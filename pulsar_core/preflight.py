"""What must be true before a session starts. A start that is refused is recorded: no stop is silent."""
import contextlib
import os
import shutil
import subprocess
import sys

from . import accounts, common, connectors, disk, github_app, history, repositories, rights, routines, watch
from .bridge import page, statebox
from .connectors import ConnectorError


def preflight(routine):
    """What would make every session of this constellation fail, found before one is paid for:
    one line per problem. Cheap checks only; the setup command runs in each session."""
    if os.environ.get("PULSAR_PREFLIGHT") == "off":
        return []
    problems = []
    base = common.STATE / "repos" / routine["repo"] / "base"
    if subprocess.run(["git", "-C", str(base), "rev-parse", "HEAD"], capture_output=True).returncode != 0:
        problems.append(f"git cannot read the clone {base}")
    elif repositories.newer_files(base):
        problems.append(repositories.newer_files(base))
    config = {}
    try:
        config = repositories.config_of(base)
        problems += filter(None, [disk.disk_problem(config)])
    except (ValueError, SystemExit):
        pass  # the sync says what is wrong with the file
    asked = set()
    for step in routines.members(routine) if "agents" in routine else [routine]:  # one agent alone has no list
        step = routines.in_constellation(step, routine.get("constellation"))
        problem = harness_problem(step, config.get("budget", {}))
        if problem or step.get("harness", "") in asked:
            problems += filter(None, [problem])
            continue
        asked.add(step.get("harness", ""))
        agent = accounts.agent_of(step)
        if not shutil.which(agent.program):
            problems.append(f"`{agent.program}` is not on the PATH of this run")
            continue
        state = agent.state(accounts.account_dir(routine["repo"], agent), env=accounts.session_env(step), sandbox=config.get("sandbox", {}).get("bash_sandbox", True))
        problems += [] if state.ready else [f"{agent.name}: {state.reason}"]
    if not shutil.which("gh"):
        problems.append("`gh` is not on the PATH of this run")
    if not shutil.which("openssl"):
        problems.append("`openssl` is not on the PATH of this run: the agents' app signs with it")
    else:
        problems += github_app.app_problems(routine["repo"], routine["url"])
    problems += filter(None, [rights.open_to_workflows(routine["repo"], common.STATE / "repos" / routine["repo"] / "base")])
    if not problems:  # the last look can be days ago
        problems += filter(None, [watch.look(routine)[0] or watch.blind(routine["repo"])])
    return list(dict.fromkeys(problems or statebox.state_repo_reach(routine["repo"], routine["url"])))


def harness_problem(step, budget=None):
    """Why this step's coding agent may not run it, "" when it may. An agent whose connector does
    not hold every rule does not start: there is no weaker mode."""
    who = step.get("agent") or step["id"]
    try:
        agent = accounts.agent_of(step)
    except ConnectorError as error:
        return f"{who}: {error}"
    missing = connectors.missing(agent)
    if missing:
        return f"{who}: {agent.name} does not hold what pulsar needs: {'; '.join(missing)}"
    if step.get("model") and not agent.knows_model(step["model"]):
        return f"{who}: {agent.name} has no model '{step['model']}'"
    if step.get("effort") and step["effort"] not in agent.efforts():
        return f"{who}: {agent.name} has no effort '{step['effort']}', only {', '.join(agent.efforts()) or 'none'}"
    if budget and not agent.tells_cost:
        return f"{who}: {agent.name} does not tell what a session costs, so the repository's `[budget]` cannot hold"
    return ""


def refuse_start(routine, problems, outcome="preflight-failed"):
    """Record why a constellation did not start, or stopped in the middle (`outcome` "error"), where
    the page and `pulsar logs` show it. No stop is silent."""
    history.record_stop(routine, problems, outcome)
    page.publish_state(routine["repo"])
    said = "did not start" if outcome == "preflight-failed" else "stopped"
    for problem in problems:
        print(f"{'not started' if outcome == 'preflight-failed' else said}: {problem}", file=sys.stderr)


@contextlib.contextmanager
def told(routine):
    """What goes wrong inside is recorded and told, with its reason, before the run ends."""
    try:
        yield
    except (Exception, SystemExit) as error:  # noqa: BLE001 - told, and raised again
        if not (isinstance(error, SystemExit) and not isinstance(error.code, str)):  # a number: a normal end, or the system's stop
            history.active_file(routine["id"]).unlink(missing_ok=True)
            refuse_start(routine, [common.first_line(error)[:400]], "error")
        elif isinstance(error, SystemExit) and (error.code or 0) >= 128:  # SIGTERM: a few seconds are left, enough for a record
            history.active_file(routine["id"]).unlink(missing_ok=True)
            history.record_stop(routine, [history.ENDED_OUTSIDE], "error")
        raise
