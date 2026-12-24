"""Runs scripts/compare.py from a throwaway plugin with two releases, against a throwaway repository."""
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import away  # noqa: F401  (first: it moves the tests away from this computer)

ROOT = Path(__file__).resolve().parents[1]
RULES = "| # | Rule | Enforced by |\n|---|---|---|\n| 1 | Pull requests only. | Protection |\n| 2 | {two} | Hook |\n{more}\n## Project rules\n"
SETTINGS = {"hooks": {"PreToolUse": [{"matcher": "{m}", "hooks": [{"type": "command", "command": "guard"}]}]}}


def settings(matcher, extra=None):
    data = json.loads(json.dumps(SETTINGS).replace("{m}", matcher))
    if extra:
        data["hooks"]["Stop"] = [{"hooks": [{"type": "command", "command": extra}]}]
    return json.dumps(data)


class Compare(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.plugin, self.repo = Path(tmp.name) / "plugin", Path(tmp.name) / "repo"
        (self.plugin / "scripts").mkdir(parents=True)
        shutil.copy(ROOT / "scripts/compare.py", self.plugin / "scripts/compare.py")
        shutil.copytree(ROOT / "pulsar_core", self.plugin / "pulsar_core")
        self.release("0.0.1", {
            "pulsar/config.toml": "[sandbox]\nverified = \"\"\n",
            "pulsar/RULES.md": RULES.format(two="The author never reviews.", more=""),
            "pulsar/PROTOCOL.md": "v1\n", "pulsar/agents/builder.md": "v1\n", "pulsar/agents/planner.md": "v1\n",
            "pulsar/hooks/guard.py": "v1\n", "claude/settings.json": settings("Edit|Bash"),
            "CLAUDE.section.md": "## pulsar\n\nAgents work here.\n"})
        self.install()

    def release(self, version, files):
        (self.plugin / ".claude-plugin").mkdir(exist_ok=True)
        (self.plugin / ".claude-plugin/plugin.json").write_text(json.dumps({"name": "pulsar", "version": version}))
        for rel, text in files.items():
            path = self.plugin / "templates" / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        self.run_compare("--record", repo=False)

    def install(self):
        templates = self.plugin / "templates"
        shutil.copytree(templates / "pulsar", self.repo / ".skills/pulsar")
        (self.repo / ".claude").mkdir()
        (self.repo / ".claude/settings.json").write_text(settings("Edit|Bash", extra="another tool's hook"))
        (self.repo / "CLAUDE.md").write_text("# Mine\n\n" + (templates / "CLAUDE.section.md").read_text() + "\n## Other\n\nText.\n")

    def run_compare(self, *args, repo=True, ok=True):
        done = subprocess.run([sys.executable, str(self.plugin / "scripts/compare.py"), *([str(self.repo)] if repo else []), *args],
                              capture_output=True, text=True)
        if ok:
            self.assertEqual(done.returncode, 0, done.stderr)
        return done

    def states(self):
        result = json.loads(self.run_compare("--json").stdout)
        return {entry["path"]: entry["state"] for entry in result["files"]}, result

    def next_release(self):
        self.release("0.1.0", {
            "pulsar/config.toml": "version = \"0.1.0\"\n\n[sandbox]\nverified = \"\"\n\n[budget]\ndaily_usd = 0\n",
            "pulsar/RULES.md": RULES.format(two="The author never reviews.", more="| 3 | Show before and after. | Reviewer |\n"),
            "pulsar/PROTOCOL.md": "v2\n", "pulsar/agents/builder.md": "v2\n", "pulsar/agents/gardener.md": "new\n",
            "pulsar/hooks/guard.py": "v2\n", "claude/settings.json": settings("Edit|Bash|mcp__.*"),
            "CLAUDE.section.md": "## pulsar\n\nAgents work here, by the protocol.\n"})

    def test_a_fresh_install_is_the_same_as_its_templates(self):
        states, result = self.states()
        self.assertEqual(set(states.values()) - {"yours"}, {"same"}, states)
        self.assertEqual({p for p, s in states.items() if s == "yours"}, {".skills/pulsar/config.toml", ".skills/pulsar/RULES.md"})

    def test_each_file_gets_the_state_that_says_what_to_do(self):
        (self.repo / ".skills/pulsar/agents/builder.md").write_text("mine\n")   # changed here, and in the next release
        (self.repo / ".skills/pulsar/agents/planner.md").write_text("mine\n")   # changed here only
        self.next_release()
        states, result = self.states()
        self.assertEqual(states[".skills/pulsar/PROTOCOL.md"], "update")
        self.assertEqual(states[".skills/pulsar/hooks/guard.py"], "update")
        self.assertEqual(states[".skills/pulsar/agents/gardener.md"], "new")
        self.assertEqual(states[".skills/pulsar/agents/builder.md"], "changed")
        self.assertEqual(states[".skills/pulsar/agents/planner.md"], "yours")
        self.assertEqual(states["CLAUDE.md (the section `## pulsar`)"], "update")
        self.assertEqual(result["keys"][".skills/pulsar/config.toml"], ["budget.daily_usd"])
        self.assertEqual({row["id"]: row["state"] for row in result["rows"][".skills/pulsar/RULES.md"]}, {"1": "same", "2": "same", "3": "new"})

    def test_a_new_row_whose_number_the_repository_used_is_not_hidden(self):
        rules = self.repo / ".skills/pulsar/RULES.md"
        rules.write_text(rules.read_text() + "| 3 | No new dependency without the owner. | Reviewer |\n")
        self.next_release()
        _, result = self.states()
        self.assertEqual({row["id"]: row["state"] for row in result["rows"][".skills/pulsar/RULES.md"]}["3"], "taken")
        self.assertIn("taken    3", self.run_compare().stdout)

    def test_a_shared_settings_file_is_compared_by_its_hooks(self):
        states, _ = self.states()
        self.assertEqual(states[".claude/settings.json"], "same", "another tool's hook is not a difference")
        self.next_release()
        states, result = self.states()
        self.assertEqual(states[".claude/settings.json"], "merge")
        self.assertEqual([hook["matcher"] for hook in result["hooks"][".claude/settings.json"]], ["Edit|Bash|mcp__.*"])
        refused = self.run_compare("--apply", ".claude/settings.json", ok=False)
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("another tool's hook", (self.repo / ".claude/settings.json").read_text())

    def test_apply_replaces_only_what_is_named_and_never_the_users_content(self):
        self.next_release()
        self.run_compare("--apply", ".skills/pulsar/PROTOCOL.md")
        self.assertEqual((self.repo / ".skills/pulsar/PROTOCOL.md").read_text(), "v2\n")
        self.assertEqual((self.repo / ".skills/pulsar/hooks/guard.py").read_text(), "v1\n")
        self.assertNotEqual(self.run_compare("--apply", ".skills/pulsar/config.toml", ok=False).returncode, 0)
        self.assertIn("+v2", self.run_compare("--diff", ".skills/pulsar/hooks/guard.py").stdout)

    def test_a_template_that_is_gone_leaves_the_installed_file_alone(self):
        (self.plugin / "templates/pulsar/agents/planner.md").unlink()
        self.next_release()
        states, _ = self.states()
        self.assertNotIn(".skills/pulsar/agents/planner.md", states)
        self.assertNotEqual(self.run_compare("--apply", ".skills/pulsar/agents/planner.md", ok=False).returncode, 0)
        self.assertEqual((self.repo / ".skills/pulsar/agents/planner.md").read_text(), "v1\n")

    def test_stamp_records_the_version_and_keeps_the_file_valid(self):
        self.next_release()
        self.run_compare("--stamp")
        import tomllib
        config = tomllib.loads((self.repo / ".skills/pulsar/config.toml").read_text())
        self.assertEqual(config["version"], "0.1.0")
        self.assertIn("verified", config["sandbox"])
        self.assertEqual(json.loads(self.run_compare("--json").stdout)["installed"], "0.1.0")

    def test_after_stamp_a_file_left_old_is_behind_and_never_yours(self):
        self.next_release()
        self.run_compare("--stamp")  # nothing applied
        states, _ = self.states()
        self.assertEqual(states[".skills/pulsar/PROTOCOL.md"], "behind")
        self.assertEqual(states["CLAUDE.md (the section `## pulsar`)"], "behind")
        self.release("0.1.1", {"pulsar/PROTOCOL.md": "v3\n"})
        self.assertEqual(self.states()[0][".skills/pulsar/PROTOCOL.md"], "update")

    def test_the_runner_carries_the_plugin_version(self):
        version = json.loads((ROOT / ".claude-plugin/plugin.json").read_text())["version"]
        self.assertIn(f'VERSION = "{version}"', (ROOT / "bin/pulsar").read_text())

    def test_the_lock_holds_this_version_of_the_real_templates(self):
        sys.path.insert(0, str(ROOT / "scripts"))
        import compare
        lock = json.loads((ROOT / "templates.lock.json").read_text())
        self.assertEqual(lock.get(compare.plugin_version()), compare.snapshot(),
                         "templates changed: run `python3 scripts/compare.py --record` before the release")


if __name__ == "__main__":
    unittest.main()
