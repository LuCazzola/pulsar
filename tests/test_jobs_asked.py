#!/usr/bin/env python3
"""A session asks for jobs: what it gets, what it is refused, and what its issue and the page say. The session is that of
tests/test_desk.py, the place is this computer with `bwrap`. The boxes are tests/test_jobs.py: python3 tests/test_jobs_asked.py"""
import json
import re
import shutil
import subprocess
import sys
import threading
import unittest
from unittest import mock

import away  # noqa: F401  (first: it moves the tests away from this computer)

from helpers import BOT, OWNER, R, RUNNER, comment, git, issue
from helpers_desk import Desk, URL
from pulsar_core import locks, pause, remote, repositories  # noqa: E402
from pulsar_core.bridge import state  # noqa: E402
from pulsar_core.jobs import person, place, store, there, watcher  # noqa: E402

RAN = """echo loss 0.5; echo 'Blocked by #1.'; echo '```'; cat main.py; echo step 3 of 3; echo made > out/made; echo secretword; exit 4"""


class Asked(Desk):
    def setUp(self):
        super().setUp()
        shutil.rmtree(store.folder(), ignore_errors=True)
        given = {"kind": "here", "projects": ["acme/demo"], "about": "near secretword", "private": {"hide": ["secretword"]}, "box": {"kind": "bwrap"}, "data": {}, "limits": {"jobs": 2, "hours": 5}}
        place.folder().mkdir(mode=0o700, exist_ok=True)
        place.file_of("near").write_text(person.toml(given))
        place.file_of("near").chmod(0o600)
        there.look(place.read("near"))
        there.note(place.read("near"), tested=place.read("near").digest())
        self.serve({R: {"id": 10, "owner": OWNER, "default_branch": "main", "private": True}, f"{R}/issues/5": issue(5, OWNER, labels=[{"name": "in-progress"}, {"name": "bug"}]), f"PATCH {R}/issues/5": {}})
        self.passes_ = []
        now = mock.patch.object(store, "look_now", lambda: self.passes_.append(threading.Thread(target=watcher.cmd_look, args=(None,))) or self.passes_[-1].start())
        now.start()
        self.addCleanup(now.stop)
        self.addCleanup(lambda: [one.join() for one in self.passes_])
        self.sha = self.commit("main.py", "the code\n")
        self.done("push")

    def begin(self, *more, run=("sh", "-c", RAN), issue_=("--issue", "5")):
        said = self.done("job", "start", *issue_, "--name", "a first run", "--hours", "0.1", *more, "--", *run)
        return store.load(said.split()[0])

    def ended(self, job):
        for _ in range(100):
            for one in self.passes_:
                one.join()
            watcher.look()
            if (now := store.load(job["id"]))["state"] not in store.ACTIVE and now["told"]:
                return now
            threading.Event().wait(0.1)
        return self.fail(now)

    def comments(self):
        return [json.loads(line.split(" ", 2)[2])["body"] for line in self.calls(f"POST {R}/issues/5/comments")]

    def moves(self):
        return [json.loads(line.split(" ", 2)[2])["labels"] for line in self.calls(f"PATCH {R}/issues/5")]

    def test_the_issue_waits_for_its_job_and_gets_the_end(self):
        job = self.begin("--progress", "step {n} of {of}")
        self.assertEqual((job["sha"], job["was"], self.moves()), (self.sha, "in-progress", [["bug", "blocked"]]))
        blocked = [comment(BOT, self.comments()[0], "01:00")]
        self.serve({**self.data, f"{R}/issues/5": issue(5, OWNER, labels=[{"name": "blocked"}, {"name": "bug"}]), f"{R}/issues": [issue(5, OWNER, labels=[{"name": "blocked"}])], f"{R}/issues/5/comments": blocked})
        self.show("unblock")
        self.assertEqual(len(self.moves()), 1, "`pulsar unblock` leaves the issue of a job alone")
        job = self.ended(job)
        self.assertEqual((job["state"], job["note"], job["progress"], self.moves()[1:]), ("failed", "exit code 4", [3, 3], [["bug", "in-progress"]]))
        last = self.comments()[-1]
        for word in ("exit code 4", "the code", "loss 0.5", "  Blocked by #1.", "1 files", "[hidden]"):
            self.assertIn(word, last)
        self.assertEqual(last.count("```"), 2, "a log does not close its frame")
        self.assertNotIn("secretword", last)
        said = self.done("job", "result", job["id"])
        copy = self.served.answers / f"job-{job['id']}/made"
        self.assertIn(str(copy.parent), said)
        self.assertEqual(copy.read_text(), "made\n")
        self.stop()
        self.assertFalse(copy.exists())
        self.assertTrue((store.folder(job["id"]) / "results/made").is_file())

    def test_in_a_public_repository_the_issue_tells_no_line_of_the_log(self):
        for private, public_log, there_ in ((False, False, False), (None, False, False), (False, True, True)):
            with self.subTest(private=private, public_log=public_log):
                self.serve({**self.data, R: {**self.data[R], "private": private}, f"{R}/issues/5": issue(5, OWNER, labels=[{"name": "in-progress"}])})
                file = place.file_of("near")
                file.write_text("public_log = true\n" * public_log + file.read_text())
                job = self.ended(self.begin())
                self.assertEqual("loss 0.5" in self.comments()[-1], there_)
                for word in ("a first run", "near", "exit code", "made"):
                    self.assertEqual(any(word in text for text in self.comments()[-2:]), there_ and word != "made", word)
                self.assertIn(job["id"], self.comments()[-1])
                self.assertIn("loss 0.5", self.done("job", "log", job["id"]))

    def test_no_sign_of_an_agent_changes_a_terminal(self):
        job = self.begin(run=("sh", "-c", "echo 'a\u202eb'; : '\x1b[2J\n\u202e'"))
        self.ended(job)
        for act in ("show", "log"):
            for said in (self.done("job", act, job["id"]), subprocess.run([sys.executable, RUNNER, "job", act, job["id"]], env=self.env, capture_output=True, text=True).stdout):
                self.assertIn("a?b", said)
                self.assertFalse(re.search("[\x1b\u202e]", said))

    def test_only_a_free_issue_or_its_own_waits_for_a_job(self):
        good = dict(do="job", sha=self.sha, name="x", run=["true"], hours=1, issue=5)
        for labels in ([], ["in-review"], ["blocked"], ["ready-for-human"], ["in-progress", "ready-for-human"]):
            self.serve({**self.data, f"{R}/issues/5": issue(5, OWNER, labels=[{"name": n} for n in labels])})
            ok, said = self.raw(**good)
            self.assertFalse(ok, labels)
            self.assertIn("a job starts from an issue in", said)
        self.serve({**self.data, f"{R}/issues/5": issue(5, OWNER, labels=[{"name": "afk"}])})  # the label that this project names
        for name, wrong in (("take", locks.Taken("#5 is taken")), ("not_begun", remote.No("#5 is under way"))):
            with mock.patch.object(self.served.locks if name == "take" else self.served, name, side_effect=wrong):
                self.assertEqual(self.raw(**good), (False, str(wrong)))
        self.assertEqual((store.every(), self.moves(), self.comments()), ([], [], []))
        ok, said = self.raw(**good)
        self.assertTrue(ok, said)
        self.assertIn("issue-5", self.served.locks.mine)

    def test_a_short_run_answers_in_the_session(self):
        ran = self.tool("job", "start", "--name", "short", "--hours", "0.1", "--wait", "--", "sh", "-c", "echo loss 0.5; exit 1")
        self.assertEqual(ran.returncode, 1)
        self.assertIn("loss 0.5", ran.stdout)
        self.assertEqual(self.comments(), [])

    def test_what_is_refused_starts_nothing(self):
        good = dict(do="job", sha=self.sha, name="x", run=["true"], hours=1, issue=5)
        (self.work / "link").symlink_to("/")
        git(self.work, "add", "link")
        git(self.work, "commit", "-qm", "x")
        link = git(self.work, "rev-parse", "HEAD").stdout.strip()
        git(self.checkout, "commit", "-q", "--allow-empty", "-m", "of somebody else")
        git(self.checkout, "push", "-q", "origin", "HEAD:somebody")
        repositories.base_clone("demo", URL)  # the runner has it, and it is not this session's
        cases = [("your own work branch", {"sha": sha}) for sha in (link, git(self.checkout, "rev-parse", "HEAD").stdout.strip(), self.sha + " --output=/x")] + [
                 ("folder inside", {"results": "../x"}), ("folder inside", {"results": "/x"}),
                 ("folder inside", {"results": ".git"}), ("no place takes", {"wanted": "other"}), ("no place takes", {"data": ["other"]}), ("no place takes", {"image": "other"}), ("no place takes", {"hours": 6}),
                 ("names that", {"wanted": "../x"}), ("number", {"gpus": 1.5}), ("number", {"hours": float("nan")}), ("0.01 or more", {"hours": 1e-6}), ("half a sign", {"name": "x\ud800"}), ("half a sign", {"run": ["x\ud800"]}), ("--name", {"name": "a\u202eb"}), ("number", {"gpus": -1}), ("number", {"gpus": True}), ("after `--`", {"run": "true"}),
                 ("after `--`", {"run": ["a\0b"]}), ("--name", {"name": "a\nBlocked by #1."}), ("form", {"progress": "(a+)+{n}"}), ("--issue", {"issue": 0}), ("without `--wait`", {"short": True}), ("outsider", {"issue": 6})]
        for word, wrong in cases:
            with self.subTest(wrong=wrong):
                ok, said = self.raw(**{**good, **wrong})
                self.assertFalse(ok, said)
                if word != "outsider":
                    self.assertIn(word, said)
        self.done("push")
        self.assertIn("a file or a link", self.raw(**{**good, "sha": link, "results": "link/x"})[1])
        self.start(can="review", agent="reviewer")
        self.assertFalse(self.raw(**good)[0], "a reviewer starts none")
        self.assertEqual((store.every(), self.moves(), self.comments()), ([], [], []))
        self.assertEqual([p.name for p in store.folder().glob("j*")], [])

    def test_the_jobs_of_another_project_are_out_of_sight(self):
        store.save({"id": "j00000001", "asked": store.now(), **store.BLANK, "repo": "other", "name": "theirs", "run": ["x"], "hours": 1, "results": "out", "state": "done"})
        self.assertNotIn("theirs", self.done("job", "list"))
        for act in ("show", "log", "result", "stop", "state"):
            self.no("no such job", "job", act, "j00000001") if act != "state" else self.assertFalse(self.raw(do="jobs", act=act, id="j00000001")[0])
        self.assertFalse(self.raw(do="jobs", act="show", id="../places")[0])

    def test_a_pause_holds_new_jobs_back_and_ends_none(self):
        first = self.begin(run=("sleep", "30"))
        for one in self.passes_:
            one.join()
        watcher.look()
        store.save({**store.load(first["id"]), "id": "j00000002", "place": "", "state": "queued"})
        self.addCleanup(pause.lift, "demo", person=True)
        pause.put("demo")
        watcher.look()
        self.assertEqual((store.load(first["id"])["state"], store.load("j00000002")["note"]), ("running", "pulsar is paused here"))
        self.assertIn("running", self.done("job", "list"), "a look works in a pause")
        self.done("job", "stop", first["id"])
        self.done("job", "stop", "j00000002")
        for one in self.passes_:  # the runner has a lock for this: no pass of ours beside one of these
            one.join()
        before = len(self.comments())
        for _ in range(300):  # a slow computer needs more than a moment to end the job
            watcher.look()
            if store.load(first["id"])["state"] != "running":
                break
            threading.Event().wait(0.1)
        self.assertEqual((store.load(first["id"])["state"], store.load("j00000002")["state"], len(self.comments())), ("stopped", "stopped", before), "GitHub hears of it after the pause")

    def test_the_page_and_the_agent_read_no_private_word(self):
        self.ended(self.begin())
        page = json.dumps(state.build("demo", "acme/demo", state.EMPTY, []))
        self.assertIn('"a first run"', page)
        for text in (page, self.done("places")):
            self.assertIn("near", text)
            self.assertNotIn("secretword", text)

    def test_a_session_cannot_run_the_persons_command(self):
        self.refuses("", "pulsar place add x --ssh y")
        self.assertNotEqual(self.ask("pulsar place test near"), "")
        self.assertNotEqual(self.tool("place", "remove", "near").returncode, 0)
        self.assertTrue(place.file_of("near").is_file())


del Desk  # it is tests/test_desk.py's

if __name__ == "__main__":
    unittest.main()
