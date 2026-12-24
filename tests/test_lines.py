#!/usr/bin/env python3
"""The lines of a constellation: which one runs, whose task is whose, and the old names of the constellations that
got new ones. Run: python3 tests/test_lines.py"""
import argparse
import contextlib
import io
import subprocess
import sys
import unittest
from pathlib import Path

import away  # noqa: F401  (first: it moves the tests away from this computer)

from helpers import ALICE, BOT, MALLORY, R, RUNNER, issue
from helpers_bridge import Sessions
from helpers_desk import URL
from pulsar_core import common, constellations, lines, local_settings, passes, routines, session, settings, stopping, sync, team  # noqa: E402

SQUAD = ('description = "Both."\nfirst = ["planner"]\nmax_rounds = 2\n[branches.build]\nagents = ["builder", "reviewer"]\n'
         '[branches.research]\nmark = "explore"\nagents = ["seeker"]\n')
SEEKER = "---\nname: seeker\ncan: code\nmodel: opus\neffort: high\n---\nYou seek.\n"


def task(number, *labels, user=BOT, **more):
    return issue(number, user, labels=[{"name": name} for name in labels], html_url=f"https://x/{number}", **more)


class Lines(Sessions):
    def setUp(self):
        super().setUp()
        self.own("agents/seeker.md", SEEKER)
        self.own("constellations/squad.toml", SQUAD)
        self.sync()

    def own(self, name, text):
        path = Path(self.env["PULSAR_CONFIG"]) / "demo" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def sync(self):
        self.assertEqual(sync.sync_quietly("demo", URL), "")

    def passes(self, *tasks, says=None, **world):
        """Who worked in one pass, when GitHub has these tasks. `says`: agent -> its outcomes, one after another."""
        self.world(**{f"{R}/issues": list(tasks), **world})
        ran, says = [], {name: list(outcomes) for name, outcomes in (says or {}).items()}

        def do_run(step, **more):
            ran.append(step["agent"])
            outcome = says[step["agent"]].pop(0) if says.get(step["agent"]) else ("success", "nothing to do")
            return {"outcome": outcome[0], "summary": outcome[1]}
        self.patch(session, "do_run", do_run)
        with contextlib.redirect_stdout(io.StringIO()) as said:
            passes.run_pass(routines.load_routine("demo-squad"))
        self.said = said.getvalue()
        return ran

    def test_only_a_line_with_a_ready_task_runs(self):
        for tasks, wanted in (
                ([], ["planner"]),
                ([task(1, "ready-for-agent")], ["planner", "builder", "reviewer"]),
                ([task(1, "ready-for-agent", "explore")], ["planner", "seeker"]),
                ([task(1, "in-review", "explore")], ["planner", "seeker"]),  # no pull request stands for it
                ([task(1, "ready-for-agent"), task(2, "changes-requested", "explore")], ["planner", "builder", "reviewer", "seeker"]),
                ([task(1, "blocked"), task(2, "ready-for-human", "explore")], ["planner"]),
                ([task(1, "ready-for-agent", user=MALLORY), task(2, "ready-for-agent", "explore", assignees=[ALICE], assignee=ALICE)], ["planner"])):
            with self.subTest(wanted):
                self.assertEqual(self.passes(*tasks), wanted)

    def test_a_line_without_a_task_still_goes_on_with_what_was_cut(self):
        note = common.STATE / "resume/demo-seeker.json"
        note.parent.mkdir(parents=True, exist_ok=True)
        note.write_text("{}")
        self.assertEqual(self.passes(), ["planner", "seeker"])

    def test_when_github_does_not_answer_each_line_looks_for_itself(self):
        self.patch(lines, "waiting", lambda *a: (_ for _ in ()).throw(RuntimeError("HTTP 502")))
        self.assertEqual(self.passes(), ["planner", "builder", "reviewer", "seeker"])

    def test_each_line_has_its_own_rounds(self):
        """A builder that fails costs the other line nothing, and the planner runs once."""
        both = [task(1, "ready-for-agent"), task(2, "ready-for-agent", "explore")]
        did = ("success", "Did it.")
        self.assertEqual(self.passes(*both, says={"planner": [did], "builder": [did, did, did]}), ["planner", "builder", "reviewer", "builder", "reviewer", "seeker"])
        self.assertEqual(self.passes(*both, says={"builder": [("error", "x")], "seeker": [did]}), ["planner", "builder", "reviewer", "seeker"])

    def test_a_stop_after_the_round_lets_one_line_work_and_no_second(self):
        for border, wanted in (("round", ["planner", "builder", "reviewer"]), ("session", ["planner"])):
            asked = []
            self.patch(stopping, "ends", lambda rid, now, border=border, asked=asked: bool(asked.append(now) or len(asked) > 1 and (now == "round" or border == "session")))
            self.assertEqual(self.passes(task(1, "ready-for-agent"), task(2, "ready-for-agent", "explore")), wanted)

    def test_a_session_hears_of_the_lines_and_keeps_to_its_own(self):
        by = lambda name: lines.told(routines.load_routine(f"demo-{name}"))  # noqa: E731
        self.assertIn("`research` (seeker) takes the tasks with the label `explore`", by("planner"))
        self.assertIn("only tasks with the label `explore`", by("seeker"))
        self.assertIn("Leave the tasks with the label `explore`", by("builder"))
        self.world(**{f"{R}/issues": [task(7, "afk"), task(8, "afk", "explore")], f"{R}/issues/7": task(7), f"{R}/issues/8": task(8, "explore")})
        for mark, mine, other in (("", 7, 8), ("explore", 8, 7)):
            self.session(marks=["explore"], mark=mark)
            self.assertEqual(self.ask(f"gh issue edit {mine} --add-label in-progress"), "")
            self.refuses("another line of agents takes it", f"gh issue edit {other} --add-label in-progress")
            listed = subprocess.run([sys.executable, str(RUNNER), "issues"], cwd=self.work, capture_output=True, text=True,
                                    env=dict(self.env, PULSAR_SESSION=str(self.run_dir / "session.json"), PULSAR_CAN="code")).stdout
            self.assertIn(f"#{mine} ", listed)
            self.assertIn(f"another line of agents takes them: #{other}", listed)
        constellations.change_constellations("demo", "remove", "squad")
        self.assertEqual((by("planner"), by("builder")), ("", ""), "where no line has a mark, nobody hears of one")

    def test_the_mark_is_a_label_before_the_planner_needs_it(self):
        self.world(**{f"{R}/labels": [{"name": "bug"}], f"POST {R}/labels": {}})
        self.run_("planner")
        self.assertEqual(len(self.calls(f"POST {R}/labels")), 1)
        self.world(**{f"{R}/labels": [{"name": "explore"}]})
        self.run_("planner")
        self.assertEqual(len(self.calls(f"POST {R}/labels")), 1)

    def test_the_persons_order_keeps_the_lines(self):
        constellations.change_constellations("demo", "agents", "squad", ["planner", "gardener", "builder", "seeker"])
        now = routines.load_routine("demo-squad")
        self.assertEqual((now["first"], [(line["name"], line["mark"], line["agents"]) for line in now["lines"]]),
                         (["planner", "gardener"], [("build", "", ["builder"]), ("research", "explore", ["seeker"])]))

    def test_a_wrong_table_stops_with_its_reason(self):
        self.files({".skills/azimuth/azimuth.toml": '[labels]\nblocked = "waiting"\n'})
        for text, why in ((SQUAD.replace('mark = "explore"\n', ""), "same mark, or none"), (SQUAD.replace('"explore"', '"in-review"'), "a label of its own"),
                          (SQUAD.replace("[branches.build]", 'agents = ["builder"]\n[branches.build]'), "`agents` and `loop` go away"),
                          (SQUAD.replace('["seeker"]', '["nobody"]'), "no agent 'nobody'"), (SQUAD.replace('["seeker"]', '["seeker:none"]'), "no method 'none'"),
                          (SQUAD.replace('"explore"', '"waiting"'), "a label of its own"), ('agents = ["builder"]\nfirst = ["planner"]\n', "`first` needs")):
            with self.subTest(why):
                self.own("constellations/squad.toml", text)
                self.assertIn(why, sync.sync_quietly("demo", URL))

    def test_a_person_moves_a_task_to_another_line(self):
        self.world(**{f"{R}/issues": [task(7, "ready-for-agent", "bug"), task(8, "in-progress")], f"{R}/issues/7": task(7, "ready-for-agent", "bug"),
                      f"{R}/issues/8": task(8, "in-progress"), f"POST {R}/issues/7/labels": {}, f"DELETE {R}/issues/7/labels/explore": {}, f"{R}/labels": [{"name": "explore"}]})
        self.look()
        state = self.state()
        self.assertEqual([(t["number"], t["mark"]) for t in state["tasks"]], [(7, ""), (8, "")])
        squad = next(c for c in state["constellations"] if c["id"] == "squad")
        self.assertEqual((squad["first"], squad["lines"][1]), (["planner"], {"id": "research", "mark": "explore", "agents": ["seeker"]}))
        self.done("task-line", number=7, mark="explore")
        self.serve({f"{R}/issues/7": task(7, "ready-for-agent", "explore")})
        self.done("task-line", number=7, mark="")
        self.assertEqual((self.calls("PATCH"), len(self.calls(f"POST {R}/issues/7/labels")), len(self.calls(f"DELETE {R}/issues/7/labels/explore"))), ([], 1, 1),
                         "never the whole list: somebody can add a label at this moment")
        self.refused("An agent works on #8 now", "task-line", number=8, mark="explore")
        self.refused("No constellation here takes tasks with the label secret", "task-line", number=7, mark="secret")


class Names(Sessions):
    """A constellation of pulsar that has a new name since 0.3.19."""

    def test_an_old_name_finds_the_new_one(self):
        constellations.change_constellations("demo", "back", "nightly-dev")
        with contextlib.redirect_stdout(io.StringIO()):
            settings.set_local(argparse.Namespace(repo="demo", setting="nightly-dev.builder.model", value="haiku", unset=False))
        self.assertEqual(local_settings.local_settings("demo")["constellations"]["dev-squad"]["agents"], {"builder": {"model": "haiku"}})
        self.assertEqual(routines.load_routine("demo-dev-cycle")["id"], "demo-dev-squad")
        self.look()
        self.done("set", constellation="nightly-dev", agent=None, key="on", value=False)
        self.assertFalse(routines.load_routine("demo-dev-squad")["enabled"])

    def test_a_settings_file_with_an_old_name_holds_for_the_new_one(self):
        local_settings.local_file("demo").write_text('[constellations.nightly-dev]\nschedule = "*-*-* 03:00:00"\nruns = 2\n[constellations.dev-squad]\nruns = 3\n')
        self.assertEqual(sync.sync_quietly("demo", URL), "")
        now = routines.load_routine("demo-dev-squad")
        self.assertEqual((now["schedule"], now["runs"]), ("*-*-* 03:00:00 Europe/Rome", 3))

    def test_a_team_under_old_names_keeps_them_all(self):
        """Two that both ran go on as two, and the new one is not there a third time."""
        folder = Path(self.env["PULSAR_CONFIG"]) / "demo/constellations"
        for name in ("dev-cycle", "nightly-dev"):
            (folder / f"{name}.toml").write_text('agents = ["builder"]\n')
        self.assertEqual({"dev-cycle", "nightly-dev", "dev-squad"} & team.constellations("demo").keys(), {"dev-cycle", "nightly-dev"})
        local_settings.change_local("demo", "constellations.nightly-dev", "schedule", "*-*-* 03:00:00")
        self.assertEqual(sync.sync_quietly("demo", URL), "")
        self.assertEqual(routines.load_routine("demo-nightly-dev")["schedule"], "*-*-* 03:00:00 Europe/Rome")
        with self.assertRaises(SystemExit):
            routines.load_routine("demo-dev-squad")


if __name__ == "__main__":
    unittest.main(verbosity=1)
