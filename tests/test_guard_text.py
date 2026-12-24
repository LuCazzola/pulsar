#!/usr/bin/env python3
"""Tests that the guard reads the commands that run, and no other text: python3 tests/test_guard_text.py"""
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import away  # noqa: F401  (first: it moves the tests away from this computer)

GUARD = Path(__file__).resolve().parents[1] / "templates/pulsar/hooks/guard.py"
YES = "pulsar approve 7"

# Text only: nothing in these approves, pushes or deletes.
TEXT = [
    f"grep -rn '{YES}' docs/",
    f'rg "{YES}" | head -5',
    f"sed -n '/{YES}/p' README.md",
    f'echo "the owner runs {YES}"',
    f'git commit -m "docs: say when {YES} is needed"',
    f"git commit -am 'x: {YES}' && git status",
    f"git log --grep '{YES}'",
    f'gh pr comment 3 --body "run {YES}"',
    f"cat > notes.md <<'EOF'\nThe owner's step:\n{YES}\nEOF",
    f"cat > notes.md <<EOF\n{YES}\nEOF\ngit add notes.md",
    f"git commit -F - <<'EOF'\nfix: it's done\n\n{YES}\nEOF",
    f"git commit -m \"$(cat <<'EOF'\nit's text (with {YES}\nEOF\n)\"",
    f"python3 - <<'EOF'\nfrom pathlib import Path\nPath('a').write_text('{YES}')\nEOF",
    f"python3 -c \"print('{YES}')\"",
    f"ls  # {YES}",
    f"pulsar record 5 --done '{YES} is the next step'",
    f"cat <<'EOF' > notes.md; bash tests/run.sh\n{YES}\nEOF",
    f"X='{YES}'; echo \"$X\"",
    f"find . -name '*.md' -newer x | grep '{YES}'",
    f"echo '{YES}' | grep owner | wc -l",
]

# These run it, or may run it.
RUNS = [
    YES,
    f"cd x && {YES}",
    f"/home/me/bin/{YES}",
    f"python3 bin/{YES}",
    "pulsar 'approve' 7",
    f"FOO=1 {YES}",
    f"sudo {YES}",
    f"timeout 5 {YES}",
    f"env -u X {YES}",
    f"if true; then {YES}; fi",
    f"f() {{ {YES}; }}; f",
    f"({YES})",
    f"echo $({YES})",
    f'echo "done: $({YES})"',
    f"echo `{YES}`",
    f"bash -c '{YES}'",
    f"bash -lc \"cd x; {YES}\"",
    f"eval '{YES}'",
    f"eval \"$(echo {YES})\"",
    f"echo '{YES}' | bash",
    f"echo '{YES}' | tee log | sh",
    f"printf '%s' '{YES}' | xargs -I{{}} sh -c '{{}}'",
    f"(echo '{YES}') | bash",
    f"{{ echo '{YES}'; }} | bash",
    f"bash <<'EOF'\n{YES}\nEOF",
    f"cat <<'EOF' | bash\n{YES}\nEOF",
    f"bash <<< '{YES}'",
    f"bash <(echo '{YES}')",
    f"cat > notes.md <<EOF\n$({YES})\nEOF",
    f"cat > run.sh <<'EOF'\n{YES}\nEOF\nbash run.sh",
    f"echo '{YES}' > run.sh && chmod +x run.sh && ./run.sh",
    f"python3 - <<'EOF'\nimport os\nos.system('{YES}')\nEOF",
    "python3 -c \"import subprocess; subprocess.run(['pulsar', 'approve', '7'])\"",
    f"X='{YES}'; $X",
    "P=pulsar; $P approve 7",
    f"find . -exec {YES} \\;",
    f"some-tool '{YES}'",
    f"echo 'not closed; {YES}",
    f"echo it is; # a note\n{YES}",
    f"ssh host '{YES}'",
    f"git -c alias.x='!{YES}' x",
    f"git config alias.x '!{YES}'",
]


class Guard(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.holder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.holder.cleanup)
        cls.work = Path(cls.holder.name)
        (cls.work / "questions").touch()  # where the questions are on; without them a person is asked nothing
        for step in (["init", "-q", "-b", "agents/pulsar/builder/issue-1"], ["-c", "user.name=t", "-c", "user.email=t@example.com",
                     "commit", "-q", "--allow-empty", "-m", "x"]):
            subprocess.run(["git", *step], cwd=cls.work, check=True)

    def answer(self, command, can=""):
        env = {k: v for k, v in os.environ.items() if not k.startswith(("PULSAR_", "CLAUDE"))} | ({"PULSAR_CAN": can} if can else {})
        done = subprocess.run([sys.executable, str(GUARD)], cwd=self.work, env=env | {"CLAUDE_PROJECT_DIR": str(self.work), "PULSAR_HOME": str(self.work)}, text=True,
                              capture_output=True, input=json.dumps({"tool_name": "Bash", "tool_input": {"command": command}}))
        self.assertNotIn("Traceback", done.stderr, command)
        return "refused" if done.returncode == 2 else "asks" if '"ask"' in done.stdout else "passes"

    def test_text_is_no_command(self):
        for command in TEXT:
            with self.subTest(command):
                self.assertEqual(self.answer(command), "passes")
                self.assertEqual(self.answer(command, "code"), "passes")

    def test_what_runs_or_may_run_asks(self):
        for command in RUNS:
            with self.subTest(command):
                self.assertEqual(self.answer(command), "asks")
                self.assertEqual(self.answer(command, "code"), "refused")

    def test_branch_names_in_a_text(self):
        for command in ('git commit -m "why git push origin main is refused"', "grep -rn 'git push origin main' docs",
                        "cat > n.md <<'EOF'\ngit push origin main\ngh pr merge 3\ngit branch -D other\nEOF",
                        'gh pr create --title x --body "then gh pr merge 3, and git branch -D other"',
                        "gh api repos/o/r/issues/3/comments -f body='see /git/refs/heads/other and git push origin main'"):
            with self.subTest(command):
                self.assertEqual(self.answer(command, "code"), "passes")

    def test_branch_names_in_a_command(self):
        mine = "agents/pulsar/builder/issue-1"
        for command in ("git push origin main", 'git push origin "HEAD:release"', "bash -c 'git push origin main'",
                        "echo 'git push origin main' | sh", f"git push origin {mine}; git push origin main", "git branch -D other",
                        "bash <<'EOF'\ngit branch -D other\nEOF", "gh pr merge 3", "sh -c 'gh pr merge 3'", "x=$(gh pr merge 3)",
                        "gh api -X DELETE 'repos/o/r/git/refs/heads/other'", "git -c alias.p=push p origin main",
                        "timeout 60 git push origin main", "env -u X git push origin main"):
            with self.subTest(command):
                self.assertEqual(self.answer(command, "code"), "refused")
        self.assertEqual(self.answer(f"git push -u origin {mine}", "code"), "refused", "the runner pushes: `pulsar push`")
        self.assertEqual(self.answer("pulsar push", "code"), "passes")

    def test_the_rules_of_a_repository_are_the_persons(self):
        for command in ("gh api -X POST repos/o/r/rulesets --input x.json", "gh api -X DELETE repos/o/r/rulesets/3", "gh api -X PUT repos/o/r/branches/main/protection --input x"):
            self.assertEqual(self.answer(command, "code"), "refused", command)

    def test_the_runners_own_list_of_protected_files_holds(self):
        """A session can move `origin/main` in its clone, and with it the list that git gives."""
        with tempfile.TemporaryDirectory() as beside:
            note = Path(beside) / "session.json"
            env = {k: v for k, v in os.environ.items() if not k.startswith(("PULSAR_", "CLAUDE"))} | {
                "PULSAR_CAN": "code", "CLAUDE_PROJECT_DIR": str(self.work), "PULSAR_HOME": str(self.work), "PULSAR_SESSION": str(note)}
            for paths, code in ((["steer.txt"], 2), ([], 0)):
                note.write_text(json.dumps({"protect": paths}))
                done = subprocess.run([sys.executable, str(GUARD)], cwd=self.work, env=env, text=True, capture_output=True,
                                      input=json.dumps({"tool_name": "Edit", "tool_input": {"file_path": str(self.work / "steer.txt")}}))
                self.assertEqual(done.returncode, code, done.stderr)


if __name__ == "__main__":
    unittest.main()
