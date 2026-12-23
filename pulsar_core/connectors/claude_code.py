"""The coding agent Claude Code. All that pulsar's program knows of it is here."""
import contextlib
import json
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
from pathlib import Path

from .base import GUARANTEES, TOP, Agent, ConnectorError, Result, Session, State, TimedOut

BACKGROUND_CUT = "Background tasks still running"  # its line in stderr when it stops them
LIMIT = re.compile(r"hit your [\w -]{0,40}limit|(usage|session|weekly) limit reached", re.I)
# Offered when Claude Code does not tell its models. Fable is never a default: it can cost more than the plan.
FAMILIES = (("opus", "Opus, the newest"), ("sonnet", "Sonnet, the newest"), ("haiku", "Haiku, the newest"), ("fable", "Fable, the newest"))
ALIASES = ("default", "best", "fable", "opus", "sonnet", "haiku", "opus[1m]", "sonnet[1m]", "opusplan")
# With one of these, Claude Code leaves the subscription for a key or another provider.
PAID = re.compile(r"ANTHROPIC_API_KEY|ANTHROPIC_AUTH_TOKEN|CLAUDE_CODE_API_KEY\w*|CLAUDE_CODE_USE_(BEDROCK|VERTEX|FOUNDRY|MANTLE|ANTHROPIC_AWS)")
PAID_LOGINS = ("api_key", "api_key_helper", "third_party")
TOOLS = {"read": ("Read",), "edit": ("Edit", "Write", "MultiEdit", "NotebookEdit"), "search": ("Grep", "Glob"),
         "command": ("Bash",), "write": ("Write",), "subagent": ("Agent", "Task"), "other": (".*",)}
KIND = {"Read": "read", "Edit": "edit", "MultiEdit": "edit", "NotebookEdit": "edit", "Write": "write", "Grep": "search",
        "Glob": "search", "Bash": "command", "Agent": "subagent", "Task": "subagent"}
# The tools of a session, and no other: each works inside the sandbox, or passes the guards. Left out is
# what acts elsewhere: cloud schedules, messages to the person's other sessions, the web, pushes, plugins.
SESSION_TOOLS = ("Bash", "Read", "Edit", "Write", "NotebookEdit", "Glob", "Grep", "Agent", "SubagentHandback", "Skill", "ToolSearch",
                 "TaskCreate", "TaskGet", "TaskList", "TaskUpdate", "TaskStop", "TodoWrite")
OLDEST = (2, 1, 314)  # the first with all that the settings below rely on
TEMP = Path(tempfile.gettempdir()) / f"pulsar-{os.getuid()}"  # one hidden folder with the temp folder of each session
GUARD_SECONDS = float(os.environ.get("PULSAR_GUARD_SECONDS") or 120)  # a guard waits for GitHub at times
GUARD_COMMAND = ('python3 -I "$CLAUDE_PROJECT_DIR/.skills/pulsar/hooks/guard.py"; said=$?; '
                 '[ $said -eq 0 ] || [ -z "$PULSAR_CAN" ] || exit 2; exit $said')  # as in templates/claude/settings.json
OLD_GUARD_COMMAND = GUARD_COMMAND.replace("python3 -I ", "python3 ")  # before 0.3.17: Python then takes a module beside the guard too
SYNC_COMMAND = ('[ -n "$PULSAR_CAN" ] || [ ! -x "$HOME/.local/share/pulsar/bin/pulsar" ] || '
                '(cd "$CLAUDE_PROJECT_DIR" && "$HOME/.local/share/pulsar/bin/pulsar" sync . >/dev/null 2>&1 &)')
OWN_HOOKS = (GUARD_COMMAND, OLD_GUARD_COMMAND, SYNC_COMMAND)  # compared whole: `hooks.py` does not read them
INSTALL = "Install it: https://code.claude.com/docs/en/setup"


def run_group(command, limit=None, **more):
    """`subprocess.run` in a process group of its own, and all of the group ends with it: a time limit that
    stops one program alone leaves what that program started, and it would go on in the working copy."""
    # In a group of its own it does not hear that the terminal closed, and nothing ends it when the runner is killed.
    tied = ["setpriv", "--pdeathsig", "TERM", "--"] if shutil.which("setpriv") else []
    program = subprocess.Popen([*tied, *command], start_new_session=True, **more)
    try:
        out, said = program.communicate(timeout=limit)
        return subprocess.CompletedProcess(command, program.returncode, out, said)
    finally:
        for sign, wait in ((signal.SIGTERM, 5), (signal.SIGKILL, None)):
            with contextlib.suppress(ProcessLookupError, PermissionError):
                os.killpg(program.pid, sign)
            with contextlib.suppress(subprocess.TimeoutExpired):
                if program.poll() is None:
                    program.wait(wait)


def read_json(path):
    try:
        found = json.loads(Path(path).read_text())
    except (OSError, ValueError):
        return {}
    return found if isinstance(found, dict) else {}


def hooks_in(text, name):
    """The commands of the hooks that the head of a skill or an agent brings. Pulsar reads no YAML in general, so only
    the plain form counts: one `key: value` on each line. Any other form gives a line that no check lets pass."""
    head = re.match(r"\s*---[ \t]*\n(.*?)\n---", text, re.S)
    start = head and re.search(r"""^[ \t]*[{"'? ]*hooks["']?\s*:""", head[1], re.M)
    if not start:
        return []
    found, strange = [], [f"(hooks in {name}, written in a form that pulsar does not read)"]
    for n, line in enumerate(head[1][start.start():].split("\n")):
        if n and line[:1].strip() not in ("", "-", "#"):
            break  # the next key of the head
        one = re.fullmatch(r"""[ \t-]*(\w+):(?:[ \t]+([^\s{\[|>&*!%@#?].*))?[ \t]*|[ \t]*(#.*)?""", line)
        if not one or n == 0 and one[2]:
            return strange
        if one[1] == "command":
            value = (one[2] or "").strip()
            if value[:1] == '"':
                try:
                    value = json.loads(value)
                except ValueError:
                    return strange
            elif value[:1] == "'":
                if not re.fullmatch(r"'([^']|'')*'", value):
                    return strange
                value = value[1:-1].replace("''", "'")
            if not value:
                return strange
            found.append(value)
    return found


class ClaudeCode(Agent):
    id = "claude-code"
    name = "Claude Code"
    program = "claude"
    holds = frozenset(GUARANTEES)
    tells_cost = True
    small_model = "haiku"
    shell_tool = "the Bash tool"
    account_word = "Claude account"
    sandbox_tools = ("bwrap", "socat")
    branch_prefixes = ("claude/",)
    started_files = (".claude/settings.json", ".claude/settings.local.json", ".mcp.json")
    started_folders = (".claude",)
    top_word = "$CLAUDE_PROJECT_DIR"
    context_files = ("CLAUDE.md", "CLAUDE.local.md", "AGENTS.md", ".claude/CLAUDE.md", ".claude/rules")

    # --- what is here ---

    def __init__(self):
        self.newest = {}  # {alias: the name of the model that it means now}, as `models` heard it

    def _ask(self, *args, env, say=""):
        try:
            return subprocess.run([self.program, *args], env=env, input=say, capture_output=True, text=True, timeout=30).stdout
        except (OSError, subprocess.TimeoutExpired):
            return ""

    def state(self, account, env=None, sandbox=True):
        if not shutil.which(self.program):
            return State(False, why_not="Claude Code is not installed", fix=INSTALL)
        env = self.environment(dict(os.environ if env is None else env), account)
        version = re.match(r"\d+(\.\d+)+", self._ask("--version", env=env))
        state = State(True, version.group(0) if version else "",
                      unchecked=["whether each model answers: only a paid session tells it"])

        def lacks(why_not, fix):
            state.why_not, state.fix = why_not, fix
            return state
        if state.version and tuple(map(int, state.version.split("."))) < OLDEST:
            return lacks(f"Claude Code {state.version} lacks locks that pulsar needs", f"Update it to {'.'.join(map(str, OLDEST))} or newer: `claude update`")
        for wrong in (self.billing_problem(account), self.open_sandbox(account)):
            if wrong:
                return lacks(*wrong)
        try:  # `auth status` asks no model, so it costs nothing
            said = json.loads(self._ask("auth", "status", env=env))
            login = said["loggedIn"], said.get("authMethod")
        except (ValueError, KeyError, TypeError):
            login = self.logged_in(account), ""
            state.unchecked.append("whether the login is a subscription: `claude auth status` gave no answer")
        if not login[0]:
            return lacks(f"no login in {account}", self.login_step(account))
        if login[1] in PAID_LOGINS:
            return lacks(f"the login in {account} is billed as API use, not on your plan", self.login_step(account))
        for tool in self.sandbox_tools if sandbox else ():
            if not shutil.which(tool):
                return lacks(f"`{tool}` is not installed, and the sandbox needs it",
                             f"Install the package {'bubblewrap' if tool == 'bwrap' else tool}")
        problem = self.sandbox_problem() if sandbox else ""
        if problem:
            return lacks(f"bubblewrap cannot make a sandbox: {problem}", "`pulsar setup` shows the command that repairs it")
        state.configured = True
        return state

    def billing_problem(self, account, work=None):
        """(what, fix) when a settings file sends sessions to a paid key, else None. It reads names, no value."""
        files = [Path(account) / "settings.json"]
        files += [Path(work) / ".claude" / name for name in ("settings.json", "settings.local.json")] if work else []
        for file in files:
            given = read_json(file)
            env = given.get("env")
            named = ["apiKeyHelper"] if given.get("apiKeyHelper") else [k for k in (env if isinstance(env, dict) else {}) if PAID.fullmatch(k)]
            if named:
                return (f"`{named[0]}` in {file} sends sessions to API billing, not to your plan", f"Take `{named[0]}` out of that file")
        return None

    def open_sandbox(self, account, work=None):
        """(what, fix) when a settings file opens the sandbox of every session, else None."""
        files = [Path(account) / "settings.json"]
        files += [Path(work) / ".claude" / name for name in ("settings.json", "settings.local.json")] if work else []
        for file in files:
            given = read_json(file).get("sandbox")
            given = given if isinstance(given, dict) else {}
            network = given.get("network") if isinstance(given.get("network"), dict) else {}
            for name, on in (("excludedCommands", given.get("excludedCommands")), ("network.allowAllUnixSockets", network.get("allowAllUnixSockets"))):
                if on:
                    return (f"`sandbox.{name}` in {file} lets commands of an agent out of the sandbox", "Take it out of that file, or give the agents another account: `pulsar account`")
        return None

    def sandbox_problem(self):
        """Whether bubblewrap can make a sandbox here: the smallest one. `pulsar verify` tries the real one."""
        try:
            probe = subprocess.run(["bwrap", "--ro-bind", "/", "/", "--dev", "/dev", "--unshare-user", "--unshare-net", "true"],
                                   capture_output=True, text=True)
        except OSError:
            return "bwrap is missing"
        if probe.returncode == 0:
            return ""
        return ((probe.stderr.strip() or probe.stdout.strip()).splitlines() or ["no answer"])[-1][:200]

    def models(self, account):
        given = read_json(Path(account) / "settings.json")

        def named(id_, key):
            family = id_.removeprefix("claude-").split("-")[0]
            return any(isinstance(m, str) and m in (id_, family, f"claude-{family}") for m in given.get(key) or [])
        allowed = given.get("availableModels")
        return [(id_, name, False) for id_, name in self.offered(account) or FAMILIES
                if (not isinstance(allowed, list) or named(id_, "availableModels")) and not named(id_, "deniedModels")]

    def offered(self, account):
        """[(full id, name)] of the present models of this login, as Claude Code itself lists them; [] when it
        does not answer. The question is the one with which its SDK starts, and no prompt follows: it costs nothing."""
        said = self._ask("-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--no-session-persistence",
                         "--setting-sources", "", "--strict-mcp-config", env=self.environment(dict(os.environ), account),
                         say=json.dumps({"type": "control_request", "request_id": "models", "request": {"subtype": "initialize"}}) + "\n")
        found = {}
        for line in said.splitlines():
            try:
                for m in json.loads(line)["response"]["response"]["models"]:
                    id_ = m.get("resolvedModel") or m["value"]
                    if m.get("overflow") or not self.knows_model(id_):  # `overflow`: an older one
                        continue
                    found[id_] = self.model_name(id_)
                    if m["value"] in ALIASES:
                        self.newest[m["value"]] = found[id_]
            except (ValueError, KeyError, TypeError, AttributeError):
                continue
        return list(found.items())

    def efforts(self):
        return ["low", "medium", "high", "xhigh", "max"]

    def knows_model(self, model):
        return model in ALIASES or bool(re.fullmatch(r"claude-[a-z0-9][a-z0-9.-]*(\[1m\])?", model))

    def model_name(self, model):
        """`claude-fable-5-2` is Fable 5.2; a date at the end stays out. An alias says which one it means now."""
        if model in self.newest:
            return f"{self.newest[model]}, or newer"
        found = re.fullmatch(r"(?:claude-)?([a-z]+)((?:-\d{1,2})*)(?:-\d{8})?(\[1m\])?", model)
        if not found:
            return model
        family, version, long = found.groups()
        return " ".join(filter(None, [family.capitalize(), version.strip("-").replace("-", "."), "(1M context)" if long else ""]))

    def model_for(self, model):
        return "opus"

    # --- accounts: one configuration folder each ---

    def default_account(self):
        return Path.home() / ".claude"

    def session_account(self):
        return Path(os.environ.get("CLAUDE_CONFIG_DIR") or self.default_account()).expanduser()

    def accounts(self):
        return sorted(p for p in Path.home().glob(".claude*") if p.is_dir() and self.logged_in(p))

    def login_files(self):
        return [f for folder in {p for p in self.private_folders() if p.is_dir()} for f in (folder / ".credentials.json", folder / ".claude.json") if f.is_file()]

    def private_folders(self):
        return [self.default_account(), *Path.home().glob(".claude*")]

    def account_name(self, account):
        if Path(account).resolve() == self.default_account().resolve():
            return "default"
        name = Path(account).name
        return name.removeprefix(".claude").strip("-_.") or name

    def logged_in(self, account):
        """Whether the configuration folder holds a login. It reads no secret."""
        return (Path(account) / ".credentials.json").is_file()

    def login_step(self, account):
        return "Run in a terminal, and log in: " + " ".join([*(f"{k}={v}" for k, v in self.account_env(account).items()), "claude"])

    def install_command(self):
        return ["bash", "-c", "curl -fsSL https://claude.ai/install.sh | bash"]

    def login_command(self, account):
        return ["env", *(f"{k}={v}" for k, v in self.account_env(account).items()), self.program, "auth", "login"]

    def skill_commands(self):
        return [[self.program, "plugin", "marketplace", "add", "LuCazzola/skills"], [self.program, "plugin", "install", "pulsar@lucazzola"]]

    def account_env(self, account):
        """~/.claude is Claude Code's default and is not named, because naming it moves the global
        settings file from ~/.claude.json into the folder."""
        return {} if Path(account).resolve() == self.default_account().resolve() else {"CLAUDE_CONFIG_DIR": str(account)}

    # --- sessions ---

    def environment(self, env, account):
        env = {key: value for key, value in env.items() if not PAID.fullmatch(key) and key != "CLAUDE_CONFIG_DIR"}
        return env | self.account_env(account)

    def own_files(self, work):
        """The folders where Claude Code keeps what a session in `work` reads again: long results of its tools, and its skills."""
        name = re.sub(r"[^A-Za-z0-9]", "-", str(work))
        return [str(folder / part) for folder in {p.resolve() for p in self.private_folders() if p.is_dir()} for part in (f"projects/{name}", "plugins/cache")]

    def started_commands(self, work, folders=()):
        found = []

        def look(value, key=""):
            if isinstance(value, dict):
                for name, one in value.items():
                    if name == "command" and isinstance(one, str) and isinstance(value.get("args"), list):
                        one = " ".join([one, *(f'"{arg}"' for arg in value["args"])])
                    look(one, name)
            elif isinstance(value, list):
                for one in value:
                    look(one, key)
            elif isinstance(value, str) and (key == "command" or key.endswith(("Helper", "Refresh", "Export"))):
                found.append(value)

        for folder in (Path(work) / name for name in dict.fromkeys((*self.started_folders, *folders))):
            for name in ("settings.json", "settings.local.json"):
                look(read_json(folder / name))
            for file in sorted(folder.rglob("*.md")):  # a skill or an agent can bring hooks too
                if file.is_file():
                    found += hooks_in(file.read_text(encoding="utf-8-sig", errors="replace"), file.relative_to(work))
        return [f"(a hook of {self.name} with a control sign)" if TOP in line else re.sub(r"\$CLAUDE_PROJECT_DIR\b|\$\{CLAUDE_PROJECT_DIR\}", TOP, line)
                for line in found if line not in OWN_HOOKS]

    def shared_temp(self):
        return [p for p in (f"/tmp/claude-{os.getuid()}", str(TEMP)) if os.path.isdir(p)]

    def settings(self, policy, own=""):
        """The `--settings` of a session: the Bash sandbox, and the same secrets denied to the
        file-reading tools, which the Bash sandbox does not cover."""
        # For the file tools a deny wins over every allow, and the Bash sandbox takes these rules too:
        # none may cover what a command of the session needs (its GitHub login: a guard keeps that).
        # `//` starts an absolute path in a permission rule, `~/` the home folder.
        rules = [("/" if p.startswith("/") else "") + p + ("**" if p.endswith("/") else "") for p in policy.private]
        settings = {"permissions": {"deny": [f"{tool}({rule})" for rule in rules for tool in ("Read", "Edit")]}, "crossSessionInbound": "refuse"}
        # Only the exit code 2 stops the call: 1, or 127 for a guard that is gone, would let it run, and
        # so would a hook that reaches Claude Code's own time limit. So the shell ends it first.
        if policy.guards:
            settings["hooks"] = {"PreToolUse": [
                {"matcher": "|".join(tool for kind in guard.kinds for tool in TOOLS[kind]),
                 "hooks": [{"type": "command", "command": shlex.join(["timeout", str(GUARD_SECONDS), *map(str, guard.command)]) + " || exit 2",
                            "timeout": 2 * GUARD_SECONDS}]} for guard in policy.guards]}
        if policy.sandbox:
            shared = self.shared_temp()
            settings["sandbox"] = {
                "enabled": True,
                "failIfUnavailable": True,
                "allowUnsandboxedCommands": False,
                "autoAllowBashIfSandboxed": True,
                # Without `strictAllowlist` the model can name one more host with a command, and another model lets it.
                "network": {"allowedDomains": policy.domains, "strictAllowlist": True, "allowAllUnixSockets": False},
            }
            settings["sandbox"]["filesystem"] = {name: paths for name, paths in (
                ("allowWrite", policy.allow_write + ([own] if own else [])), ("denyRead", policy.deny_read + shared),
                ("allowRead", policy.allow_read + ([own] if own else [])), ("denyWrite", policy.deny_write)) if paths}
        return settings

    def run(self, session: Session):
        # Claude Code's sandbox opens one temp folder to all sessions of this user, the person's own too:
        # one could read or delete what another keeps there. So each gets its own, and it is gone after.
        TEMP.mkdir(mode=0o700, exist_ok=True)
        about = TEMP.lstat()
        if TEMP.is_symlink() or about.st_uid != os.getuid() or about.st_mode & 0o077:
            raise ConnectorError(f"{TEMP} is not a private folder of yours: look at it, then remove it")
        with tempfile.TemporaryDirectory(prefix="s-", dir=TEMP, ignore_cleanup_errors=True) as own:
            return self._run(session, own)

    def _run(self, session, own):
        wrong = self.billing_problem(session.account, session.work) or session.policy and session.policy.sandbox and self.open_sandbox(session.account, session.work)
        if wrong:
            raise ConnectorError(". ".join(wrong))
        command = [self.program, "-p", session.prompt, "--permission-mode", "dontAsk" if session.read_only else "auto",
                   "--permission-prompts", "none", "--output-format", "json"]
        if session.read_only:  # the tools that read, and none from a settings file, a plugin or an MCP server
            command += ["--tools", ",".join(TOOLS["read"] + TOOLS["search"]), "--setting-sources", "", "--strict-mcp-config", "--disable-slash-commands"]
        elif session.policy:
            command += ["--tools", ",".join(SESSION_TOOLS), "--strict-mcp-config"]
        if session.name:
            command += ["--name", session.name]
        if session.policy:
            settings = self.settings(session.policy, own)
            if session.read_only:  # its folder is all it reads
                settings["permissions"]["blockReadsOutsideWorkingDirectories"] = True
            command += ["--settings", json.dumps(settings)]
        if session.id:
            command += ["--resume" if session.resume else "--session-id", session.id]
        if session.model:
            command += ["--model", session.model]
        if session.effort:
            command += ["--effort", session.effort]
        env = self.environment(session.env, session.account) | {"CLAUDE_CODE_TMPDIR": own, "TMPDIR": own}
        # No session gets a claude.ai connector (mail, files, GitHub...): on a public repository
        # anyone can write the issue text an agent reads, and a connector acts outside the
        # repository's rules.
        env["ENABLE_CLAUDEAI_MCP_SERVERS"] = "false"
        # `@path` in a prompt puts a file into it before any guard sees a call, and a prompt can hold a
        # title or an answer that somebody else wrote.
        env["CLAUDE_CODE_DISABLE_FILE_MENTIONS"] = "1"
        # Claude Code stops the background tasks of a print session 10 minutes after its last turn: a
        # session that waits for a subagent would end in the middle. Every caller has its own limit.
        env["CLAUDE_CODE_PRINT_BG_WAIT_CEILING_MS"] = "0"
        if session.command_minutes:  # by default it stops a shell command after 2 minutes, and 10 at most
            env["BASH_DEFAULT_TIMEOUT_MS"] = env["BASH_MAX_TIMEOUT_MS"] = str(session.command_minutes * 60_000)
        errors = open(session.errors, "w") if session.errors else None
        try:
            done = run_group(command, cwd=session.work, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                             stderr=errors or subprocess.PIPE, text=True, limit=session.limit)
        except subprocess.TimeoutExpired:
            raise TimedOut from None
        finally:
            if errors:
                errors.close()
        said = Path(session.errors).read_text(errors="replace") if errors else done.stderr
        try:
            out = json.loads(done.stdout)
        except ValueError:
            out = None
        out = out if isinstance(out, dict) else None
        if out is None:  # no result: the session never started
            return Result(False, True, error=said.strip() or done.stdout.strip(), limit=bool(LIMIT.search(said)),
                          exit_code=done.returncode, raw=done.stdout)
        text = str(out.get("result") or "").strip()
        failed = bool(done.returncode != 0 or out.get("is_error"))
        # It ended the session while its background task still ran, and reports no error.
        cut = "Claude Code stopped a background task the session waited for" if not failed and BACKGROUND_CUT in said else ""
        return Result(True, failed, text, said.strip(), out.get("session_id") or session.id, out.get("total_cost_usd"), cut,
                      failed and bool(LIMIT.search(text + said)), done.returncode, done.stdout)

    # --- pulsar's guards: hooks before a tool call ---

    def read_call(self, text):
        event = json.loads(text)
        tool, given = event.get("tool_name", ""), event.get("tool_input") or {}
        return {"kind": KIND.get(tool, "plain" if tool in SESSION_TOOLS else "other"), "cwd": event.get("cwd") or "", "command": given.get("command", ""),
                "paths": [given[key] for key in ("file_path", "notebook_path", "path") if given.get(key)],
                "pattern": given.get("pattern", "") if tool == "Glob" else "", "content": given.get("content", ""),
                "model": given.get("model"), "effort": given.get("effort"), "fork": given.get("subagent_type") == "fork"}

    def refuse(self, reason):
        print(reason, file=sys.stderr)
        sys.exit(2)  # any other code lets the call run

    def repository_guard(self, read):
        """The whole command must be the template's: `true # guard.py` names the guard and runs nothing."""
        try:
            for name in (".claude/settings.local.json", ".claude/settings.json"):  # the last one has the hook
                settings = json.loads(read(name) or "{}")
                if settings.get("disableAllHooks"):
                    return f"`disableAllHooks` in {name} turns the guard off: take it out"
            matchers = [entry.get("matcher", "") for entry in settings.get("hooks", {}).get("PreToolUse", []) for hook in entry["hooks"]
                        if hook["command"] in (GUARD_COMMAND, OLD_GUARD_COMMAND) and hook["type"] == "command" and not hook.keys() - {"type", "command"}]
            covers = any(all(re.fullmatch(m, tool) for tool in ("Bash", "Edit", "Write", "MultiEdit", "NotebookEdit", "mcp__x__y")) for m in matchers)
        except (ValueError, KeyError, TypeError, AttributeError, re.error):
            covers = False
        return "" if covers else ("no PreToolUse hook in .claude/settings.json runs the guard as pulsar's template does, for "
                                  "`Edit|Write|MultiEdit|NotebookEdit|Bash|mcp__.*`: `/pulsar:init` puts it back")

    def guard_note(self, read):
        if json.dumps(OLD_GUARD_COMMAND) not in (read(".claude/settings.json") or ""):
            return ""
        return ("the hook in .claude/settings.json is the one from before 0.3.17. It works. The new one starts the guard with `python3 -I`, "
                "so no file beside it can stand in for a part of Python: `/pulsar:init` updates it")

    # --- the program and its folders ---

    def in_session(self):
        return bool(os.environ.get("CLAUDECODE"))

    def own_folder(self, folder):
        home = self.session_account().resolve()
        return "/plugins/cache/" in f"{folder}/" or ((folder == home or home in folder.parents) and not (folder / self.program).exists())

    def plugin_copies(self):
        """Those of pulsar's own marketplace. Anybody can give a marketplace that name, so its recorded address counts."""
        plugins = self.session_account() / "plugins"
        market = read_json(plugins / "known_marketplaces.json").get("lucazzola")
        source = market.get("source") if isinstance(market, dict) else None
        address = " ".join(str(source.get(key, "")) for key in ("repo", "url")) if isinstance(source, dict) else ""
        if address.strip() and not re.fullmatch(r"((https://|ssh://git@|git@)github\.com[/:])?LuCazzola/skills(\.git)?/?", address.strip(), re.I):
            return []
        return list((plugins / "cache").glob("lucazzola/pulsar/*/bin/pulsar"))


CONNECTOR = ClaudeCode()
