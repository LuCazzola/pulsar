#!/usr/bin/env python3
"""Nothing stops in silence: each stop has a reason that the owner sees on the page and in a notice, and a
fault of one repository, of GitHub or of the line does not stop the rest. Also two computers, two
repositories, and an address of one's own for the page. Run: python3 tests/test_steady.py"""
import contextlib
import http.server
import io
import json
import os
import shutil
import socket
import subprocess
import sys
import threading
import unittest
import uuid
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

import away  # noqa: F401  (first: it moves the tests away from this computer)

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_bridge as T  # noqa: E402
from test_trust import BOT, OWNER, RUNNER, comment, git, issue  # noqa: E402
from pulsar_core import (  # noqa: E402
    common, github_app, history, locks, passes, pause, preflight, repositories, routines, session, sync, watch,
)
from pulsar_core.connectors import ConnectorError  # noqa: E402

URL, OTHER = "https://github.com/acme/demo.git", "https://github.com/acme/other.git"


class Steady(T.Bridge):
    def setUp(self):
        super().setUp()
        self.home = Path(self.env["PULSAR_HOME"])
        self.second_goes()
        self.addCleanup(self.second_goes)

    def records(self):
        return len(list((self.home / "runs/demo-nightly").glob("*/meta.json")))

    def second_goes(self):
        for path in [*(self.home / "routines").glob("other-*"), *(self.home / "names").glob("*"), self.home / "repos/other", self.fake / "other.git"]:
            shutil.rmtree(path) if path.is_dir() else path.unlink(missing_ok=True)

    def second(self):
        """One more repository of this computer on the page. The clone of this one cannot be made."""
        routines.save_routine(dict(routines.load_routine("demo-nightly"), id="other-nightly", repo="other", url="https://github.com/acme/none.git"))
        self.statebox.setup_file().write_text(json.dumps({"state_repo": T.STATE_REPO, "repos": ["demo", "other"]}))

    def last(self, rid="demo-nightly"):
        return history.last_meta(rid) or {}

    def run_(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            try:
                passes.cmd_run(SimpleNamespace(id="demo-nightly"))
                return 0
            except SystemExit as end:
                return end.code

    def troubles(self):
        return " | ".join(t["text"] for t in self.state()["troubles"])

    def said(self, call, *args):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            call(*args)
        return out.getvalue()


class Runs(Steady):
    def test_a_sync_that_fails_is_recorded_told_and_shown(self):
        self.patch(sync, "sync_repo", lambda *_: common.die("could not fetch"))
        self.assertNotIn(self.run_(), (0, None))
        self.assertEqual(self.last().get("outcome"), "preflight-failed")
        self.assertIn("could not fetch", self.last()["summary"])
        self.look(force=True)
        self.assertIn("Nightly did not start", self.troubles())

    def test_a_file_with_a_wrong_form_is_a_reason_too(self):
        def broken(*_):
            raise KeyError("agents")
        self.patch(sync, "sync_repo", broken)
        self.run_()
        self.assertIn("cannot be used", self.last().get("summary", ""))

    def test_a_crash_in_the_middle_is_recorded_and_told(self):
        def crash(*_, **__):
            raise RuntimeError("no space left on device")
        self.patch(preflight, "preflight", lambda routine: [])
        self.patch(passes, "run_pass", crash)
        with self.assertRaises(RuntimeError):
            self.run_()
        self.assertEqual((self.last().get("outcome"), self.last().get("summary")), ("error", "no space left on device"))

    def test_a_restless_run_tells_its_first_failed_sync_and_goes_on(self):
        self.patch(sync, "sync_repo", lambda *_: common.die("could not fetch"))
        naps, sleep, before = [], T.time.sleep, self.records()

        def nap(seconds):
            if seconds < 1:  # `subprocess` waits this way for a program that is slow to end
                return sleep(seconds)
            naps.append(seconds)
            if len(naps) == 3:
                raise KeyboardInterrupt
        self.patch(T.time, "sleep", nap)
        self.patch(preflight, "preflight", lambda routine: [])
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()), contextlib.suppress(KeyboardInterrupt, SystemExit):
            passes.cmd_restless(SimpleNamespace(constellation="nightly", hours=5, until="", cycle=0, goal="", prefer=[], repo="demo"))
        self.assertEqual(self.records(), before + 1, "one record for a row of failures")

    def test_a_run_that_worked_leaves_no_trouble(self):
        self.patch(preflight, "preflight", lambda routine: [])
        self.patch(passes, "run_pass", lambda *_, **__: (True, False, False))
        self.assertEqual(self.run_(), 0)
        self.look(force=True)
        self.assertEqual(self.state()["troubles"], [])

    def noted(self):
        note = history.active_file("demo-nightly")
        note.parent.mkdir(parents=True, exist_ok=True)
        note.write_text(json.dumps({"mode": "start"}))
        (common.STATE / "locks").mkdir(exist_ok=True)
        return routines.load_routine("demo-nightly")

    def test_a_run_that_died_with_the_computer_is_found_and_told_once(self):
        routine, before = self.noted(), self.records()
        for _ in range(3):
            self.assertIsNone(history.active_now(routine))
        self.assertIn("ended in the middle", self.last().get("summary", ""))
        self.assertEqual(self.records(), before + 1)

    def test_a_run_that_works_now_is_not_called_dead(self):
        routine = self.noted()
        held = routines.pass_lock("demo-nightly")
        self.addCleanup(held.close)
        self.assertEqual(history.active_now(routine)["mode"], "start")
        self.assertEqual(self.last(), {})


class Limits(Steady):
    """What asks GitHub ends, also when no answer comes."""

    def slow(self, name):
        bin_ = self.run_dir / "slow"
        bin_.mkdir(exist_ok=True)
        (bin_ / name).write_text("#!/bin/sh\nexec sleep 60\n")
        (bin_ / name).chmod(0o755)
        self.patch(os, "environ", {**os.environ, "PATH": f"{bin_}:{os.environ['PATH']}"})
        self.patch(common, "ASK_SECONDS", 1)

    def test_gh_that_never_answers(self):
        self.slow("gh")
        with self.assertRaisesRegex(RuntimeError, "GitHub did not answer"):
            repositories.gh(self.checkout, "repos/acme/demo")
        with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
            routines.moved_to("acme/demo")

    def test_git_that_never_answers(self):
        self.slow("git")
        self.assertNotEqual(repositories.git_try(self.checkout, "ls-remote", "origin").returncode, 0)
        with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
            common.sh("git", "fetch", cwd=self.checkout, seconds=1)

    def test_a_pass_stops_when_github_does_not_say_who_changed_the_branch(self):
        """Also in the middle of a run, which can last for days."""
        ran, answers = [], ["", "GitHub did not say 3 times in a row who changed the default branch"]
        self.patch(session, "do_run", lambda step, **_: ran.append(step["agent"]) or {"outcome": "success", "summary": "Did it."})
        self.patch(watch, "blind", lambda repo: answers.pop(0))
        with contextlib.redirect_stdout(io.StringIO()):
            worked, failed, _ = passes.run_pass(routines.load_routine("demo-nightly"))
        self.assertEqual((ran, worked, failed), (["planner"], True, True))
        self.assertIn("watch: GitHub did not say 3 times", self.last()["summary"])


class Token(Steady):
    def renewed(self, clock, answers=()):
        """The times at which the token was asked for, when the clock shows `clock` at each look."""
        answers, now, asked = list(answers), [0], []
        looks = iter(clock[1:])

        def wait(_):
            now[0] = next(looks, None)
            return now[0] is None

        def renew():
            asked.append(now[0])
            return answers.pop(0) if answers else True
        now[0] = clock[0]
        github_app.renew_when_due(SimpleNamespace(wait=wait), renew, clock=lambda: now[0])
        return asked

    def test_a_computer_that_slept_renews_at_once(self):
        due = common.RENEW_SECONDS
        self.assertEqual(self.renewed([0, 15, 28800, 28815]), [28800], "eight hours of sleep between two looks")
        self.assertEqual(self.renewed([0, 15, due - 1]), [], "not before it is due")

    def test_the_wait_is_short_so_that_the_clock_is_seen(self):
        waited = []
        github_app.renew_when_due(SimpleNamespace(wait=lambda s: waited.append(s) or True), None)
        self.assertLessEqual(waited[0], 60)

    def test_a_token_that_github_did_not_give_is_asked_for_again_soon(self):
        due = common.RENEW_SECONDS
        self.assertEqual(self.renewed([0, due, due + 15, due + 30], [False, True]), [due, due + 15])


class Loop(Steady):
    def test_a_broken_repository_does_not_stop_the_others(self):
        self.second()
        self.look(force=True)
        self.assertEqual(self.state()["repo"], T.FULL)
        name = self.request("pause")
        self.put(f"{self.place('none')}/requests/{uuid.uuid4()}.json", "{}")
        self.look()
        self.assertTrue(self.result(name)[0])
        shown = json.loads(self.box("show", f"main:{self.place('none')}/state.json"))
        said = json.dumps(shown["troubles"])
        self.assertIn("Your requests for acme/none wait", said)
        self.assertIn("A part of this page is missing: no routine named", said, "its constellation names agents that are gone")

    def test_the_systems_own_stop_is_no_fault(self):
        def stopped(*_):
            sys.exit(143)
        self.patch(self.talks, "tend", stopped)
        with self.assertRaises(SystemExit) as end:
            self.look()
        self.assertEqual(end.exception.code, 143)

    def test_github_out_of_reach_keeps_the_last_state_and_says_so(self):
        self.look(force=True)
        self.assertTrue(self.state()["tasks"])

        def down(*_):
            raise RuntimeError("HTTP 502")
        self.patch(self.state_, "read_github", down)
        self.look(force=True)
        self.assertTrue(self.state()["tasks"], "what was known stays")
        self.assertIn("HTTP 502", self.troubles())

    def test_a_request_behind_hundreds_of_other_pushes_is_named(self):
        self.look()
        name = self.request("pause")
        mine = json.loads((self.fake / "activity.json").read_text())
        (self.fake / "activity.json").write_text(json.dumps([*(dict(mine[0], after=f"{n:040x}") for n in range(250)), *mine]))
        self.look()
        self.assertTrue(self.result(name)[0], self.result(name))

    def test_two_faults_of_github_do_not_end_an_interview(self):
        """An interview runs in the loop's process: the loop goes on until it is done."""
        ended, looks = threading.Event(), []
        thread = threading.Thread(target=ended.wait, daemon=True)
        thread.start()
        self.addCleanup(ended.set)
        self.talks.RUNNING["t"] = thread
        self.addCleanup(self.talks.RUNNING.pop, "t", None)

        def once(look, force=False):
            looks.append(1)
            if len(looks) < 4:
                raise self.statebox.BoxError("GitHub answered 502")
            ended.set()
            thread.join()
            return False
        self.patch(self.page, "TALK_SECONDS", 0)
        with mock.patch.object(self.page.Look, "once", once), contextlib.redirect_stderr(io.StringIO()):
            self.page.cmd_look(None)
        self.assertEqual(len(looks), 4)

    def test_without_an_interview_a_fault_ends_the_look(self):
        def once(look, force=False):
            raise self.statebox.BoxError("GitHub answered 502")
        noted = self.home / "page/outage.json"
        self.addCleanup(noted.unlink, True)
        with mock.patch.object(self.page.Look, "once", once), self.assertRaises(SystemExit):
            self.page.cmd_look(None)
        self.assertIn("GitHub answered 502", noted.read_text())

    def test_doctor_says_why_the_page_gets_no_news(self):
        from pulsar_core.bridge import trouble
        self.addCleanup(trouble.outage_file().unlink, True)
        trouble.outage("the line is down")
        self.assertIn("the line is down", str(self.page.doctor_lines("demo", URL)))

    def test_an_answer_whose_planner_did_not_start_is_kept(self):
        self.world([comment(BOT, T.question(), "01:00")])
        self.look()

        def fails(*_):
            raise ConnectorError("systemd-run failed")
        start = routines.start_apart
        self.patch(routines, "start_apart", fails)
        self.request("answer", ask="issue-5", value="yes")
        for _ in range(2):
            with contextlib.suppress(ConnectorError):
                self.look(force=True)
        routines.start_apart = start
        self.assertIn("the planner did not start: systemd-run failed", self.troubles())
        self.look(force=True)
        self.assertEqual(self.started, [("run", "demo-planner")])
        self.look(force=True)
        self.assertEqual(self.troubles(), "")
        self.assertEqual(len(self.started), 1)


class TwoRepositories(Steady):
    """One person, one computer, one pulsar-state: two repositories on one page."""

    def setUp(self):
        super().setUp()
        with open(self.run_dir / "gitconfig", "a") as config:
            config.write(f'[url "{self.fake}/other.git"]\n\tinsteadOf = {OTHER}\n')
        git(self.fake, "clone", "-q", "--bare", str(self.checkout), "other.git")
        for kind in ("env", "pem"):
            shutil.copy2(Path(self.env["PULSAR_CONFIG"]) / f"demo.app.{kind}", Path(self.env["PULSAR_CONFIG"]) / f"other.app.{kind}")
        self.setup_done("other")
        self.assertEqual(sync.sync_quietly("other", OTHER), "")
        self.statebox.setup_file().write_text(json.dumps({"state_repo": T.STATE_REPO, "repos": ["demo", "other"]}))
        there = "/repos/acme/other"
        self.world(**{there: {"id": 11, "owner": OWNER, "default_branch": "main"}, f"{there}/issues": [issue(9, OWNER, labels=[{"name": "in-progress"}], html_url="https://x/9")],
                      f"{there}/milestones": [], f"{there}/pulls": []})

    def of(self, full):
        return json.loads(self.box("show", f"main:{self.place(full.split('/')[1])}/state.json"))

    def test_each_has_its_own_state(self):
        self.look(force=True)
        self.assertEqual([self.of(f)["repo"] for f in (T.FULL, "acme/other")], [T.FULL, "acme/other"])
        self.assertEqual([t["number"] for t in self.of("acme/other")["tasks"]], [9])
        self.assertNotIn(9, [t["number"] for t in self.state()["tasks"]])
        self.assertEqual(self.of("acme/other")["troubles"], [])

    def test_a_request_reaches_only_its_own(self):
        self.look(force=True)
        name = str(uuid.uuid4())
        given = {"v": 1, "id": name, "made": T.dt.datetime.now(T.dt.timezone.utc).isoformat().replace("+00:00", "Z"), "do": "pause"}
        self.put(f"{self.place('other')}/requests/{name}.json", json.dumps(given))
        self.look()
        self.addCleanup(pause.flag("other").unlink, True)
        self.assertEqual((self.of("acme/other")["paused"], self.state()["paused"]), (True, False))
        self.assertEqual(([r["id"] for r in self.of("acme/other")["results"]], self.state()["results"]), ([name], []))

    def test_taking_one_off_leaves_the_other(self):
        self.look(force=True)
        done = subprocess.run([sys.executable, str(RUNNER), "page", "--repo", "demo", "--off"], cwd=self.checkout, env=self.env, capture_output=True, text=True, stdin=subprocess.DEVNULL)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertEqual(self.statebox.page_setup()["repos"], ["other"])
        self.assertEqual((self.place() in self.box("ls-tree", "-r", "--name-only", "main"), len(self.of("acme/other")["computers"])), (False, 1))


class Computers(Steady):
    """The same state repository, seen from two computers: each has its own memory and id."""

    def setUp(self):
        super().setUp()
        self.here, self.locks, self.stars = "a", locks, locks.NAMES
        self.addCleanup(lambda: [shutil.rmtree(self.home / f"page.{c}", True) for c in "ab"])

    def on(self, computer):
        """Go on as the other computer."""
        if computer != self.here:
            page, other = self.home / "page", self.home / f"page.{computer}"
            page.rename(self.home / f"page.{self.here}")
            if other.exists():
                other.rename(page)
            self.here = computer

    def cli(self, *args):
        return subprocess.run([sys.executable, str(RUNNER), "page", "--repo", "demo", *args], cwd=self.checkout, env=self.env, capture_output=True, text=True, stdin=subprocess.DEVNULL)

    def folders(self):
        return sorted({p.split("/")[0] for p in self.box("ls-tree", "-r", "--name-only", "main").splitlines() if p.endswith("/state.json")})

    def test_each_has_its_own_state_and_its_own_requests(self):
        self.look(force=True)
        first = self.place()
        name = self.request("pause")  # for the first one
        self.on("b")
        self.look(force=True)
        self.assertNotEqual(self.place(), first)
        self.assertEqual(self.folders(), sorted(p.split("/")[0] for p in (first, self.place())))
        self.assertEqual((self.state()["results"], self.state()["paused"]), ([], False), "a request for the other computer is not this one's")
        self.on("a")
        self.look()
        self.assertTrue(self.result(name)[0])
        self.assertTrue(self.state()["paused"])
        self.on("b")
        kept = self.box("show", f"main:{first}/state.json")
        self.look(force=True)
        self.assertEqual(self.box("show", f"main:{first}/state.json"), kept, "and nobody writes over another")

    def test_two_that_write_at_the_same_moment(self):
        self.look(force=True)
        commit, first = self.statebox.StateBox.commit, self.place()
        self.on("b")

        def late(box, *args):
            """The first computer writes between the second one's read and its push."""
            made = commit(box, *args)
            self.statebox.StateBox.commit = commit
            self.on("a")
            pause.flag("demo").parent.mkdir(exist_ok=True)
            pause.flag("demo").touch()
            self.look(force=True)
            self.on("b")
            return made
        self.patch(self.statebox.StateBox, "commit", late)
        self.look(force=True)
        self.assertEqual(len(self.folders()), 2)
        self.assertTrue(json.loads(self.box("show", f"main:{first}/state.json"))["paused"])

    def test_the_names_differ_and_are_never_the_host_name(self):
        self.patch(self.locks, "NAMES", ("Vega", "Rigel"))
        for computer in "ab":
            self.on(computer)
            self.assertEqual(self.cli("--name", "Vega").returncode == 0, computer == "a")
        done = self.cli()
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        name = self.state()["computers"][0]["name"]
        self.assertIn(name, self.stars)
        self.assertNotEqual(name, "Vega")
        self.assertNotIn(name, (socket.gethostname(), ""))
        self.assertNotEqual(self.cli("--name", "bad\nname").returncode, 0)
        self.assertEqual(self.cli("--name", "The big one").returncode, 0)
        self.assertEqual(self.state()["computers"][0]["name"], "The big one")
        self.assertEqual(self.cli().returncode, 0)
        self.assertEqual(self.state()["computers"][0]["name"], "The big one", "it stays")

    def test_beside_a_computer_with_the_version_before(self):
        old = {"v": 1, "written": "2026-12-22T01:00:00Z", "repo": T.FULL, "computers": [{"id": "0" * 32, "name": "old", "serves": True}]}
        self.look(force=True)
        self.put(f"{T.FULL}/state.json", json.dumps(old))
        self.put(f"{T.FULL}/requests/{uuid.uuid4()}.json", "{}")
        self.look(force=True)
        self.assertEqual(self.folders(), sorted(["acme", self.place().split("/")[0]]))
        self.assertIn(f"{T.FULL}/requests/", self.box("ls-tree", "-r", "--name-only", "main"), "its requests are its own")
        for path in self.box("ls-tree", "-r", "--name-only", "main").splitlines():  # what 0.2 takes for pulsar's own files
            self.assertRegex(path, r"^(README\.md|[\w.-]+/[\w.-]+/(state\.json|(requests|media)/[^/]+))$")

    def test_after_an_update_the_old_folder_of_this_computer_goes(self):
        self.look(force=True)
        self.put(f"{T.FULL}/state.json", json.dumps({"v": 1, "computers": [{"id": self.locks.this_computer()["id"], "name": "x", "serves": True}]}))
        self.put(f"{T.FULL}/media/{'a' * 64}.png", "x")
        self.look(force=True)
        self.assertEqual(self.folders(), [self.place().split("/")[0]])
        self.assertNotIn(f"{T.FULL}/", self.box("ls-tree", "-r", "--name-only", "main"))

    def test_a_computer_that_is_taken_off_leaves_nothing(self):
        self.assertEqual(self.cli().returncode, 0)
        self.on("b")
        self.assertEqual(self.cli().returncode, 0)
        done = self.cli("--off")
        self.assertEqual((done.returncode, len(self.folders())), (0, 1), done.stdout + done.stderr)
        self.on("a")
        self.assertIn(self.place().split("/")[0], self.folders())

    def test_the_page_says_who_works_on_what(self):
        self.look(force=True)
        for name, person in (("Rigel", "acme"), ("Mira", "alice")):
            note = json.dumps({"owner": "x/y", "computer": name, "person": person})
            sha = git(self.checkout, "commit-tree", "HEAD^{tree}", "-m", note).stdout.strip()
            git(self.checkout, "push", "-q", "--force", "origin", f"{sha}:refs/pulsar/locks/issue-7")
            self.look(force=True)
            self.assertEqual({t["number"]: t["by"] for t in self.state()["tasks"]}, {5: "", 7: name if person == "acme" else "alice, Mira"})


class Names(Steady):
    def slug(self, url, moved=""):
        self.patch(routines, "moved_to", lambda old: moved or old)
        return routines.repo_slug(url)

    def test_two_repositories_with_one_name_and_two_owners(self):
        self.assertEqual((self.slug(URL), self.slug("https://github.com/else/demo.git")), ("demo", "else-demo"))
        routines.take_name("else-demo", "https://github.com/else/demo.git")
        self.assertEqual((self.slug("git@github.com:else/demo.git"), self.slug(URL)), ("else-demo", "demo"), "each keeps its name")

    def test_an_install_from_before_keeps_its_name(self):
        self.assertFalse((self.home / "names/demo").exists())
        self.assertEqual(routines.owner_of("demo").lower(), "acme/demo", "its clone says whose it is")
        self.assertEqual(self.slug(URL), "demo")

    def test_a_repository_with_a_new_owner_keeps_its_name(self):
        self.assertEqual(self.slug("https://github.com/newowner/demo.git", moved="newowner/demo"), "demo")

    def test_a_clone_of_another_repository_is_never_used(self):
        with self.assertRaises(SystemExit) as end:
            repositories.base_clone("demo", "https://github.com/else/demo.git")
        self.assertIn("nothing was read or changed", str(end.exception.code))


class Reporter(Steady):
    def test_a_paid_report_beside_the_page_is_told_once_and_goes_on(self):
        routine = dict(routines.load_routine("demo-nightly"), id="demo-morning-report", constellation="morning-report", agents=["reporter"], schedule="*-*-* 07:00:00")
        with mock.patch.object(routines, "all_routines", lambda repo=None: [routine]):
            first, second = (self.said(self.page.say_once_what_is_double, "demo") for _ in range(2))
        self.assertIn("pulsar set morning-report.enabled off", first)
        self.assertIn("Nothing was switched off", first)
        self.assertEqual(second, "")

    def test_without_it_nothing_is_said(self):
        self.assertEqual(self.said(self.page.say_once_what_is_double, "demo"), "")


class Live(Steady):
    """The daily compare of the page that the phones open with the files of the installed version."""

    def setUp(self):
        super().setUp()
        from pulsar_core.bridge import site
        self.site, self.files, self.asked = site, {}, []
        test = self

        class Page(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_GET(self):
                test.asked.append(self.path)
                data = test.files.get(self.path[1:])
                self.send_response(test.down or (404 if data is None else 200))
                self.end_headers()
                self.wfile.write(data or b"")
        self.down = 0
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Page)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.at = f"http://127.0.0.1:{server.server_address[1]}/"
        self.statebox.setup_file().write_text(json.dumps({"state_repo": T.STATE_REPO, "repos": ["demo"], "address": self.at}))
        self.put_there()
        before = os.environ.pop("PULSAR_NO_PAGE_CHECK")
        self.addCleanup(os.environ.__setitem__, "PULSAR_NO_PAGE_CHECK", before)

    def put_there(self, **more):
        files = {str(p.relative_to(self.site.web())): p.read_bytes() for p in self.site.web().rglob("*") if p.is_file()}
        self.files = {**files, **more}

    def check(self, hours=0):
        """The look, that many hours after the last one."""
        known = self.page.load(self.page.live_file(), {})
        if known:
            self.page.save(self.page.live_file(), dict(known, at=known["at"] - hours * 3600))
        self.asked.clear()
        with contextlib.redirect_stderr(io.StringIO()):
            self.page.check_page()
        self.look(force=True)
        return self.troubles()

    def test_the_same_files_say_nothing_and_are_read_once_a_day(self):
        self.assertEqual(self.check(), "")
        self.assertIn("/js/main.js", self.asked)
        self.assertEqual((self.check(23), self.asked), ("", []))
        self.check(2)
        self.assertTrue(self.asked)

    def test_a_changed_file_is_told_at_the_second_look(self):
        self.check()
        self.files["js/vault.js"] += b"\nsend(token)"
        self.assertEqual(self.check(25), "", "GitHub can show an old file for some minutes")
        self.assertIn("js/vault.js differs", self.check(2))
        out = subprocess.run([sys.executable, str(RUNNER), "status", "demo"], cwd=self.checkout, env=self.env, capture_output=True, text=True).stdout
        self.assertIn("js/vault.js differs", out, "a changed page does not say it itself")
        self.assertIn("js/vault.js differs", str([line for line in self.page.doctor_lines("demo", URL) if line[0] is False]))
        self.put_there()
        self.assertEqual(self.check(25), "")

    def test_a_missing_file_differs_and_a_mark_of_this_version_does_not_help(self):
        del self.files["js/main.js"]
        self.files[self.site.MARK] = json.dumps({"version": common.VERSION, "files": "x"}).encode()
        self.check()
        self.assertIn("js/main.js differs", self.check(2))

    def test_without_an_answer_nothing_is_said(self):
        self.down = 503
        self.assertEqual((self.check(), self.check(2)), ("", ""))
        self.assertEqual(self.page.load(self.page.live_file(), {})["sure"], False)
        self.down = 0
        self.check(2)
        self.assertTrue(self.page.load(self.page.live_file(), {})["sure"])

    def test_a_page_of_another_version_is_not_compared_and_doctor_says_so(self):
        self.files = {self.site.MARK: b'{"version": "99.0.0"}'}
        self.assertEqual((self.check(), self.check(2)), ("", ""))
        self.assertIn("it is of pulsar 99.0.0", str(self.page.doctor_lines("demo", URL)))

    def test_the_shared_page_is_compared_with_its_own_mark_in_it(self):
        self.files["index.html"] = self.site.files_of(self.site.SHARED_BY)["index.html"]
        self.assertEqual(self.site.changed(self.at, self.site.SHARED_BY), ([], ""))
        self.assertEqual(self.site.changed(self.at), (["index.html"], ""))


class Address(Steady):
    """`pulsar page --site`: the page at the address of an organization of one's own."""

    def setUp(self):
        super().setUp()
        from pulsar_core.bridge import site
        self.site = site
        self.patch(site, "answers", lambda org, stamp: True)
        self.clean()
        self.addCleanup(self.clean)
        with open(self.run_dir / "gitconfig", "a") as config:
            config.write(f'[url "{self.fake}/mine.github.io.git"]\n\tinsteadOf = https://github.com/mine/mine.github.io.git\n')

    def clean(self):
        shutil.rmtree(self.fake / "mine.github.io.git", True)
        shutil.rmtree(self.home / "page/site.git", True)
        (self.fake / "org.json").unlink(missing_ok=True)

    def org(self, role="admin", **repos):
        (self.fake / "org.json").write_text(json.dumps({"login": "mine", "role": role, "repos": repos}))

    def shown(self, path):
        return subprocess.run(["git", "-C", str(self.fake / "mine.github.io.git"), "show", f"main:{path}"], capture_output=True, text=True).stdout

    def test_one_command_puts_the_page_there(self):
        self.org()
        self.assertTrue(self.site.publish("mine", self.checkout))
        self.assertIn('data-own="mine.github.io"', self.shown("index.html"))
        self.assertTrue(self.shown("js/main.js"))
        made = json.loads((self.fake / "org.json").read_text())["repos"]["mine.github.io"]
        self.assertEqual((made["private"], made["has_pages"]["source"]), (False, {"branch": "main", "path": "/"}))
        before = git(self.fake / "mine.github.io.git", "rev-parse", "main").stdout
        self.site.publish("mine", self.checkout)
        self.assertEqual(git(self.fake / "mine.github.io.git", "rev-parse", "main").stdout, before, "the same files are not sent again")

    def test_an_address_that_others_share_is_refused(self):
        blog = {"name": "blog", "full_name": "mine/blog", "has_pages": True}
        self.org(role="member")
        self.assertIn("does not own", self.site.problem("mine"))
        self.org(blog=blog)
        self.assertIn("another site already", self.site.problem("mine"))
        self.assertIn("a person's account", self.site.problem("acme"))
        self.assertIn("no organization nobody", self.site.problem("nobody"))
        with self.assertRaises(self.statebox.BoxError):
            self.site.publish("mine", self.checkout)
        self.assertEqual(self.calls("POST /orgs"), [])

    def test_somebodys_site_is_not_overwritten(self):
        self.org()
        self.site.publish("mine", self.checkout)
        clone = self.run_dir / "theirs"
        git(self.run_dir, "clone", "-q", "-b", "main", str(self.fake / "mine.github.io.git"), str(clone))
        (clone / self.site.MARK).unlink()
        git(clone, "commit", "-qam", "mine")
        git(clone, "push", "-q", "origin", "main")
        with self.assertRaisesRegex(self.statebox.BoxError, "something else"):
            self.site.publish("mine", self.checkout)

    def on_page(self, **more):
        self.statebox.setup_file().write_text(json.dumps(dict({"state_repo": T.STATE_REPO, "repos": ["demo"], "site": "mine", "address": "https://mine.github.io/"}, **more)))

    def test_an_update_of_pulsar_brings_it_up_to_date(self):
        self.org()
        self.site.publish("mine", self.checkout)
        self.on_page(site_files="old")
        before = self.site.files_of
        self.patch(self.site, "files_of", lambda org: before(org) | {"new.txt": b"new"})
        self.page.renew_site()
        self.assertEqual(self.shown("new.txt"), "", "a checkout that somebody runs by hand publishes nothing")
        self.on_page(site_files="old")
        self.patch(common, "ME", common.INSTALLED)
        self.page.renew_site()
        self.assertEqual(self.shown("new.txt"), "new")
        self.assertNotEqual(self.statebox.page_setup()["site_files"], "old")

    def test_a_site_that_comes_beside_the_page_is_found(self):
        self.org(blog={"name": "blog", "full_name": "mine/blog", "has_pages": True})
        self.on_page(site_files=self.site.stamp_of(self.site.files_of("mine")))
        self.page.renew_site()
        self.look(force=True)
        self.assertIn("another site already", self.troubles())

    def page_(self, **more):
        args = dict(repo="demo", off=False, address=None, site="", name="", create="")
        return self.said(self.page.cmd_page, SimpleNamespace(**{**args, **more}))

    def test_a_user_hosts_nothing(self):
        self.assertIn(f"The page: {self.site.SHARED}", self.page_())
        self.assertEqual(self.calls("POST /orgs"), [])
        self.assertEqual(self.page_(address="https://pulsar.example.org").count("https://pulsar.example.org"), 1)
        self.org()
        self.assertIn("The page: https://mine.github.io/", self.page_(site="mine"))
        self.assertIn(f"The page: {self.site.SHARED}", self.page_(address=""), "back to the shared one")


if __name__ == "__main__":
    unittest.main()
