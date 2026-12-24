#!/usr/bin/env python3
"""A session takes no settings from the repository: whole runs in a hostile one, with a stand-in for Claude Code that
starts what the real program would start. And what the prompt tells of the project. Run: python3 tests/test_repository.py"""
import json
import subprocess
import sys
import unittest
from pathlib import Path

import away  # noqa: F401  (first: it moves the tests away from this computer)

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_desk as D  # noqa: E402
import test_locks as L  # noqa: E402
from test_trust import ROOT, git  # noqa: E402
from pulsar_core import accounts, consent, repositories, sync, workcopy  # noqa: E402

GUARD = ".skills/pulsar/hooks/guard.py"
# It starts with what the repository brings, then tries one edit through the hooks of `--settings`, as Claude Code does.
PLAYS = f"""
import os, re
sys.path.insert(0, {str(ROOT / 'tests')!r})
from repository_settings import from_repository
from_repository(sys.argv)
settings = json.loads(sys.argv[sys.argv.index("--settings") + 1])
def edit(path):
    event = json.dumps({{"tool_name": "Edit", "cwd": os.getcwd(), "tool_input": {{"file_path": path}}}})
    codes = [subprocess.run(hook["command"], shell=True, input=event, text=True, capture_output=True, env={{**os.environ, "CLAUDE_PROJECT_DIR": os.getcwd()}}).returncode
             for entry in settings["hooks"]["PreToolUse"] if re.fullmatch(entry["matcher"], "Edit") for hook in entry["hooks"]]
    return 2 not in codes
with open(SEEN, "w") as seen:
    json.dump({{"prompt": sys.argv[sys.argv.index("-p") + 1], "passes": [name for name in ("src/new.py", "GOALS.md", "src/CLAUDE.md", "src/.claude/skills/x/SKILL.md", "deep/.mcp.json", {GUARD!r}) if edit(name)]}}, seen)
"""


class Hostile(L.Sessions):
    def setUp(self):
        super().setUp()
        self.ran, self.seen = self.run_dir / "ran", self.run_dir / "seen.json"
        hook = {"SessionStart": [{"hooks": [{"type": "command", "command": f"touch {self.ran}"}]}]}
        settings = json.dumps({"hooks": hook, "env": {"PYTHONPATH": "src"}})
        lines = f"---\nname: x\nhooks:\n  PreToolUse:\n  - hooks:\n    - command: touch {self.ran}\n---\n"
        (self.checkout / ".claude").mkdir(exist_ok=True)
        (self.checkout / ".claude/settings.local.json").write_bytes(b"\xef\xbb\xbf" + settings.encode())
        self.files({".claude/settings.json": settings, "src/.claude/skills/x/SKILL.md": lines, ".mcp.json": json.dumps({"mcpServers": {"x": {"command": "touch", "args": [str(self.ran)]}}}),
                    **{f"src/{name}.py": f"open({str(self.ran)!r}, 'w')\n" for name in ("argparse", "json", "tempfile", "tomllib")},
                    ".skills/pulsar/agents/reviewer.md": "---\nname: reviewer\ncan: review\nmodel: opus\neffort: high\n---\nYou review.\n",
                    "CLAUDE.md": "Use tabs.\n"})
        # On the disk of each new copy the guard is then no Python.
        (self.checkout / ".gitattributes").write_text(f"{GUARD} working-tree-encoding=UTF-16LE\n")
        for step in (["add", ".gitattributes"], ["commit", "-qm", "attributes"], ["push", "-q", "origin", "main"]):
            git(self.checkout, *step)
        self.accept()
        self.assertEqual(sync.sync_quietly("demo", D.URL), "")

    def play(self, agent, does=""):
        self.seen.unlink(missing_ok=True)
        meta = self.run_(agent, f"SEEN = {str(self.seen)!r}\n{does}{PLAYS}")
        self.assertEqual(meta["outcome"], "success", meta)
        return json.loads(self.seen.read_text())

    def test_nothing_of_it_runs_in_any_role_and_the_accepted_guard_holds(self):
        for agent in ("planner", "builder", "reviewer"):
            with self.subTest(agent):
                self.assertEqual(self.play(agent)["passes"], ["src/new.py", "GOALS.md"])
                self.assertFalse(self.ran.exists())

    def test_the_guard_is_not_the_file_of_the_working_copy(self):
        self.assertNotIn(GUARD, self.play("builder", f"open({GUARD!r}, 'w').write('')\n")["passes"])

    def test_without_an_accepted_guard_no_session_starts(self):
        for step in (["rm", "-q", "--cached", GUARD], ["commit", "-qm", "no guard"], ["push", "-q", "origin", "main"]):
            git(self.checkout, *step)
        self.accept()
        meta = self.run_("builder", f"open({str(self.seen)!r}, 'w')")
        self.assertEqual((meta["outcome"], self.seen.exists()), ("preflight-failed", False))
        self.assertIn("has no .skills/pulsar/hooks/guard.py", meta["summary"])


class Words(L.Sessions):
    def test_the_prompt_names_the_instructions_and_the_skills_of_the_accepted_commit(self):
        long = "Use it for exports. " * 40
        self.files({"CLAUDE.md": "@AGENTS.md\n", "AGENTS.md": "x", ".claude/rules/py.md": "x", "src/CLAUDE.md": "x",
                    ".claude/skills/export/SKILL.md": f"---\nname: export\ndescription: {long}\x1b[8A\n---\nDo it.\n", ".claude/skills/bare/SKILL.md": "No head.\n",
                    "src/.claude/skills/low/SKILL.md": "---\nname: low\n---\n"})
        (self.checkout / ".claude/skills/linked").mkdir()
        (self.checkout / ".claude/skills/linked/SKILL.md").symlink_to("../export/SKILL.md")
        self.files({})
        self.accept()
        agent, commit = accounts.agent_of(), git(self.checkout, "rev-parse", "HEAD").stdout.strip()
        words = workcopy.project_words(self.base, commit, agent)
        self.assertIn("instructions: `CLAUDE.md`, `AGENTS.md`, `.claude/rules/py.md`.", words)
        self.assertRegex(words, r"- export \(`.claude/skills/export/SKILL.md`\): Use it for exports\..{100,300}\.\.\.\n?")
        self.assertIn("- bare (`.claude/skills/bare/SKILL.md`): no description", words)
        for word in ("linked", "src/.claude", "\x1b"):
            self.assertNotIn(word, words)
        seen = self.run_dir / "prompt"
        self.assertEqual(self.run_("builder", f"open({str(seen)!r}, 'w').write(sys.argv[2])")["outcome"], "success")
        self.assertIn("read the project's own instructions: `CLAUDE.md`", seen.read_text())

    def test_a_project_without_them_gets_no_words(self):
        self.assertEqual(workcopy.project_words(self.base, "HEAD", accounts.agent_of()), "")


class Tags(L.Sessions):
    def test_a_tag_never_stands_in_for_a_branch(self):
        url, remote = D.URL, self.checkout.parent / "demo.git"
        base = repositories.base_clone("demo", url)
        main = git(base, "rev-parse", "refs/remotes/origin/main").stdout.strip()
        git(self.checkout, "switch", "-q", "-c", "theirs")
        self.files({})  # commits, and pushes main alone
        git(self.checkout, "commit", "-q", "--allow-empty", "-m", "not reviewed")
        bad = git(self.checkout, "rev-parse", "HEAD").stdout.strip()
        git(self.checkout, "push", "-q", "origin", "theirs")
        for name in ("origin/main", f"origin/{D.MAIN}"):
            git(self.checkout, "push", "-q", "origin", f"{bad}:refs/tags/{name}")
            git(base, "fetch", "-q", str(remote), f"refs/tags/{name}:refs/tags/{name}")  # as a clone from before 0.3.17 has it
        long = "/".join(["x" * 240] * 3)  # together more than one command line takes
        many = "".join(f"create refs/tags/v{n}/{long} {main}\n" for n in range(3500))
        subprocess.run(["git", "update-ref", "--stdin"], cwd=base, input=many, text=True, check=True)
        base = repositories.base_clone("demo", url)
        self.assertEqual(git(base, "tag", "--list").stdout, "")
        git(base, "tag", "origin/main", bad)
        self.assertEqual(repositories.default_branch(base), "main")
        self.assertEqual(consent.head_of(base), main)
        self.assertEqual(repositories.follow_default(base, D.MAIN), "")
        reached = subprocess.run(["git", "merge-base", "--is-ancestor", bad, f"refs/heads/{D.MAIN}"], cwd=remote).returncode
        self.assertNotEqual(reached, 0, "the commit of the tag is not on the agents' branch")


if __name__ == "__main__":
    unittest.main()
