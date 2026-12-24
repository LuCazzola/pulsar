#!/usr/bin/env python3
"""Open questions: the notebook, what a scientist and the one who challenges it may do, and the look that a result
gets once. Run: python3 tests/test_notebook.py"""
import unittest

import away  # noqa: F401  (first: it moves the tests away from this computer)

from helpers import BOT, MALLORY, OWNER, R, comment, git, issue
from helpers_desk import Desk
from pulsar_core import github_app

MINE = "agents/pulsar/scientist/issue-5"
PLAN = "## Question\nDoes it learn?\n## Known\nNo.\n## Experiment\nTrain.\n## Compared with\nThe old one.\n## Yes when\nabove 0.8\n## No when\nbelow 0.7\n"
HEAD = "**scientist** · dream-team 2026-12-22 01:00, run 1 of 1, round 1 · 2026-12-22 01:10\n\n### "
ENTRY = {"plan": "Experiment 1", "try": "Try", "failed": "Try: failed", "points": "Points against the result"}


class Question(Desk):
    """A session on the open question #5."""

    def book(self, *kinds, state="in-progress", who=BOT):
        """The issue with these entries. "person": a word of the owner."""
        said = [comment(OWNER if kind == "person" else who, "Go on." if kind == "person" else HEAD + ENTRY[kind], f"01:{n:02}", n) for n, kind in enumerate(kinds)]
        one = issue(5, BOT, labels=[{"name": state}, {"name": "explore"}])
        self.serve({f"{R}/issues/5": one, f"{R}/issues/5/comments": said, f"PATCH {R}/issues/5": {}, f"POST {R}/issues/5/comments": {}, f"{R}/pulls": []})
        (self.fake / "log").write_text("")

    def file(self, text):
        (self.work / "say.md").write_text(text)
        return "say.md"

    def helper(self):
        return self.ask("", tool_name="Agent", tool_input={"prompt": "x", "model": "haiku"})


class Notebook(Question):
    def setUp(self):
        super().setUp()
        self.start(can="research", agent="scientist")
        self.commit("exp.py", branch=MINE)

    def test_no_helper_starts_before_the_rule_for_yes_and_no(self):
        self.book()
        self.assertIn("write the experiment into the notebook first", self.helper())
        self.book("plan", who=MALLORY)
        self.assertIn("write the experiment into the notebook first", self.helper(), "a stranger's plan is none")
        self.book("plan")
        self.assertEqual(self.helper(), "")
        git(self.work, "switch", "-q", "--detach")
        self.assertIn("claim the question first", self.helper())

    def test_after_the_last_failed_try_the_person_is_asked(self):
        self.book("plan", "failed", "try", "failed", "failed")
        self.assertIn("ask the person", self.helper())
        self.no("ask the person", "notebook", "5", "--plan", self.file(PLAN))
        self.book("plan", "failed", "failed", "failed", "person", "failed")
        self.assertEqual(self.helper(), "")
        self.session(can="research", max_tries=1)
        self.assertIn("1 failed try on", self.helper())

    def test_an_entry_says_what_the_next_session_needs(self):
        self.book()
        self.no("the plan lacks No when", "notebook", "5", "--plan", self.file(PLAN.partition("## No when")[0]))
        self.no("write the experiment into the notebook first", "notebook", "5", "--try", self.file("0.9 at abcdef1"))
        self.book("plan")
        self.no("names its commit", "notebook", "5", "--try", self.file("It gave 0.9."), "--worked")
        self.assertIn("2 more can fail", self.done("notebook", "5", "--try", self.file("0.4 at abcdef1"), "--failed"))
        self.no("say how the try went", "notebook", "5", "--try", self.file("0.4 at abcdef1"))
        self.done("notebook", "5", "--plan", self.file(PLAN))
        sent = self.calls(f"POST {R}/issues/5/comments")
        self.assertIn("### Try: failed", sent[0])
        self.assertIn("### Experiment 2", sent[1], "a new rule is a new experiment")

    def test_a_yes_had_its_look_and_a_question_closes_with_its_answer(self):
        self.book("plan", "try")
        self.no("nobody tried to break this result", "notebook", "5", "--answer", "yes", "--text", self.file("Yes."))
        self.book("plan", "try", "points")
        self.done("notebook", "5", "--answer", "yes", "--text", self.file("Yes."))
        self.assertIn("closed", self.calls(f"PATCH {R}/issues/5")[0])

    def test_the_notebook_is_written_with_its_commands_alone(self):
        self.book("plan", "try")
        (self.work / "in.json").write_text('{"labels": ["in-review"]}')
        issue5 = "repos/acme/demo/issues/5"
        for raw in ("gh issue close 5", "gh issue reopen 5", "gh issue comment 5 --body x", f"gh api {issue5}/comments -f body=x", f"gh api -X PATCH {issue5} -f state=closed",
                    f"gh api -X PATCH {issue5} --input in.json", f"gh api {issue5}/labels --input in.json", f"gh api {issue5}/labels -F labels[]=@in.json"):
            with self.subTest(raw):
                self.refuses("the notebook of a question has commands", raw)
        self.no("heading of an entry", "record", "5", "--text", self.file("### Points against the result\n\n- 0.9"))
        self.assertEqual(self.ask("gh api repos/acme/demo/issues -f title=x -f body=x"), "", "a new issue is no entry")

    def test_a_result_goes_to_its_look_once_and_with_a_try(self):
        for move in ("gh issue edit 5 --add-label in-review", "gh api -X PATCH repos/acme/demo/issues/5 -f labels[]=in-review", "python3 .skills/azimuth/tools/set_state.py 5 in-review"):
            with self.subTest(move):
                self.book("plan")
                self.refuses("nothing in the notebook shows this result", move)
                self.book("plan", "try", "points")
                self.refuses("had its look", move)
                self.book("plan", "try")
                self.assertEqual(self.ask(move), "")

    def test_a_scientist_pushes_its_own_branch_and_opens_no_pull_request(self):
        self.book("plan")
        self.done("push")
        self.assertTrue(self.at(MINE))
        self.no("a `research` session does not do this", "pull", "--title", "x", "--body", self.file("Fixes #5: x"))
        git(self.work, "switch", "-q", "-c", "agents/pulsar/builder/issue-7")
        self.no("", "push")
        for do in ({"do": "verdict", "number": 9, "approve": True, "body": "x"}, {"do": "merge", "number": 9}, {"do": "challenge", "number": 5, "body": "- 1"}):
            self.assertFalse(self.raw(typed=False, **do)[0], do)


class Challenge(Question):
    def setUp(self):
        super().setUp()
        self.start(can="challenge", agent="reviewer-2")

    def test_it_writes_its_points_once_and_gives_the_question_back(self):
        self.book("plan", "try", state="in-review")
        self.no("a number or a run", "challenge", "5", "--text", self.file("- The seed looks lucky"))
        self.done("challenge", "5", "--text", self.file("- With seed 2 it gives 0.61"))
        self.assertIn("### Points against the result", self.calls(f"POST {R}/issues/5/comments")[0])
        self.assertIn("changes-requested", self.calls(f"PATCH {R}/issues/5")[0])
        self.book("plan", "try", state="in-review")
        self.assertIn("nobody typed this decision", self.raw(typed=False, do="challenge", number=5, body="- With seed 2 it gives 0.61")[1], "a program of the result can ask too")
        self.book("plan", "try", "points", state="in-review")
        self.no("has its points already", "challenge", "5", "--text", self.file("- 0.61"))
        self.book("plan", "try")
        self.no("no result that waits for you", "challenge", "5", "--text", self.file("- 0.61"))

    def test_it_can_do_nothing_else(self):
        self.book("plan", "try", state="in-review")
        for do in ({"do": "push", "branch": MINE, "sha": "a" * 40, "was": "", "new": False, "force": False, "dry": False}, {"do": "comment", "number": 9, "body": HEAD},
                   {"do": "drop", "branch": MINE}, {"do": "verdict", "number": 9, "approve": True, "body": "x"}, {"do": "job"}, {"do": "pull"}):
            with self.subTest(do["do"]):
                self.assertIn("writes one thing", self.raw(typed=False, **do)[1])
        self.assertEqual(self.calls("POST /repos") + self.calls("PATCH"), [])
        self.assertEqual(github_app.ROLE_PERMISSIONS["challenge"]["issues"], "read")


if __name__ == "__main__":
    unittest.main(verbosity=1)
