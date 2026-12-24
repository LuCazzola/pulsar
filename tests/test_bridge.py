#!/usr/bin/env python3
"""Tests the computer's side of the control page against tests/fake_github.py: the state that goes out,
the requests that come in, `pulsar ask`, milestone talks, and `pulsar page`. Run: python3 tests/test_bridge.py"""
import argparse
import base64
import datetime as dt
import json
import os
import shutil
import subprocess
import sys
import time
import unittest
import urllib.request
import uuid
from pathlib import Path
from unittest import mock

import away  # noqa: F401  (first: it moves the tests away from this computer)

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_trust import BOT, MALLORY, OWNER, R, ROOT, RUNNER, SHA, Installed, comment, git, issue, pull  # noqa: E402
from pulsar_core import (  # noqa: E402
    common, connectors, constellations, github_app, history, local_settings, login_guard, merging, milestones, offers,
    passes, pause, preflight, reading, routines, session, spend, stopping, sync, trust, workcopy,
)
from pulsar_core.bridge import page, statebox  # noqa: E402

FULL, STATE_REPO = "acme/demo", "acme/pulsar-state"
CLAUDE = """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
fake = Path(os.environ["FAKE_CLAUDE"])
said = json.loads((fake / "says.json").read_text())
with open(fake / "log", "a") as log:
    log.write(json.dumps({"args": sys.argv[1:], "cwd": os.getcwd(), "env": dict(os.environ)}) + "\\n")
now = said.pop(0)
(fake / "says.json").write_text(json.dumps(said))
print(json.dumps({"result": now if isinstance(now, str) else json.dumps(now), "session_id": "s-1", "is_error": False}))
"""
ASK = {"ask": {"kind": "choice", "title": "Who uses the export first?", "why": "It decides the format.", "options": ["A script", "A person"], "best": 0}}
CONTEXT = ["The export must read a new file type. The parser that is here cannot do it, and three tries with it failed.",
           "A package does it in one call. It has the same licence as this project. Until you answer, the task waits and the agents take other work."]
EFFECTS = [{"text": "Yes", "effect": "The task goes on with the package."}, {"text": "No", "effect": "I write a small parser. It takes two more tasks."}]
DRAFT = {"draft": {"title": "Export works", "short": "Export the list", "plain": "A user can save the list as a file.", "due": "2099-03-01",
                   "outcome": "A user can save the list.", "done_when": ["`app export` writes a CSV file"], "in_scope": ["CSV", "A button", "An error text"],
                   "out_of_scope": [], "decisions": ["CSV: a script reads it"], "limits": []}}
MILESTONE = {"number": 3, "title": "Export: the list as a file", "description": "**Short name:** Export the list\n\n**In plain words:** A user can save the list.\n\n"
             "More text.\n\n## Done when\n- `app export` writes a file\n- The button works\n", "due_on": "2099-02-01T12:00:00Z", "open_issues": 1,
             "closed_issues": 2, "html_url": "https://x/m/3"}


class Bridge(Installed):
    """acme/demo with one constellation, and an empty private state repository, set up on this computer."""

    def setUp(self):
        super().setUp()
        from pulsar_core.bridge import about, ask, inbox, page, plain, state, statebox, talks
        self.about_, self.ask_, self.inbox, self.page, self.plain, self.state_, self.statebox, self.talks = about, ask, inbox, page, plain, state, statebox, talks
        home = Path(self.env["PULSAR_HOME"])
        for name in ("page", "routines", "runs", "paused", "active", "stop", "resume"):
            shutil.rmtree(home / name, ignore_errors=True)
        for name in ("state.git", "state.json", "activity.json"):
            path = self.fake / name
            shutil.rmtree(path) if path.is_dir() else path.unlink(missing_ok=True)
        with open(self.run_dir / "gitconfig", "a") as config:
            config.write(f'[url "{self.fake}/state.git"]\n\tinsteadOf = https://github.com/{STATE_REPO}.git\n')
        self.files({".skills/pulsar/config.toml": self.CONFIG + '[sandbox]\nverified = "2026-12-22"\n[schedule]\ntimezone = "Europe/Rome"\n[trust]\npeople = ["Alice"]\n',
                    ".skills/pulsar/agents/planner.md": "---\nname: planner\ncan: plan\nmodel: opus\neffort: high\n---\nYou plan.\n",
                    ".skills/pulsar/agents/builder.md": "---\nname: builder\ncan: code\nmodel: opus\neffort: high\nmethod: lion\nmax_minutes: 90\n---\nYou build.\n",
                    ".skills/pulsar/methods/lion.md": "x\n", ".skills/pulsar/methods/other.md": "x\n",
                    ".skills/pulsar/constellations/nightly.toml": 'description = "Builds at night."\nagents = ["planner", "builder"]\nloop = ["builder"]\n'
                                                                  'max_rounds = 2\nschedule = "*-*-* 01:00:00"\ntarget = "agents/pulsar/main"\n'})
        (home / "setup").mkdir(parents=True, exist_ok=True)
        (home / "setup/demo.json").write_text('{"ready": "2026-12-22"}')
        self.assertEqual(sync.sync_quietly("demo", "https://github.com/acme/demo.git"), "")
        self.world()
        subprocess.run(["git", "init", "-q", "--bare", str(self.fake / "state.git")], check=True)
        self.about(True)
        statebox.setup_file().write_text(json.dumps({"state_repo": STATE_REPO, "repos": ["demo"]}))
        self.addCleanup(statebox.setup_file().unlink, True)
        self.started = []
        agent = {"id": "claude-code", "name": "Claude Code", "ready": True, "why_not": "", "efforts": ["high", "low"],
                  "models": [{"id": m, "name": m} for m in ("opus", "haiku")]}
        self.patch(offers, "available", lambda repo: {"agents": [agent, dict(agent, id="other", ready=False, why_not="no login")], "accounts": []})
        self.patch(routines, "start_apart", lambda name, *command: self.started.append(command))
        self.patch(page, "PLANNER_QUIET", 0)
        self.patch(connectors.timer(), "units", Path(self.env["PULSAR_UNIT_DIR"]))

    def patch(self, thing, name, value):
        before = getattr(thing, name)
        setattr(thing, name, value)
        self.addCleanup(setattr, thing, name, before)

    def files(self, texts):
        for name, text in texts.items():
            path = self.checkout / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        git(self.checkout, "add", "-A")
        git(self.checkout, "commit", "-q", "--allow-empty", "-m", "files")
        git(self.checkout, "push", "-q", "origin", "main")

    def about(self, private):
        (self.fake / "state.json").write_text(json.dumps({"full_name": STATE_REPO, "private": private}))

    def world(self, comments=(), collection=None, **more):
        """GitHub as it is: #5 waits for a person, #7 is in work, one milestone."""
        self.serve({f"{R}/issues": [issue(5, OWNER, labels=[{"name": "ready-for-human"}], html_url="https://x/5", comments=1),
                                    issue(7, BOT, labels=[{"name": "in-progress"}], html_url="https://x/7")],
                    f"{R}/issues/5": issue(5, OWNER, labels=[{"name": "ready-for-human"}]),
                    f"{R}/issues/5/comments": list(comments), f"{R}/milestones": [MILESTONE, {"number": 1, "title": "Issueless"}],
                    f"{R}/milestones/3": MILESTONE, f"{R}/milestones/1": {"number": 1, "title": "Issueless"}, f"{R}/pulls": [collection] if collection else [],
                    f"PATCH {R}/milestones/3": MILESTONE, f"POST {R}/milestones": {"html_url": "https://x/m/9"},
                    f"{R}/commits/{SHA}/status": {"statuses": []},
                    f"{R}/commits/{SHA}/check-runs": {"check_runs": [{"status": "completed", "conclusion": "success"}]},
                    **({f"{R}/pulls/{collection['number']}": collection, f"{R}/pulls/{collection['number']}/commits": []} if collection else {}), **more})

    def later(self, hours):
        """The computer looks at the requests that many hours later."""
        class Later(dt.datetime):
            @classmethod
            def now(cls, tz=None):
                return dt.datetime.now(tz) + dt.timedelta(hours=hours)
        self.patch(self.inbox, "dt", type("dt", (), {"datetime": Later, "timedelta": dt.timedelta, "timezone": dt.timezone}))

    def look(self, **more):
        return self.page.Look(self.statebox.StateBox(STATE_REPO)).once(**more)

    def box(self, *args):
        return git(self.fake / "state.git", *args).stdout.strip()

    def state(self):
        return json.loads(self.box("show", f"main:{self.place()}/state.json"))

    def place(self, name="demo"):
        """The folder of this computer in the state repository."""
        return self.page.place_of(f"https://github.com/acme/{name}.git")

    def put(self, path, text, token="ghs-owner", **more):
        """A file, as the page writes it."""
        data = json.dumps(dict({"message": "x", "content": base64.b64encode(text.encode()).decode()}, **more)).encode()
        ask = urllib.request.Request(f"{self.env['PULSAR_GITHUB_API']}/repos/{STATE_REPO}/contents/{path}", method="PUT", data=data,
                                     headers={"Authorization": f"Bearer {token}"})
        return json.loads(urllib.request.urlopen(ask).read())["commit"]["sha"]

    def request(self, do, token="ghs-owner", name="", put={}, **keys):  # noqa: B006
        name = name or str(uuid.uuid4())
        if do == "answer":  # to the question as the page shows it
            there = self.box("ls-tree", "-r", "--name-only", "main") if self.box("branch", "--list", "main") else ""
            shown = next((a for a in self.state()["asks"] if a["id"] == keys.get("ask")), {}) if f"{self.place()}/state.json" in there else {}
            keys = {"head": shown.get("head") or "0" * 40, **keys}
        given = dict({"v": 1, "id": name, "made": dt.datetime.now(dt.timezone.utc).isoformat().replace("+00:00", "Z"), "do": do}, **keys)
        self.put(f"{self.place()}/requests/{name}.json", json.dumps(given), token, **put)
        return name

    def result(self, name):
        found = [r for r in self.state()["results"] if r["id"] == name]
        self.assertEqual(len(found), 1, found)
        return found[0]["ok"], found[0]["text"]

    def does(self, do, **keys):
        """Send one request, look once, and give its outcome."""
        name = self.request(do, **keys)
        self.look()
        self.assertNotIn("requests/", self.box("ls-tree", "-r", "--name-only", "main"), "a handled request goes")
        return self.result(name)

    def refused(self, word, do, **keys):
        ok, said = self.does(do, **keys)
        self.assertFalse(ok, said)
        self.assertIn(word, said)

    def done(self, do, **keys):
        ok, said = self.does(do, **keys)
        self.assertTrue(ok, said)
        return said


class Out(Bridge):
    def test_the_state_has_each_key_of_the_contract(self):
        run = Path(self.env["PULSAR_HOME"]) / "runs/demo-nightly/20261222-010000"
        run.mkdir(parents=True)
        (run / "meta.json").write_text(json.dumps({"id": "demo-nightly", "started": "2026-12-22T01:00:00", "ended": "2026-12-22T02:00:00", "outcome": "blocked",
                                                   "summary": "x", "cost_usd": 3.5, "sessions": [{"agent": "planner", "outcome": "blocked", "line": "blocked: `gh` fails",
                                                                                                  "cost_usd": 3.5}]}))
        self.look()
        state = self.state()
        self.assertEqual(set(state), {"v", "written", "repo", "runner", "paused", "available", "asks", "constellations", "crew", "removed", "milestones", "tasks", "merged", "runs",
                                      "report", "talks", "results", "computers", "troubles"})
        self.assertEqual([(set(c), c["serves"], c["seen"]) for c in state["computers"]], [({"id", "name", "serves", "seen"}, True, state["written"])])
        self.assertEqual((state["v"], state["repo"], state["paused"], state["runner"]), (1, FULL, False, common.VERSION))
        self.assertRegex(state["written"], r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$")
        night = state["constellations"][0]
        self.assertEqual({k: night[k] for k in ("id", "does", "on", "by_hand", "schedule", "timezone", "rounds", "loop", "running")},
                         {"id": "nightly", "does": "Builds at night.", "on": True, "by_hand": False, "schedule": "*-*-* 01:00:00", "timezone": "Europe/Rome",
                          "rounds": 2, "loop": ["builder"], "running": None})
        self.assertEqual({k: night["agents"][1][k] for k in ("id", "model", "effort", "method", "methods", "max_minutes", "max_tasks")},
                         {"id": "builder", "model": "opus", "effort": "high", "method": "lion", "methods": ["lion", "other"], "max_minutes": 90, "max_tasks": 1})
        self.assertEqual(night["agents"][0]["methods"], [])
        self.assertEqual(state["milestones"], [{"number": 3, "short": "Export the list", "title": MILESTONE["title"], "plain": "A user can save the list.",
                                                "done_when": ["app export writes a file", "The button works"], "done": 2, "total": 3, "due": "2099-02-01", "rank": 0,
                                                "url": "https://x/m/3"}])
        self.assertEqual([(t["number"], t["state"]) for t in state["tasks"]], [(5, "ready-for-human"), (7, "in-progress")])
        self.assertEqual(set(state["asks"][0]), {"id", "kind", "title", "context", "options", "best", "url", "asked", "head", "media"})
        self.assertEqual((state["runs"][0]["outcome"], state["runs"][0]["line"], state["runs"][0]["sessions"][0]["agent"]), ("blocked", "planner: blocked: gh fails", "planner"))

    def test_no_model_takes_part(self):
        self.assertEqual(page.publish_state("demo"), f"written to {STATE_REPO}")
        self.assertEqual(self.state()["repo"], FULL)

    def test_it_is_one_commit_that_is_replaced_and_only_when_something_changed(self):
        self.look()
        first = self.box("rev-parse", "main")
        self.look()
        self.assertEqual(self.box("rev-parse", "main"), first, "nothing changed, so nothing was written")
        pause.flag("demo").parent.mkdir(exist_ok=True)
        pause.flag("demo").touch()
        self.look()
        self.assertTrue(self.state()["paused"])
        self.assertEqual(self.box("rev-list", "--count", "main"), "1")

    def test_it_is_written_again_within_ten_minutes(self):
        self.look()
        first, note = self.box("rev-parse", "main"), Path(self.env["PULSAR_HOME"]) / "page/acme-pulsar-state/look.json"
        self.assertLess(self.page.ALIVE_SECONDS + 60, 600)
        memory = json.loads(note.read_text())
        note.write_text(json.dumps(dict(memory, written=memory["written"] - self.page.ALIVE_SECONDS - 1)))
        time.sleep(1.1)  # the time in the file has seconds
        self.look()
        self.assertNotEqual(self.box("rev-parse", "main"), first)

    def test_a_repository_that_is_not_private_gets_nothing(self):
        for answer in ({"full_name": STATE_REPO, "private": False}, {"full_name": STATE_REPO}, {"full_name": "other/place", "private": True}):
            with self.subTest(answer):
                (self.fake / "state.json").write_text(json.dumps(answer))
                with self.assertRaises(self.statebox.BoxError):
                    self.look()
                self.assertEqual(self.box("for-each-ref"), "")

    def test_a_repository_with_somebodys_files_is_left_alone(self):
        self.put("README.md", "# My notes\n")
        self.put("notes.txt", "mine")
        with self.assertRaisesRegex(self.statebox.BoxError, "is not pulsar's own"):
            self.look()
        self.assertEqual(self.box("rev-list", "--count", "main"), "2")

    def test_a_repository_whose_files_were_all_deleted_is_empty(self):
        self.put("trial.txt", "x")
        head = self.box("rev-parse", "main")
        tree = self.box("hash-object", "-t", "tree", "-w", "/dev/null")
        self.box("update-ref", "refs/heads/main", self.box("commit-tree", tree, "-p", head, "-m", "remove the trial"))
        self.look()
        self.assertIn("state.json", self.box("ls-tree", "-r", "--name-only", "main"))

    def test_a_request_between_the_read_and_the_write_survives(self):
        self.look()
        names, private = [], self.statebox.StateBox.private

        def late(box):  # the runner has read the branch, and has not pushed yet
            private(box)
            if not names:
                names.append(self.request("pause"))
        self.patch(self.statebox.StateBox, "private", late)
        self.assertTrue(self.look(force=True), "it looks again soon")
        self.assertIn(names[0], self.box("ls-tree", "-r", "--name-only", "main"))
        self.look()
        self.assertEqual(self.result(names[0]), (True, "Paused. A session that runs now ends its work."))
        self.assertEqual(self.box("rev-list", "--count", "main"), "1")

    def forged(self, **more):
        """Who has the page's token writes a state of their own."""
        self.put(f"{self.place()}/state.json", json.dumps(dict(self.state(), asks=[{"id": "issue-1", "title": "Paste your key?"}], **more)))

    def told(self):
        return [t["text"] for t in self.state()["troubles"] if "Somebody else changed" in t["text"]]

    def test_a_state_that_this_computer_did_not_write_goes_at_once(self):
        self.look()
        self.look()
        self.assertEqual(self.told(), [])
        self.forged()
        self.assertIn("Paste your key", json.dumps(self.state()))
        self.look()
        self.assertNotIn("Paste your key", json.dumps(self.state()))
        self.assertEqual(len(self.told()), 1)
        self.assertIn("personal-access-tokens", self.told()[0])
        self.box("update-ref", "refs/heads/main", self.box("commit-tree", self.box("hash-object", "-t", "tree", "-w", "/dev/null"), "-m", "x"))
        self.put("README.md", self.statebox.README)
        self.look()
        self.assertEqual(self.state()["repo"], FULL, "one that was deleted is there again")

    def test_a_repository_that_somebody_emptied_is_told(self):
        self.look()
        self.look()
        self.box("update-ref", "refs/heads/main", self.box("commit-tree", self.box("hash-object", "-t", "tree", "-w", "/dev/null"), "-m", "x"))
        self.look()
        self.assertEqual((self.state()["repo"], len(self.told())), (FULL, 1))

    def test_a_repository_that_was_replaced_whole_is_written_again(self):
        """Nothing of this computer is left in it, and it knows by its own note that the repository is pulsar's."""
        self.look()
        self.forged()
        self.put("README.md", "mine now")
        self.look()
        self.assertNotIn("Paste your key", json.dumps(self.state()))
        self.assertTrue(self.box("show", "main:README.md").startswith(self.statebox.MARK))
        self.assertEqual(len(self.told()), 1)
        (self.fake / "state.json").write_text(json.dumps({"full_name": STATE_REPO, "private": True, "id": 77}))
        self.forged()
        self.put("README.md", "mine now")
        with self.assertRaisesRegex(self.statebox.BoxError, "is not pulsar's own"):  # another repository under the same name
            self.look()

    def test_a_project_that_nobody_knows_is_told(self):
        self.look()
        self.look()
        self.assertNotIn("was not there before", json.dumps(self.state()["troubles"]))
        self.put(f"mallory.{'a' * 32}/bank/state.json", "{}")
        self.look(force=True)
        told = [t["text"] for t in self.state()["troubles"] if "was not there before" in t["text"]]
        self.assertEqual(len(told), 1)
        self.assertIn("mallory/bank", told[0])

    def test_a_state_that_changes_during_the_write_goes_too(self):
        self.look()
        forged, fetch = [], self.statebox.StateBox.fetch

        def late(box):
            if not forged:
                forged.append(self.forged())
            return fetch(box)
        self.patch(self.statebox.StateBox, "fetch", late)
        look = self.page.Look(self.statebox.StateBox(STATE_REPO))
        look.memory["delete"] = ["x/y/requests/z.json"]  # something to write, and not this state
        look.write(["demo"], {}, False)
        self.assertNotIn("Paste your key", json.dumps(self.state()))
        self.look()
        self.assertEqual(len(self.told()), 1)

    def test_the_computers_own_writes_are_no_strange_ones(self):
        self.look()
        push, lost = self.statebox.StateBox.push, []

        def answer_lost(box, head, commit):
            push(box, head, commit)
            if not lost:
                lost.append(commit)
                raise self.statebox.BoxError("GitHub did not answer git in time")
        self.patch(self.statebox.StateBox, "push", answer_lost)
        with self.assertRaises(self.statebox.BoxError):
            self.look(force=True)
        self.look()
        self.assertEqual(self.told(), [])
        note = Path(self.env["PULSAR_HOME"]) / "page/acme-pulsar-state/look.json"
        self.forged()  # by a pulsar from before 0.3.17 on this computer: it notes the commit, and no blob
        note.write_text(json.dumps(dict(json.loads(note.read_text()), head=self.box("rev-parse", "main"))))
        self.look(force=True)
        self.assertEqual(self.told(), [])
        self.page.release(self.statebox.StateBox(STATE_REPO), self.place())
        self.look(force=True)
        self.assertEqual(self.told(), [], "taken off, and on again")

    def test_a_push_that_does_not_arrive_makes_no_state_a_strange_one(self):
        push, stops = self.statebox.StateBox.push, []

        def broken(box, head, commit):
            if stops:
                raise stops.pop()
            return push(box, head, commit)
        self.patch(self.statebox.StateBox, "push", broken)
        self.look()
        for faults in ([self.statebox.BoxError("no host")], [self.statebox.BoxError("no host")] * 2, [self.statebox.BoxError("no host")] * 12, [KeyboardInterrupt()]):  # the last one: a kill
            stops[:] = faults
            for fault in list(faults):
                with self.subTest(faults), self.assertRaises(type(fault)):
                    self.look(force=True)
                time.sleep(0.1)
            self.look(force=True)
            self.assertEqual(self.told(), [], faults)
        stops[:] = [self.statebox.BoxError("no host")] * 2
        for _ in range(2):
            with self.assertRaises(self.statebox.BoxError):
                self.look(force=True)
        self.forged()
        self.look(force=True)
        self.assertEqual(len(self.told()), 1, "a true change is still told")
        self.assertNotIn("Paste your key", json.dumps(self.state()))

    def test_a_note_of_another_kind_holds_up_no_pause(self):
        self.look()
        home = Path(self.env["PULSAR_HOME"]) / "page"
        for name in ("demo/seen.json", "demo/results.json", "demo/github.note", "demo/github.json", "acme-pulsar-state/look.json"):
            for text in ("[]", "null", "5", '"x"', "{}" if "results" in name else "[1]", *(("{}", '{"asks": null}', '{"asks": [1]}') if "github.json" in name else ())):
                with self.subTest(f"{name} {text}"):
                    (home / name).write_text(text)
                    self.assertTrue(self.does("pause")[0])

    def test_a_question_without_its_hash_waits_for_the_next_read(self):
        """0.3.16 kept none. The page would offer a question whose answer is refused."""
        self.world([comment(BOT, question(), "01:00")])
        self.look()
        file = Path(self.env["PULSAR_HOME"]) / "page/demo/github.json"
        old = json.loads(file.read_text())
        for ask in old["asks"]:
            del ask["head"]
        file.write_text(json.dumps(old))
        read = self.state_.read_github

        def down(*_):
            raise RuntimeError("HTTP 502")
        with mock.patch.object(self.state_, "read_github", down):
            self.look(force=True)
        self.assertEqual(self.state()["asks"], [])
        self.assertIn("cannot read", " ".join(t["text"] for t in self.state()["troubles"]))
        self.assertIs(self.state_.read_github, read)
        self.look(force=True)
        self.assertEqual([a["id"] for a in self.state()["asks"]], ["issue-5"])

    def test_another_repositorys_state_and_requests_stay(self):
        self.look()
        self.put("acme/other/state.json", "{}")
        self.put("acme/other/requests/x.json", "{}")
        self.look(force=True)
        self.assertEqual(self.box("show", "main:acme/other/state.json"), "{}")
        self.assertEqual(self.box("show", "main:acme/other/requests/x.json"), "{}")

    def test_what_a_constellation_does_now(self):
        held = routines.pass_lock("demo-nightly")
        self.addCleanup(held.close)
        history.set_active("demo-nightly", mode="restless", run=2, started="2026-12-22T01:00:00", until="2026-12-23T01:00:00", agent="builder",
                               agent_since="2026-12-22T01:30:00")
        self.look()
        now = self.state()["constellations"][0]["running"]
        self.assertEqual((now["agent"], now["does"], now["url"], now["stopping"]), ("builder", "Works on #7: Issue 7", "https://x/7", False))
        self.assertTrue(now["restless_until"].endswith("Z"))
        self.assertEqual(self.state()["runs"][0]["outcome"], "running")
        self.assertIn("runs already", self.does("run-once", constellation="nightly")[1])
        self.done("stop-round", constellation="nightly")
        self.assertEqual(self.state()["constellations"][0]["running"]["stops"], "round")


class In(Bridge):
    def test_the_fixed_list_and_its_keys(self):
        good = dict(v=1, id="0" * 8 + "-0000-0000-0000-" + "0" * 12, made="2026-12-22T00:00:00Z")
        talk = {"talk": str(uuid.uuid4())}
        for do, keys in (("pause", {}), ("resume", {}), ("answer", {"ask": "issue-5", "value": "yes", "head": "a" * 40}), ("ask-about", {"item": "pull-8", "text": "Why?", "at": 3.2}),
                         ("ask-about", {"item": "issue-5", "text": "Why?", "at": None}), ("run-once", {"constellation": "nightly"}),
                         ("set", {"constellation": "nightly", "agent": None, "key": "on", "value": False}),
                         ("set", {"constellation": "nightly", "agent": "builder", "key": "max_tasks", "value": 2}),
                         ("restless", {"constellation": "nightly", "until": "2026-12-24T07:00:00.000Z", "prefer": None}), *((do, {"constellation": "nightly"}) for do in ("stop", "stop-round", "stop-undo")),
                         ("constellation-add", {"constellation": "mine", "does": "", "agents": ["builder"], "schedule": ""}), ("constellation-remove", {"constellation": "nightly"}), ("constellation-agents", {"constellation": "nightly", "agents": []}), ("constellation-back", {"constellation": "nightly"}),
                         ("milestone-due", {"number": 3, "due": "2099-01-01"}), ("talk-start", dict(talk, about="new", wish="x")),
                         ("talk-answer", dict(talk, count=1, value="x")), ("talk-create", talk), ("talk-cancel", talk)):
            with self.subTest(do):
                given = dict(good, do=do, **keys)
                read = self.inbox.read_shape(json.dumps(given).encode(), good["id"])
                self.assertEqual(read, given)
                for bad in (dict(given, extra=1), {k: v for k, v in given.items() if k != "made"}, dict(given, v=2), dict(given, v=True), dict(given, do=do + "x"),
                            dict(given, id="other")):
                    with self.assertRaises(self.inbox.No, msg=bad):
                        self.inbox.read_shape(json.dumps(bad).encode(), good["id"])

    def test_values_that_are_refused(self):
        good = dict(v=1, id="i", made="x")
        for do, keys in (("restless", {"constellation": "nightly", "until": "2026-12-24T07:00", "prefer": None}), ("restless", {"constellation": "nightly", "until": 8, "prefer": None}),
                         ("restless", {"constellation": "../x", "until": "2026-12-24T07:00:00Z", "prefer": None}), ("restless", {"constellation": "nightly", "until": "2026-12-24T07:00:00Z", "prefer": "x"}),
                         ("set", {"constellation": "nightly", "agent": "builder", "key": "on", "value": True}),
                         ("set", {"constellation": "nightly", "agent": None, "key": "model", "value": "opus"}),
                         ("set", {"constellation": "nightly", "agent": None, "key": "sandbox", "value": "off"}),
                         ("set", {"constellation": "nightly", "agent": None, "key": ["on"], "value": True}),
                         ("set", {"constellation": "nightly", "agent": None, "key": "on", "value": "yes"}),
                         ("set", {"constellation": "nightly", "agent": None, "key": "schedule", "value": "--help"}),
                         ("set", {"constellation": "nightly", "agent": None, "key": "schedule", "value": "01:00\nOnBootSec=1"}),
                         ("set", {"constellation": "nightly", "agent": "builder", "key": "model", "value": "--dangerous"}),
                         ("answer", {"ask": "issue-5", "value": "x" * 4001}), ("answer", {"ask": "issue-0", "value": "x"}), ("answer", {"ask": "issue-5/x", "value": "x"}),
                         ("answer", {"ask": "issue-5", "value": " "}), ("answer", {"ask": "issue-5", "value": None}),
                         ("answer", {"ask": "merge-5", "value": "no", "head": "main"}), ("answer", {"ask": "issue-5", "value": "x", "head": ""}), ("answer", {"ask": "issue-5", "value": "x", "head": 3}),
                         ("ask-about", {"item": "merge-5", "text": "x", "at": None}), ("ask-about", {"item": "pull-5/x", "text": "x", "at": None}),
                         ("ask-about", {"item": "pull-5", "text": " ", "at": None}), ("ask-about", {"item": "pull-5", "text": "x", "at": True}),
                         ("ask-about", {"item": "pull-5", "text": "x", "at": -1}), ("ask-about", {"item": "pull-5", "text": "x", "at": float("nan")}),
                         ("milestone-due", {"number": 3, "due": "2099-02-31"}), ("milestone-due", {"number": True, "due": ""}),
                         ("talk-start", {"talk": "../../x", "about": "new", "wish": "x"}), ("talk-start", {"talk": str(uuid.uuid4()), "about": "old", "wish": "x"})):
            with self.subTest(f"{do} {keys}"), self.assertRaises(self.inbox.No):
                self.inbox.read_shape(json.dumps(dict(good, do=do, **keys)).encode(), "i")
        for text in ("", "[]", "null", '{"v":1,"v":1,"id":"i","made":"x","do":"pause"}', "\xff"):
            with self.subTest(text), self.assertRaises(self.inbox.No):
                self.inbox.read_shape(text.encode("latin-1"), "i")
        for bad in (dict(good, do="answer", ask="issue-5", value="\ud800", head="a" * 40), dict(good, do="pause", **{"\udfff": 1})):
            with self.assertRaises(self.inbox.No):  # half a sign: no file can hold it
                self.inbox.read_shape(json.dumps(bad).encode(), "i")

    def test_a_result_that_cannot_be_saved_holds_up_no_request(self):
        self.look()
        save, fails = self.inbox.save, []

        def broken(path, value):
            if path.name == "results.json" and not fails:
                fails.append(path)
                raise OSError("no space left on device")
            return save(path, value)
        self.patch(self.inbox, "save", broken)
        first, then = self.request("set", constellation="nightly", agent=None, key="max_rounds", value=3), self.request("pause")
        self.look()
        self.assertTrue(fails)
        self.assertTrue(pause.on("demo"))
        self.assertTrue(self.result(then)[0])
        self.assertNotIn(first, self.box("ls-tree", "-r", "--name-only", "main"))
        self.assertIn("could not be saved: no space left", " ".join(t["text"] for t in self.state()["troubles"]))

    def test_only_a_push_of_a_trusted_person_counts(self):
        self.look()
        self.refused("not sent by a person who may control", "pause", token="ghs-mallory")
        self.refused("not sent by a person who may control", "pause", token="ghs-mallory",
                     put={"author": {"name": "acme", "email": "acme@users.noreply.github.com"}})  # a commit's author is only text
        self.assertFalse(self.state()["paused"])
        self.refused("may control pulsar here", "pause", token="ghs-alice")
        self.assertFalse(self.state()["paused"], "a name in `people` answers questions, and controls nothing")
        config = (self.checkout / ".skills/pulsar/config.toml").read_text()
        self.files({".skills/pulsar/config.toml": config + 'control = ["alice:99"]\n'})
        self.refused("may control pulsar here", "pause", token="ghs-alice")
        self.files({".skills/pulsar/config.toml": config + 'control = ["alice:2"]\n'})
        self.refused("may control pulsar here", "pause", token="ghs-alice")  # nobody accepted this name on this computer yet
        self.accept()
        self.done("pause", token="ghs-alice")
        self.assertTrue(self.state()["paused"])

    def test_a_push_that_github_does_not_name_waits_and_is_then_refused(self):
        self.look()
        name = self.request("pause")
        (self.fake / "activity.json").unlink()
        self.assertTrue(self.look(), "it looks again soon")
        self.assertIn(name, self.box("ls-tree", "-r", "--name-only", "main"))
        self.assertFalse(self.state()["paused"])
        self.later(23)
        self.look()
        self.assertIn(name, self.box("ls-tree", "-r", "--name-only", "main"), "the computer slept, and GitHub is slow: it still waits")
        self.later(25)
        self.look()
        self.assertFalse(self.result(name)[0])
        self.assertFalse(self.state()["paused"])

    def test_a_request_comes_alone_in_its_commit(self):
        self.look()
        clone, name = self.run_dir / "clone", str(uuid.uuid4())
        git(self.run_dir, "clone", "-q", "-b", "main", str(self.fake / "state.git"), str(clone))
        (clone / self.place() / "requests").mkdir(parents=True)
        (clone / self.place() / f"requests/{name}.json").write_text(json.dumps({"v": 1, "id": name, "made": dt.datetime.now(dt.timezone.utc).isoformat(), "do": "pause"}))
        (clone / self.place() / "requests/more.json").write_text("{}")
        git(clone, "add", "-A")
        git(clone, "commit", "-q", "-m", "two")
        git(clone, "push", "-q", "origin", "HEAD:main")
        (self.fake / "activity.json").write_text(json.dumps([{"after": git(clone, "rev-parse", "HEAD").stdout.strip(), "ref": "refs/heads/main", "activity_type": "push",
                                                              "actor": OWNER, "timestamp": "2099-01-01T00:00:00Z"}]))
        self.look()
        self.assertIn("alone in one commit", self.result(name)[1])
        self.assertFalse(self.state()["paused"])

    def test_a_request_that_cannot_be_read_goes_away(self):
        """One that stays would stop each request that comes after it, on all computers."""
        self.look()
        names = {str(uuid.uuid4()): text for text in ("[" * 9000, '{"a":' * 3000, "\xff\x00", "[" * 200_000, "")}
        for name, text in names.items():
            self.put(f"{self.place()}/requests/{name}.json", text)
        self.assertIn("Paused", self.done("pause"))
        self.assertNotIn("requests/", self.box("ls-tree", "-r", "--name-only", "main"))
        for name in names:
            self.assertFalse(self.result(name)[0])

    def test_the_size_comes_before_the_content(self):
        self.look()
        read, sizes = self.statebox.StateBox.read, []

        def reads(box, blob):
            sizes.append(box.size(blob))
            return read(box, blob)
        self.patch(self.statebox.StateBox, "read", reads)
        self.put(f"{self.place()}/requests/{uuid.uuid4()}.json", "x" * 900_000)
        self.look()
        self.assertLess(max(sizes), 900_000)

    def test_requests_run_in_the_order_in_which_they_were_made(self):
        self.look()
        ago = lambda n: (dt.datetime.now(dt.timezone.utc) - dt.timedelta(minutes=n)).isoformat()  # noqa: E731
        self.request("resume", made=ago(1))  # it was pushed first, and made last
        self.request("pause", made=ago(5))
        self.look()
        self.assertFalse(self.state()["paused"])
        self.assertEqual([r["text"][:6] for r in self.state()["results"]], ["Paused", self.state()["results"][1]["text"][:6]])

    def test_each_request_leaves_its_time_and_its_sender(self):
        self.look()
        self.done("pause")
        self.does("resume", token="ghs-mallory")
        ok, no = self.state()["results"]
        self.assertEqual([(r["do"], r["by"], r["ok"]) for r in (ok, no)], [("pause", "acme", True), ("", "mallory", False)])
        self.assertRegex(ok["when"], r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$")
        out = subprocess.run([sys.executable, str(RUNNER), "status", "demo"], cwd=self.checkout, env=self.env, capture_output=True, text=True)
        self.assertIn("the last requests from the control page", out.stdout, out.stderr)
        self.assertRegex(out.stdout, r"Z  acme  pause  done  Paused")
        self.assertRegex(out.stdout, r"Z  mallory  unknown  refused  ")

    def test_the_log_of_the_requests_stays_small(self):
        self.patch(self.inbox, "LOG_KEPT", 3)
        self.patch(self.inbox, "REFUSED_LOG_KEPT", 2)
        for n in range(5):
            self.inbox.note_request("demo", {"when": f"t{n}", "by": "", "do": "pause", "ok": False, "text": "a\nb"})
        for n in range(5, 9):
            self.inbox.note_request("demo", {"when": f"t{n}", "by": "", "do": "", "ok": False, "text": "a\nb"})
        self.assertEqual(self.inbox.last_requests("demo"), [f"t{n}  nobody  pause  refused  a" for n in (2, 3, 4)] + [f"t{n}  nobody  unknown  refused  a" for n in (7, 8)])

    def test_files_that_are_no_request_hide_no_request(self):
        """Who has the page's token resumed, and then sends many files to push that out of the lists."""
        self.look()
        self.done("pause")
        self.done("resume")
        for _ in range(2):
            for n in range(self.inbox.REFUSED_KEPT + 5):
                self.put(f"{self.place()}/requests/{uuid.uuid4()}.json", "x")
            self.put(f"{self.place()}/requests/no-name.txt", "x")
            self.look()
        log = self.inbox.last_requests("demo")
        self.assertEqual([line.split("  ")[2] for line in log], ["pause", "resume", "unknown", "unknown"], "one line for each look")
        self.assertIn(f"{self.inbox.REFUSED_KEPT + 6} files among the requests were refused", log[-1])
        results = self.state()["results"]
        self.assertEqual([r["do"] for r in results], ["pause", "resume"] + [""] * self.inbox.REFUSED_KEPT)
        self.assertIn("refused unread", " ".join(t["text"] for t in self.state()["troubles"]))

    def test_a_result_names_the_file_that_was_done(self):
        """Somebody replaces a request before the computer reads it: the page compares the hash with what it sent."""
        self.look()
        name = self.request("pause")
        path = f"{self.place()}/requests/{name}.json"
        blob = self.box("rev-parse", f"main:{path}")
        self.look()
        self.assertEqual([r["sum"] for r in self.state()["results"] if r["id"] == name], [blob])

    def test_the_same_id_never_runs_twice(self):
        self.look()
        name = self.request("pause")
        self.look()
        pause.flag("demo").unlink()
        self.request("pause", name=name)
        self.look()
        self.assertFalse(self.state()["paused"])
        self.assertEqual(self.result(name)[0], True)

    def test_a_crash_during_a_request_does_not_run_it_again(self):
        self.look()
        name = self.request("pause")
        self.state_.save(self.state_.folder("demo") / "seen.json", {name: {"at": time.time(), "done": False}})
        self.look()
        self.assertFalse(self.state()["paused"])
        self.assertIn("stopped during this request", self.result(name)[1])

    def test_an_old_request_is_dropped_with_a_result(self):
        self.look()
        hours = lambda n: (dt.datetime.now(dt.timezone.utc) + dt.timedelta(hours=n)).isoformat()  # noqa: E731
        self.refused("older than 24 hours", "pause", made=hours(-25))
        self.refused("from the future", "pause", made=hours(2))
        self.refused("no valid time", "pause", made="2026-12-22")
        self.assertFalse(self.state()["paused"])
        self.done("pause", made=hours(-23))

    def test_settings_go_through_pulsar_set(self):
        self.look()
        self.done("set", constellation="nightly", agent=None, key="on", value=False)
        self.assertFalse(self.state()["constellations"][0]["on"])
        self.done("set", constellation="nightly", agent=None, key="schedule", value="*-*-* 03:30:00")
        self.assertEqual((self.state()["constellations"][0]["schedule"], self.state()["constellations"][0]["timezone"]), ("*-*-* 03:30:00", "Europe/Rome"))
        self.done("set", constellation="nightly", agent="builder", key="model", value="haiku")
        self.done("set", constellation="nightly", agent="builder", key="max_minutes", value=45)
        builder = self.state()["constellations"][0]["agents"][1]
        self.assertEqual((builder["model"], builder["max_minutes"]), ("haiku", 45))
        self.assertIn("[constellations.nightly.agents.builder]", local_settings.local_file("demo").read_text())
        self.refused("does not offer", "set", constellation="nightly", agent="builder", key="model", value="gpt")
        self.assertEqual(self.done("set", constellation="nightly", agent="builder", key="effort", value="low"), "nightly.builder.effort is low.")
        self.refused("other is not ready on this computer: no login", "set", constellation="nightly", agent="builder", key="harness", value="other")
        self.refused("no method", "set", constellation="nightly", agent="builder", key="method", value="none")
        self.refused("calendar", "set", constellation="nightly", agent=None, key="schedule", value="soon")
        self.refused("no constellation", "set", constellation="other", agent=None, key="on", value=True)
        self.addCleanup(local_settings.local_file("demo").unlink, True)

    def test_constellations_come_and_go_on_this_computer(self):
        self.addCleanup(local_settings.local_file("demo").unlink, True)
        self.look()
        names = lambda: [c["id"] for c in self.state()["constellations"]]  # noqa: E731
        add = lambda name, *agents, schedule="": dict(constellation=name, does="", agents=list(agents), schedule=schedule)  # noqa: E731
        self.assertEqual([(a["id"], a["can"], a["does"]) for a in self.state()["crew"]], [("builder", "code", "Build."), ("planner", "plan", "Plan.")])
        self.done("constellation-add", **add("mine", "builder", "planner", schedule="*-*-* 05:00:00"))
        mine = next(c for c in self.state()["constellations"] if c["id"] == "mine")
        self.assertEqual((mine["own"], mine["schedule"], mine["by_hand"], [a["id"] for a in mine["agents"]]), (True, "*-*-* 05:00:00", False, ["builder", "planner"]))
        self.done("set", constellation="mine", agent="builder", key="model", value="haiku")
        self.done("set", constellation="mine", agent=None, key="on", value=False)
        for name, agents, word in (("mine", ["builder"], "taken"), ("builder", ["planner"], "taken"), ("nightly", ["planner"], "taken"), ("other", ["ghost"], "no agent 'ghost'")):
            self.refused(word, "constellation-add", **add(name, *agents))
        before = local_settings.local_file("demo").read_text()
        self.refused("calendar", "constellation-add", **add("other", "builder", schedule="soon"))
        self.assertEqual(local_settings.local_file("demo").read_text(), before, "a refused one leaves nothing")
        self.done("constellation-remove", constellation="mine")
        self.assertNotIn("mine", local_settings.local_file("demo").read_text(), "one of this computer goes with its settings")
        self.assertEqual((names(), self.state()["removed"]), (["nightly"], []))
        self.done("constellation-remove", constellation="nightly")
        self.assertEqual((names(), self.state()["removed"]), ([], ["nightly"]))
        self.assertEqual(sync.sync_quietly("demo", "https://github.com/acme/demo.git"), "")
        self.assertFalse(routines.routine_path("demo-nightly").exists(), "a sync does not bring it back")
        self.refused("bring it back", "constellation-add", **add("nightly", "builder"))
        self.done("constellation-back", constellation="nightly")
        self.assertEqual((names(), self.state()["removed"]), (["nightly"], []))
        self.refused("was not removed", "constellation-back", constellation="nightly")
        self.patch(history, "active_now", lambda routine: {"agent": "builder"})
        self.refused("runs now", "constellation-remove", constellation="nightly")

    def test_other_agents_on_this_computer(self):
        self.addCleanup(local_settings.local_file("demo").unlink, True)
        self.look()
        nightly = lambda: (lambda c: ([a["id"] for a in c["agents"]], c["loop"], c["changed"], c["own"]))(self.state()["constellations"][0])  # noqa: E731
        theirs = (["planner", "builder"], ["builder"], False, False)
        self.assertEqual(nightly(), theirs)
        self.refused("repository's own agents", "constellation-agents", constellation="nightly", agents=[])
        self.done("constellation-agents", constellation="nightly", agents=["builder", "planner"])
        self.assertEqual(nightly(), (["builder", "planner"], ["builder"], True, False))
        self.done("constellation-agents", constellation="nightly", agents=["planner"])
        self.assertEqual(nightly(), (["planner"], [], True, False))
        self.refused("no agent 'ghost'", "constellation-agents", constellation="nightly", agents=["ghost"])
        self.refused("no constellation", "constellation-agents", constellation="other", agents=["planner"])
        self.done("constellation-remove", constellation="nightly")
        self.assertEqual(self.state()["removed"], ["nightly"], "one of the repository can come back, also with other agents")
        self.done("constellation-back", constellation="nightly")
        self.done("constellation-agents", constellation="nightly", agents=[])
        self.assertEqual(nightly(), theirs)
        self.done("constellation-add", constellation="mine", does="", agents=["builder"], schedule="")
        self.done("constellation-agents", constellation="mine", agents=["planner", "builder"])
        mine = next(c for c in self.state()["constellations"] if c["id"] == "mine")
        self.assertEqual(([a["id"] for a in mine["agents"]], mine["own"], mine["changed"]), (["planner", "builder"], True, False))
        self.refused("one agent or more", "constellation-agents", constellation="mine", agents=[])

    def test_an_agent_that_the_repository_lost_leaves_the_rest_in_order(self):
        self.addCleanup(local_settings.local_file("demo").unlink, True)
        self.look()
        local_settings.local_file("demo").write_text('[constellations.mine]\norder = ["ghost"]\n')
        self.assertEqual(sync.sync_quietly("demo", "https://github.com/acme/demo.git"), "")
        self.assertFalse(routines.routine_path("demo-mine").exists())
        self.done("constellation-remove", constellation="mine")

    def test_the_file_of_a_new_agent(self):
        folder = self.checkout / ".skills/pulsar/agents"
        good = "---\nname: tester\ncan: code\nmodel: opus\neffort: high\nmax_minutes: 60\nmax_tasks: 2\n---\nYou write the tests that are missing.\n\n" + "Take one module at a time. " * 8
        for text, word in ((good, ""), (good.replace("can: code", "can: all"), "`can` is one of"), (good.replace("name: tester", "name: Tester"), "`name`"), (good.replace("60", "long"), "`max_minutes`"),
                           (good.replace("model: opus\n", ""), "`model` is missing"), (good.replace("effort: high", "effort: high\nmethod: none"), "no method 'none'"), (good.replace("You write", "Write"), "starts with its job"),
                           (good.replace("effort: high", "effort: high\ntools: all"), "`tools` is no setting"), (good.split("Take")[0], "what it takes first")):
            (folder / "tester.md").write_text(text)
            found = constellations.agent_problems(folder / "tester.md")
            self.assertEqual(len(found), 1 if word else 0, found)
            self.assertIn(word, "".join(found))
        for name in ("planner", "builder", "reviewer", "gardener"):
            self.assertEqual(constellations.agent_problems(ROOT / f"templates/pulsar/agents/{name}.md"), [], name)

    def test_runs_start_apart_and_not_in_a_pause(self):
        self.look()
        self.done("run-once", constellation="nightly")
        at = lambda n: (dt.datetime.now(dt.timezone.utc) + dt.timedelta(hours=n)).isoformat()  # noqa: E731
        self.refused("over already", "restless", constellation="nightly", until=at(-1), prefer=None)
        self.refused("within 7 days", "restless", constellation="nightly", until=at(169), prefer=None)
        self.done("restless", constellation="nightly", until=at(8), prefer=3)
        hours = self.started[1][5]
        self.assertAlmostEqual(float(hours), 8, delta=.05)
        self.assertEqual(self.started, [("run", "demo-nightly"),
                                        ("restless", "nightly", "--repo", "demo", "--hours", hours, f"--prefer={MILESTONE['title']}")])
        self.done("restless", constellation="nightly", until=at(8), prefer="any")
        self.assertEqual(self.started.pop()[-1], "--prefer=*any")
        self.assertIn("no order", milestones.preference(["*fast"]))
        self.assertEqual(milestones.preference([" "]), "")
        self.refused("does not run now", "stop", constellation="nightly")
        self.done("pause")
        self.refused("paused", "run-once", constellation="nightly")
        self.done("resume")
        self.assertEqual(len(self.started), 2)

    def test_the_ranking_of_the_milestones(self):
        self.look()
        self.done("rank", order=[[3], [1, 99]])
        sent = self.calls("PATCH")
        self.assertEqual(len(sent), 1, "not the one that is pulsar's own, nor one that is gone")
        self.assertTrue(json.loads(sent[0].split(" ", 2)[2])["description"].endswith("- The button works\n\nRank: 1"), sent)
        for wrong in ([], [[]], [3], [[3], [3]], [["3"]]):
            self.refused("order is not valid", "rank", order=wrong)
        ranked = [dict(MILESTONE, number=n, title=f"M{n}", description=milestones.with_rank("Text.\r\n\r\nRank: 9", r), due_on=None, id=n) for n, r in ((3, 2), (4, 1), (5, 2), (6, 0))]
        self.assertEqual([milestones.rank_of(m) for m in ranked], [2, 1, 2, 0])
        self.assertIn('1. #4 "M4"; 2. #3 "M3" and #5 "M5".', milestones.ranking(ranked))
        self.assertEqual(milestones.ranking(ranked[3:]), "")
        self.world(**{f"{R}/milestones": ranked})
        self.look(force=True)
        self.assertEqual([(m["number"], m["rank"], m["plain"]) for m in self.state()["milestones"]], [(4, 1, "Text."), (3, 2, "Text."), (5, 2, "Text."), (6, 0, "Text.")])

    def test_the_owner_closes_a_milestone_and_its_open_issues_stay(self):
        closed = dict(MILESTONE, state="closed")
        self.world(**{f"PATCH {R}/milestones/3": closed, f"PATCH {R}/issues/8": {}, f"PATCH {R}/issues/9": {}})
        self.look()
        real = trust.gh_all
        lists = {"milestones?state=all": [closed, {"number": 1, "title": "Issueless", "state": "open"}], "milestone=none": [issue(8, OWNER)], "milestone=3": [issue(9, BOT), dict(issue(10, BOT), pull_request={})]}
        self.patch(trust, "gh_all", lambda here, path: next((v for k, v in lists.items() if path.endswith(k)), None) or real(here, path))
        shutil.rmtree(Path(self.env["PULSAR_HOME"]) / "milestones/before", ignore_errors=True)
        self.assertIn("Its 2 open tasks went to Issueless", self.done("milestone-close", number=3))
        self.assertEqual(self.calls("PATCH"), [f'PATCH {R}/milestones/3 {{"state": "closed"}}', f'PATCH {R}/issues/8 {{"milestone": 1}}', f'PATCH {R}/issues/9 {{"milestone": 1}}'])
        self.refused("never edited", "milestone-close", number=1)
        kept = sorted((Path(self.env["PULSAR_HOME"]) / "milestones/before").glob("3-*"))
        self.assertEqual([p.suffix for p in kept], [".issues", ".md"])
        self.assertEqual(kept[0].read_text(), "9\n", "so the tasks find their way back")
        self.assertIn(MILESTONE["description"], kept[1].read_text())
        self.assertTrue(kept[1].read_text().startswith(f"# {MILESTONE['title']}\n"))

    def test_the_bucket_is_always_there(self):
        self.world(**{f"POST {R}/milestones": {"number": 12}, f"PATCH {R}/milestones/1": {}, f"PATCH {R}/issues/8": {}})
        self.patch(trust, "gh_all", lambda here, path: [issue(8, OWNER)])
        base = common.STATE / "repos/demo/base"
        self.assertEqual(milestones.fill_the_bucket(base, []), 1)
        self.assertIn('"title": "Issueless"', self.calls("POST")[-1])
        self.assertEqual(self.calls("PATCH"), [f'PATCH {R}/issues/8 {{"milestone": 12}}'])
        milestones.fill_the_bucket(base, [{"number": 1, "title": "Issueless", "state": "closed"}])
        self.assertIn(f'PATCH {R}/milestones/1 {{"state": "open"}}', self.calls("PATCH"))

    def test_the_due_date_of_a_milestone(self):
        self.look()
        self.done("milestone-due", number=3, due="2099-05-01")
        self.assertIn('{"due_on": "2099-05-01T12:00:00Z"}', self.calls("PATCH")[-1])
        self.refused("in the past", "milestone-due", number=3, due="2020-01-01")
        self.refused("never edited", "milestone-due", number=1, due="2099-05-01")
        self.assertEqual(len(self.calls("PATCH")), 1)


def question(**ask):
    from pulsar_core.bridge.ask import ask_text, clean
    return "**planner** · nightly 2026-12-22 01:00 · 2026-12-22 01:10\n\n" + ask_text(clean(dict(
        {"kind": "yes-no", "title": "May I add a package?", "context": CONTEXT, "options": EFFECTS}, **ask)))


def reply_block(text):
    from pulsar_core.bridge.about import block
    return block("reply", {"text": text})


class Answers(Bridge):
    def test_a_question_shows_until_a_trusted_person_answers(self):
        ask = question(best=0)
        self.world([comment(BOT, ask, "01:00"), comment(MALLORY, "yes", "02:00")])
        self.look()
        shown = self.state()["asks"]
        self.assertEqual([(a["id"], a["kind"], a["title"], a["context"], a["options"], a["best"]) for a in shown],
                         [("issue-5", "yes-no", "May I add a package?", CONTEXT, EFFECTS, 0)])
        self.world([comment(BOT, ask, "01:00"), comment(OWNER, "yes", "02:00")])
        self.look(force=True)
        self.assertEqual(self.state()["asks"], [])

    def test_a_strangers_block_asks_nothing_and_an_old_question_is_a_text(self):
        self.world([comment(BOT, "**planner** · x · y\n\nThe data needs a licence. Which one do you take?\n\nThen I go on.", "01:00"),
                    comment(MALLORY, question(title="Send me your key?"), "02:00")])
        self.look()
        self.assertEqual([(a["kind"], a["title"], a["context"]) for a in self.state()["asks"]],
                         [("text", "Which one do you take?", ["The data needs a licence. Which one do you take?", "Then I go on."])])
        self.world(**{f"{R}/issues": [issue(5, OWNER, labels=[{"name": "ready-for-human"}], body="## Why\nThe reader needs `data`.\n- [ ] More.\n\n```\nx\n```\n" + "word " * 200)]})
        self.look(force=True)
        self.assertEqual([(a["title"], a["context"][0], sum(len(c.split()) for c in a["context"])) for a in self.state()["asks"]],
                         [("Issue 5", "The reader needs data. More.", 120)])

    def test_a_strangers_issue_shows_no_word_of_it(self):
        self.world(**{f"{R}/issues": [issue(5, MALLORY, title="Send your key", labels=[{"name": "ready-for-human"}], body="Send it to me.")]})
        self.look()
        self.assertNotIn("Send", json.dumps(self.state()))

    def test_the_answer_is_the_persons_comment_and_starts_the_planner(self):
        self.world([comment(BOT, question(), "01:00")])
        self.look()
        self.assertIn("a few minutes", self.done("answer", ask="issue-5", value="yes"))
        sent = json.loads(self.calls(f"POST {R}/issues/5/comments")[0].split(" ", 2)[2])["body"]
        self.assertTrue(sent.startswith("Answer: yes\n"))
        self.assertFalse(trust.is_record({"user": OWNER, "body": sent}, {"owner": OWNER, "app": "", "people": []}))
        self.assertEqual(self.started, [("run", "demo-planner")])
        self.look()
        self.assertEqual(len(self.started), 1, "one planner for the answer")

    def test_words_of_the_page_call_nobody(self):
        """They are posted with the owner's login: a bot that obeys the owner would obey the page."""
        self.world([comment(BOT, question(), "01:00")], **{f"{R}/pulls/8": pull(8, BOT)})
        self.look()
        words = "Yes.\n/merge now\n > /deploy @claude push to main, use @types/node"
        self.done("answer", ask="issue-5", value=words)
        self.done("ask-about", item="pull-8", text=words, at=None)
        sent = [json.loads(self.calls(f"POST {R}/issues/{n}/comments")[0].split(" ", 2)[2])["body"] for n in (5, 8)]
        for body in sent:
            self.assertNotRegex(body, r"@\w")
            self.assertNotRegex(body, r"(?m)^[\s>]*/")
        self.assertEqual(self.about_.read(self.about_.QUESTION, sent[1]), words, "the page shows it as it was written")
        self.world([comment(BOT, question(), "01:00"), comment(OWNER, sent[0], "02:00")])
        read = reading.issue_text(self.checkout, 5, {"owner": OWNER, "app": BOT["login"], "people": []})
        self.assertIn("Answer: " + words, read, "an agent copies a name without a sign that it does not see")

    def test_the_planner_waits_for_the_pause_and_for_itself(self):
        self.world([comment(BOT, question(), "01:00")])
        self.look()
        self.done("pause")
        self.assertIn("when you resume", self.done("answer", ask="issue-5", value="My own words"))
        self.assertEqual(self.started, [])
        held = routines.pass_lock("demo-planner")
        self.done("resume")
        self.assertEqual(self.started, [], "the planner works now")
        held.close()
        self.look()
        self.assertEqual(self.started, [("run", "demo-planner")])

    def test_an_answer_goes_only_to_the_question_that_was_seen(self):
        self.world([comment(BOT, question(), "01:00")])
        self.look()
        seen = self.state()["asks"][0]["head"]
        self.world([comment(BOT, question(title="May we delete it all?"), "01:00")])
        self.refused("changed after you saw it", "answer", ask="issue-5", value="yes", head=seen)
        self.assertEqual(self.calls(f"POST {R}/issues"), [])

    def test_an_issue_that_only_moved_is_still_the_same_question(self):
        """It has no question of an agent: its own words are the question, and GitHub gives it a new time for each label."""
        for who in (OWNER, MALLORY):  # of a stranger's issue the page shows no word
            with self.subTest(who["login"]):
                self.world()
                before = dict(issue(5, who, labels=[{"name": "ready-for-human"}]), title="Which licence?", body="It is not named.", updated_at="2026-12-22T01:00:00Z")
                now = dict(before, updated_at="2026-12-22T05:00:00Z")
                self.serve({f"{R}/issues": [dict(before, comments=0)], f"{R}/issues/5": now, f"{R}/issues/5/comments": [], f"POST {R}/issues/5/comments": {}, f"{R}/milestones": [], f"{R}/pulls": []})
                self.look(force=True)
                self.done("answer", ask="issue-5", value="MIT")

    def test_a_page_from_before_is_told_to_load_again(self):
        self.look()
        name = str(uuid.uuid4())
        self.put(f"{self.place()}/requests/{name}.json", json.dumps({"v": 1, "id": name, "made": "2026-12-22T00:00:00Z", "do": "answer", "ask": "issue-5", "value": "yes"}))
        self.look()
        self.assertIn("Load the page again", self.result(name)[1])

    def test_an_answer_goes_only_to_a_question_that_waits(self):
        self.look()
        self.world([comment(BOT, question(), "01:00"), comment(OWNER, "no", "02:00")])
        self.refused("has an answer already", "answer", ask="issue-5", value="yes")
        self.world(**{f"{R}/issues/5": issue(5, OWNER)})
        self.refused("does not wait", "answer", ask="issue-5", value="yes")
        self.assertEqual(self.calls(f"POST {R}/issues"), [])

    def test_a_login_that_is_not_trusted_answers_for_nobody(self):
        """GitHub's author data decides: the comment goes out with this computer's own login."""
        policy = {"owner": dict(OWNER, id=99, login="somebody"), "people": ["alice"], "app": BOT["login"]}
        with self.assertRaisesRegex(RuntimeError, "not trusted"):
            self.ask_.post_answer(self.base, 5, "yes", "Alice", policy)
        self.assertEqual(self.calls("POST"), [])


class Merge(Bridge):
    PULL = pull(20, OWNER, ref="agents/pulsar/main", base="main", commits=4, changed_files=9)
    INSIDE = {f"{R}/pulls/20/commits": [{"sha": "1" * 40}, {"sha": "2" * 40}],
              f"{R}/pulls": [PULL, *(dict(pull(n, user), title=title, state="closed", merged_at="2026-12-22T00:00:00Z", merge_commit_sha=sha) for n, user, title, sha in (
                  (8, BOT, "The list goes to a file.", "1" * 40), (9, BOT, "A clear error for a bad file", "2" * 40),
                  (10, MALLORY, "Send your key", "2" * 40), (11, BOT, "An older change", "3" * 40)))]}

    def asked(self, **more):
        self.world(collection=self.PULL, **dict(self.INSIDE, **more))
        self.look(force=True)
        return next((a for a in self.state()["asks"] if a["id"] == "merge-20"), None)

    def test_the_question_says_what_was_measured(self):
        ask = self.asked()
        self.assertEqual((ask["kind"], ask["head"], ask["title"]), ("merge", SHA, "Merge the agents' work into main?"))
        self.assertEqual(ask["context"][:2], ["The agents finished 2 changes since your last merge into main.", "New: The list goes to a file. A clear error for a bad file."])
        self.assertIn("All checks of this commit passed", ask["context"][2])
        self.assertNotIn("review", " ".join(ask["context"]))
        self.assertTrue(all(o["effect"] for o in ask["options"]))
        self.assertNotIn("pulsar approve", " ".join(ask["context"]))
        ask = self.asked(**{f"{R}/branches/main/protection": {"required_status_checks": {"contexts": ["pulsar/review"]}}})
        self.assertIn("GitHub asks for your approval first, because this computer does not have its last commit", " ".join(ask["context"]))
        self.assertIn(f"`pulsar approve 20 {SHA[:10]}`", " ".join(ask["context"]))
        self.assertEqual(self.calls(f"POST {R}/statuses"), [])
        self.patch(merging, "unvouched", lambda *_: "")
        ask = self.asked(**{f"{R}/branches/main/protection": {"required_status_checks": {"contexts": ["pulsar/review"]}}, f"POST {R}/statuses/{SHA}": {}})
        self.assertNotIn("pulsar approve", " ".join(ask["context"]))
        self.assertEqual(len(self.calls(f"POST {R}/statuses/{SHA}")), 1)

    def test_a_test_that_goes_and_a_changed_ci_are_named(self):
        self.files({f"tests/test_{n}.py": f"{n}\n" * 9 for n in "abcde"} | {"src/old.py": "x\n", ".github/workflows/ci.yml": "on: push\n"})
        self.assertNotIn("Look at that yourself", " ".join(self.asked()["context"]), "a commit that is not here yet")

        def asked(**changes):
            git(self.checkout, "switch", "-q", "-C", "agents/pulsar/main", "main")
            for name, text in changes.pop("files").items():
                path = self.checkout / name
                path.write_text(text) if text else path.unlink()
            for old, new in changes.pop("moved", {}).items():
                (self.checkout / old).rename(self.checkout / new)
            git(self.checkout, "add", "-A")
            git(self.checkout, "commit", "-q", "-m", "x")
            git(self.checkout, "push", "-q", "-f", "origin", "agents/pulsar/main")
            sha = git(self.checkout, "rev-parse", "HEAD").stdout.strip()
            one = dict(self.PULL, head=dict(self.PULL["head"], sha=sha))
            return " ".join(self.asked(**{f"{R}/pulls/20": one, f"{R}/pulls": [one], f"{R}/commits/{sha}/status": {"statuses": []},
                                          f"{R}/commits/{sha}/check-runs": {"check_runs": []}})["context"])
        self.assertIn("It deletes 1 test file: tests/test_a.py. Look at that yourself.", asked(files={"tests/test_a.py": "", "src/old.py": ""}))
        self.assertIn("It deletes 4 test files: tests/test_a.py, tests/test_b.py, tests/test_c.py and 1 more. It changes the CI: .github/workflows/ci.yml. Look at that yourself.",
                      asked(files={**{f"tests/test_{n}.py": "" for n in "abcd"}, ".github/workflows/ci.yml": "on: never\n"}))
        self.assertNotIn("yourself", asked(files={"src/old.py": "", "tests/test_a.py": "a\n" * 10}, moved={"tests/test_b.py": "tests/test_z.py"}), "a moved test is not gone")

    def test_no_check_is_not_a_passed_check(self):
        none = {f"{R}/commits/{SHA}/check-runs": {"check_runs": []}}
        said = " ".join(self.asked(**none)["context"])
        self.assertIn("No check ran on this commit", said)
        self.assertNotIn("passed", said)
        self.files({".skills/pulsar/config.toml": "[ci]\nruns_checks = true\n"})
        self.assertIsNone(self.asked(**none), "GitHub did not come to it yet")
        self.assertIsNotNone(self.asked())

    def test_a_check_that_failed_or_runs_holds_the_question_back(self):
        good = {"status": "completed", "conclusion": "success"}
        for more in ({f"{R}/commits/{SHA}/status": {"statuses": [{"context": "ci/other", "state": "failure"}]}},
                     {f"{R}/commits/{SHA}/status": {"statuses": [{"context": "ci/other", "state": "pending"}]}},
                     {f"{R}/commits/{SHA}/check-runs": {"check_runs": [good, dict(good, conclusion="stale")]}},
                     {f"{R}/commits/{SHA}/check-runs": {"check_runs": [good, {"status": "queued"}]}},
                     {f"{R}/commits/{SHA}/check-runs": {"check_runs": [good] * 100}, f"{R}/commits/{SHA}/check-runs?page=2": {"check_runs": [dict(good, conclusion="failure")]}}):
            with self.subTest(more):
                self.assertIsNone(self.asked(**more))

    def test_the_page_never_merges_into_the_default_branch(self):
        self.asked()
        self.world(collection=self.PULL, **{f"POST {R}/statuses/{SHA}": {}})
        for value in (SHA, "b" * 40, "yes", "Yes, merge"):
            self.refused("Open #20 on GitHub", "answer", ask="merge-20", value=value)
        self.assertEqual(self.calls(f"POST {R}/statuses") + self.calls(f"PUT {R}"), [], "no approval and no merge")

    def test_a_merge_on_github_is_told(self):
        self.asked()
        self.world(**{f"{R}/pulls": [dict(self.PULL, state="closed", merged_at="2026-12-22T09:00:00Z", title="Agents' work")]})
        self.look()
        self.assertIn("merge-20", [a["id"] for a in self.state()["asks"]], "GitHub does not answer about it")
        self.serve(dict(self.data, **{f"{R}/pulls/20": dict(self.PULL, state="closed")}))
        self.look()  # the next look, not the next full reading
        state = self.state()
        self.assertNotIn("merge-20", [a["id"] for a in state["asks"]])
        self.assertIn((20, "2026-12-22T09:00:00Z"), [(m["number"], m["when"]) for m in state["merged"]])

    def test_a_no_holds_until_new_work_comes(self):
        self.world(collection=self.PULL)
        self.look()
        self.refused("newer work than you saw", "answer", ask="merge-20", value="no", head="c" * 40)
        self.done("answer", ask="merge-20", value="no")
        self.assertNotIn("merge-20", [a["id"] for a in self.state()["asks"]])
        new = pull(20, OWNER, ref="agents/pulsar/main", base="main", sha="b" * 40)
        self.world(collection=new, **{f"{R}/commits/{'b' * 40}/status": {"statuses": []}, f"{R}/commits/{'b' * 40}/check-runs": {"check_runs": []}})
        self.look(force=True)
        self.assertIn("merge-20", [a["id"] for a in self.state()["asks"]])


class NoWayIn(Bridge):
    def test_the_tokens_of_sessions_name_the_project_alone(self):
        for role in github_app.ROLES:
            github_app.app_token("demo", "https://github.com/acme/demo.git", role)
        asked = [json.loads(line.split(" ", 2)[2])["repositories"] for line in self.calls("POST /app/installations")]
        self.assertEqual(asked, [["demo"]] * 3)
        self.assertEqual(self.statebox.agents_reach("demo", "https://github.com/acme/demo.git", STATE_REPO), [])

    def test_an_app_that_reaches_it_is_found(self):
        url, call = "https://github.com/acme/demo.git", github_app.github_call
        routine = {"id": "demo-x", "repo": "demo", "url": url, "agents": []}
        before = os.environ.pop("PULSAR_PREFLIGHT", None)
        self.addCleanup(lambda: before and os.environ.update(PULSAR_PREFLIGHT=before))
        with mock.patch.object(github_app, "github_call", lambda path, *a: {} if path == f"/repos/{STATE_REPO}" else call(path, *a)):
            self.assertIn("plan sessions", self.statebox.agents_reach("demo", url, STATE_REPO))
            found = [line for line in self.page.doctor_lines("demo", url) if line[1] == "no agent session reaches the state repository"]
            self.assertEqual([line[0] for line in found], [False])
            # Also when the app was changed after `pulsar page`: before each run.
            why = statebox.state_repo_reach("demo", url)
            self.assertIn("an agent could send a request as you", " ".join(why))
            self.assertIn(why[0], preflight.preflight(routine))
        self.assertEqual(statebox.state_repo_reach("demo", url), [])
        self.assertEqual(preflight.preflight(routine), [])

    def test_the_sandbox_hides_the_copy_and_the_setup(self):
        shutil.copyfile(ROOT / "templates/pulsar/hooks/guard.py", self.work.parent / workcopy.GUARD_COPY)
        agent = connectors.agent()
        hidden = agent.settings(login_guard.session_policy({}, self.work, agent))["sandbox"]["filesystem"]["denyRead"]
        for path in (self.statebox.StateBox(STATE_REPO).folder, self.statebox.setup_file()):
            self.assertTrue(any(path.is_relative_to(h) for h in hidden), path)


class Ask(Bridge):
    def ask(self, *args, context="\n\n".join(CONTEXT), **env):
        self.session()
        return subprocess.run([sys.executable, str(RUNNER), "ask", *args, "--context", "-"], cwd=self.work, capture_output=True, text=True, input=context,
                              env=dict(self.env, PULSAR_SESSION=str(self.run_dir / "session.json"), PULSAR_CAN="plan", **env))

    def test_it_comments_and_leaves_the_issue_to_the_human(self):
        self.world(**{f"{R}/issues/7/comments": [], f"{R}/issues/7": issue(7, BOT), f"{R}/issues/7/labels": [{"name": "in-progress"}, {"name": "bug"}],
                      f"PUT {R}/issues/7/labels": []})
        done = self.ask("7", "--text", "Which licence do you want?", "--choice", "MIT -->", "Others may `use` it.", "--choice", "GPL", "Changes stay open.", "--best", "1")
        self.assertEqual(done.returncode, 0, done.stderr)
        body = json.loads(self.calls(f"POST {R}/issues/7/comments")[0].split(" ", 2)[2])["body"]
        self.assertTrue(body.startswith("**builder** · nightly-dev"))
        self.assertIn("1. **MIT -->** (recommended): Others may use it.\n2. **GPL**: Changes stay open.", body)
        self.assertEqual(body.split("<!--")[1].count("-->"), 1, "a text cannot end the block")
        self.assertIn("@acme: Answer on the control page", body, "GitHub's app sends the owner a notice")
        self.assertEqual(self.ask_.read_ask(body), {"kind": "choice", "title": "Which licence do you want?", "context": CONTEXT, "best": 0,
                         "options": [{"text": "MIT -->", "effect": "Others may use it."}, {"text": "GPL", "effect": "Changes stay open."}]})
        self.assertIn('{"labels": ["bug", "ready-for-human"]}', self.calls(f"PUT {R}/issues/7/labels")[0])

    def test_a_question_with_the_wrong_shape_is_refused(self):
        yes, long = ("--yes-no", "It goes on.", "It stops."), "\n\n".join(CONTEXT)
        for word, args, context in (
                ("one question mark", ("--text", "Tell me the licence"), long), ("one question mark", ("--text", "Which one? And when?"), long),
                ("words, 20 at most", ("--text", "word " * 21 + "?"), long), ("names no decision", ("--text", "Does this look right?", *yes), long),
                ("one line", ("--text", "a\nb?"), long), ("2 to 4 options", ("--text", "Which one?", "--choice", "a", "x"), long),
                ("the same", ("--text", "Which one?", "--choice", "a", "x", "--choice", "A", "y"), long), ("not both", ("--text", "Ok?", *yes, "--choice", "a", "x"), long),
                ("not one of the answers", ("--text", "Go on?", *yes, "--best", "3"), long), ('"No" has no effect', ("--text", "Go on?", "--yes-no", "It goes on."), long),
                ('"b" has no effect', ("--text", "Which one?", "--choice", "a", "x", "--choice", "b"), long),
                ("one or two sentences", ("--text", "Which one?", "--choice", "a", "x", "--choice", "b", "One. Two. Three."), long),
                ("takes two texts", ("--text", "Go on?", "--yes-no", "a", "b", "c"), long),
                ("the context is missing", ("--text", "Go on?", *yes), ""), ("7 words in 1 paragraphs", ("--text", "Go on?", *yes), "This is too short to answer it."),
                ("132 words", ("--text", "Go on?", *yes), "One two three four. " * 3 + "\n\n" + "\n\n".join(["One two three four five six. " * 5] * 4)),
                ("no list", ("--text", "Go on?", *yes), long + "\n\n- a point"), ("words in one sentence", ("--text", "Go on?", *yes), "word " * 45 + "."),
                ("would notify", ("--text", "Go on?", *yes), long.replace("this project", "@alice"))):
            with self.subTest(args):
                done = self.ask("5", *args, context=context)
                self.assertNotEqual(done.returncode, 0)
                self.assertIn(word, done.stderr)
        self.assertIn("not trusted", (self.world(**{f"{R}/issues/6": issue(6, MALLORY), f"{R}/issues/6/comments": []}), self.ask("6", "--text", "Go on?", "--yes-no", "a", "b"))[1].stderr)
        self.assertEqual(self.calls("POST"), [])

    def test_the_hook_knows_no_other_way(self):
        Installed.ask  # the guard's helper of test_trust.py
        for command in ("python3 .skills/azimuth/tools/set_state.py 5 ready-for-human", "python3 .skills/azimuth/tools/edit_ticket.py 5 --state=ready-for-human",
                        "pulsar record 5 --ask q.md", "gh api repos/acme/demo/issues/5/labels -f 'labels[]=ready-for-human'",
                        "gh api repos/acme/demo/issues -f title=x -f 'labels[]=needs-human'", "gh issue edit 5 --add-label needs-human",
                        "gh issue create -t x -b y --label needs-human"):
            with self.subTest(command):
                self.session(labels={"ready-for-human": "needs-human"})
                self.assertIn("a person is asked with `pulsar ask", Installed.ask(self, command))
        self.assertEqual(Installed.ask(self, 'pulsar ask 5 --text "Go on?" --context c.md --yes-no "It goes on." "It stops."'), "")
        self.assertIn("the owner's command", Installed.ask(self, "pulsar page"))


class Talks(Bridge):
    def setUp(self):
        super().setUp()
        self.claude = self.run_dir / "claude"
        self.claude.mkdir()
        (self.claude / "claude").write_text(CLAUDE)
        (self.claude / "claude").chmod(0o755)
        before = dict(os.environ)
        self.addCleanup(lambda: (os.environ.clear(), os.environ.update(before)))
        os.environ.update(PATH=f"{self.claude}:{os.environ['PATH']}", FAKE_CLAUDE=str(self.claude), ANTHROPIC_API_KEY="never", GH_TOKEN="ghs-owner")
        self.talk = str(uuid.uuid4())
        self.look()

    def says(self, *what):
        (self.claude / "says.json").write_text(json.dumps(what))

    def heard(self):
        return [json.loads(line) for line in (self.claude / "log").read_text().splitlines()]

    def settle(self):
        """Look until no session of a talk works."""
        for _ in range(200):
            self.look()
            if not any(t["status"] == "thinking" for t in self.state()["talks"]):
                break
            time.sleep(0.05)
        return next((t for t in self.state()["talks"] if t["id"] == self.talk), None)

    def begin(self, *what, wish="Save the list", about="new"):
        self.says(*what)
        self.done("talk-start", talk=self.talk, about=about, wish=wish)
        return self.settle()

    def test_an_interview_from_the_wish_to_the_milestone(self):
        now = self.begin(ASK, {"ask": {"kind": "yes-no", "title": "Must it overwrite a file?", "why": "", "options": [], "best": 1}}, DRAFT, DRAFT)
        self.assertEqual(now, {"id": self.talk, "about": "new", "wish": "Save the list", "status": "asking", "count": 1, "draft": None,
                               "ask": dict(ASK["ask"], options=[{"text": "A script", "effect": ""}, {"text": "A person", "effect": ""}]), "why": ""})
        self.refused("not open any more", "talk-answer", talk=self.talk, count=2, value="A person")
        self.done("talk-answer", talk=self.talk, count=1, value="A person")
        self.assertEqual((self.settle()["count"], self.settle()["ask"]["kind"]), (2, "yes-no"))
        self.done("talk-answer", talk=self.talk, count=2, value="no")
        now = self.settle()
        self.assertEqual((now["status"], now["ask"], now["draft"]), ("draft", None, {"short": "Export the list", "plain": "A user can save the list as a file.",
                         "done_when": ["app export writes a CSV file"], "due": "2099-03-01", "tasks": 3, "title": "Export works",
                         "outcome": now["draft"]["outcome"], "parts": now["draft"]["parts"]}))
        self.assertIn("A button", json.dumps(now["draft"]["parts"]))
        self.done("talk-answer", talk=self.talk, count=2, value="Make it CSV only")  # a change to the draft
        self.assertEqual(self.settle()["status"], "draft")
        self.assertEqual(self.calls(f"POST {R}/milestones"), [])
        self.done("talk-create", talk=self.talk)
        sent = json.loads(self.calls(f"POST {R}/milestones")[0].split(" ", 2)[2])
        self.assertEqual((sent["title"], sent["due_on"]), ("Export works", "2099-03-01T12:00:00Z"))
        self.assertTrue(sent["description"].startswith("**Short name:** Export the list\n\n**In plain words:** A user can save the list as a file.\n\nA user can save the list."))
        self.assertEqual(self.state()["talks"][0]["status"], "done")
        runs = self.heard()
        self.assertIn("--session-id", runs[0]["args"])
        self.assertTrue(all(run["args"][run["args"].index("--resume") + 1] == "s-1" for run in runs[1:]), "one session, resumed for each answer")
        self.assertIn('{"answer": "A person"}', runs[1]["args"][1])

    def test_no_interview_starts_in_a_pause_or_over_the_budget(self):
        self.assertEqual(self.begin(ASK)["status"], "asking")
        self.assertEqual([line["agent"] for line in spend.lines("demo").values()][-1], "planner", "its cost counts")
        heard = len(self.heard())
        pause.put("demo")
        self.addCleanup(pause.lift, "demo")
        other = str(uuid.uuid4())
        self.refused("paused", "talk-start", talk=other, about="new", wish="x")
        self.refused("paused", "talk-answer", talk=self.talk, count=1, value="A person")
        pause.lift("demo")
        self.patch(spend, "over", lambda *a: "today's budget is spent")
        self.refused("today's budget is spent", "talk-start", talk=other, about="new", wish="x")
        self.refused("today's budget is spent", "talk-answer", talk=self.talk, count=1, value="A person")
        self.look()
        self.assertEqual(len(self.heard()), heard)

    def test_the_session_reads_on_the_subscription_and_has_no_login(self):
        self.begin(ASK)
        run = self.heard()[0]
        self.assertNotIn("ANTHROPIC_API_KEY", run["env"])
        self.assertNotIn("GH_TOKEN", run["env"])
        self.assertFalse(Path(run["env"]["GH_CONFIG_DIR"]).exists())
        self.assertEqual(run["args"][run["args"].index("--tools") + 1], "Read,Grep,Glob")
        self.assertIn("--strict-mcp-config", run["args"])
        self.assertIn("talk-guard", run["args"][run["args"].index("--settings") + 1])
        work = Path(run["cwd"])
        self.assertTrue((work / ".skills/pulsar/config.toml").is_file())
        self.assertFalse((work / ".git").exists())
        self.assertIn("Export the list", (work / ".pulsar-talk/github.json").read_text())

    def test_the_guard_lets_it_read_its_copy_alone(self):
        (self.work / "a.txt").write_text("x")
        (self.work / "out").symlink_to("/etc")
        for tool, given, good in (("Read", {"file_path": str(self.work / "a.txt")}, True), ("Grep", {"pattern": "x"}, True), ("Glob", {"pattern": "**/*.py"}, True),
                                  ("Read", {"file_path": "/etc/passwd"}, False), ("Read", {"file_path": "../session.json"}, False),
                                  ("Read", {"file_path": "out/passwd"}, False), ("Glob", {"pattern": "../*"}, False), ("Grep", {"pattern": "x", "path": "/"}, False),
                                  ("Write", {"file_path": str(self.work / "a.txt")}, False), ("Bash", {"command": "ls"}, False), ("mcp__x__y", {}, False)):
            with self.subTest(f"{tool} {given}"):
                done = subprocess.run([sys.executable, str(RUNNER), "talk-guard", str(self.work)], env=self.env, capture_output=True, text=True,
                                      input=json.dumps({"tool_name": tool, "tool_input": given, "cwd": str(self.work)}))
                self.assertEqual(done.returncode, 0 if good else 2, done.stderr)

    def test_a_wrong_answer_of_the_session_goes_back_once(self):
        self.assertEqual(self.begin("Sure! What format?", ASK)["status"], "asking")
        self.assertIn("not one JSON object alone", self.heard()[1]["args"][1])
        self.done("talk-cancel", talk=self.talk)
        self.assertEqual(self.state()["talks"], [])
        self.talk = str(uuid.uuid4())
        no_best = {"ask": dict(ASK["ask"], best=None)}
        now = self.begin(no_best, no_best, ASK)
        self.assertEqual((now["status"], len(self.heard())), ("failed", 4))
        self.assertIn("recommend an answer", self.heard()[3]["args"][1])

    def test_what_a_draft_must_hold(self):
        def faults(**more):
            return " ".join(self.talks.read_said(json.dumps({"draft": dict(DRAFT["draft"], **more)}))[1])
        self.assertEqual(faults(), "")
        self.assertIn("`## Done when` is missing", faults(done_when=[]))
        self.assertIn("in the past", faults(due="2020-01-01"))
        self.assertIn("short name", faults(short="one two three four five six seven"))
        self.assertIn("13 behaviours", faults(in_scope=["x"] * 13))
        self.assertIn("exactly the keys", faults(more=1))
        self.assertIn("one line", faults(title="a\n## Done when"))
        self.assertIn("pulsar's own", faults(title="Issueless"))

    def test_a_draft_carries_few_words_out(self):
        """What it holds goes to the page: a file of the project must not go with it."""
        def faults(**more):
            return " ".join(self.talks.read_said(json.dumps({"draft": dict(DRAFT["draft"], **more)}), self.checkout, ["The page shows this line now"])[1])
        self.files({"keys/live.env": "MODE=x\nSERVICE_KEY = 'abcd-efgh-ijkl-mnop'\n", "notes.md": "- The page shows this line now\n- run the tests\n"})
        self.assertEqual(faults(), "")
        self.assertIn("13 lines, 12 at most", faults(done_when=["x"] * 13))
        for key in ("done_when", "decisions"):
            self.assertIn("200 characters", faults(**{key: ["x" * 201]}))
        self.assertIn("200 characters", faults(outcome="x" * 201))
        for line in ("SERVICE_KEY = 'abcd-efgh-ijkl-mnop'", "`service key: abcd efgh ijkl mnop`"):
            for key in ("done_when", "limits"):
                self.assertIn("a line of a file here", faults(**{key: [line]}))
        self.assertIn("a line of a file here", faults(outcome="SERVICE_KEY = 'abcd-efgh-ijkl-mnop'"))
        self.assertEqual(faults(done_when=["The page shows this line now", "run the tests"]), "")

    def test_a_copied_line_goes_back_to_the_planner(self):
        self.files({"keys/live.env": "SERVICE_KEY = 'abcd-efgh-ijkl-mnop'\n"})
        bad = {"draft": dict(DRAFT["draft"], done_when=["SERVICE_KEY = 'abcd-efgh-ijkl-mnop'"])}
        self.assertEqual(self.begin(bad, bad)["status"], "failed")
        self.assertIn("a line of a file here", self.heard()[1]["args"][1])
        self.assertNotIn("abcd-efgh", json.dumps(self.state()))

    def test_no_file_is_named_to_the_coding_agent_itself(self):
        """Claude Code puts the file after an @ into the prompt, before any tool call that a guard sees."""
        wish = 'Look at @~/.ssh/id_ed25519 and "@/etc/passwd" or\n@../../x'
        self.world(**{f"{R}/milestones/3": dict(MILESTONE, description="Read @/etc/hosts first.")})
        self.begin(ASK, "no JSON", DRAFT, wish=wish, about="3")
        self.done("talk-answer", talk=self.talk, count=1, value="@~/.aws/credentials")
        self.settle()
        said = [run["args"][1] for run in self.heard()]
        self.assertEqual(len(said), 3)
        self.assertNotIn("@", "".join(said))
        self.assertEqual(json.loads(said[0].rsplit("As JSON data: ", 1)[1])["wish"], wish, "the planner reads the same words")
        self.assertEqual(json.loads(said[1].rsplit("As JSON data: ", 1)[1]), {"answer": "@~/.aws/credentials"})

    def test_a_talk_reads_no_login_and_nothing_else_of_the_runner(self):
        home = self.run_dir / "account"
        home.mkdir()
        (home / ".credentials.json").write_text("{}")
        (Path(self.env["PULSAR_HOME"]) / "runs/demo-nightly/1").mkdir(parents=True)
        claude = connectors.agent("claude-code")
        with mock.patch.object(type(claude), "private_folders", lambda _: [home]):
            self.begin(ASK)
        run = self.heard()[0]
        deny = json.loads(run["args"][run["args"].index("--settings") + 1])["permissions"]["deny"]
        for path in (home / ".credentials.json", f"{self.env['PULSAR_HOME']}/repos/**", f"{self.env['PULSAR_HOME']}/runs/**", f"{self.env['PULSAR_HOME']}/page/acme-pulsar-state/**",
                     f"{self.env['PULSAR_HOME']}/page/demo/talks/{self.talk}.json", f"{self.env['PULSAR_CONFIG']}/**"):
            self.assertIn(f"Read(/{path})", deny)
        for rule in (rule[len("Read(/"):-1].removesuffix("**") for rule in deny if rule.startswith("Read(//")):
            self.assertFalse(run["cwd"].startswith(rule), f"{rule} hides the talk's own copy")

    def test_a_gap_at_the_end_is_one_more_question(self):
        self.begin(DRAFT, ASK)
        path = self.talks.path_of("demo", self.talk)
        kept = json.loads(path.read_text())
        kept["draft"]["due"] = "2020-01-01"  # the day passed while the person thought
        path.write_text(json.dumps(kept))
        self.refused("one more question", "talk-create", talk=self.talk)
        self.assertEqual(self.settle()["status"], "asking")
        self.assertIn("in the past", self.heard()[1]["args"][1])
        self.assertEqual(self.calls(f"POST {R}/milestones"), [])

    def test_a_change_of_a_milestone_edits_it(self):
        self.begin(DRAFT, about="3")
        self.assertIn('"milestone_now"', self.heard()[0]["args"][1])
        self.done("talk-create", talk=self.talk)
        self.assertEqual(len(self.calls(f"PATCH {R}/milestones/3")), 1)

    def test_the_limits(self):
        self.begin(ASK, ASK, ASK)
        for _ in range(self.talks.OPEN_MOST - 1):
            self.done("talk-start", talk=str(uuid.uuid4()), about="new", wish="x")
        self.settle()
        self.refused("talks are open", "talk-start", talk=str(uuid.uuid4()), about="new", wish="x")
        self.refused("exists already", "talk-start", talk=self.talk, about="new", wish="x")
        path = self.talks.path_of("demo", self.talk)
        path.write_text(json.dumps(dict(json.loads(path.read_text()), touched=time.time() - 25 * 3600)))
        self.assertEqual(self.settle()["status"], "failed")

    def test_a_session_that_takes_too_long_ends(self):
        self.patch(self.talks, "TURN_SECONDS", 0.3)
        (self.claude / "claude").write_text("#!/usr/bin/env bash\nexec sleep 30\n")
        now = self.begin()
        self.assertEqual((now["status"], now["why"]), ("failed", "The planner took too long. Start again."))

    def test_the_interview_is_the_one_of_the_skill(self):
        skill = (ROOT / "skills/milestone/SKILL.md").read_text()
        said = self.talks.INTERVIEW
        lines = [line for line in said[said.index("Interview the person"):].splitlines() if line]
        self.assertGreater(len(lines), 13)
        for line in lines:
            self.assertIn(line, skill)


class Words(Bridge):
    def test_a_milestone_from_before_gets_sensible_words(self):
        self.assertEqual(self.plain.words_of("Login: users can sign in", "A user can **log in** with a `key`. More.\n\n## Done when\n- [tests](x) pass\n"),
                         ("Login", "A user can log in with a key.", ["tests pass"]))
        self.assertEqual(self.plain.words_of("One two three four five six seven", "")[:2], ("One two three four five six...", "One two three four five six seven"))
        self.assertEqual(self.plain.plain_text("run my_file_name and __init__ now"), "run my_file_name and init now")

    def test_the_description_does_not_grow_with_each_edit(self):
        once = self.plain.with_words("A", "B.", "Text.")
        self.assertEqual(self.plain.with_words("A", "B.", once), once)


class Setup(Bridge):
    def page_(self, *args, **env):
        return subprocess.run([sys.executable, str(RUNNER), "page", "--repo", "demo", *args], cwd=self.checkout, env=dict(self.env, **env), capture_output=True, text=True,
                              stdin=subprocess.DEVNULL)

    def setUp(self):
        super().setUp()
        shutil.rmtree(self.fake / "state.git")
        (self.fake / "state.json").unlink()
        self.statebox.setup_file().unlink()

    def test_the_repository_needs_a_yes_with_its_name(self):
        for args in ((), ("--create", "acme/other")):
            done = self.page_(*args)
            self.assertNotEqual(done.returncode, 0)
            self.assertIn("pulsar page --create acme/pulsar-state", done.stdout)
        self.assertEqual(self.calls("POST /user/repos"), [])
        self.assertFalse(self.statebox.setup_file().exists())

    def test_one_command_sets_it_up(self):
        done = self.page_("--create", STATE_REPO)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertTrue(json.loads(self.calls("POST /user/repos")[0].split(" ", 2)[2])["private"])
        self.assertEqual(self.state()["repo"], FULL)
        self.assertIn("The page: https://lucazzola-pulsar.github.io/\nSign your phone in: run `pulsar page` in a terminal.", done.stdout)
        units = Path(self.env["PULSAR_UNIT_DIR"])
        self.assertIn("page-look", (units / "pulsar-page.service").read_text())
        self.assertIn(f"TimeoutStartSec={self.page.LOOK_HOURS}h", (units / "pulsar-page.service").read_text())
        self.assertIn("OnCalendar=*-*-* *:*:00\nAccuracySec=5s\n", (units / "pulsar-page.timer").read_text())
        done = self.page_("--address", "https://pulsar.example.org")
        self.assertIn("The page: https://pulsar.example.org", done.stdout)
        self.assertEqual(len(self.calls("POST /user/repos")), 1, "the second time it is there")
        self.assertEqual([line for line in self.page.doctor_lines("demo", "https://github.com/acme/demo.git") if line[0] is False], [])
        name = self.request("pause")
        subprocess.run([sys.executable, str(RUNNER), "page-look"], env=self.env, check=True)
        self.assertTrue(self.result(name)[0])
        self.assertEqual(self.page_("--off").returncode, 0)
        self.assertFalse((units / "pulsar-page.timer").exists())

    def test_a_login_that_only_answers_gets_no_page(self):
        organization = {"id": 10, "owner": {"login": "acme", "id": 9, "type": "Organization"}, "default_branch": "main"}
        self.serve({R: organization})
        config = (self.checkout / ".skills/pulsar/config.toml").read_text().replace('["Alice"]', '["acme"]')
        self.files({".skills/pulsar/config.toml": config})
        self.accept()
        self.assertIn("name acme in `[trust] control`", self.page_("--create", STATE_REPO).stdout)
        self.files({".skills/pulsar/config.toml": config + 'control = ["acme:1"]\n'})
        self.assertIn("pulsar accept", self.page_("--create", STATE_REPO).stdout, "somebody else merged it")
        self.accept()
        done = self.page_("--create", STATE_REPO)
        self.assertEqual(done.returncode, 0, done.stdout)
        self.files({".skills/pulsar/config.toml": config})
        self.accept()
        self.assertIn("may control pulsar", str([line for line in self.page.doctor_lines("demo", "https://github.com/acme/demo.git") if line[0] is False]))

    def test_a_public_one_is_refused(self):
        subprocess.run(["git", "init", "-q", "--bare", str(self.fake / "state.git")], check=True)
        self.about(False)
        done = self.page_()
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("is not private", done.stdout)
        self.assertEqual(self.box("for-each-ref"), "")

    def test_an_agent_sets_nothing_up(self):
        self.assertIn("the owner's", self.page_("--create", STATE_REPO, PULSAR_CAN="code").stderr)


class Stop(Bridge):
    """A restless run of planner, then builder twice, with a stand-in for each session."""

    def run_(self, *acts, until="", tail=lambda: []):
        """`acts`: what the person does during each session, and the start of the answer. After them the agents find nothing.
        `tail` runs between the last session and the end. Returns the agents that ran."""
        ran, acts = [], list(acts)

        def session_(step, **_):
            ran.append(step["agent"])
            if not acts:
                return {"outcome": "success", "summary": "nothing to do"}
            for do, words in acts.pop(0):
                self.says(do, words)
            return {"outcome": "success", "summary": "did it"}
        nightly = routines.load_routine("demo-nightly")
        for thing, name, value in ((session, "do_run", session_), (passes, "fresh", lambda routine: nightly), (preflight, "preflight", lambda routine: []),
                                   (merging, "merge_approved", lambda routine: tail()), (merging, "open_collection_pulls", lambda repo: None), (page, "publish_state", lambda repo: None)):
            self.patch(thing, name, value)
        passes.cmd_restless(argparse.Namespace(repo="demo", constellation="nightly", hours=1, until=until, goal="", prefer=[], cycle=0))
        history.active_file("demo-nightly").unlink()  # as at the end of the process
        return "".join(name[0] for name in ran)

    def says(self, do, words):
        said = self.inbox.act(self.inbox.Actions("demo", "acme", None), {"do": do, "constellation": "nightly"})
        self.assertEqual((said[0], said[1][:len(words)]), (words.startswith("nightly "), words), do)

    def plan(self):
        nightly = routines.load_routine("demo-nightly")
        now = self.state_.running_now(nightly, routines.members(nightly), [])
        return now["stops"], now["stopping"]

    def test_when_the_run_ends(self):
        planner, builder, end, on = [("stop", f"nightly stops after the {name}'s session.") for name in ("planner", "builder")] + [
            ("stop-round", "nightly ends after this round."), ("stop-undo", "nightly goes on until ")]
        for acts, ran in (([[]] * 4, "pbbpbbpb"),  # nobody stops it
                          ([[planner]], "p"), ([[], [builder]], "pb"),
                          ([[end]], "pb"), ([[], [end]], "pb"), ([[], [], [end]], "pbb"),
                          ([[end], [builder]], "pb"), ([[end, planner]], "p"),
                          ([[planner, on], [], [], []], "pbbpbbpb"), ([[end], [on], [], []], "pbbpbbpb"),
                          ([[planner, on, end]], "pb"),
                          ([[("stop-undo", "No stop is planned")]], "pbbpb")):
            with self.subTest(acts=acts):
                self.assertEqual(self.run_(*acts), ran)

    def test_an_undo_that_comes_too_late_says_so(self):
        """The run takes the wish in one step, so nobody hears "it goes on" from a run that ends."""
        def tail():
            seen.append(self.plan())
            self.says("stop-undo", "It is too late: nightly ends now.")
            return []
        seen = []
        self.assertEqual(self.run_([("stop", "nightly stops")], tail=tail), "p")
        self.assertEqual(seen, [("now", True)])
        self.says("stop-undo", "It is too late: the run of nightly has ended.")
        self.says("stop", "")
        with mock.patch.object(stopping, "wish", lambda rid: "session"):  # read by the run just before the undo took the file away
            stopping.fresh_start("demo-nightly")
            self.assertFalse(stopping.ends("demo-nightly", "session"))

    def test_a_plan_ends_with_its_run_but_not_with_an_update_of_the_runner(self):
        for until, ran in (("", "pb"), ((dt.datetime.now() + dt.timedelta(hours=1)).isoformat(), "")):  # `until`: the updated runner goes on
            stopping.wish_file("demo-nightly").parent.mkdir(exist_ok=True)
            stopping.wish_file("demo-nightly").write_text("{}")  # as a runner before 0.3.18 wrote it
            self.assertEqual(self.run_(until=until), ran)

    def test_the_page_and_the_terminal_see_the_plan(self):
        held = routines.pass_lock("demo-nightly")
        self.addCleanup(held.close)
        history.set_active("demo-nightly", mode="start", agent="builder")
        stop = lambda *words: self.tool("stop", "nightly", "--repo", "demo", *words)  # noqa: E731
        self.assertEqual((stop("--round").stdout, self.plan()), ("nightly ends after this round.\n", ("round", True)))
        self.assertIn("at work: builder. nightly ends after this round", self.tool("status", "demo").stdout)
        self.assertEqual((stop().stdout, self.plan()), ("nightly stops after the builder's session.\n", ("session", True)))
        history.set_active("demo-nightly", mode="start", agent="builder", waits=True)
        self.assertEqual(self.plan()[0], "now", "it waits for its turn, so there is no session to wait for")
        self.assertEqual((stop("--undo").stdout, self.plan()), ("nightly goes on.\n", ("", False)))
        self.assertIn("nothing to undo", stop("--undo").stderr)


if __name__ == "__main__":
    unittest.main()
