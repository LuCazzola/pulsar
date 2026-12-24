"""Runs scripts/compare.py from a throwaway copy of the plugin, against a throwaway repository."""
import json
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

import away  # noqa: F401  (first: it moves the tests away from this computer)

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = ".github/workflows/pulsar-owner.yml"
SECTION = "CLAUDE.md (the section `## pulsar`)"


class Compare(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.plugin, self.repo = Path(tmp.name) / "plugin", Path(tmp.name) / "repo"
        for folder in ("scripts", "pulsar_core", "templates"):
            shutil.copytree(ROOT / folder, self.plugin / folder)
        shutil.copy(ROOT / "templates.lock.json", self.plugin)
        self.old = (self.plugin / "templates/github/workflows/pulsar-owner.yml").read_text()
        for name, template in ((".skills/pulsar/config.toml", "pulsar/config.toml"), (".skills/pulsar/RULES.md", "PROJECT_RULES.md"), (WORKFLOW, WORKFLOW[1:])):
            (self.repo / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(self.plugin / "templates" / template, self.repo / name)
        (self.repo / "CLAUDE.md").write_text("# Mine\n\n" + (self.plugin / "templates/CLAUDE.section.md").read_text() + "\n## Other\n\nText.\n")
        self.compare("--record", repo=False)

    def compare(self, *args, repo=True, ok=True):
        done = subprocess.run([sys.executable, str(self.plugin / "scripts/compare.py"), *([str(self.repo)] if repo else []), *args],
                              capture_output=True, text=True)
        self.assertEqual(done.returncode == 0, ok, done.stderr)
        return done

    def states(self):
        result = json.loads(self.compare("--json").stdout)
        return {entry["path"]: entry["state"] for entry in result["files"]}, result

    def next_release(self):
        templates = self.plugin / "templates"
        (templates / WORKFLOW[1:]).write_text(self.old + "# more\n")
        (templates / "CLAUDE.section.md").write_text("## pulsar\n\nOther words.\n")
        (templates / "pulsar/config.toml").write_text((templates / "pulsar/config.toml").read_text() + "\n[new]\nkey = 1\n")

    def test_each_file_gets_the_state_that_says_what_to_do(self):
        self.assertEqual(self.states()[0], {".skills/pulsar/config.toml": "yours", ".skills/pulsar/RULES.md": "yours", WORKFLOW: "same", SECTION: "same"})
        self.next_release()
        states, result = self.states()
        self.assertEqual((states[WORKFLOW], states[SECTION], result["keys"]), ("update", "update", ["new.key"]))
        (self.repo / WORKFLOW).write_text("mine\n")
        self.assertEqual(self.states()[0][WORKFLOW], "changed")
        (self.repo / WORKFLOW).unlink()
        self.assertEqual(self.states()[0][WORKFLOW], "new")

    def test_apply_replaces_only_what_is_named_and_never_the_users_content(self):
        self.next_release()
        self.assertIn("+# more", self.compare("--diff", WORKFLOW).stdout)
        self.assertEqual((self.repo / WORKFLOW).read_text(), self.old)
        self.compare("--apply", WORKFLOW)
        self.assertEqual((self.repo / WORKFLOW).read_text(), self.old + "# more\n")
        for name in (".skills/pulsar/config.toml", ".skills/pulsar/RULES.md", "CLAUDE.md", ".skills/pulsar/agents/builder.md"):
            self.compare("--apply", name, ok=False)

    def test_stamp_records_the_version_and_keeps_the_file_valid(self):
        self.compare("--stamp")
        config = tomllib.loads((self.repo / ".skills/pulsar/config.toml").read_text())
        self.assertEqual((config["version"], "verified" in config["sandbox"]), (self.states()[1]["plugin"], True))
        self.assertEqual(self.states()[1]["installed"], config["version"])

    def test_the_runner_carries_the_plugin_version(self):
        version = json.loads((ROOT / ".claude-plugin/plugin.json").read_text())["version"]
        self.assertIn(f'VERSION = "{version}"', (ROOT / "bin/pulsar").read_text())

    def test_the_lock_knows_the_real_templates(self):
        shutil.copy(ROOT / "templates.lock.json", self.plugin)
        before = (self.plugin / "templates.lock.json").read_text()
        self.compare("--record", repo=False)
        self.assertEqual((self.plugin / "templates.lock.json").read_text(), before, "templates changed: run `python3 scripts/compare.py --record` before the release")


if __name__ == "__main__":
    unittest.main()
