"""Tests what bin/pulsar says an open pull request waits for. Run: python3 tests/test_state.py"""
import sys
import unittest
from pathlib import Path
from unittest import mock

import away  # noqa: F401  (first: it moves the tests away from this computer)

sys.path.insert(0, str(Path(__file__).resolve().parent))
from test_trust import BOT, OWNER, R, Fake, pull  # noqa: E402
from pulsar_core import repositories, reviews, states  # noqa: E402


class Waits(Fake):
    def pulls(self, **merge):
        """#6 has green checks and no review, #7 is reviewed, #8 is red."""
        rows = ((6, BOT, "a" * 40, "", "success", "src/a.py"), (7, OWNER, "b" * 40, "success", "success", ".github/workflows/ci.yml"), (8, BOT, "c" * 40, "", "failure", "src/a.py"))
        self.serve({R: {"id": 10, "owner": OWNER}, f"{R}/pulls": [pull(n, user, sha=sha, base="main") for n, user, sha, *_ in rows],
                    **{f"{R}/commits/{sha}/status": {"statuses": [{"context": "pulsar/review", "state": review}] if review else []} for _, _, sha, review, *_ in rows},
                    **{f"{R}/commits/{sha}/statuses": [{"context": "pulsar/review", "state": review, "creator": OWNER}] if review else [] for _, _, sha, review, *_ in rows},
                    **{f"{R}/commits/{sha}/check-runs": {"check_runs": [{"status": "completed", "conclusion": checks}]} for _, _, sha, _, checks, _ in rows},
                    **{f"{R}/pulls/{n}/files": [{"filename": file}] for n, *_, file in rows}})
        with mock.patch.object(reviews, "merge_policy", lambda base: {"owner_merges": [], "owner_branches": [], **merge}), \
                mock.patch("pulsar_core.consent.accepted_config", lambda base: {}):
            return reviews.owner_marks(self.work, [reviews.pull_state(self.work, one, reviews.pull_policy(self.work)) for one in repositories.gh(self.work, "repos/{owner}/{repo}/pulls?state=open")])

    def test_a_pull_request_says_what_it_waits_for(self):
        self.assertEqual([(p["number"], p["review"], p["checks"], p["waits"]) for p in self.pulls()],
                         [(6, "", "success", "review"), (7, "success", "success", ""), (8, "", "failure", "")])

    def test_an_approved_pull_request_on_an_owner_path_waits_for_the_owner(self):
        self.assertEqual([(p["number"], p["owner"], p["waits"]) for p in self.pulls(owner_merges=[".github/"])],
                         [(6, False, "review"), (7, True, "owner"), (8, False, "")])

    def test_the_labels_are_azimuths_or_the_states_own_names(self):
        (self.work / ".skills/azimuth").mkdir(parents=True)
        (self.work / ".skills/azimuth/azimuth.toml").write_text('[labels]\nready-for-agent = "afk"\n')
        labels = states.state_labels(self.work)
        self.assertEqual([labels[s] for s in ("ready-for-agent", "in-review", "ready-for-human", "blocked")], ["afk", "in-review", "needs-human", "blocked"])


if __name__ == "__main__":
    unittest.main()
