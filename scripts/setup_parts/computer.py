"""The gates of this computer: the tools, the login for GitHub, the sandbox, the runner, the agents' account, the timers after a logout."""
import shutil
import tempfile
from contextlib import redirect_stdout, suppress
from io import StringIO
from pathlib import Path

from pulsar_core import accounts, common, connectors, doctor, github_app, installing, package

from . import facts
from .steps import NoPlan, Stop, offer, run, the_agent

PACKAGES = {"bwrap": "bubblewrap", "socat": "socat", "openssl": "openssl", "git": "git", "gh": "gh"}
APPARMOR = """sudo tee /etc/apparmor.d/bwrap > /dev/null <<'END'
abi <abi/4.0>,
include <tunables/global>

profile bwrap /usr/bin/bwrap flags=(unconfined) {
  userns,
  include if exists <local/bwrap>
}
END
sudo systemctl reload apparmor"""


def lacks_packages(*tools):
    missing = [PACKAGES[t] for t in tools if t in PACKAGES and not shutil.which(t)]
    if missing:
        raise Stop(f"this computer lacks {', '.join(missing)}", "you",
                   ["sudo", "apt", "install", "-y", *missing] if shutil.which("apt") else [])


def lacks_github_login():
    if shutil.which("gh") and run("gh", "auth", "status", "-h", "github.com").returncode != 0:
        raise Stop("this computer has no login for GitHub", "you", ["gh", "auth", "login", "-h", "github.com", "-p", "https", "-w", "-s", "workflow"])


def prepare():
    """Before the plan: the tools and the GitHub login without which there is no plan."""
    for need in (lambda: lacks_packages(*PACKAGES), lacks_github_login):
        try:
            need()
        except Stop as stop:
            offer(stop)


def gate_tools(s):
    agent = the_agent()
    tools = ["git", "gh", *agent.sandbox_tools, "openssl"]
    lacks_packages(*tools)
    if not shutil.which(agent.program):
        raise Stop(f"{agent.name} is not installed", "you", agent.install_command())
    hidden = [] if s.installed() else facts.hidden_tools(s.record["answers"])
    if hidden:
        raise Stop(f"the sandbox hides {', '.join(hidden)}, which a check needs", "you",
                   ["sudo", "install", "-m", "755", *(str(Path(h).expanduser().resolve()) for h in hidden), "/usr/local/bin/"])
    return ", ".join([agent.program, *tools])


def gate_github(s):
    lacks_github_login()
    try:
        about = s.api() or {}
    except (RuntimeError, OSError) as error:
        raise Stop(f"{common.first_line(error)[:300]}. Run: gh auth login", "you") from None
    if not (about.get("permissions") or {}).get("admin"):
        raise Stop(f"your GitHub login is no administrator of {s.owner}/{s.name}, so it cannot protect a branch. "
                   "Log in as one: gh auth login", "you")
    scopes = doctor.gh_scopes()
    if scopes is not None and "workflow" not in scopes:
        raise Stop("your GitHub login cannot push a workflow file", "you", ["gh", "auth", "refresh", "-h", "github.com", "-s", "workflow"])
    with tempfile.TemporaryDirectory() as probe:
        s.git("init", "-q", probe)
        s.git("-C", probe, "remote", "add", "origin", f"https://github.com/{s.owner}/{s.name}.git")
        try:
            github_app.straight(probe, s.owner, s.name)
        except github_app.AppError as error:
            raise Stop(str(error), "you") from None
    with suppress(NoPlan):  # there pulsar holds the branch, with the app
        s.protection(s.default())
    return f"administrator of {s.owner}/{s.name}"


def gate_sandbox(_s):
    problem = the_agent().sandbox_problem()
    if problem:
        if not Path("/etc/apparmor.d").is_dir():
            raise Stop(f"bubblewrap cannot make a sandbox: {problem}", "you")
        raise Stop(f"bubblewrap cannot make a sandbox: {problem}. This allows it, for bubblewrap alone", "you", ["bash", "-c", APPARMOR])
    return "bubblewrap makes one"


def gate_runner(_s):
    if not common.INSTALLED.is_file():
        raise Stop("the runner is not installed")
    if not package.same(common.INSTALLED, common.RUNNER):
        raise Stop(f"{common.INSTALLED} is version {installing.file_version(common.INSTALLED) or 'unknown'}, and the plugin is {common.VERSION}")
    return f"{common.VERSION}, {common.INSTALLED}"


def do_runner(_s):
    have = installing.file_version(common.INSTALLED)
    if have and common.version_key(have) > common.version_key(common.VERSION):
        raise Stop(f"the runner on this computer is {have}, newer than this plugin ({common.VERSION}). Update the plugin", "you")
    if have == common.VERSION:
        raise Stop(f"{common.INSTALLED} has the plugin's version and other content: somebody changed it. To replace it, "
                   f"run in a terminal: {common.RUNNER} install", "you")
    with redirect_stdout(StringIO()):
        installing.cmd_install(None)


def gate_account(s):
    want = Path(s.record["answers"]["account"]).expanduser()
    if not s.record.get("ready"):  # later the person may move it with `pulsar account`
        if not accounts.account_file(s.repo).is_file() or accounts.account_dir(s.repo).resolve() != want.resolve():
            raise Stop(f"the sessions do not use {want} yet")
    folder = accounts.account_dir(s.repo)
    agent = the_agent()
    if not agent.logged_in(folder):
        raise Stop(f"no login in {folder}", "you", agent.login_command(folder))
    state = agent.state(folder, sandbox=False)  # the sandbox has its own gate
    if not state.ready:
        raise Stop(state.reason, "you")
    return str(folder)


def do_account(s):
    if not s.record.get("ready"):
        accounts.set_account(s.repo, Path(s.record["answers"]["account"]).expanduser())


def gate_linger(_s):
    timer = connectors.timer()
    if not timer.outlives_login():
        raise Stop(f"the timers stop when you log out. In a terminal, {timer.outlive_step}", "you")
    return "the timers run while you are logged out"
