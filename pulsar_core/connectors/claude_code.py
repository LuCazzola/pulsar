"""The coding agent Claude Code. All that pulsar's program knows of it is here."""
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from .base import GUARANTEES, Agent, ConnectorError, Result, Session, State, TimedOut

BACKGROUND_CUT = "Background tasks still running"  # its line in stderr when it stops them
LIMIT = re.compile(r"hit your [\w -]{0,40}limit|(usage|session|weekly) limit reached", re.I)
# Offered when Claude Code does not tell its models. Fable is never a default: it can cost more than the plan.
FAMILIES = (("opus", "Opus, the newest"), ("sonnet", "Sonnet, the newest"), ("haiku", "Haiku, the newest"), ("fable", "Fable, the newest"))
ALIASES = ("default", "best", "fable", "opus", "sonnet", "haiku", "opus[1m]", "sonnet[1m]", "opusplan")
# With one of these, Claude Code leaves the subscription for a key or another provider.
PAID = re.compile(r"ANTHROPIC_API_KEY|ANTHROPIC_AUTH_TOKEN|CLAUDE_CODE_API_KEY\w*|CLAUDE_CODE_USE_(BEDROCK|VERTEX|FOUNDRY|MANTLE|ANTHROPIC_AWS)")
PAID_LOGINS = ("api_key", "api_key_helper", "third_party")
TOOLS = {"read": ("Read",), "edit": ("Edit", "Write", "MultiEdit", "NotebookEdit"), "search": ("Grep", "Glob"),
         "command": ("Bash",), "write": ("Write",), "subagent": ("Agent", "Task")}
KIND = {"Read": "read", "Edit": "edit", "MultiEdit": "edit", "NotebookEdit": "edit", "Write": "write", "Grep": "search",
        "Glob": "search", "Bash": "command", "Agent": "subagent", "Task": "subagent"}
GUARD_SECONDS = float(os.environ.get("PULSAR_GUARD_SECONDS") or 120)  # a guard waits for GitHub at times
GUARD_COMMAND = ('python3 "$CLAUDE_PROJECT_DIR/.skills/pulsar/hooks/guard.py"; said=$?; '
                 '[ $said -eq 0 ] || [ -z "$PULSAR_CAN" ] || exit 2; exit $said')  # as in templates/claude/settings.json
INSTALL = "Install it: https://code.claude.com/docs/en/setup"


def read_json(path):
    try:
        found = json.loads(Path(path).read_text())
    except (OSError, ValueError):
        return {}
    return found if isinstance(found, dict) else {}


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
        paid = self.billing_problem(account)
        if paid:
            return lacks(*paid)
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

    def settings(self, policy):
        """The `--settings` of a session: the Bash sandbox, and the same secrets denied to the
        file-reading tools, which the Bash sandbox does not cover."""
        # For the file tools a deny wins over every allow, and the Bash sandbox takes these rules too:
        # none may cover what a command of the session needs (its GitHub login: a guard keeps that).
        # `//` starts an absolute path in a permission rule, `~/` the home folder.
        rules = [("/" if p.startswith("/") else "") + p + ("**" if p.endswith("/") else "") for p in policy.private]
        settings = {"permissions": {"deny": [f"{tool}({rule})" for rule in rules for tool in ("Read", "Edit")]}}
        # Only the exit code 2 stops the call: 1, or 127 for a guard that is gone, would let it run, and
        # so would a hook that reaches Claude Code's own time limit. So the shell ends it first.
        if policy.guards:
            settings["hooks"] = {"PreToolUse": [
                {"matcher": "|".join(tool for kind in guard.kinds for tool in TOOLS[kind]),
                 "hooks": [{"type": "command", "command": shlex.join(["timeout", str(GUARD_SECONDS), *map(str, guard.command)]) + " || exit 2",
                            "timeout": 2 * GUARD_SECONDS}]} for guard in policy.guards]}
        if policy.sandbox:
            shared = [p for p in (f"/tmp/claude-{os.getuid()}",) if os.path.isdir(p)]  # the temp folder of the person's own sessions
            settings["sandbox"] = {
                "enabled": True,
                "failIfUnavailable": True,
                "allowUnsandboxedCommands": False,
                "autoAllowBashIfSandboxed": True,
                "network": {"allowedDomains": policy.domains},
            }
            settings["sandbox"]["filesystem"] = {name: paths for name, paths in (
                ("allowWrite", policy.allow_write), ("denyRead", policy.deny_read + shared),
                ("allowRead", policy.allow_read), ("denyWrite", policy.deny_write)) if paths}
        return settings

    def run(self, session: Session):
        # Claude Code's sandbox opens one temp folder to all sessions of this user, the person's own too:
        # one could read or delete what another keeps there. So each gets its own, and it is gone after.
        with tempfile.TemporaryDirectory(prefix="pulsar-", ignore_cleanup_errors=True) as own:
            return self._run(session, own)

    def _run(self, session, own):
        paid = self.billing_problem(session.account, session.work)
        if paid:
            raise ConnectorError(". ".join(paid))
        command = [self.program, "-p", session.prompt, "--permission-mode", "dontAsk" if session.read_only else "auto",
                   "--permission-prompts", "none", "--output-format", "json"]
        if session.read_only:  # the tools that read, and none from a settings file, a plugin or an MCP server
            command += ["--tools", ",".join(TOOLS["read"] + TOOLS["search"]), "--setting-sources", "", "--strict-mcp-config", "--disable-slash-commands"]
        if session.name:
            command += ["--name", session.name]
        if session.policy:
            command += ["--settings", json.dumps(self.settings(session.policy))]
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
        # Claude Code stops the background tasks of a print session 10 minutes after its last turn: a
        # session that waits for a subagent would end in the middle. Every caller has its own limit.
        env["CLAUDE_CODE_PRINT_BG_WAIT_CEILING_MS"] = "0"
        if session.command_minutes:  # by default it stops a shell command after 2 minutes, and 10 at most
            env["BASH_DEFAULT_TIMEOUT_MS"] = env["BASH_MAX_TIMEOUT_MS"] = str(session.command_minutes * 60_000)
        errors = open(session.errors, "w") if session.errors else None
        try:
            done = subprocess.run(command, cwd=session.work, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                  stderr=errors or subprocess.PIPE, text=True, timeout=session.limit)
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
        return {"kind": KIND.get(tool, "other"), "cwd": event.get("cwd") or "", "command": given.get("command", ""),
                "paths": [given[key] for key in ("file_path", "notebook_path", "path") if given.get(key)],
                "pattern": given.get("pattern", "") if tool == "Glob" else "", "content": given.get("content", ""),
                "model": given.get("model"), "effort": given.get("effort"), "fork": given.get("subagent_type") == "fork"}

    def refuse(self, reason):
        print(reason, file=sys.stderr)
        sys.exit(2)  # any other code lets the call run

    def repository_guard(self, read):
        """The whole command must be the template's: `true # guard.py` names the guard and runs nothing."""
        try:
            settings = json.loads(read(".claude/settings.json") or "{}")
            if settings.get("disableAllHooks"):
                return "`disableAllHooks` in .claude/settings.json turns the guard off: take it out"
            matchers = [entry.get("matcher", "") for entry in settings.get("hooks", {}).get("PreToolUse", []) for hook in entry["hooks"]
                        if hook["command"] == GUARD_COMMAND and hook["type"] == "command" and not hook.keys() - {"type", "command"}]
            covers = any(all(re.fullmatch(m, tool) for tool in ("Bash", "Edit", "Write", "MultiEdit", "NotebookEdit", "mcp__x__y")) for m in matchers)
        except (ValueError, KeyError, TypeError, AttributeError, re.error):
            covers = False
        return "" if covers else ("no PreToolUse hook in .claude/settings.json runs the guard as pulsar's template does, for "
                                  "`Edit|Write|MultiEdit|NotebookEdit|Bash|mcp__.*`: `/pulsar:init` puts it back")

    # --- the program and its folders ---

    def in_session(self):
        return bool(os.environ.get("CLAUDECODE"))

    def own_folder(self, folder):
        home = self.session_account().resolve()
        return "/plugins/cache/" in f"{folder}/" or ((folder == home or home in folder.parents) and not (folder / self.program).exists())

    def plugin_copies(self):
        return list((self.session_account() / "plugins" / "cache").glob("lucazzola/pulsar/*/bin/pulsar"))  # no other marketplace's plugin of that name


CONNECTOR = ClaudeCode()
