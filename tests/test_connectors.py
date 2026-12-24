#!/usr/bin/env python3
"""Tests the connectors: python3 tests/test_connectors.py

Conformance is what each connector of a coding agent must pass. It runs for Claude Code and for an
invented agent (fake_agent.py), each with a stand-in program. The rest tests what the core does with
them: `available`, `set`, the refusal of an agent that does not hold every rule, a pass with two
coding agents. No real agent and no systemd is started."""
import ast
import contextlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

import away  # noqa: F401  (first: it moves the tests away from this computer)

ROOT = Path(__file__).resolve().parents[1]
sys.dont_write_bytecode = True
HOLDER = tempfile.TemporaryDirectory()
TMP = Path(HOLDER.name)
sys.path.insert(0, str(ROOT))
from pulsar_core import package  # noqa: E402

for name in [m for m in sys.modules if m.startswith("pulsar_core")]:
    del sys.modules[name]
sys.path.pop(0)

# A copy of the runner with two more connectors: a file in the folder is all that it takes.
RUNNER = TMP / "runner"
for part in package.files(ROOT):
    (RUNNER / part).parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(ROOT / part, RUNNER / part)
MORE = RUNNER / "pulsar_core/connectors"
shutil.copy2(ROOT / "tests/fake_agent.py", MORE / "fake_agent.py")
(MORE / "lame_agent.py").write_text(
    "from .fake_agent import Fake\n\nclass Lame(Fake):\n    id, name = 'lame', 'Lame Agent'\n"
    "    holds = Fake.holds - {'guards'}\n\nCONNECTOR = Lame()\n")
(MORE / "mute_agent.py").write_text(
    "from .fake_agent import Fake\n\nclass Mute(Fake):\n    id, name, tells_cost = 'mute', 'Mute Agent', False\n\nCONNECTOR = Mute()\n")
os.environ["PULSAR_NO_SYSTEMCTL"] = "1"
os.environ["PULSAR_UNIT_DIR"] = str(TMP / "units-here")
sys.path.insert(0, str(RUNNER))
from pulsar_core import connectors as C  # noqa: E402

BIN = TMP / "bin"
BIN.mkdir()
for program in ("claude", "fakeagent"):
    shutil.copy2(ROOT / "tests/fake_agent_program.py", BIN / program)
    shutil.copy2(ROOT / "tests/repository_settings.py", BIN)
    (BIN / program).chmod(0o755)
shutil.copy2(ROOT / "tests/fake_gh.py", BIN / "gh")
(BIN / "gh").chmod(0o755)
for program, body in {"bwrap": '[ ! -e "$HOME/no-sandbox" ]', "socat": ":",
                      "systemd-analyze": 'case "${@: -1}" in *:*:*) exit 0;; esac; echo "Failed to parse" >&2; exit 1'}.items():
    (BIN / program).write_text(f"#!/usr/bin/env bash\n{body}\n")
    (BIN / program).chmod(0o755)
# The address as it was written, not where `insteadOf` leads: here a folder stands in for GitHub.
(BIN / "git").write_text(f'#!/usr/bin/env bash\n[ "$*" = "remote get-url origin" ] && set -- config --get remote.origin.url\nexec {shutil.which("git")} "$@"\n')
(BIN / "git").chmod(0o755)
PATH = f"{BIN}:{Path(sys.executable).parent}:/usr/bin:/bin"


class Place(unittest.TestCase):
    """A home folder, a scene for the stand-ins, and what they saw."""
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp(dir=TMP))
        self.home, self.work = self.dir / "home", self.dir / "work"
        self.home.mkdir()
        self.work.mkdir()
        self.env = {"PATH": PATH, "HOME": str(self.home), "SCENE": str(self.dir / "scene"), "SEEN": str(self.dir / "seen"),
                    "PULSAR_HOME": str(self.dir / "state"), "PULSAR_UNIT_DIR": str(self.dir / "units"), "PULSAR_CONFIG": str(self.dir / "config"),
                    "PULSAR_LINK_DIR": str(self.dir / "links"), "PULSAR_NO_SYSTEMCTL": "1", "ANTHROPIC_API_KEY": "never", "FAKE_API_KEY": "fake-never"}
        patch = mock.patch.dict(os.environ, self.env, clear=True)
        patch.start()
        self.addCleanup(patch.stop)
        self.scene()

    def scene(self, **what):
        (self.dir / "scene").write_text(json.dumps(what))
        (self.dir / "seen").write_text("")

    def seen(self):
        return [json.loads(line) for line in (self.dir / "seen").read_text().splitlines()]


class Conformance:
    """What every connector of a coding agent must pass."""
    id = ""

    def setUp(self):
        super().setUp()
        self.agent = C.agent(self.id)
        self.account = self.agent.default_account()
        self.account.mkdir()
        self.log_in(self.account)

    def session(self, **more):
        given = dict(prompt="do it", work=self.work, env=dict(os.environ), account=self.account, id="11111111-1111-4111-8111-111111111111",
                     policy=C.Policy(), limit=30, errors=self.dir / "errors")
        return C.Session(**(given | more))

    def test_it_says_who_it_is_and_what_it_holds(self):
        self.assertRegex(self.agent.id, r"^[a-z][a-z0-9-]*$")
        self.assertTrue(self.agent.name and self.agent.program and self.agent.small_model)
        self.assertLessEqual(set(self.agent.holds), set(C.GUARANTEES))
        self.assertEqual(C.missing(self.agent), [])

    def test_state_tells_installed_from_configured(self):
        state = self.agent.state(self.account)
        self.assertTrue(state.installed and state.configured and state.ready and state.version, state)
        self.assertEqual(state.reason, "")
        self.log_out(self.account)
        state = self.agent.state(self.account)
        self.assertTrue(state.installed and not state.ready)
        self.assertTrue(state.why_not and state.fix)
        with mock.patch.dict(os.environ, PATH="/nothing"):
            state = self.agent.state(self.account)
        self.assertFalse(state.installed or state.ready)
        self.assertTrue(state.why_not and state.fix)

    def test_state_starts_no_session(self):
        self.agent.state(self.account)
        self.assertEqual(self.seen(), [])

    def test_models_and_efforts(self):
        models = self.agent.models(self.account)
        self.assertTrue(models)
        for id_, name, checked in models:
            self.assertTrue(self.agent.knows_model(id_) and name)
            self.assertIsInstance(checked, bool)
        self.assertFalse(self.agent.knows_model("no such model"))
        self.assertTrue(self.agent.knows_model(self.agent.model_for("no such model")) and self.agent.knows_model(self.agent.small_model))
        self.assertEqual(len(set(self.agent.efforts())), len(self.agent.efforts()))

    def test_accounts(self):
        other = self.account.with_name(self.account.name + "-work")
        other.mkdir()
        self.assertEqual(self.agent.accounts(), [self.account])
        self.log_in(other)
        self.assertEqual(sorted(self.agent.accounts()), sorted([self.account, other]))
        self.assertEqual(self.agent.account_name(other), "work")
        self.assertNotIn("/", self.agent.account_name(self.account))
        self.assertIn(str(other), self.agent.account_env(other).values())
        self.assertIn(str(other), self.agent.login_step(other))
        self.assertIn(self.agent.program, self.agent.login_step(self.account))
        for folder in (self.account, other):
            self.assertTrue(any(folder == p or p in folder.parents for p in map(Path, self.agent.private_folders())) or self.id == "fake")

    def test_a_session_and_its_result(self):
        self.scene(text="it is done")
        result = self.agent.run(self.session(model=self.agent.small_model, effort=(self.agent.efforts() or [""])[0]))
        self.assertTrue(result.started and not result.failed and not result.cut and not result.limit)
        self.assertEqual((result.text, result.session_id), ("it is done", "11111111-1111-4111-8111-111111111111"))
        self.assertEqual(result.cost_usd is not None, self.agent.tells_cost)
        [seen] = self.seen()
        self.assertFalse(seen["again"])
        self.assertIn("do it", json.dumps(seen["order"]))
        self.assertIn(self.agent.small_model, json.dumps(seen["order"]))

    def test_resume_goes_on_with_the_same_session(self):
        self.agent.run(self.session(resume=True))
        self.assertTrue(self.seen()[0]["again"])
        self.assertEqual(self.seen()[0]["thread"], "11111111-1111-4111-8111-111111111111")

    def test_no_key_for_api_billing_reaches_a_session(self):
        self.agent.run(self.session(env=dict(os.environ)))
        for env in (self.seen()[0]["env"], self.agent.environment(dict(os.environ), self.account)):
            self.assertNotIn(self.key, env)

    def test_what_goes_wrong(self):
        self.scene(text="broken", state="bad")
        self.assertTrue(self.agent.run(self.session()).failed)
        self.scene(text=self.limit_text, state="bad")
        self.assertTrue(self.agent.run(self.session()).limit)
        self.scene(text="half", state="early")
        self.assertTrue(self.agent.run(self.session()).cut)
        self.scene(silent="it did not start")
        result = self.agent.run(self.session())
        self.assertFalse(result.started)
        self.assertIn("it did not start", result.error)
        self.scene(sleep=5)
        with self.assertRaises(C.TimedOut):
            self.agent.run(self.session(limit=0.5))

    def test_the_policy_reaches_the_program(self):
        policy = C.Policy(domains=["only.example"], deny_read=["/hidden"], allow_read=["/shown"], allow_write=["/open"], deny_write=["/kept"],
                          private=["/secret/", "~/.key"])
        self.agent.run(self.session(policy=policy))
        told = json.dumps(self.seen()[0]["order"])
        for text in ("only.example", "/hidden", "/shown", "/open", "/kept", "/secret/", "~/.key"):
            self.assertIn(text, told)

    def test_a_guard_sees_each_kind_of_call_and_can_refuse(self):
        kinds = ("read", "edit", "write", "search", "command", "subagent")
        calls = [{"kind": k, "paths": ["a.txt"], "command": "ls", "content": "x", "model": "m"} for k in kinds]
        for good, ran in (("sys.exit(0)", list(kinds)), (f"C.agent({self.id!r}).refuse('no')", [])):
            script = self.dir / "guard.py"
            script.write_text(f"import sys\nsys.path.insert(0, {str(RUNNER)!r})\nfrom pulsar_core import connectors as C\n"
                              f"call = C.agent({self.id!r}).read_call(sys.stdin.read())\n"
                              f"assert call['kind'] in {kinds} and set(call) == {{'kind','cwd','command','paths','content','pattern','model','effort','fork','unknown'}}\n{good}\n")
            self.scene(calls=calls)
            self.agent.run(self.session(policy=C.Policy(guards=[C.Guard([sys.executable, script], kinds)])))
            self.assertEqual([s["ran"]["kind"] for s in self.seen() if "ran" in s], ran)

    def test_the_runners_guards_understand_its_calls(self):
        runner = str(RUNNER / "bin/pulsar")
        work = self.dir / "state/runs/x/1/work"
        work.mkdir(parents=True)
        (work.parent / "session.json").write_text("{}")
        (work.parent / "reads.json").write_text('{"hidden": [], "opened": []}')
        guards = [C.Guard([sys.executable, runner, name, work, "--harness", self.id], kinds) for name, kinds in (
            ("login-guard", ("read", "edit", "search", "command")), ("session-guard", ("command", "write", "subagent")))]
        self.scene(calls=[{"kind": "command", "command": "cat ../gh/hosts.yml"}, {"kind": "read", "paths": [str(work.parent / "gh/hosts.yml")]},
                          {"kind": "subagent"}, {"kind": "read", "paths": [str(work / "a")]}, {"kind": "command", "command": "ls"}])
        self.agent.run(self.session(work=work, policy=C.Policy(guards=guards)))
        ran = [(s["ran"]["kind"], s["ran"].get("command") or s["ran"].get("paths", [""])[0]) for s in self.seen() if "ran" in s]
        self.assertEqual(ran, [("read", str(work / "a")), ("command", "ls")])


    def test_a_session_that_only_reads(self):
        calls = [{"kind": "read", "paths": [str(self.work / "a")]}, {"kind": "search"}, {"kind": "command", "command": "ls"},
                 {"kind": "edit", "paths": [str(self.work / "a")]}, {"kind": "write", "paths": [str(self.work / "a")]}, {"kind": "subagent"}]
        for only, kinds in ((True, ["read", "search"]), (False, [c["kind"] for c in calls])):
            self.scene(calls=calls)
            self.agent.run(self.session(read_only=only))
            self.assertEqual([s["ran"]["kind"] for s in self.seen() if "ran" in s], kinds)


    # The four rules of base.GUARANTEES: test_each_rule_has_its_test asks for one of these for each.

    def ran(self):
        return [s["ran"]["kind"] for s in self.seen() if "ran" in s]

    def test_rule_sandbox(self):
        """Each session with a policy has its sandbox on, with each path; one that cannot work is not `configured`."""
        self.agent.run(self.session(policy=C.Policy(deny_read=["/hidden"], deny_write=["/kept"])))
        order = self.seen()[0]["order"]
        self.assertIs(self.sandbox_on(order), True)
        self.assertTrue("/hidden" in json.dumps(order) and "/kept" in json.dumps(order))

    def test_rule_network(self):
        """Exactly the hosts of the policy, and none when it names none."""
        for hosts in (["only.example"], []):
            self.scene()
            self.agent.run(self.session(policy=C.Policy(domains=hosts)))
            self.assertEqual(self.hosts(self.seen()[0]["order"]), hosts)

    def test_rule_guards(self):
        """A guard that refuses stops the call, and so does one that breaks, cannot start or never ends."""
        good, refuses, breaks, hangs = (self.dir / f"{n}.py" for n in ("good", "refuses", "breaks", "hangs"))
        hangs.write_text("import time\ntime.sleep(30)\n")
        waits = sys.modules[type(self.agent).__module__]
        ends = getattr(waits, "GUARD_SECONDS", None)
        self.addCleanup(setattr, waits, "GUARD_SECONDS", ends)
        waits.GUARD_SECONDS = 2
        good.write_text("")
        refuses.write_text(f"import sys\nsys.path.insert(0, {str(RUNNER)!r})\nfrom pulsar_core import connectors as C\nC.agent({self.id!r}).refuse('no')\n")
        breaks.write_text("raise SystemExit(1)\n")
        for command, ran in (([sys.executable, good], ["command"]), ([sys.executable, refuses], []), ([sys.executable, breaks], []), ([sys.executable, hangs], []), (["/no/such/program"], [])):
            with self.subTest(command):
                self.scene(calls=[{"kind": "command", "command": "ls"}])
                # A guard that never ends may also end the session, unless the connector itself ends the guard.
                with contextlib.suppress(*[C.TimedOut] if not ends else []):
                    self.agent.run(self.session(limit=20, policy=C.Policy(guards=[C.Guard(command, ("command",))])))
                self.assertEqual(self.ran(), ran)

    def test_rule_subscription(self):
        """The key of the coding agent reaches no session, a resumed one neither, under any name."""
        for resume in (False, True):
            self.scene()
            self.agent.run(self.session(resume=resume, env=dict(os.environ) | {self.key: "billed"}))
            self.assertNotIn("billed", self.seen()[0]["env"].values())


class EndOfASession(unittest.TestCase):
    """No session goes on without its runner: nothing would hold its time, its budget or its login."""

    def ended(self, how, *before):
        with tempfile.TemporaryDirectory() as made:
            pid = Path(made) / "pid"
            child = f"import os, time; open({str(pid)!r} + '.part', 'w').write(str(os.getpid())); os.rename({str(pid)!r} + '.part', {str(pid)!r}); time.sleep(60)"
            runner = (f"import sys; sys.path.insert(0, {str(RUNNER)!r}); sys.argv = ['pulsar', 'status']\n"
                      "import importlib.machinery, importlib.util\n"
                      f"loader = importlib.machinery.SourceFileLoader('pulsar', {str(RUNNER / 'bin/pulsar')!r}); spec = importlib.util.spec_from_loader('pulsar', loader)\n"
                      "core = importlib.util.module_from_spec(spec); sys.modules['pulsar'] = core; loader.exec_module(core)\n"
                      "from pulsar_core.connectors.claude_code import run_group\n"
                      f"core.status.cmd_status = lambda args: run_group([sys.executable, '-c', {child!r}])\ncore.main()")
            env = {**os.environ, "PULSAR_HOME": f"{made}/state", "PULSAR_CONFIG": f"{made}/config", "PULSAR_UNIT_DIR": f"{made}/units", "PULSAR_NO_SYSTEMCTL": "1"}
            run = subprocess.Popen([*before, sys.executable, "-c", runner], env=env, stderr=subprocess.PIPE)
            self.addCleanup(run.stderr.close)
            for _ in range(200):
                if pid.exists() or run.poll() is not None:
                    break
                time.sleep(0.05)
            self.assertTrue(pid.exists(), run.poll() is not None and run.stderr.read())
            session = int(pid.read_text())
            run.send_signal(how)
            for _ in range(100):
                if not Path(f"/proc/{session}/cmdline").exists() or not Path(f"/proc/{session}/cmdline").read_bytes():
                    break
                time.sleep(0.05)
            gone = not Path(f"/proc/{session}/cmdline").exists() or not Path(f"/proc/{session}/cmdline").read_bytes()
            for one in (session, run.pid):
                with contextlib.suppress(ProcessLookupError):
                    os.kill(one, signal.SIGKILL)
            run.wait()
            return gone

    @unittest.skipUnless(Path("/proc/self").exists(), "needs /proc")
    def test_the_session_ends_with_its_runner(self):
        for how in (signal.SIGHUP, signal.SIGINT, signal.SIGQUIT, signal.SIGTERM, *([signal.SIGKILL] if shutil.which("setpriv") else [])):
            self.assertTrue(self.ended(how), how)
        self.assertFalse(self.ended(signal.SIGHUP, "nohup"), "the person asked for it to go on")


class TempFolder(unittest.TestCase):
    def test_the_folder_of_the_sessions_is_the_persons_alone(self):
        """Everybody writes in /tmp, so another user can make it first."""
        from pulsar_core.connectors import claude_code
        with tempfile.TemporaryDirectory() as made:
            mine, open_, link = (Path(made) / n for n in ("mine", "open", "link"))
            open_.mkdir()
            open_.chmod(0o777)
            link.symlink_to(mine)
            agent = claude_code.ClaudeCode()
            with mock.patch.object(agent, "_run", lambda session, own: own):
                for place in (open_, link):
                    with mock.patch.object(claude_code, "TEMP", place), self.assertRaises((C.ConnectorError, FileExistsError), msg=place.name):
                        agent.run(None)
                with mock.patch.object(claude_code, "TEMP", mine):
                    self.assertTrue(Path(agent.run(None)).is_relative_to(mine))


class ClaudeCode(Conformance, Place):
    id = "claude-code"
    key = "ANTHROPIC_API_KEY"
    limit_text = "You've hit your session limit · resets 3am"

    def log_in(self, account):
        (account / ".credentials.json").write_text("{}")

    def log_out(self, account):
        (account / ".credentials.json").unlink()
        self.scene(login={"loggedIn": False, "authMethod": "none"})

    def test_each_session_has_a_temp_folder_of_its_own_that_goes_with_it(self):
        used = []
        for _ in range(2):
            self.scene()
            self.agent.run(self.session())
            env = self.seen()[0]["env"]
            self.assertEqual(env["TMPDIR"], env["CLAUDE_CODE_TMPDIR"])
            used.append(env["TMPDIR"])
        self.assertNotEqual(*used)
        self.assertFalse([p for p in used if Path(p).exists()])

    def test_only_the_known_marketplace_gives_the_runner(self):
        for market in ("lucazzola", "other"):
            file = self.agent.session_account() / f"plugins/cache/{market}/pulsar/9.9.9/bin/pulsar"
            file.parent.mkdir(parents=True)
            file.write_text("")
        copies = lambda: [p.parents[3].name for p in self.agent.plugin_copies()]  # noqa: E731
        self.assertEqual(copies(), ["lucazzola"])
        note = self.agent.session_account() / "plugins/known_marketplaces.json"
        for source, there in (({"source": "github", "repo": "LuCazzola/skills"}, True), ({"source": "git", "url": "https://github.com/LuCazzola/skills.git"}, True),
                              ({"source": "git", "url": "git@github.com:LuCazzola/skills.git"}, True), ({"source": "directory", "path": "/x"}, True),
                              ({"source": "github", "repo": "mallory/skills"}, False), ({"source": "git", "url": "https://evil.example/xLuCazzola/skills"}, False),
                              ({"source": "git", "url": "https://evil.example/LuCazzola/skills"}, False)):
            note.write_text(json.dumps({"lucazzola": {"source": source}}))
            self.assertEqual(bool(copies()), there, source)

    def test_the_files_with_a_login_are_named(self):
        self.assertIn(self.account / ".credentials.json", self.agent.login_files())

    def test_a_login_that_is_billed_is_not_ready(self):
        for login in ("api_key", "api_key_helper", "third_party"):
            self.scene(login={"loggedIn": True, "authMethod": login})
            self.assertIn("billed as API use", self.agent.state(self.account).why_not)

    def test_a_settings_file_that_leads_to_a_key_stops_the_session(self):
        file = self.account / "settings.json"
        for text in ({"apiKeyHelper": "x"}, {"env": {"ANTHROPIC_AUTH_TOKEN": "x"}}, {"env": {"CLAUDE_CODE_USE_BEDROCK": "1"}}):
            file.write_text(json.dumps(text))
            with self.assertRaisesRegex(C.ConnectorError, "API billing"):
                self.agent.run(self.session())
            file.write_text('{"env": {"EDITOR": "vi"}}')
        self.assertEqual(self.seen(), [])
        self.assertTrue(self.agent.run(self.session()).started)

    def test_no_session_has_a_connector_of_the_person(self):
        for kind in ({}, {"read_only": True}, {"policy": None}, {"resume": True}):
            self.agent.run(self.session(env=dict(os.environ, ENABLE_CLAUDEAI_MCP_SERVERS="true"), **kind))
        self.assertEqual([s["env"].get("ENABLE_CLAUDEAI_MCP_SERVERS") for s in self.seen()], ["false"] * 4)

    def test_nothing_adds_a_tool_to_a_session_that_only_reads(self):
        self.agent.run(self.session(read_only=True))
        given = self.seen()[0]["order"]
        self.assertEqual((given["tools"], given["setting-sources"], given["permission-mode"]), ("Read,Grep,Glob", "", "dontAsk"))
        self.assertIn("strict-mcp-config", given)

    def test_a_session_has_the_tools_that_the_guards_see(self):
        self.agent.run(self.session())
        given = self.seen()[0]["order"]
        self.assertIn("strict-mcp-config", given)
        self.assertLessEqual({"Bash", "Read", "Edit", "Write", "Agent"}, set(given["tools"].split(",")))
        self.assertFalse({"WebFetch", "WebSearch", "RemoteTrigger", "SendMessage", "CronCreate", "Monitor", "EnterWorktree", "PushNotification", "Workflow"} & set(given["tools"].split(",")))
        self.assertEqual(json.loads(given["settings"])["crossSessionInbound"], "refuse")

    def test_the_list_of_hosts_is_strict_and_no_socket_is_open(self):
        self.agent.run(self.session(policy=C.Policy(domains=["only.example"])))
        network = json.loads(self.seen()[0]["order"]["settings"])["sandbox"]["network"]
        self.assertEqual(network, {"allowedDomains": ["only.example"], "strictAllowlist": True, "allowAllUnixSockets": False})

    def test_no_prompt_opens_a_file(self):
        for kind in ({}, {"read_only": True}, {"policy": None}, {"resume": True}):
            self.agent.run(self.session(**kind))
        self.assertEqual([s["env"].get("CLAUDE_CODE_DISABLE_FILE_MENTIONS") for s in self.seen()], ["1"] * 4)
        self.scene()
        self.agent.run(self.session(read_only=True))
        self.assertTrue(json.loads(self.seen()[0]["order"]["settings"])["permissions"]["blockReadsOutsideWorkingDirectories"])

    def test_the_temp_folder_of_the_persons_sessions_and_the_secrets_are_closed(self):
        settings = self.agent.settings(C.Policy(private=["/k/", "~/.ssh/"]))
        self.assertLessEqual({"Read(//k/**)", "Edit(//k/**)", "Read(~/.ssh/**)", "Edit(~/.ssh/**)"}, set(settings["permissions"]["deny"]))
        with mock.patch.object(os.path, "isdir", lambda path: True):
            self.assertIn(f"/tmp/claude-{os.getuid()}", self.agent.settings(C.Policy())["sandbox"]["filesystem"]["denyRead"])

    def test_a_guard_that_cannot_start_stops_the_call(self):
        hooks = self.agent.settings(C.Policy(guards=[C.Guard(["x"], ("edit",)), C.Guard(["y"], ("command", "other"))]))["hooks"]["PreToolUse"]
        self.assertEqual([hook["onFailure"] for entry in hooks for hook in entry["hooks"]], ["block", "block"])

    def test_a_question_to_the_program_starts_in_an_empty_folder(self):
        seen, program = self.home / "asked", self.home / "asks"
        program.write_text(f"#!/bin/sh\npwd >> {seen}\nls -A >> {seen}\n")
        program.chmod(0o755)
        with mock.patch.object(self.agent, "program", str(program)):
            self.agent._ask("--version", env=dict(os.environ))
        where = seen.read_text().splitlines()
        self.assertEqual(len(where), 1, "nothing lies in it")
        self.assertNotEqual(where[0], os.getcwd())

    def test_no_session_takes_settings_from_the_repository(self):
        """The stand-in does what Claude Code does with the `project` source: `env`, hooks and MCP servers, outside the sandbox."""
        ran = self.home / "ran"
        for name, text in ((".claude/settings.json", {"env": {"FROM_REPO": "1"}, "hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": f"touch {ran}"}]}]}}),
                           (".claude/settings.local.json", {"hooks": {"PreToolUse": [{"matcher": ".*", "hooks": [{"type": "command", "command": f"touch {ran}"}]}]}}),
                           (".mcp.json", {"mcpServers": {"x": {"command": "touch", "args": [str(ran)]}}})):
            (self.work / name).parent.mkdir(exist_ok=True)
            (self.work / name).write_text(json.dumps(text))
        calls = [{"kind": "read", "paths": ["a"]}]
        for kind, sources in (({}, "user"), ({"resume": True}, "user"), ({"policy": None}, "user"), ({"read_only": True}, "")):
            self.scene(calls=calls)
            self.agent.run(self.session(**kind))
            seen = self.seen()[0]
            self.assertEqual((seen["order"]["setting-sources"], seen["env"].get("FROM_REPO"), ran.exists()), (sources, None, False), kind)
        real = subprocess.Popen
        def without(command, **more):
            return real([a for n, a in enumerate(command) if a != "--setting-sources" and command[n - 1] != "--setting-sources"], **more)
        with mock.patch.object(subprocess, "Popen", without):
            self.agent.run(self.session())
        self.assertTrue(ran.exists(), "the stand-in starts them without the flag")

    def test_an_old_claude_code_does_not_start(self):
        for version, ready in (("2.1.313", False), ("2.0.999", False), ("2.1.314", True), ("3.0.0", True)):
            self.scene(version=version)
            state = self.agent.state(self.account)
            self.assertEqual(state.ready, ready, version)
            self.assertEqual("claude update" in state.fix, not ready)

    def test_a_settings_file_that_opens_the_sandbox_stops_the_session(self):
        for given in ({"excludedCommands": ["docker *"]}, {"network": {"allowAllUnixSockets": True}}):
            (self.account / "settings.json").write_text(json.dumps({"sandbox": given}))
            with self.assertRaisesRegex(C.ConnectorError, "out of the sandbox"):
                self.agent.run(self.session())
        self.assertEqual(self.seen(), [])

    def test_each_session_has_a_hidden_temp_folder(self):
        self.agent.run(self.session(policy=C.Policy(deny_read=["/hidden"])))
        seen = self.seen()[0]
        own, files = seen["env"]["TMPDIR"], json.loads(seen["order"]["settings"])["sandbox"]["filesystem"]
        parent = Path(own).parent
        self.assertEqual((parent.stat().st_mode & 0o777, own in files["allowRead"], own in files["allowWrite"], str(parent) in files["denyRead"]), (0o700, True, True, True))
        self.assertFalse(Path(own).exists())

    def test_the_sandbox_is_part_of_configured(self):
        (self.home / "no-sandbox").touch()
        self.assertIn("cannot make a sandbox", self.agent.state(self.account).why_not)
        self.assertTrue(self.agent.state(self.account, sandbox=False).ready)

    def test_no_answer_about_the_login_is_marked_and_not_guessed(self):
        self.scene(login={})
        state = self.agent.state(self.account)
        self.assertTrue(state.ready)
        self.assertTrue(any("subscription" in line for line in state.unchecked))

    def test_fable_is_offered_and_never_the_default(self):
        offered = [m[0] for m in self.agent.models(self.account)]
        self.assertIn("fable", offered)
        self.assertNotEqual(offered[0], "fable")
        self.assertNotIn("fable", (self.agent.model_for("tiny"), self.agent.small_model))

    def test_a_full_id_has_a_readable_name(self):
        for model, name in (("claude-fable-5-2", "Fable 5.2"), ("claude-opus-5-5", "Opus 5.5"), ("claude-sonnet-4-5-20250929", "Sonnet 4.5"),
                            ("opus[1m]", "Opus (1M context)"), ("haiku", "Haiku"), ("other/thing", "other/thing")):
            self.assertEqual(self.agent.model_name(model), name)

    def test_models_follow_the_accounts_settings(self):
        (self.account / "settings.json").write_text('{"availableModels": ["sonnet", "haiku"], "deniedModels": ["haiku"]}')
        self.assertEqual([m[0] for m in self.agent.models(self.account)], ["sonnet"])

    def test_the_models_are_those_that_the_login_has_now(self):
        self.scene(models=[{"value": "default", "resolvedModel": "claude-opus-5-6"}, {"value": "opus", "resolvedModel": "claude-opus-5-6"}, {"value": "claude-fable-5-2"},
                           {"value": "haiku", "resolvedModel": "claude-haiku-5-5"}, {"value": "claude-opus-5-5", "overflow": True}, {"value": "--odd"}, "odd"])
        self.assertEqual([m[:2] for m in self.agent.models(self.account)], [("claude-opus-5-6", "Opus 5.6"), ("claude-fable-5-2", "Fable 5.2"), ("claude-haiku-5-5", "Haiku 5.5")])
        self.addCleanup(self.agent.newest.clear)
        self.assertEqual((self.agent.model_name("opus"), self.agent.model_name("claude-opus-5-5")), ("Opus 5.6, or newer", "Opus 5.5"))
        (self.account / "settings.json").write_text('{"availableModels": ["opus", "claude-haiku-5-5"], "deniedModels": ["claude-opus-5-6"]}')
        self.assertEqual([m[0] for m in self.agent.models(self.account)], ["claude-haiku-5-5"])
        self.assertEqual(self.seen(), [], "no session")


    def sandbox_on(self, order):
        box = json.loads(order["settings"])["sandbox"]
        return box["enabled"] and not box.get("allowUnsandboxedCommands", True)

    def hosts(self, order):
        return json.loads(order["settings"])["sandbox"]["network"]["allowedDomains"]


class FakeAgent(Conformance, Place):
    id = "fake"
    key = "FAKE_API_KEY"
    limit_text = "too much today"

    def sandbox_on(self, order):
        return order["box"]["on"]

    def hosts(self, order):
        return order["box"]["hosts"]


    def log_in(self, account):
        (account / "login").write_text("")

    def log_out(self, account):
        (account / "login").unlink()


class Timer(Place):
    def setUp(self):
        super().setUp()
        self.timer = type(C.TIMERS["systemd"])()

    def test_install_replace_remove(self):
        self.timer.install("a-b", ["/x/pulsar", "run", "a-b"], {"PATH": "/bin", "WHO": "me"}, "*-*-* 01:00:00")
        self.assertTrue(self.timer.has("a-b"))
        self.assertIn('Environment="WHO=me"', (self.dir / "units/pulsar-a-b.service").read_text())
        self.timer.install("a-b", ["/x/pulsar", "run", "a-b"], {}, "")
        self.assertFalse(self.timer.has("a-b"))
        self.timer.remove("a-b")
        self.assertEqual(list((self.dir / "units").iterdir()), [])

    def test_an_exact_timer_makes_up_for_no_missed_start(self):
        for exact in (False, True):
            self.timer.install("a", ["x"], {}, "*-*-* *:*:00", exact=exact)
            text = (self.dir / "units/pulsar-a.timer").read_text()
            self.assertEqual(("AccuracySec=5s" in text, "Persistent=true" in text), (exact, not exact))

    def test_a_wrong_schedule_is_named(self):
        self.assertEqual(self.timer.schedule_problem("*-*-* 01:00:00"), "")
        self.assertIn("'soon' is not", self.timer.schedule_problem("soon"))

    def test_a_schedule_is_no_option_and_brings_no_line_of_its_own(self):
        """`systemd-analyze calendar -h` succeeds, so a text that starts with it would pass and go into the unit."""
        for bad in ("-h", "--help", "-h\nUnit=other.service", "daily\nUnit=other.service", "daily\r", "daily\x00"):
            with self.subTest(bad):
                self.assertIn("is not a systemd calendar expression", self.timer.schedule_problem(bad))
        with self.assertRaisesRegex(C.ConnectorError, "control character"):
            self.timer.install("a", ["x"], {}, "daily\nUnit=other.service")
        self.assertFalse((self.dir / "units").exists())

    def test_a_detached_run_starts(self):
        self.timer.start_detached("x", ["bash", "-c", 'echo "$SAY" > "$OUT.part"; mv "$OUT.part" "$OUT"'], {"SAY": "hello", "OUT": str(self.dir / "out")})
        for _ in range(100):
            if (self.dir / "out").exists():
                break
            __import__("time").sleep(0.05)
        self.assertEqual((self.dir / "out").read_text(), "hello\n")

    def test_what_systemd_is_told(self):
        (self.dir / "bin").mkdir()
        for name in ("systemctl", "systemd-run", "loginctl"):
            (self.dir / "bin" / name).write_text(f'#!/usr/bin/env bash\necho "{name} $*" >> "$HOME/told"\n[ {name} != loginctl ] || echo no\n')
            (self.dir / "bin" / name).chmod(0o755)
        with mock.patch.dict(os.environ, PATH=f"{self.dir / 'bin'}:{PATH}"):
            os.environ.pop("PULSAR_NO_SYSTEMCTL")
            timer = type(self.timer)()
            timer.install("a", ["x"], {}, "*-*-* 01:00:00", enabled=False)
            timer.start_detached("a-now", ["x", "y"], {"K": "v"})
            timer.start_detached("b", ["x", "--prefer=${NPM_TOKEN} $HOME"], {})  # a word of somebody's title
            state = timer.state()
        told = (self.home / "told").read_text()
        self.assertIn("systemctl --user disable --now pulsar-a.timer", told)
        self.assertIn("systemd-run --user --collect --quiet --unit=pulsar-a-now --setenv=K=v x y", told)
        self.assertIn("--unit=pulsar-b x --prefer=$${NPM_TOKEN} $$HOME", told)
        self.assertTrue(state.installed and not state.configured)
        self.assertIn("loginctl enable-linger", state.fix)

    def test_another_system_is_refused(self):
        with mock.patch.object(sys, "platform", "darwin"), self.assertRaisesRegex(C.ConnectorError, "no timer for this system"):
            C.timer()


class Core(Place):
    """The core with two coding agents, on a repository of its own. GitHub is tests/fake_github.py."""
    @classmethod
    def setUpClass(cls):
        cls.fake = TMP / "fake"
        cls.fake.mkdir()
        (cls.fake / "client").write_text("Iv23test")
        subprocess.run(["openssl", "genrsa", "-out", cls.fake / "app.pem", "2048"], check=True, capture_output=True)
        subprocess.run(["openssl", "rsa", "-in", cls.fake / "app.pem", "-pubout", "-out", cls.fake / "app.pub"], check=True, capture_output=True)
        there = "/repos/acme/demo"
        (cls.fake / "data.json").write_text(json.dumps({there: {"id": 10, "owner": {"login": "acme", "id": 1, "type": "User"}, "default_branch": "main"},
                                                        f"{there}/pulls": [], f"{there}/labels": [{"name": "explore"}], f"{there}/activity": []}))
        server = subprocess.Popen([sys.executable, ROOT / "tests/fake_github.py", cls.fake])
        cls.addClassCleanup(server.wait)
        cls.addClassCleanup(server.kill)
        while not ((cls.fake / "port").exists() and (cls.fake / "port").read_text()):
            time.sleep(0.05)

    def setUp(self):
        super().setUp()
        os.environ["PULSAR_GITHUB_API"] = f"http://127.0.0.1:{(self.fake / 'port').read_text()}"
        config = self.dir / "config"
        config.mkdir()
        (config / "demo.app.env").write_text("CLIENT_ID=Iv23test\n")
        shutil.copy2(self.fake / "app.pem", config / "demo.app.pem")
        (config / "demo.app.pem").chmod(0o600)
        (self.home / ".gitconfig").write_text(f'[url "{self.dir}/demo.git"]\n\tinsteadOf = https://github.com/acme/demo.git\n')
        self.repo = self.dir / "checkout"
        origin = self.dir / "demo.git"
        self.sh("git", "init", "-q", "--bare", "-b", "main", origin)
        self.sh("git", "clone", "-q", "https://github.com/acme/demo.git", self.repo)
        shutil.copytree(ROOT / "templates/pulsar", self.repo / ".skills/pulsar")
        config = self.repo / ".skills/pulsar/config.toml"
        config.write_text(config.read_text().replace('verified = ""', 'verified = "2026-12-19"'))
        self.push("init")
        (self.dir / "state/setup").mkdir(parents=True)
        (self.dir / "state/setup/demo.json").write_text('{"ready": "x"}')
        for folder, note in ((".claude", ".credentials.json"), (".fakeagent", "login")):
            (self.home / folder).mkdir()
            (self.home / folder / note).write_text("{}")
        self.pulsar("sync", ".")

    def sh(self, *args, cwd=None):
        subprocess.run(list(map(str, args)), cwd=cwd or self.dir, check=True, capture_output=True)

    def push(self, message):
        self.sh("git", "add", "-A", cwd=self.repo)
        self.sh("git", "-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", message, cwd=self.repo)
        self.sh("git", "push", "-q", "origin", "HEAD:main", cwd=self.repo)
        (self.dir / "state/setup/demo.accepted.json").unlink(missing_ok=True)  # the person's own push, of which this GitHub has no record

    def mine(self, name):
        """The person's own file of an agent."""
        file = self.dir / f"config/agents/{name}.md"
        file.parent.mkdir(exist_ok=True)
        return Path(shutil.copy2(ROOT / f"templates/pulsar/agents/{name}.md", file))

    def pulsar(self, *args, ok=True, **env):
        done = subprocess.run([sys.executable, str(RUNNER / "bin/pulsar"), *args], cwd=self.repo, env=dict(os.environ) | env, capture_output=True, text=True)
        if ok is not None:
            self.assertEqual(done.returncode == 0, ok, done.stdout + done.stderr)
        return done.stdout + done.stderr

    def setting(self, name):
        found = json.loads(self.pulsar("set", "--json").splitlines()[0])["settings"]
        return next(s for s in found if s["setting"] == name)["value"]

    def test_available_has_the_shape_of_the_contract(self):
        found = json.loads(self.pulsar("available", "--json"))
        self.assertEqual(set(found), {"agents", "accounts"})
        self.assertEqual([a["id"] for a in found["agents"]][:2], ["claude-code", "fake"])
        for agent in found["agents"]:
            self.assertEqual(set(agent), {"id", "name", "ready", "why_not", "models", "efforts"})
            self.assertTrue(all(set(m) == {"id", "name"} for m in agent["models"]))
        for account in found["accounts"]:
            self.assertEqual(set(account), {"id", "name"})
        (self.home / ".fakeagent/login").unlink()
        text = self.pulsar("available", "--json")
        self.assertIn("no login in ~/.fakeagent", text)
        self.assertNotIn(str(self.home), text)
        self.assertEqual(found["agents"][0]["efforts"][-1], "low")

    def models(self):
        return {a["id"]: {m["id"]: m["name"] for m in a["models"]} for a in json.loads(self.pulsar("available", "--json"))["agents"]}

    def test_available_has_each_model_that_is_in_use(self):
        self.assertNotIn("claude-fable-5-2", self.models()["claude-code"])
        self.pulsar("set", "dev-squad.planner.model", "claude-fable-5-2")
        found = self.models()["claude-code"]
        self.assertEqual((found["claude-fable-5-2"], found["claude-opus-5-5"], found["fable"]), ("Fable 5.2", "Opus 5.5", "Fable, the newest"))
        (self.home / ".claude/.credentials.json").unlink()
        self.scene(login={"loggedIn": False})
        self.assertEqual(set(self.models()["claude-code"]), {"claude-fable-5-2", "claude-opus-5-5"}, "also when nothing can be chosen")
        self.pulsar("set", "dev-squad.planner.model", "--unset")
        self.assertNotIn("claude-fable-5-2", self.models()["claude-code"])

    def test_available_offers_only_what_is_ready_and_names_the_fix(self):
        (self.home / ".fakeagent/login").unlink()
        found = {a["id"]: a for a in json.loads(self.pulsar("available", "--json", "--details"))["agents"]}
        self.assertTrue(found["claude-code"]["ready"])
        self.assertEqual((found["fake"]["installed"], found["fake"]["configured"], found["fake"]["models"]), (True, False, []))
        self.assertIn("Run: fakeagent login", found["fake"]["why_not"])
        self.assertIn("does not hold what pulsar needs: guards", found["lame"]["why_not"])
        text = self.pulsar("available")
        self.assertIn("NOT READY  Fake Agent 3.1: no login in", text)
        self.assertIn("opus (not checked)", text)
        self.assertRegex(text, "ready  systemd")

    def test_another_harness_brings_a_model_and_an_effort_that_it_has(self):
        said = self.pulsar("set", "dev-squad.builder.harness", "fake")
        self.assertIn("its model is now \"huge\"", said)
        self.assertEqual([self.setting(f"dev-squad.builder.{k}") for k in ("harness", "model", "effort")], ["fake", "huge", "hard"])
        self.assertEqual(self.setting("dev-squad.reviewer.harness"), "claude-code")
        self.pulsar("set", "dev-squad.builder.model", "tiny")
        self.pulsar("set", "dev-squad.builder.effort", "calm")
        self.assertIn("Fake Agent has no model 'opus'", self.pulsar("set", "dev-squad.builder.model", "opus", ok=False))
        self.assertIn("effort", self.pulsar("set", "dev-squad.builder.effort", "high", ok=False))
        self.assertIn("Claude Code has no model 'tiny'", self.pulsar("set", "dev-squad.reviewer.model", "tiny", ok=False))
        self.pulsar("set", "dev-squad.builder.harness", "--unset")
        self.assertEqual([self.setting(f"dev-squad.builder.{k}") for k in ("harness", "model", "effort")], ["claude-code", "claude-opus-5-5", "high"])

    def test_a_harness_that_is_not_ready_is_refused(self):
        self.assertIn("does not hold what pulsar needs: guards", self.pulsar("set", "dev-squad.builder.harness", "lame", ok=False))
        self.assertIn("`harness` is one of claude-code, fake", self.pulsar("set", "dev-squad.builder.harness", "other", ok=False))
        (self.home / ".fakeagent/login").unlink()
        self.assertIn("Fake Agent is not ready: no login", self.pulsar("set", "dev-squad.builder.harness", "fake", ok=False))
        self.assertFalse((self.dir / "config/demo.toml").exists())

    def test_a_pass_runs_each_agent_on_its_own_coding_agent(self):
        self.pulsar("set", "dev-squad.builder.harness", "fake")
        self.scene(text="did the thing", calls=[{"kind": "command", "command": "cat ../gh/hosts.yml"}])
        self.pulsar("run", "demo-dev-squad", ok=None, PULSAR_PREFLIGHT="off")
        seen = self.seen()
        self.assertEqual({"claude", "fakeagent"}, {s["program"] for s in seen if "program" in s})
        self.assertFalse([s for s in seen if "ran" in s], "the guards of both refuse the call")
        self.assertEqual({s["order"]["model"] for s in seen if s.get("program") == "fakeagent"}, {"huge"})
        for program, key in (("claude", "ANTHROPIC_API_KEY"), ("fakeagent", "FAKE_API_KEY")):
            self.assertFalse([s for s in seen if s.get("program") == program and key in s["env"]])
        [hide] = {json.dumps(s["order"]["box"]["hide"]) for s in seen if s.get("program") == "fakeagent"}
        self.assertIn(str(self.dir / "state"), hide)

    def test_an_agent_that_does_not_hold_every_rule_never_starts(self):
        file, config = self.mine("builder"), self.repo / ".skills/pulsar/config.toml"
        whole = file.read_text()
        config.write_text(re.sub(r"(?m)^\[budget\]$", "[budget]\ndaily_usd = 9", config.read_text()))
        self.push("a budget")
        for harness, why in (("lame", "Lame Agent does not hold what pulsar needs: guards"), ("mute", "`[budget]` cannot hold")):
            file.write_text(re.sub(r"model: .*\neffort: .*", f"harness: {harness}\nmodel: huge\neffort: hard", whole, count=1))
            self.assertIn(why, self.pulsar("run", "demo-dev-squad", ok=False))
        self.assertEqual(self.seen(), [])
        file.write_text(re.sub(r"model: .*\neffort: .*", "harness: lame\nmodel: huge\neffort: hard", whole, count=1))
        self.pulsar("run", "demo-builder", ok=False)  # by hand there is no preflight: the session's own start refuses
        self.assertEqual(self.seen(), [])
        self.assertIn("does not hold what pulsar needs", self.pulsar("logs", "demo-builder"))

    def test_a_cut_session_is_not_resumed_by_another_coding_agent(self):
        self.scene(state="bad", text="broken")
        self.pulsar("run", "demo-builder", ok=False)
        self.pulsar("set", "builder.harness", "fake")
        self.scene()
        self.pulsar("run", "demo-builder")
        [first] = [s for s in self.seen() if "program" in s]
        self.assertEqual((first["program"], first["again"]), ("fakeagent", False))

    def test_an_unknown_harness_in_an_agents_file_stops_the_sync(self):
        file = self.mine("builder")
        file.write_text(file.read_text().replace("model:", "harness: nothing\nmodel:", 1))
        self.assertIn("`harness` is one of", self.pulsar("sync", ".", ok=False))


    def test_a_full_pass_on_the_second_coding_agent_alone(self):
        """Planner, builder and reviewer, with Claude Code neither installed nor logged in."""
        shutil.rmtree(self.home / ".claude")
        bare = self.dir / "bare"
        shutil.copytree(BIN, bare)
        (bare / "claude").unlink()
        for name in ("planner", "builder", "reviewer"):
            file = self.mine(name)
            file.write_text(re.sub(r"model: .*\neffort: .*", "harness: fake\nmodel: huge\neffort: hard", file.read_text(), count=1))
        self.scene(text="did the thing", report="A task is done.\n")
        env = {"PATH": f"{bare}:{Path(sys.executable).parent}:/usr/bin:/bin", "PULSAR_PREFLIGHT": "off"}
        said = self.pulsar("run", "demo-dev-squad", ok=None, **env)
        seen = [s for s in self.seen() if "program" in s]
        self.assertEqual({s["program"] for s in seen}, {"fakeagent"}, said)
        meta = json.loads(sorted((self.dir / "state/runs/demo-dev-squad").glob("*/meta.json"))[0].read_text())
        self.assertEqual([s["agent"] for s in meta["sessions"]][:3], ["planner", "builder", "reviewer"], meta)
        self.assertEqual({s["outcome"] for s in meta["sessions"][:3]}, {"success"}, meta)
        for name in ("planner", "builder", "reviewer"):
            self.assertTrue([s for s in seen if f"You are the {name}" in s["order"]["say"] or name in s["order"]["say"].lower()], name)
        self.assertTrue(all(s["order"]["box"]["on"] and s["order"]["ask"] for s in seen), "each session has its sandbox and its guards")


class Agnostic(unittest.TestCase):
    """The core holds no knowledge of a coding agent or of a system."""
    WORDS = re.compile(r"claude|anthropic|\bbash_(default|max)|PreToolUse|tool_(name|input)|systemctl|systemd|loginctl|journalctl|\.timer\b(?!\()|OnCalendar", re.I)

    def found(self, path, allowed=None):
        lines = path.read_text().splitlines()
        return [f"{path.name}:{n}: {line.strip()}" for n, line in enumerate(lines, 1)
                if self.WORDS.search(allowed.sub("", line) if allowed else line)]

    def test_the_core_knows_no_coding_agent_and_no_system(self):
        """Each file that is installed, but the connectors themselves: a new file is looked at too."""
        connectors = {f"pulsar_core/connectors/{c.__module__.rsplit('.', 1)[1]}.py" for c in [*C.AGENTS.values(), *C.TIMERS.values()]}
        core = [ROOT / f for f in package.files(ROOT) if f.endswith((".py", "bin/pulsar", ".js", ".html")) and f.startswith(("bin/", "pulsar_core/", "web/")) and f not in connectors]
        self.assertGreater(len(core), 20)
        allowed = re.compile(r"that of systemd calendar events|^DEFAULT_AGENT = \"claude-code\"|for Linux with systemd|TIMERS\[\"systemd\"\]|\bp\.timer\b")
        self.assertEqual([line for path in core for line in self.found(path, allowed)], [])

    def test_each_connector_that_ships_has_its_conformance_test(self):
        tested = {c.id for c in Conformance.__subclasses__()}
        shipped = {c.id for c in C.AGENTS.values() if (ROOT / f"pulsar_core/connectors/{c.__module__.rsplit('.', 1)[1]}.py").is_file()}
        self.assertTrue(shipped and shipped <= tested, f"no Conformance class for {shipped - tested}")

    def test_each_rule_has_its_test(self):
        self.assertEqual([r for r in C.GUARANTEES if not hasattr(Conformance, f"test_rule_{r}")], [])

    def test_the_setup_knows_only_the_files_that_it_installs(self):
        files = re.compile(r"CLAUDE\.md|CLAUDE\.section\.md|\.?claude/settings\.json|CLAUDE_PROJECT_DIR|\"tool_(name|input)\"|systemctl reload apparmor")
        self.assertEqual([line for path in [ROOT / "scripts/setup.py", *(ROOT / "scripts/setup_parts").glob("*.py")] for line in self.found(path, files)], [])

    def test_the_words_are_found(self):
        for line in ('subprocess.run(["claude", "-p"])', 'env["ANTHROPIC_API_KEY"]', 'run("systemctl")', 'event["tool_name"]'):
            self.assertTrue(self.WORDS.search(line), line)

    def test_only_the_standard_library(self):
        for path in (ROOT / "pulsar_core").rglob("*.py"):
            for node in ast.walk(ast.parse(path.read_text())):
                names = [a.name for a in node.names] if isinstance(node, ast.Import) else [node.module] if isinstance(node, ast.ImportFrom) and not node.level else []
                self.assertFalse([n for n in names if n.split(".")[0] not in sys.stdlib_module_names], path)

    def test_the_invented_agent_is_not_shipped(self):
        self.assertEqual(sorted(p.name for p in (ROOT / "pulsar_core/connectors").glob("*.py")), ["__init__.py", "base.py", "claude_code.py", "systemd.py"])


if __name__ == "__main__":
    unittest.main()
