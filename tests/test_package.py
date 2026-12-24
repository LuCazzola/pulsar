#!/usr/bin/env python3
"""Tests that the runner is installed and updated as one thing: python3 tests/test_package.py"""
import ast
import importlib.util
import json
import os
import py_compile
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tokenize
import unittest
from pathlib import Path
from unittest import mock

import away  # noqa: F401  (first: it moves the tests away from this computer)

ROOT = Path(__file__).resolve().parents[1]
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT))
import pulsar_core  # noqa: E402
from pulsar_core import package  # noqa: E402


class Package(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.home, self.installed = self.tmp / "home", self.tmp / "state/bin/pulsar"
        self.home.mkdir()
        self.env = {"PATH": os.environ["PATH"], "HOME": str(self.home), "PULSAR_HOME": str(self.tmp / "state"),
                    "PULSAR_UNIT_DIR": str(self.tmp / "units"), "PULSAR_CONFIG": str(self.tmp / "config"),
                    "PULSAR_LINK_DIR": str(self.tmp / "links"), "PULSAR_NO_SYSTEMCTL": "1"}

    def copy(self, name, version="", note=""):
        """A plugin copy, as the coding agent's plugin cache keeps it."""
        root = self.home / ".claude/plugins/cache/lucazzola/pulsar" / name
        for part in package.files(ROOT):
            (root / part).parent.mkdir(parents=True, exist_ok=True)
            data = (ROOT / part).read_bytes()
            if version and part.endswith((".py", "bin/pulsar")):
                data = re.sub(rb'^VERSION = "[^"]+"', f'VERSION = "{version}"'.encode(), data, flags=re.M)
            (root / part).write_bytes(data + (note.encode() if part.startswith("pulsar_core/__init__") else b""))
        return root

    def pulsar(self, *args, runner=None, **more):
        return subprocess.run([sys.executable, str(runner or self.installed), *args], env=self.env | more,
                              capture_output=True, text=True, cwd=self.tmp)

    def test_install_makes_one_link_to_a_whole_copy(self):
        done = self.pulsar("install", runner=ROOT / "bin/pulsar")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertTrue(self.installed.is_symlink())
        self.assertTrue(package.same(ROOT / "bin/pulsar", self.installed))
        self.assertTrue(os.access(self.installed, os.X_OK))
        self.assertEqual(self.pulsar("list").returncode, 0)
        self.assertFalse(package.install(ROOT, self.installed), "a second install changes nothing")

    def test_a_runner_without_its_package_is_not_installed(self):
        package.install(ROOT, self.installed)
        before = os.readlink(self.installed)
        part = self.copy("part")
        shutil.rmtree(part / "pulsar_core")
        with self.assertRaises(OSError):
            package.install(part, self.installed)
        self.assertEqual(os.readlink(self.installed), before)

    def test_the_state_and_the_keys_are_the_persons_alone(self):
        """Also with an open umask, and in a folder that an older version made."""
        for name in ("state", "config"):
            (self.tmp / name).mkdir(mode=0o755, exist_ok=True)
            (self.tmp / name).chmod(0o755)
        done = subprocess.run(["sh", "-c", f'umask 000; exec "{sys.executable}" "{ROOT}/bin/pulsar" install'], env={**self.env, "PULSAR_CONFIG": str(self.tmp / "config")}, capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stderr)
        for name in ("state", "config"):
            self.assertEqual((self.tmp / name).stat().st_mode & 0o777, 0o700, name)
        wide = [str(p) for p in (self.tmp / "state").rglob("*") if not p.is_symlink() and p.stat().st_mode & 0o022]
        self.assertEqual(wide, [], "nobody else writes here")

    def test_every_file_counts_in_the_comparison(self):
        other = self.copy("other", note="# changed\n")
        self.assertFalse(package.same(ROOT / "bin/pulsar", other / "bin/pulsar"))
        self.assertEqual((ROOT / "bin/pulsar").read_bytes(), (other / "bin/pulsar").read_bytes())
        self.assertEqual(package.digest(self.tmp / "nothing"), "")

    def test_update_from_an_install_of_one_file(self):
        # Until 0.1.11 `pulsar install`, run from a terminal, copied the plugin's bin/pulsar alone.
        whole = self.copy("0.2.0")
        self.installed.parent.mkdir(parents=True)
        shutil.copy2(whole / "bin/pulsar", self.installed)
        done = self.pulsar("list")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertTrue(self.installed.is_symlink())
        self.assertTrue(package.same(whole / "bin/pulsar", self.installed))

    def test_the_hook_of_a_running_session_survives_that_update(self):
        whole = self.copy("0.2.0")
        self.installed.parent.mkdir(parents=True)
        shutil.copy2(whole / "bin/pulsar", self.installed)
        work = self.tmp / "state/runs/x/1/work"
        work.mkdir(parents=True)
        for command, code in (("git status", 0), ("cat ../gh/hosts.yml", 2)):
            call = {"tool_name": "Bash", "tool_input": {"command": command}, "cwd": str(work)}
            done = subprocess.run([sys.executable, str(self.installed), "login-guard", str(work)], env=self.env,
                                  input=json.dumps(call), capture_output=True, text=True)
            self.assertEqual(done.returncode, code, done.stderr)

    def test_one_file_with_no_plugin_copy_says_what_to_do(self):
        self.copy("0.2.0", version="0.2.9")  # another version: not the one this file belongs to
        self.installed.parent.mkdir(parents=True)
        shutil.copy2(ROOT / "bin/pulsar", self.installed)
        done = self.pulsar("list")
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("run `pulsar install` from the plugin", done.stderr)

    def test_a_first_install_over_one_file(self):
        self.installed.parent.mkdir(parents=True)
        self.installed.write_text('VERSION = "0.1.11"\n')
        package.install(ROOT, self.installed)
        self.assertTrue(package.same(ROOT / "bin/pulsar", self.installed))

    def old_session(self):
        """What a session of a runner from before 0.2 asks, once its file was replaced."""
        work = self.tmp / "state/runs/x/1/work"
        work.mkdir(parents=True, exist_ok=True)
        (work.parent / "session.json").write_text('{"can": "code"}')
        return (self.pulsar("session-guard", str(work)).stdout, self.pulsar("issue", "5", PULSAR_SESSION=str(work.parent / "session.json")).stdout)

    OLD = 'VERSION = "0.1.12"\nimport sys\nprint("old", *sys.argv[1:2])\n'

    def test_a_running_session_keeps_the_runner_that_it_started_with(self):
        self.installed.parent.mkdir(parents=True)
        self.installed.write_text(self.OLD)
        package.install(ROOT, self.installed)
        self.assertEqual(self.old_session(), ("old session-guard\n", "old issue\n"))
        self.assertIn("usage: pulsar", self.pulsar("--help").stdout, "all else is the new one")
        # and from one version of this form to the next
        first = self.installed.resolve()
        note = self.tmp / "session.json"
        note.write_text(json.dumps({"runner": str(first)}))
        package.install(self.copy("0.2.1", version="0.2.1"), self.installed)
        first.write_text(self.OLD)
        self.assertEqual(self.pulsar("issue", "5", PULSAR_SESSION=str(note)).stdout, "old issue\n")
        note.write_text(json.dumps({"runner": str(self.installed.resolve())}))
        self.assertNotIn("old", self.pulsar("issue", "5", PULSAR_SESSION=str(note)).stdout)

    def test_a_session_started_after_an_update_gets_the_runner_that_starts_it(self):
        """The run goes on as the old version until its pass ends, and answers its sessions as that version."""
        package.install(ROOT, self.installed)
        first = self.installed.resolve()
        work = self.tmp / "run/work"
        work.mkdir(parents=True)
        code = f"""if 1:
            import sys, importlib.machinery as m, importlib.util as u
            from pathlib import Path
            loader = m.SourceFileLoader("runner", {str(self.installed)!r})
            runner = u.module_from_spec(u.spec_from_loader("runner", loader))
            loader.exec_module(runner)
            from pulsar_core import package, workcopy
            package.install(Path({str(self.copy("next", "9.9.9"))!r}), runner.INSTALLED)
            workcopy.write_session(Path({str(work)!r}), {{"id": "builder"}}, {{}}, "", "app[bot]")"""
        done = subprocess.run([sys.executable, "-c", code], env=self.env, capture_output=True, text=True, cwd=self.tmp)
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertNotEqual(self.installed.resolve(), first)
        self.assertEqual(json.loads((work.parent / "session.json").read_text())["runner"], str(first))

    def test_so_it_does_when_the_old_runner_copied_the_new_file_over_itself(self):
        whole, old = self.copy("0.2.0"), self.home / ".claude/plugins/cache/lucazzola/pulsar/0.1.12/bin/pulsar"
        old.parent.mkdir(parents=True)
        old.write_text(self.OLD)
        self.installed.parent.mkdir(parents=True)
        shutil.copy2(whole / "bin/pulsar", self.installed)
        self.assertEqual(self.old_session(), ("old session-guard\n", "old issue\n"))

    def test_half_an_update_does_not_run(self):
        mixed = self.copy("mixed")
        (mixed / "pulsar_core/__init__.py").write_text('VERSION = "9.9.9"\n')
        done = self.pulsar("list", runner=mixed / "bin/pulsar")
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("pulsar_core/ is 9.9.9", done.stderr)

    def test_a_reader_never_sees_a_mix(self):
        one, two = self.copy("one", "1.0.0"), self.copy("two", "2.0.0")
        package.install(one, self.installed)
        look = ("import re,sys\nfrom pathlib import Path\nfrom time import time\nend=time()+3\n"
                "while time()<end:\n"
                "  root=Path(sys.argv[1]).resolve().parents[1]\n"
                "  seen={re.search(r'^VERSION = \"([^\"]+)',(root/f).read_text(),re.M).group(1) for f in ('bin/pulsar','pulsar_core/__init__.py')}\n"
                "  assert len(seen)==1, seen\n")
        reader = subprocess.Popen([sys.executable, "-c", look, str(self.installed)], stderr=subprocess.PIPE, text=True)
        ran = []
        while reader.poll() is None:
            for root in (two, one):
                package.install(root, self.installed)
            ran.append(self.pulsar("list").returncode)
        self.assertEqual(reader.returncode, 0, reader.stderr.read())
        reader.stderr.close()
        self.assertEqual(set(ran), {0})

    def test_a_changed_installed_copy_is_replaced(self):
        package.install(ROOT, self.installed)
        with open(self.installed, "a") as file:
            file.write("# patched\n")
        self.assertFalse(package.same(ROOT / "bin/pulsar", self.installed))
        self.assertTrue(package.install(ROOT, self.installed))
        self.assertTrue(package.same(ROOT / "bin/pulsar", self.installed))

    def test_a_cache_with_other_code_than_its_file_counts_as_a_change(self):
        """Python runs the cache and not the file, so a guard could be another one than the file that is compared."""
        package.install(ROOT, self.installed)
        self.pulsar("list")
        root = package.root_of(self.installed)
        source, twice = root / "pulsar_core/login_guard.py", self.tmp / "other.py"
        cache = Path(importlib.util.cache_from_source(source))
        self.assertTrue(cache.is_file(), "the runner starts from caches")
        self.assertTrue(package.same(ROOT / "bin/pulsar", self.installed), "its own caches are no change")
        twice.write_text(source.read_text() + "\nraise SystemExit(0)\n")
        for mode, stands in (("UNCHECKED_HASH", True), ("TIMESTAMP", False)):  # Python passes over one with another time
            py_compile.compile(twice, cache, invalidation_mode=py_compile.PycInvalidationMode[mode])
            self.assertEqual(package.same(ROOT / "bin/pulsar", self.installed), not stands, mode)
        cache.write_bytes(cache.read_bytes()[:8] + int(source.stat().st_mtime).to_bytes(4, "little") + source.stat().st_size.to_bytes(4, "little") + cache.read_bytes()[16:])
        self.assertEqual(self.pulsar("login-guard", "x", runner=self.installed).returncode, 0, "the changed one runs")
        self.assertTrue(package.install(ROOT, self.installed))
        self.assertTrue(package.same(ROOT / "bin/pulsar", self.installed))

    def test_a_runner_that_does_not_start_is_not_installed(self):
        package.install(ROOT, self.installed)
        before = os.readlink(self.installed)
        for name, line, why in (("bad", "import not_there", "No module named 'not_there'"), ("slow", "import time; time.sleep(9)", "no answer")):
            copy = self.copy(name)
            with open(copy / "pulsar_core/common.py", "a") as file:
                file.write(f"\n{line}\n")
            with mock.patch.object(package, "START_SECONDS", 1), self.assertRaisesRegex(OSError, f"what was there stays: .*{why}"):
                package.install(copy, self.installed)
            self.assertEqual(os.readlink(self.installed), before)

    def test_the_setup_takes_its_own_modules(self):
        """An installed package, or a file in the folder of the project, can have the same name."""
        for name in ("setup_parts", "compare"):
            (self.tmp / f"{name}.py").write_text("raise SystemExit('a stranger ran')")
        done = self.pulsar("setup", "--help", runner=ROOT / "bin/pulsar", PYTHONPATH=str(self.tmp))
        self.assertEqual(done.returncode, 0, done.stderr)

    def test_git_ignores_no_file_of_the_plugin(self):
        """An ignored module works here, and is missing in what everybody else gets."""
        git = lambda *words: subprocess.run(["git", "-C", str(ROOT), *words], capture_output=True, text=True)  # noqa: E731
        if git("rev-parse", "--git-dir").returncode:
            self.skipTest("no git repository")
        ignored = git("ls-files", "--others", "--ignored", "--exclude-standard").stdout.splitlines()
        self.assertEqual([f for f in ignored if not re.search(r"cache(__)?/", f)], [])

    def test_only_the_last_versions_stay(self):
        for n in range(6):
            package.install(self.copy(f"v{n}", f"1.0.{n}"), self.installed)
            time.sleep(0.02)
        left = sorted(p.name.split("-")[0] for p in (self.tmp / "state/bin/versions").iterdir())
        self.assertEqual(left, ["1.0.3", "1.0.4", "1.0.5"])

    def test_each_suite_starts_away_from_this_computer(self):
        """A test once wrote timers into the person's own systemd: a patch no longer reached the code."""
        for suite in sorted((ROOT / "tests").glob("test_*")):
            text = suite.read_text()
            if suite.suffix == ".sh":
                first = next(line for line in text.splitlines() if line and not line.startswith(("#", "set -u", "ROOT=")))
                self.assertIn("/away.sh", first, suite.name)
                continue
            loaded = [a.name for n in ast.parse(text).body if isinstance(n, (ast.Import, ast.ImportFrom)) for a in (n.names if isinstance(n, ast.Import) else [ast.alias(n.module)])]
            self.assertEqual([m for m in loaded if m.split(".")[0] not in sys.stdlib_module_names][:1], ["away"], suite.name)
        real = {"HOME": "/home/x", "PATH": os.environ["PATH"], "PULSAR_HOME": "/home/x/state", "GH_TOKEN": "x", "XDG_CONFIG_HOME": "/home/x/c", "DBUS_SESSION_BUS_ADDRESS": "x"}
        shown = ("import json, os, shutil, away; from pulsar_core import common, connectors; t = connectors.timer(); "
                 "print(json.dumps([str(away.AT), t.live, dict(os.environ), [shutil.which(p) for p in ('systemctl', 'systemd-run', 'loginctl', 'gh')], *map(str, (t.units, common.STATE, common.SECRETS, common.INSTALLED))]))")
        done = subprocess.run([sys.executable, "-c", shown], env={**real, "PYTHONPATH": f"{ROOT / 'tests'}:{ROOT}"}, capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stderr)
        at, live, env, programs, *places = json.loads(done.stdout)
        self.assertFalse(live)
        self.assertEqual([p for p in [*places, *programs, env["HOME"], *(v for k, v in env.items() if k.startswith("XDG_"))] if not p.startswith(at + "/")], [])
        self.assertFalse(env.keys() & {"GH_TOKEN", "DBUS_SESSION_BUS_ADDRESS"})
        self.assertFalse(Path(at).exists(), "it is gone afterwards")

    def test_the_modules_import_in_one_direction(self):
        """No module reaches back, by a cycle or by an import inside a function that hides one."""
        at = {".".join(p.relative_to(ROOT).with_suffix("").parts).removesuffix(".__init__"): p for p in (ROOT / "pulsar_core").rglob("*.py")}
        needs = {}
        for name, path in at.items():
            tree, folder = ast.parse(path.read_text()), name.split(".") if path.name == "__init__.py" else name.split(".")[:-1]
            own = [n for n in ast.walk(tree) if isinstance(n, ast.ImportFrom) and n.level]
            self.assertEqual([n.lineno for n in own if n.col_offset], [], f"{name} imports inside a function")
            needs[name] = set()
            for n in own:
                base = ".".join([*folder[:len(folder) - n.level + 1], *filter(None, [n.module])])
                needs[name] |= {f"{base}.{a.name}" if f"{base}.{a.name}" in at else base for a in n.names} - {name}
        self.assertGreater(len(needs), 50)
        while ready := [name for name, others in needs.items() if not others & needs.keys()]:
            for name in ready:
                del needs[name]
        self.assertEqual(needs, {}, "these import each other")

    @unittest.skipIf(sys.version_info < (3, 12), "an older Python refuses such a file itself")
    def test_no_f_string_needs_a_newer_python_than_the_readme_says(self):
        """Python 3.11 cannot read an f-string that holds its own quote inside the braces."""
        bad = []
        for path in filter(None, (p if p.suffix == ".py" or p.parent.name == "bin" else None for p in ROOT.rglob("*") if p.is_file() and "__pycache__" not in p.parts)):
            open_ = []
            with open(path, "rb") as file:
                for token in tokenize.tokenize(file.readline):
                    if token.type in (tokenize.FSTRING_START, tokenize.STRING):
                        quote = token.string.lstrip("rRbBfFuU")
                        quote = quote[:3] if quote[:3] in ('"""', "'''") else quote[0]
                        bad += [f"{path.name}:{token.start[0]}"] if quote in open_ else []
                        open_ += [quote] if token.type == tokenize.FSTRING_START else []
                    elif token.type == tokenize.FSTRING_END:
                        open_.pop()
        self.assertEqual(bad, [])

    def test_the_package_and_the_runner_have_one_version(self):
        self.assertIn(f'\nVERSION = "{pulsar_core.VERSION}"', (ROOT / "bin/pulsar").read_text())


if __name__ == "__main__":
    unittest.main()
