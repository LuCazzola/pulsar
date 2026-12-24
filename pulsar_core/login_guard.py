"""What no tool of a session may read: the hook that holds the logins, and the sandbox of a session."""
import json
import os
import re
import sys
from pathlib import Path

from . import briefing, common, connectors, places, trust, workcopy


def session_guards(work, agent):
    """The guards of a session. The first keeps its tools off the GitHub logins; the second holds
    the rules that need GitHub's answer or a memory of the session."""
    named = [] if agent.id == connectors.DEFAULT_AGENT else ["--harness", agent.id]
    return [connectors.Guard([sys.executable, "-I", work.parent / workcopy.GUARD_COPY], ("edit", "command"))] + [
        connectors.Guard([sys.executable, "-I", common.ME, name, work, *named], kinds) for name, kinds in (
        ("login-guard", ("read", "edit", "search", "command", "other")), ("session-guard", ("command", "write", "subagent")))]


def login_refusal(call, work):
    """Why a tool call may not run, or None. In the runner's state a file tool reaches its own
    working copy only, and no command names the login. It stops slips, not a disguised command:
    the login itself is short-lived and holds one role on one repository."""
    if call["kind"] == "other":
        return "agent sessions do not have this tool: pulsar's guards cannot read what it does. Use the shell, the file tools and `gh`."
    if call["kind"] == "plain":
        return None
    if call["kind"] == "command":
        named = re.search(rf"hosts\.ya?ml|(\.\./+|/runs/\S*/){common.LOGIN}(?![\w.-])", call["command"])
        return "this command names the session's GitHub login: use `gh` and `git`, which read it themselves." if named else None
    state, own, cwd = common.STATE.resolve(), Path(work).resolve(), Path(call["cwd"] or work)
    asked = list(call["paths"]) or [str(cwd)]
    lists = json.loads((Path(work).parent / READS_FILE).read_text())  # without it nothing is known, so the call is refused
    hidden, opened = ([Path(p).expanduser().resolve() for p in lists[key]] for key in ("hidden", "opened"))
    if os.environ.get("TMPDIR"):  # the runner's hook has the session's own temp folder there
        opened.append(Path(os.environ["TMPDIR"]).resolve())
    if call["pattern"].startswith(("/", "~", "..")):
        asked.append(re.split(r"[*?\[{]", call["pattern"])[0])
    for name in asked:
        target = (cwd / Path(name).expanduser()).resolve()
        if call["kind"] in ("edit", "write") and ".git" in [part.lower() for part in (*Path(name).parts, *target.parts)]:
            return f"{name} is git's own: a file tool changes nothing there. Use `git`."
        if any(target.is_relative_to(p) for p in ("/proc", "/sys", "/dev")):
            return f"{name} shows this computer's programs, not the project: use the shell, which has its own."
        inside = target.is_relative_to(state) and not target.is_relative_to(own) and not (call["kind"] == "read" and target.is_relative_to(own.parent / briefing.FOLDER))
        if inside or (call["kind"] == "search" and state.is_relative_to(target)):
            return "the runner's state holds the sessions' GitHub logins: stay in your working copy."
        if any(target.is_relative_to(h) for h in hidden) and not any(target.is_relative_to(o) for o in opened) \
                or call["kind"] == "search" and any(h.is_relative_to(target) for h in hidden):
            return f"{name} is hidden from agent sessions (`[sandbox] deny_read`): stay in your working copy."
    return None


def cmd_login_guard(args):
    """Run by the coding agent before a tool call of an agent session. A fault refuses the call."""
    agent = connectors.agent(args.harness)
    try:
        reason = login_refusal(agent.read_call(sys.stdin.read()), args.work)
    except Exception as error:
        reason = f"the check of the GitHub login failed: {error}"
    if reason:
        agent.refuse(f"pulsar: {reason}")


READS_FILE = "reads.json"  # beside the working copy: what the file tools of the session may not read


def session_policy(config, work, agent):
    """What an agent session may reach, from `[sandbox]`. The connector makes its settings from it."""
    sandbox, cache = dict(config.get("sandbox", {})), str(work.parent / "cache")
    for key in ("allow_read", "allow_write"):  # the sync refuses these places already: this is the last look
        sandbox[key] = [p for p in sandbox.get(key, []) if not places.problem(p, key == "allow_write")]
    logins = [str(p) for a in connectors.AGENTS.values() for p in a.login_files()]
    owners = [Path(p).expanduser() for p in places.CACHES.values()]  # a config from before 0.2 opens them to every session
    opened = [p for p in sandbox.get("allow_write", []) if not any(Path(p).expanduser().is_relative_to(o) for o in owners)]
    if (work / ".git").is_dir():
        workcopy.hold_git(work)  # the sandbox can hold a file only when it is there: without it, git cannot run
    # Inside the runner's state, the session's own working copy and login stay readable, and so do
    # the runner itself (`pulsar issue`) and the note of who is trusted.
    own = [str(work), str(work.parent / common.LOGIN), str(work.parent / trust.SESSION_FILE), str(work.parent / "answers"), str(work.parent / briefing.FOLDER), cache, str(common.ME.parent)]
    if common.ME != common.INSTALLED:  # the plugin's own runner, by hand: its package is beside bin/, not in it
        own.append(str(common.ROOT / "pulsar_core"))
    hidden = list(dict.fromkeys(sandbox.get("deny_read", []) + places.hidden_paths() + logins))
    shown = list(dict.fromkeys(sandbox.get("allow_read", []) + own))
    # The Bash sandbox does not hold the file tools. `login-guard` holds them to the same lists.
    beside = agent.shared_temp()
    (work.parent / READS_FILE).write_text(json.dumps({"hidden": hidden + beside, "opened": shown + agent.own_files(work)}))
    return connectors.Policy(
        sandbox=bool(sandbox.get("bash_sandbox", True)), domains=sandbox.get("allowed_domains", []), allow_write=opened + [cache],
        deny_read=hidden, allow_read=shown,
        deny_write=workcopy.guarded_paths(work, config) + [str(work / ".git/commondir")] + [str(o) for o in owners if o.exists()],
        private=[f"{common.SECRETS}/", f"{common.STATE}/repos/", "~/.config/gh/", "~/.git-credentials", "~/.ssh/", *logins], guards=session_guards(work, agent))
