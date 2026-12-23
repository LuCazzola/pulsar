"""Tests what bin/pulsar says an open pull request waits for, with a stub `gh`. Run: python3 tests/test_state.py"""
import json
import os
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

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
        cls.gh_log = cls.tmp / "gh.log"
        cls.state = state
        env = dict(os.environ, PATH=f"{cls.tmp / 'bin'}:{os.environ['PATH']}", PULSAR_HOME=str(state),
                   PULSAR_UNIT_DIR=str(cls.tmp / "units"), PULSAR_NO_SYSTEMCTL="1", GH_LOG=str(cls.gh_log))
        os.environ.update(env)
        from importlib.machinery import SourceFileLoader
        cls.pulsar = SourceFileLoader("pulsar", str(ROOT / "bin/pulsar")).load_module()
        cls.checkout = checkout

    def pulls(self, **merge):
        p, listed = self.pulsar, "repos/{owner}/{repo}/pulls?state=open&per_page=100"
        with mock.patch.object(p, "merge_policy", lambda base: {"owner_merges": [], "owner_branches": [], **merge}):
            return p.owner_marks(self.checkout, [p.pull_state(self.checkout, one, p.pull_policy(self.checkout)) for one in p.gh(self.checkout, listed)])

    def test_a_pull_request_says_what_it_waits_for(self):
        # #6 has green checks and no review: it waits only for the reviewer. #7 is reviewed, #8 is red.
        self.assertEqual([(p["number"], p["review"], p["checks"], p["waits"]) for p in self.pulls()],
                         [(6, "", "success", "review"), (7, "success", "success", ""), (8, "", "failure", "")])

    def test_an_approved_pull_request_on_an_owner_path_waits_for_the_owner(self):
        self.assertEqual([(p["number"], p["owner"], p["waits"]) for p in self.pulls(owner_merges=[".github/"])],
                         [(6, False, "review"), (7, True, "owner"), (8, False, "")])

    def test_the_labels_are_azimuths_or_the_states_own_names(self):
        labels = self.pulsar.state_labels(self.checkout)
        self.assertEqual([labels[s] for s in ("ready-for-agent", "in-review", "ready-for-human", "blocked")], ["afk", "in-review", "needs-human", "blocked"])


if __name__ == "__main__":
    unittest.main()
