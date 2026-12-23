"""Tests the project state that bin/pulsar builds for the phone page, with a stub `gh`. Run: python3 tests/test_state.py"""
import json
import os
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
STUB_GH = r'''#!/usr/bin/env python3
import json, os, sys
args = sys.argv[1:]
method, path = args[2], args[3]
body = sys.stdin.read() if "--input" in args else ""
with open(os.environ["GH_LOG"], "a") as log:
    log.write(json.dumps({"method": method, "path": path, "body": body and json.loads(body)}) + "\n")
if method != "GET":
    print("{}")
elif "/milestones" in path:
    print(json.dumps([{"number": 1, "title": "Login <b>", "description": "Users can log in", "due_on": None,
                       "state": "open", "open_issues": 1, "closed_issues": 1, "html_url": "https://x/m/1"},
                      {"number": 2, "title": "Issueless", "description": "", "due_on": None,
                       "state": "open", "open_issues": 4, "closed_issues": 9, "html_url": "https://x/m/2"}]))
elif "/issues" in path:
    print(json.dumps([
        {"number": 5, "title": "Add form", "html_url": "https://x/5", "labels": [{"name": "afk"}], "milestone": {"number": 1}},
        {"number": 6, "title": "A pull request", "html_url": "https://x/6", "labels": [], "pull_request": {}},
    ]))
elif "/pulls?" in path:
    print(json.dumps([{"number": 6, "title": "A pull request", "html_url": "https://x/6",
                       "head": {"ref": "agents/pulsar/builder/issue-5", "sha": "aaa", "repo": {"id": 1}}, "base": {"ref": "main", "repo": {"id": 1}}, "labels": [{"name": "ci"}]},
                      {"number": 7, "title": "Reviewed", "html_url": "https://x/7",
                       "head": {"ref": "fix-typo", "sha": "bbb", "repo": {"id": 1}}, "base": {"ref": "main", "repo": {"id": 1}}, "labels": []},
                      {"number": 8, "title": "Red", "html_url": "https://x/8",
                       "head": {"ref": "agents/pulsar/builder/issue-9", "sha": "ccc", "repo": {"id": 1}}, "base": {"ref": "main", "repo": {"id": 1}}, "labels": []}]))
elif path.endswith("{repo}"):
    print(json.dumps({"owner": {"login": "o", "id": 1, "type": "User"}}))
elif path.endswith("/files?per_page=100"):
    print(json.dumps([{"filename": ".github/workflows/ci.yml" if "/pulls/7/" in path else "src/a.py"}]))
elif path.split("?")[0].endswith("/status"):
    print(json.dumps({"statuses": [{"context": "pulsar/review", "state": "success"}] if "/bbb/" in path else []}))
elif path.split("?")[0].endswith("/check-runs"):
    print(json.dumps({"check_runs": [{"status": "completed", "conclusion": "failure" if "/ccc/" in path else "success"}]}))
'''


class StateTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = Path(tempfile.mkdtemp())
        (cls.tmp / "bin").mkdir()
        stub = cls.tmp / "bin" / "gh"
        stub.write_text(STUB_GH)
        stub.chmod(stub.stat().st_mode | stat.S_IEXEC)
        checkout = cls.tmp / "checkout"
        subprocess.run(["git", "init", "-q", str(checkout)], check=True)
        subprocess.run(["git", "-C", str(checkout), "remote", "add", "origin", "https://example.com/o/Demo.git"], check=True)
        (checkout / ".skills/azimuth").mkdir(parents=True)
        (checkout / ".skills/azimuth" / "azimuth.toml").write_text('[labels]\nready-for-agent = "afk"\n')
        state = cls.tmp / "state"
        (state / "routines").mkdir(parents=True)
        (state / "routines" / "demo-builder.json").write_text(json.dumps(
            {"id": "demo-builder", "repo": "demo", "agent": "builder", "can": "code", "schedule": "daily", "enabled": True}))
        (state / "runs" / "demo-builder" / "20261219-030000").mkdir(parents=True)
        (state / "runs" / "demo-builder" / "20261219-030000" / "meta.json").write_text(json.dumps(
            {"id": "demo-builder", "started": "2026-12-19T03:00:00", "outcome": "success", "summary": "opened #6"}))
        (state / "routines" / "demo-reporter.json").write_text(json.dumps(
            {"id": "demo-reporter", "repo": "demo", "agent": "reporter", "can": "plan", "schedule": "daily", "enabled": True}))
        for stamp, text in (("20261218-070000", "Merged #4.\n\nMain is green."), ("20261219-070000", "nothing to do")):
            run = state / "runs" / "demo-reporter" / stamp
            run.mkdir(parents=True)
            (run / "meta.json").write_text(json.dumps(
                {"id": "demo-reporter", "started": f"{stamp[:4]}-{stamp[4:6]}-{stamp[6:8]}T07:00:00", "outcome": "success", "summary": text[:500]}))
            (run / "result.json").write_text(json.dumps({"result": text}))
        (state / "routines" / "demo-nightly.json").write_text(json.dumps(
            {"id": "demo-nightly", "repo": "demo", "constellation": "nightly", "agents": ["planner", "builder"], "schedule": "daily", "enabled": True}))
        (state / "runs" / "demo-nightly" / "20261219-010000").mkdir(parents=True)
        (state / "runs" / "demo-nightly" / "20261219-010000" / "meta.json").write_text(json.dumps(
            {"id": "demo-nightly", "started": "2026-12-19T01:00:00", "outcome": "success", "summary": "planner: success\nbuilder: success",
             "run": {"mode": "restless", "run": 3, "until": "2026-12-20T08:00:00"}, "cost_usd": 4.2,
             "sessions": [{"agent": "planner", "outcome": "success", "line": "queued 3", "cost_usd": 1.2},
                          {"agent": "builder", "outcome": "success", "line": "opened #6", "cost_usd": 3.0}]}))
        (state / "runs" / "demo-builder" / "20261219-011500").mkdir(parents=True)
        (state / "runs" / "demo-builder" / "20261219-011500" / "meta.json").write_text(json.dumps(
            {"id": "demo-builder", "started": "2026-12-19T01:15:00", "outcome": "success", "summary": "in the run", "by": "demo-nightly"}))
        (state / "active").mkdir()
        (state / "active" / "demo-nightly.json").write_text(json.dumps({"mode": "restless", "run": 4}))
        cls.gh_log = cls.tmp / "gh.log"
        cls.state = state
        env = dict(os.environ, PATH=f"{cls.tmp / 'bin'}:{os.environ['PATH']}", PULSAR_HOME=str(state),
                   PULSAR_UNIT_DIR=str(cls.tmp / "units"), PULSAR_NO_SYSTEMCTL="1", GH_LOG=str(cls.gh_log))
        os.environ.update(env)
        from importlib.machinery import SourceFileLoader
        cls.pulsar = SourceFileLoader("pulsar", str(ROOT / "bin/pulsar")).load_module()
        cls.checkout = checkout

    def test_state_combines_github_and_local_runs(self):
        state = self.pulsar.project_state(self.checkout, "demo")
        self.assertEqual(state["repo"], "demo")
        self.assertEqual(state["milestones"][0]["closed_issues"], 1)
        self.assertEqual([m["bucket"] for m in state["milestones"]], [False, True])
        self.assertEqual([i["number"] for i in state["issues"]], [5])  # pull requests are filtered out
        self.assertEqual(state["issues"][0]["milestone"], 1)
        self.assertEqual(state["pulls"][0]["labels"], ["ci"])
        # #6 has green checks and no review: it waits only for the reviewer. #7 is reviewed, #8 is red.
        self.assertEqual([(p["number"], p["review"], p["checks"], p["waits"]) for p in state["pulls"]],
                         [(6, "", "success", "review"), (7, "success", "success", ""), (8, "", "failure", "")])
        self.assertEqual(state["merge"], {"owner_merges": [], "owner_branches": []})
        self.assertEqual(state["labels"]["ready-for-agent"], "afk")  # from azimuth.toml
        self.assertEqual(state["labels"]["in-review"], "in-review")  # default: the state's own name
        self.assertEqual(state["labels"]["ready-for-human"], "needs-human")  # azimuth's own default
        self.assertEqual(state["labels"]["blocked"], "blocked")
        self.assertEqual(state["routines"][0]["last"]["outcome"], "success")
        # a session started by hand is listed apart from the runs of a constellation
        self.assertEqual([s["summary"] for s in state["sessions"] if s["id"] == "demo-builder"], ["opened #6"])
        self.assertEqual([(r["id"], r["run"], [s["agent"] for s in r["sessions"]]) for r in state["runs"]],
                         [("demo-nightly", {"mode": "restless", "run": 3, "until": "2026-12-20T08:00:00"}, ["planner", "builder"])])
        self.assertEqual(state["cost"]["today_usd"], 0.0)
        nightly = next(r for r in state["routines"] if r["id"] == "demo-nightly")
        self.assertIsNone(nightly["active"], "nobody holds the lock, so the note is stale")
        # the report is the newest reporter message that says something, whole
        self.assertEqual(state["report"], {"written": "2026-12-18T07:00:00", "text": "Merged #4.\n\nMain is green."})


    def test_an_approved_pull_request_on_an_owner_path_waits_for_the_owner(self):
        policy = self.pulsar.merge_policy
        self.pulsar.merge_policy = lambda base: {"owner_merges": [".github/"], "owner_branches": []}
        try:
            state = self.pulsar.project_state(self.checkout, "demo")
        finally:
            self.pulsar.merge_policy = policy
        self.assertEqual([(p["number"], p["owner"], p["waits"]) for p in state["pulls"]],
                         [(6, False, "review"), (7, True, "owner"), (8, False, "")])


    def test_a_notice_is_sent_once_for_what_newly_waits(self):
        state = {"labels": {"ready-for-human": "needs-human"},
                 "issues": [{"number": 5, "title": "Which licence?", "labels": ["needs-human"]}],
                 "pulls": [{"number": 7, "title": "Reviewed", "waits": "owner"}, {"number": 6, "title": "Open", "waits": "review"}]}
        self.assertEqual(self.pulsar.notices("fresh", state), [], "the first look only records")
        self.assertEqual(self.pulsar.notices("fresh", state), [])
        state["issues"].append({"number": 9, "title": "An account for the dataset host", "labels": ["needs-human", "bug"]})
        self.assertEqual(self.pulsar.notices("fresh", state), ["#9 needs you: An account for the dataset host"])
        self.assertEqual(self.pulsar.notices("fresh", state), [])


if __name__ == "__main__":
    unittest.main()
