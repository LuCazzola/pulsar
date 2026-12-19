"""Tests the dashboard server of bin/pulsar with a stub `gh`. Run: python3 tests/test_dashboard.py"""
import json
import os
import re
import stat
import subprocess
import sys
import tempfile
import time
import unittest
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PORT = 18377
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
                       "state": "open", "open_issues": 1, "closed_issues": 1, "html_url": "https://x/m/1"}]))
elif "/issues" in path:
    print(json.dumps([
        {"number": 5, "title": "Add form", "html_url": "https://x/5", "labels": [{"name": "afk"}], "milestone": {"number": 1}},
        {"number": 6, "title": "A pull request", "html_url": "https://x/6", "labels": [], "pull_request": {}},
    ]))
elif "/pulls" in path:
    print(json.dumps([{"number": 6, "title": "A pull request", "html_url": "https://x/6",
                       "head": {"ref": "claude/builder/issue-5"}, "labels": [{"name": "ci"}]}]))
'''


class DashboardTest(unittest.TestCase):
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
        (checkout / ".meridian").mkdir()
        (checkout / ".meridian" / "meridian.toml").write_text('[labels]\nready-for-agent = "afk"\n')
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
        cls.gh_log = cls.tmp / "gh.log"
        cls.state = state
        env = dict(os.environ, PATH=f"{cls.tmp / 'bin'}:{os.environ['PATH']}", PULSAR_HOME=str(state),
                   PULSAR_UNIT_DIR=str(cls.tmp / "units"), PULSAR_NO_SYSTEMCTL="1", GH_LOG=str(cls.gh_log))
        cls.server = subprocess.Popen([sys.executable, str(ROOT / "bin/pulsar"), "dashboard", str(checkout),
                                       "--port", str(PORT)], env=env, stdout=subprocess.PIPE, text=True)
        cls.server.stdout.readline()  # wait for the "listening" line
        page = urllib.request.urlopen(f"http://127.0.0.1:{PORT}/").read().decode()
        cls.token = re.search(r'const TOKEN = "([^"]+)"', page).group(1)

    @classmethod
    def tearDownClass(cls):
        cls.server.terminate()
        cls.server.wait()

    def call(self, path, body=None, token=None):
        request = urllib.request.Request(
            f"http://127.0.0.1:{PORT}/api/{path}", data=json.dumps(body).encode() if body is not None else None,
            headers={"X-Pulsar-Token": self.token if token is None else token, "Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(request) as response:
                return response.status, json.loads(response.read())
        except urllib.error.HTTPError as error:
            return error.code, json.loads(error.read())

    def gh_calls(self):
        return [json.loads(line) for line in self.gh_log.read_text().splitlines()]

    def test_state_combines_github_and_local_runs(self):
        status, state = self.call("state")
        self.assertEqual(status, 200)
        self.assertEqual(state["repo"], "demo")
        self.assertEqual(state["milestones"][0]["closed_issues"], 1)
        self.assertEqual([i["number"] for i in state["issues"]], [5])  # pull requests are filtered out
        self.assertEqual(state["issues"][0]["milestone"], 1)
        self.assertEqual(state["pulls"][0]["labels"], ["ci"])
        self.assertEqual(state["labels"]["ready-for-agent"], "afk")  # from meridian.toml
        self.assertEqual(state["labels"]["in-review"], "in-review")  # default: the state's own name
        self.assertEqual(state["routines"][0]["last"]["outcome"], "success")
        self.assertIn("opened #6", [run["summary"] for run in state["runs"]])
        # the report is the newest reporter message that says something, whole
        self.assertEqual(state["report"], {"written": "2026-12-18T07:00:00", "text": "Merged #4.\n\nMain is green."})

    def test_requests_without_the_token_are_refused(self):
        self.assertEqual(self.call("state", token="wrong")[0], 404)
        self.assertEqual(self.call("pause", {"paused": True}, token="wrong")[0], 403)
        self.assertFalse((self.state / "paused" / "demo").exists())

    def test_create_and_edit_milestone(self):
        self.call("milestone", {"title": "Search", "description": "Users can search", "due_on": "2027-01-31T12:00:00Z"})
        self.call("milestone", {"number": 1, "state": "closed"})
        created, edited = self.gh_calls()[-2:]
        self.assertEqual((created["method"], created["path"]), ("POST", "repos/{owner}/{repo}/milestones"))
        self.assertEqual(created["body"]["due_on"], "2027-01-31T12:00:00Z")
        self.assertEqual((edited["method"], edited["path"]), ("PATCH", "repos/{owner}/{repo}/milestones/1"))
        self.assertEqual(edited["body"], {"state": "closed"})

    def test_added_task_is_ready_and_attached(self):
        self.call("issue", {"title": "Add logout", "body": "checks", "milestone": 1})
        body = self.gh_calls()[-1]["body"]
        self.assertEqual(body["labels"], ["afk"])  # the repository's own name for ready-for-agent
        self.assertEqual(body["milestone"], 1)

    def test_pause_and_resume(self):
        self.assertEqual(self.call("pause", {"paused": True})[1], {"paused": True})
        self.assertTrue(self.call("state")[1]["paused"])
        self.assertEqual(self.call("pause", {"paused": False})[1], {"paused": False})

    def test_toggle_agent(self):
        self.call("toggle", {"id": "demo-builder", "enabled": False})
        self.assertFalse(json.loads((self.state / "routines" / "demo-builder.json").read_text())["enabled"])
        self.assertEqual(self.call("toggle", {"id": "nope", "enabled": True})[0], 400)


if __name__ == "__main__":
    unittest.main()
