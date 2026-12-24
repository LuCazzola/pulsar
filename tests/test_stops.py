#!/usr/bin/env python3
"""What holds paid work back on this computer: the pause (pulsar_core/pause.py) and the budget (spend.py)."""
import datetime as dt
import sys
import unittest
import uuid
from pathlib import Path
from unittest import mock

import away  # noqa: F401  (first: it moves the tests away from this computer)

import test_locks as L
from test_trust import git
from pulsar_core import (  # noqa: E402
    disk, history, merging, milestone_texts, pause, repositories, routines, session, spend,
)

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

COSTS = ", total_cost_usd={}"


class Stops(L.Sessions):
    def setUp(self):
        super().setUp()
        self.addCleanup(pause.lift, "demo", person=True)
        spend.ledger("demo").unlink(missing_ok=True)
        self.ran = self.run_dir / "ran"

    def budget(self, text):
        path = self.checkout / ".skills/pulsar/config.toml"
        config = path.read_text().split("[budget]")[0]
        self.files({".skills/pulsar/config.toml": f"{config}[budget]\n{text}\n"})
        self.accept()  # what it pays is one of the settings that a computer accepts

    def line(self, agent="builder", usd=None, ended=True, days=0, by="", **more):
        with spend.changing("demo") as found:
            found[uuid.uuid4().hex] = {"agent": agent, "by": by, "at": (dt.datetime.now() - dt.timedelta(days=days)).isoformat(timespec="seconds"), "usd": usd, "ended": ended, **more}

    def test_a_session_and_its_cost(self):
        self.budget("daily_usd = 1")
        self.assertEqual(self.run_("builder", extra=COSTS.format(0.4))["outcome"], "success")
        self.assertEqual((spend.spent("demo", dt.datetime.min), spend.over("demo")), ((0.4, False), ""))
        self.line(agent="gone since", usd=0.6)
        self.assertEqual(spend.over("demo"), "today's budget is spent ($1.00 of $1)")

    def test_a_session_that_told_no_cost_counts_at_the_highest_of_its_agent(self):
        self.budget("daily_usd = 5")
        self.line(usd=3, days=2)
        self.line(usd=1, days=2)
        self.line(agent="planner", usd=9, days=2)
        self.line()
        self.assertEqual((spend.spent("demo", dt.datetime.now() - dt.timedelta(hours=1)), spend.over("demo")), ((3, False), ""))
        self.line(ended=False)  # it was killed, or it runs now
        self.assertIn("today's budget is spent ($6.00 of $5)", spend.over("demo"))

    def test_with_no_cost_known_at_all_nothing_more_starts(self):
        self.budget("daily_usd = 5")
        self.line(ended=False)
        self.assertEqual(spend.over("demo"), "", "the first session of all runs now")
        self.line()
        self.assertIn("a session ended today without its cost", spend.over("demo"))
        self.budget("")
        self.assertEqual(spend.over("demo"), "")

    def test_a_session_that_was_killed_ends_with_its_time(self):
        self.budget("daily_usd = 5")
        self.line(ended=False, until=(dt.datetime.now() + dt.timedelta(hours=1)).isoformat(timespec="seconds"))
        self.assertEqual(spend.over("demo"), "", "it can still run")
        self.line(ended=False, until=(dt.datetime.now() - dt.timedelta(seconds=5)).isoformat(timespec="seconds"))
        self.assertIn("a session ended today without its cost", spend.over("demo"))

    def test_a_full_disk_at_the_end_skips_nothing(self):
        """What comes after the ledger ends the app's token and looks at what changed."""
        ended = []
        with mock.patch.object(spend, "end", side_effect=OSError(28, "No space left on device")), \
                mock.patch.object(disk, "watch_size", lambda *a: lambda: ended.append(1)):
            self.run_("builder")
        self.assertEqual(ended, [1])

    def test_the_runners_pause_ends_only_by_a_person(self):
        pause.put("demo", "the app changed main")
        self.assertEqual(pause.lift("demo"), "the app changed main")
        self.assertTrue(pause.on("demo"))
        self.assertEqual((pause.lift("demo", person=True), pause.on("demo")), ("", False))

    def test_a_ledger_that_cannot_be_read_holds_a_budget_and_no_run_without_one(self):
        spend.ledger("demo").parent.mkdir(exist_ok=True)
        for text in ("{", "[]", "3", '{"a": 1}', '{"a": {}}', '{"a": {"at": 3}}'):
            spend.ledger("demo").write_text(text)
            self.budget("daily_usd = 5")
            self.assertIn("cannot be read", spend.over("demo"))
        self.budget("")
        spend.ledger("demo").write_text("{")
        self.assertEqual(spend.over("demo"), "")
        self.assertEqual(self.run_("builder")["outcome"], "success")

    def test_a_run_has_a_budget_of_its_own(self):
        self.budget("run_usd = 1")
        self.line(usd=5)
        self.line(usd=1, by="demo-nightly")
        ago = dt.datetime.now() - dt.timedelta(minutes=1)
        self.assertIn("this run reached its budget", spend.over("demo", "demo-nightly", ago))
        self.assertEqual((spend.over("demo", "demo-weekly", ago), spend.over("demo")), ("", ""))

    def test_one_agent_alone_has_the_same_budget(self):
        self.budget("daily_usd = 1")
        self.line(usd=2)
        meta = session.run_alone(routines.load_routine("demo-builder"))
        self.assertEqual(meta["outcome"], "budget")
        self.assertIn("today's budget is spent", history.last_meta("demo-builder")["summary"])

    def test_a_pause_that_comes_during_the_setup(self):
        for resumed in (False, True):  # a cut session stays to be taken up again
            if resumed:
                self.assertEqual(self.run_("builder", extra=", is_error=True")["outcome"], "error")
            with mock.patch.object(milestone_texts, "milestones", lambda routine, real=milestone_texts.milestones: (pause.put("demo"), real(routine))[1]):
                meta = self.run_("builder", f"open({str(self.ran)!r}, 'w')")
            self.assertEqual((meta["outcome"], self.ran.exists()), ("paused", False))
            pause.lift("demo")
        self.assertTrue(self.run_("builder")["resumed"])

    def test_in_a_pause_nothing_goes_to_github(self):
        base = repositories.base_clone("demo", L.D.URL)
        self.files({"new.txt": "x"})
        repositories.base_clone("demo", L.D.URL)
        pause.put("demo")
        tip = lambda: git(self.checkout, "ls-remote", "origin", L.D.MAIN).stdout  # noqa: E731
        before = tip()
        self.assertEqual(repositories.follow_default(base, L.D.MAIN), "")
        merging.open_collection_pulls("demo")
        self.assertEqual((tip(), self.calls("POST")), (before, []))
        with mock.patch.object(merging, "unvouched", lambda *a: ""):
            self.assertEqual(merging.vouch(base, L.pull(20, L.OWNER, ref=L.D.MAIN, base="main")), "pulsar is paused")
        self.assertEqual(self.calls("POST"), [])
        pause.lift("demo")
        self.assertEqual(repositories.follow_default(base, L.D.MAIN), "")
        self.assertNotEqual(tip(), before)

    def test_a_damaged_file_holds_up_only_itself(self):
        bad = routines.routine_path("zother")
        bad.write_text("")
        self.addCleanup(bad.unlink, True)
        with mock.patch.object(sys, "stderr") as said:
            self.assertIn("demo-builder", [r["id"] for r in routines.all_routines()])
        self.assertIn("zother.json is damaged", "".join(c.args[0] for c in said.write.call_args_list))
        note = Path(self.env["PULSAR_HOME"]) / "resume/demo-builder.json"
        for text in ("", "[]", "{}", "null"):
            note.parent.mkdir(exist_ok=True)
            note.write_text(text)
            self.assertEqual(self.run_("builder")["outcome"], "success", text)


if __name__ == "__main__":
    unittest.main()
