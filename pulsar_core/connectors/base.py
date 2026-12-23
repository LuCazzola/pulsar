"""The interface between pulsar's core and what it runs on. The core knows no coding agent and no
operating system: it calls the methods below and nothing else. docs/connectors.md says how to
write a connector, and tests/test_connectors.py holds what each must pass."""
from dataclasses import dataclass, field
from pathlib import Path

# What must hold before the runner starts a session. A connector names in `holds` those that its
# coding agent holds by software, on every session, with no way for the model to leave them.
GUARANTEES = {
    "sandbox": "commands run in a sandbox that hides and write-protects the paths it is given",
    "network": "commands reach only the listed hosts, and no tool of a session goes around the list",
    "guards": "pulsar's guards see each tool call before it runs, and can refuse it",
    "subscription": "sessions run on the person's subscription, never on API billing",
}


TOP = "\x02"  # stands for the top of the working copy in a command of `started_commands`: no command holds this sign


class ConnectorError(Exception):
    """What a connector cannot do, in one sentence for the person, with the fix."""


class TimedOut(Exception):
    """The session reached its limit of time and was stopped."""


@dataclass
class State:
    """What a connector found on this computer. `installed` and `configured` are both measured; it
    is `ready` when both are true. `why_not` names the first thing that is missing, and `fix` the
    one step that repairs it. `unchecked` lists what could not be measured."""
    installed: bool
    version: str = ""
    configured: bool = False
    why_not: str = ""
    fix: str = ""
    unchecked: list = field(default_factory=list)

    @property
    def ready(self):
        return self.installed and self.configured

    @property
    def reason(self):
        return "" if self.ready else f"{self.why_not}. {self.fix}".strip()


@dataclass
class Policy:
    """What a session may reach. Paths are absolute or start with `~/`; one that ends in `/` is a folder."""
    sandbox: bool = True
    domains: list = field(default_factory=list)      # the only hosts that commands reach
    allow_write: list = field(default_factory=list)  # for commands
    deny_read: list = field(default_factory=list)
    allow_read: list = field(default_factory=list)   # opened again inside `deny_read`
    deny_write: list = field(default_factory=list)
    private: list = field(default_factory=list)      # no tool reads or edits these, sandboxed or not
    guards: list = field(default_factory=list)       # Guard, each called before a tool call


@dataclass
class Guard:
    """A command that is called before each tool call of one of `kinds`, with the call on stdin. It
    reads it with the connector's `read_call`, and refuses with `refuse`. A guard that cannot
    decide refuses, and a guard that does not run must stop the call."""
    command: list
    kinds: tuple     # of "read", "edit", "write", "search", "command", "subagent", or "other": it then sees every call


@dataclass
class Session:
    prompt: str
    work: Path                 # the folder it runs in
    env: dict                  # from the core; the connector adds its own and cleans it (`environment`)
    account: Path
    id: str = ""               # a UUID that the core chose, or the id of the session to go on with
    resume: bool = False
    name: str = ""
    model: str = ""            # "" is the coding agent's own default
    effort: str = ""
    policy: Policy = None      # None: a small session of the runner itself, with no text of others
    limit: float = None        # seconds
    command_minutes: int = 0   # how long one shell command may take; 0 keeps the default
    errors: Path = None        # the file for the coding agent's own messages
    read_only: bool = False    # it can read files and search them, and has no other tool; no settings file adds one


@dataclass
class Result:
    started: bool              # False: there was no session at all, and `error` says why
    failed: bool = False
    text: str = ""             # the last message
    error: str = ""
    session_id: str = ""
    cost_usd: float = None     # None when the coding agent does not tell it
    cut: str = ""              # why a session that reports no fault did not end its work
    limit: bool = False        # the subscription's usage limit is reached: waiting helps
    exit_code: int = 0
    raw: str = ""


class Agent:
    """A coding agent. One module in this folder with `CONNECTOR = <a subclass>()` adds one."""
    id = ""                    # as in `harness = "<id>"`
    name = ""
    program = ""               # its command
    holds = frozenset()        # of GUARANTEES
    tells_cost = False         # whether `Result.cost_usd` is set: a budget needs it
    small_model = ""           # for the runner's own short checks
    shell_tool = "your shell"  # how a prompt names the tool that runs commands
    account_word = "account"
    sandbox_tools = ()         # programs that its sandbox needs
    branch_prefixes = ()       # work branches that it names by itself
    started_files = ()         # files of a repository that name programs which it starts outside its sandbox
    started_folders = ()       # folders that hold such files, whole
    top_word = "."             # how the repository's own files write the top of the working copy
    context_files = ()         # files, in the folder of a file that it reads and in each one above, whose text it takes by itself

    # what is here
    def state(self, account, env=None, sandbox=True):
        """State of this coding agent with `account`, in the environment `env` (this process's own by
        default). `sandbox` False leaves out what only the sandbox needs. No paid call."""
        raise NotImplementedError

    def models(self, account):
        """[(id, name, checked)] that a person can choose. `checked` is False when only a paid
        call could tell that this login may use it."""
        raise NotImplementedError

    def efforts(self):
        """The efforts, lowest first; [] when it has none."""
        raise NotImplementedError

    def knows_model(self, model):
        raise NotImplementedError

    def model_name(self, model):
        """A readable name for a model that this coding agent knows, also one that `models` leaves out."""
        return model

    def model_for(self, model):
        """A model of this coding agent, to go on with after a change of coding agent."""
        raise NotImplementedError

    # accounts
    def default_account(self):
        raise NotImplementedError

    def session_account(self):
        """The account of the terminal or session that runs this command."""
        return self.default_account()

    def accounts(self):
        """Every account folder on this computer that holds a login."""
        raise NotImplementedError

    def login_files(self):
        """The files on this computer that hold a login of it. No session reads them."""
        return []

    def own_files(self, work):
        """The folders where it keeps what a session in `work` reads again, such as a long result."""
        return []

    def started_commands(self, work, folders=()):
        """The shell commands that the repository in `work` makes this agent start outside its sandbox, such as
        hooks, but those that pulsar itself ships. The top of the working copy is `TOP` in them, not a variable
        of the agent. A file whose commands cannot be read gives a text that says so. `folders`: its
        `started_folders` that also lie lower in the repository, as paths from the top."""
        return []

    def shared_temp(self):
        """The temp folders where other sessions, the person's too, keep what they work on: hidden from a session."""
        return []

    def private_folders(self):
        """Every folder that can hold its logins: setup opens none of them to a session."""
        return [self.default_account()]

    def account_name(self, account):
        """A short name with no path in it: it leaves this computer."""
        raise NotImplementedError

    def logged_in(self, account):
        raise NotImplementedError

    def login_step(self, account):
        """How the person logs in, as one step."""
        raise NotImplementedError

    # What the setup offers to run in the person's terminal, after a yes to each. [] when there is none.
    def install_command(self):
        """The command that installs this coding agent."""
        return []

    def login_command(self, account):
        """The command that logs in with `account`, and ends after it."""
        return []

    def skill_commands(self):
        """The commands that give this coding agent pulsar's skills. They teach; nothing depends on them."""
        return []

    def account_env(self, account):
        """The variables that make a process use `account`."""
        return {}

    # sessions
    def environment(self, env, account):
        """`env` for a process that acts for `account`: with no variable that leads to API billing."""
        raise NotImplementedError

    def run(self, session):
        """Run or resume one session to its end. Returns a Result, or raises TimedOut."""
        raise NotImplementedError

    # pulsar's guards
    def read_call(self, text):
        """The tool call that a guard gets on stdin, as {"kind", "cwd", "command", "paths", "content",
        "pattern", "model", "effort", "fork"}. `kind` is one of Guard.kinds. "plain" is a tool that
        reaches nothing, such as a list of tasks. "other" is a tool that the connector does not know."""
        raise NotImplementedError

    def refuse(self, reason):
        """End this guard's process so that the call does not run and the model reads `reason`."""
        raise NotImplementedError

    def repository_guard(self, read):
        """What is wrong with the guard hook that the repository carries, "" when it covers every
        tool. `read(path)` gives a file of the default branch, or None."""
        return ""

    # smaller things, with an answer for a coding agent that does not have them

    def guard_note(self, read):
        """What the person should know of a guard that works and has a newer form, or ""."""
        return ""

    def sandbox_problem(self):
        """Why its sandbox cannot work on this computer, or ""."""
        return ""

    def in_session(self):
        """Whether this process runs inside a session, where a secret must not be typed."""
        return False

    def own_folder(self, folder):
        """Whether a folder of the PATH belongs to one session or one version, and will go away."""
        return False

    def plugin_copies(self):
        """The `bin/pulsar` of each pulsar plugin that it keeps."""
        return []


class Timer:
    """What starts pulsar at a time, and lets a long run go on without a terminal. Names are the
    runner's ids; the connector keeps its own files under names that start with `pulsar-`."""
    id = ""
    name = ""
    start_folders = ()         # folders under the home folder whose files it starts: no session writes there

    def state(self):
        raise NotImplementedError

    def schedule_problem(self, schedule):
        """Why `schedule` cannot be used, or "". The form is that of systemd calendar events."""
        raise NotImplementedError

    def install(self, name, command, env, schedule, enabled=True, exact=False, hours=0):
        """Make what starts `command`, and its timer when there is a schedule. It replaces an older one.
        `exact`: it starts within seconds of its time, and a start that was missed is not made up for.
        `hours`: it is stopped after so many, 0 for never."""
        raise NotImplementedError

    def remove(self, name):
        raise NotImplementedError

    def has(self, name):
        """Whether `name` has a timer."""
        raise NotImplementedError

    def next_start(self, name):
        """When the timer fires next, "" when it is not known."""
        raise NotImplementedError

    def start_detached(self, name, command, env):
        """Start `command` now, so that it outlives this process and its terminal."""
        raise NotImplementedError

    def running(self, name):
        """Whether the job or the detached run `name` runs now."""
        raise NotImplementedError

    def outlives_login(self):
        """Whether timers run while the person is logged out."""
        return True

    def let_outlive_login(self):
        pass

    outlive_step = ""  # how the person allows that by hand
