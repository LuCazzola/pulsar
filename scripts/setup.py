"""pulsar setup: the part of the setup that must not go wrong, as a program.

`pulsar_core/installing.py` loads this file for `pulsar setup`. It stays in the plugin, beside the templates it
installs: a scheduled run never needs it.

  pulsar setup                         in a terminal: show the plan, ask for one yes, do it to the end
  pulsar setup plan [--answers FILE]   check the answers, print the exact changes and the plan's number
  pulsar setup apply --plan N          do that plan, after the person's yes
  pulsar setup apply                   go on where it stopped; no new yes
  pulsar setup status                  measure every gate; changes nothing in the repository or on GitHub

A gate is one thing that must be true. Its check measures the real state each time, so a gate
passes because it is so, never because somebody said it. `apply` goes through the gates in
order, does what is missing, and leaves what depends on a gate that does not pass. The answers
file holds only what differs from the plan of `pulsar setup plan`.
"""
import argparse
import datetime as dt
import fcntl
import hashlib
import importlib.util
import json
import os
import re
import shlex
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import tomllib
import zoneinfo
from contextlib import contextmanager, redirect_stdout, suppress
from functools import cached_property
from io import StringIO
from pathlib import Path

from pulsar_core import (
    accounts, common, connectors, consent, doctor, files, github_app, installing, newapp, package, paint,
    places, repositories, rights, routines, settings, states, sync, terminal, trust, workcopy,
)
from pulsar_core.bridge import page
from pulsar_core.bridge.plain import line_of
from pulsar_core.consent import clean

PLUGIN = Path(__file__).resolve().parents[1]
TEMPLATES = PLUGIN / "templates"
BRANCH = "pulsar-init"
CONFIG = ".skills/pulsar/config.toml"

_spec = importlib.util.spec_from_file_location("pulsar_compare", PLUGIN / "scripts/compare.py")
compare = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(compare)

WAIT_SECONDS = float(os.environ.get("PULSAR_SETUP_WAIT") or 12 * 3600)  # for the merge
LOOK_SECONDS = float(os.environ.get("PULSAR_SETUP_LOOK") or 30)
ASKED_SECONDS = 3600  # how long a question shown by the plugin's hook counts for its plan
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


class Stop(Exception):
    """A gate that cannot pass now. `who` is "you" when only the person can go on: with `command`, by
    running it, and in a terminal the setup offers that."""
    def __init__(self, why, who="FAIL", command=()):
        text = shown(command) if command else ""
        super().__init__(f"{why}. Run in a terminal:" + ("\n" if "\n" in text else " ") + text if text else why)
        self.why, self.who, self.command = why, who, command


class NoPlan(Stop):
    """GitHub has no branch protection for this repository."""


def run(*args, cwd=None):
    """A program whose output nobody sees, so it finds nobody to ask either."""
    return subprocess.run([str(a) for a in args], cwd=cwd, stdin=subprocess.DEVNULL, capture_output=True, text=True)


def shown(command):
    return command[-1] if command[:2] == ["bash", "-c"] else shlex.join(map(str, command))


def offer(stop):
    """Run the person's command: shown first, after a yes, in their own terminal, where it can ask for a
    password or a code. False when there is none, nobody is there, or the answer is no."""
    if not stop.command or not terminal.at_terminal():
        return False
    print(f"\n{stop.why[0].upper()}{stop.why[1:]}:\n\n{shown(stop.command)}\n", flush=True)
    if not terminal.says_yes("Run it now?"):
        return False
    subprocess.run([str(c) for c in stop.command])
    there = str(Path.home() / ".local/bin")  # where an installer puts a program, and this process may not look yet
    if there not in os.environ.get("PATH", "").split(os.pathsep):
        os.environ["PATH"] = f"{os.environ.get('PATH', '')}{os.pathsep}{there}"
    return True


def last_line(result):
    return ((result.stderr.strip() or result.stdout.strip()).splitlines() or ["no answer"])[-1][:200]


def first_line(error):
    return (str(error).splitlines() or [type(error).__name__])[0][:300]


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


# --- this computer ---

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


def the_agent():
    """The coding agent that a new setup uses. `pulsar set <constellation>.<agent>.harness` changes it later."""
    return connectors.agent()


def time_zone():
    link = os.path.realpath("/etc/localtime")
    return link.split("/zoneinfo/")[-1] if "/zoneinfo/" in link else "UTC"


# --- what the repository says ---------------------------------------------------------------

CHECK = re.compile(r"\b(?:(?P<test>pytest|tox|nox|vitest|jest|cargo test|go test|make (?:test|check)|(?:npm|pnpm|yarn)(?: run)? test)"
                   r"|(?P<lint>ruff|flake8|eslint|cargo clippy|cargo fmt|go vet|make lint|(?:npm|pnpm|yarn)(?: run)? lint)"
                   r"|(?P<types>mypy|pyright|tsc|(?:npm|pnpm|yarn)(?: run)? (?:typecheck|type-check))"
                   r"|(?P<build>cargo build|go build|make build|(?:npm|pnpm|yarn)(?: run)? build))\b")
INSTALLS = re.compile(r"\b(pip3?|uv pip|uv tool|npm|pnpm|yarn|apt(-get)?|brew) (install|add|ci)\b")


def ci_commands(root):
    """(name, command, file) for each check command of the CI workflows. It reads `run:` lines, not
    the whole of YAML: what it misses, the skill or the person adds."""
    found = []
    for path in sorted((root / ".github/workflows").glob("*.y*ml")):
        if path.name == "pulsar-owner.yml":
            continue
        lines, i = path.read_text(errors="replace").splitlines(), 0
        while i < len(lines):
            match = re.match(r"^(\s*)(?:- +)?run:\s*(.*)$", lines[i])
            i += 1
            if not match:
                continue
            block = [match.group(2).strip()]
            if block[0][:1] in ("|", ">"):
                block = []
                while i < len(lines) and (not lines[i].strip() or len(lines[i]) - len(lines[i].lstrip()) > len(match.group(1))):
                    block.append(lines[i].strip())
                    i += 1
            for command in block:
                kind = CHECK.search(command)
                if kind and "${{" not in command and not command.endswith("\\") and not INSTALLS.search(command):
                    found.append((kind.lastgroup, command.strip("\"'") if command[:1] in "\"'" else command, path.name))
    return found


def named(commands):
    """Commands under the names test, test-2, lint...; the same command once."""
    out = {}
    for kind, command in commands:
        if command in out.values():
            continue
        names = [kind] + [f"{kind}-{n}" for n in range(2, 50)]
        out[next(n for n in names if n not in out)] = command
    return out


def ecosystem(root):
    """What the manifests say: the checks, the setup command, the hosts, and the folders to read."""
    checks, setups, hosts, reads, sources = [], [], [], [], []
    def text(*names):
        return "".join((root / name).read_text(errors="replace") for name in names if (root / name).is_file())
    def found(source, setup, its_hosts, its_checks):
        sources.append(source)
        setups.append(setup)
        hosts.extend(its_hosts)
        checks.extend(its_checks)
    project, needs = text("pyproject.toml"), text("requirements.txt", "requirements-dev.txt")
    before = ""  # what comes before a Python tool
    if project or needs or text("setup.py"):
        if text("uv.lock"):
            before, setup = "uv run ", "uv sync --locked"
            reads += [p for p in ("~/.local/share/uv/python",) if Path(p).expanduser().is_dir()]
        elif text("poetry.lock"):
            before, setup = "poetry run ", "poetry install"
        else:
            wants = [f"-r {n}" for n in ("requirements.txt", "requirements-dev.txt") if text(n)]
            if not wants or "[build-system]" in project:
                extra = next((e for e in ("dev", "test", "tests") if re.search(rf"(?m)^{e}\s*=", project)), "")
                wants.append(f"-e '.[{extra}]'" if extra else "-e .")
            tools = [t for t in ("pytest", "ruff") if t in project + needs or (t == "pytest" and (root / "tests").is_dir())]
            before = VENV
            setup = "python3 -m venv .venv && echo .venv >> .git/info/exclude && .venv/bin/pip install -q " + " ".join(wants + tools)
        found("the Python manifest", setup, ["pypi.org", "files.pythonhosted.org"], [])
        if "pytest" in project + needs or (root / "pytest.ini").is_file() or list(root.glob("tests/test_*.py")):
            checks.append(("test", before + "pytest -q"))
        if "ruff" in project + needs or (root / "ruff.toml").is_file():
            checks.append(("lint", before + "ruff check"))
    if text("package.json"):
        try:
            scripts = json.loads(text("package.json")).get("scripts", {})
        except ValueError:
            scripts = {}
        tool = "pnpm" if text("pnpm-lock.yaml") else "yarn" if text("yarn.lock") else "npm"
        setup = f"{tool} install --frozen-lockfile" if tool != "npm" else "npm ci" if text("package-lock.json") else "npm install"
        found("package.json", setup, ["registry.yarnpkg.com" if tool == "yarn" else "registry.npmjs.org"],
              [(kind, f"{tool} run {name}") for name, kind in (("test", "test"), ("lint", "lint"), ("typecheck", "types"), ("build", "build"))
               if name in scripts and "no test specified" not in scripts[name]])
    if text("Cargo.toml"):
        found("Cargo.toml", "cargo fetch", ["index.crates.io", "static.crates.io"], [("test", "cargo test")])
    if text("go.mod"):
        found("go.mod", "go mod download", ["proxy.golang.org", "sum.golang.org"], [("test", "go test ./..."), ("lint", "go vet ./...")])
    target = next((name for name in ("test", "check") if re.search(rf"(?m)^{name}:", text("Makefile"))), "")
    if target and not checks:
        checks.append(("test", f"make {target}"))
        sources.append("the Makefile")
    return {"checks": checks, "setup": " && ".join(setups), "hosts": hosts, "reads": reads,
            "venv": before == VENV, "source": " and ".join(sources)}


VENV = ".venv/bin/"
BUILTINS = {"cd", "test", "[", "export", "set", "true", "false", "echo", "source", ".", "(", "{", "!", "if", "for", "command"}
# Installed language versions under the home folder that a check only reads.
TOOL_HOMES = (".nvm", ".pyenv", ".rustup", ".volta", ".bun", ".deno", "miniconda3", "anaconda3")


def first_word(command):
    """The program a command starts, or "" when that cannot be read."""
    try:
        words = shlex.split(command)
    except ValueError:
        return ""
    words = [w for w in words if not re.fullmatch(r"[A-Za-z_]\w*=.*", w)]
    return "" if not words or words[0] in BUILTINS or "$" in words[0] else words[0]


def tool_in_home(tool):
    """Where a program lies, as `~/...`, when it is under the home folder; else ""."""
    path = shutil.which(tool) if tool and "/" not in tool else None
    home = str(Path.home())
    return "~" + path[len(home):] if path and path.startswith(home + "/") else ""


PROTECT = ("CODEOWNERS", ".github/CODEOWNERS", "pytest.ini", "tox.ini", "ruff.toml", ".ruff.toml", "mypy.ini", ".flake8",
           ".eslintrc.json", ".eslintrc.js", "eslint.config.js", "eslint.config.mjs", "jest.config.js", "vitest.config.ts",
           ".pre-commit-config.yaml", "clippy.toml", "rustfmt.toml", ".golangci.yml")


def constellations():
    """Name -> schedule of each shipped constellation; "" runs by hand only."""
    return {p.stem: tomllib.loads(p.read_text()).get("schedule", "")
            for p in sorted((TEMPLATES / "pulsar/constellations").glob("*.toml"))}


def hidden_tools(answers):
    """The programs of the checks that the sandbox hides: their folder may not be opened."""
    if "~" not in answers["sandbox"]["deny_read"]:
        return []
    return sorted({where for c in answers["checks"].values() for where in [tool_in_home(first_word(c))]
                   if where and installing.opens_tools(os.path.dirname(where))})


NOTHING = "nothing found"
SECTIONS = ("checks", "environment", "sandbox", "protect", "review", "trust", "ci")  # answers that are parts of config.toml
UNSET = {"setup_roles": ["code", "review"], "scope": "agents"}  # what a missing line of config.toml means, when that is not empty


# --- the setup of one repository ---------------------------------------------------------------

class Setup:
    def __init__(self, path):
        top = run("git", "rev-parse", "--show-toplevel", cwd=path)
        if top.returncode != 0:
            common.die(f"{path} is not in a git repository. Make one with a GitHub remote, then run this again")
        self.root = Path(top.stdout.strip())
        self.url = run("git", "config", "--get", "remote.origin.url", cwd=self.root).stdout.strip()
        self.owner, self.name = common.github_name(self.url)
        if not self.owner:
            common.die(f"the remote `origin` must be on GitHub, and it is {self.url or 'not set'}")
        self.repo = routines.repo_slug(self.url)
        self.folder = common.STATE / "setup"
        self.record_file = self.folder / f"{self.repo}.json"
        try:
            self.record = json.loads(self.record_file.read_text())
        except (OSError, ValueError):
            self.record = {}
        self.base = None

    # what is read

    def git(self, *args, cwd=None):
        return run("git", *args, cwd=cwd or self.root)

    def api(self, path="", method="GET", data=None):
        return repositories.gh(self.root, f"repos/{self.owner}/{self.name}/{path}".rstrip("/"), method, data)

    def fetch(self):
        """The runner's own clone, with the default branch as it is on GitHub now."""
        if self.base is None:
            self.base = repositories.base_clone(self.repo, self.url)
        return self.base

    @cached_property
    def empty(self):
        """No branch on GitHub, and no commit here."""
        there = self.git("ls-remote", "--heads", "origin")
        if there.returncode != 0 or there.stdout.strip():
            return False
        if self.git("rev-parse", "--verify", "-q", "HEAD").returncode == 0:
            common.die("the repository is empty on GitHub, and it has commits here. Push them, then run this again: git push -u origin HEAD")
        return True

    def first_commit(self):
        """After the yes: a commit with no file, so nothing of the person's goes out unseen."""
        if not self.empty:
            return
        branch = self.default()
        tree = run("git", "hash-object", "-t", "tree", "-w", "/dev/null", cwd=self.root).stdout.strip()
        made = self.git("commit-tree", tree, "-m", "chore: start the repository")
        done = made if made.returncode else self.git("push", "-q", "origin", f"{made.stdout.strip()}:refs/heads/{branch}")
        if done.returncode != 0:
            common.die(f"the first commit did not go out: {last_line(done)}")
        self.git("fetch", "-q", "origin")
        self.git("update-ref", f"refs/heads/{branch}", made.stdout.strip())
        self.empty = False

    def default(self):
        return self.branch() if self.empty else repositories.default_branch(self.fetch())

    def branch(self):
        return self.git("symbolic-ref", "--short", "-q", "HEAD").stdout.strip()

    def merged_config(self):
        """config.toml on the default branch, or {}."""
        if self.empty:
            return {}
        try:
            return tomllib.loads(repositories.read_at_default(self.fetch(), CONFIG) or "")
        except ValueError:
            return {}

    def installed(self):
        """The setup's files are on the default branch: nothing in the repository is left to do."""
        return bool(self.merged_config().get("sandbox", {}).get("verified"))

    def constellations(self):
        """Name -> schedule of each constellation on the default branch, the repository's own too."""
        names = common.sh("git", "ls-tree", "--name-only", f"refs/remotes/origin/{self.default()}", ".skills/pulsar/constellations/", cwd=self.fetch()).splitlines()
        return {Path(n).stem: tomllib.loads(repositories.read_at_default(self.base, n)).get("schedule", "") for n in names if n.endswith(".toml")}

    def on_branch(self, path):
        """A file as committed on `pulsar-init`, or None."""
        shown = self.git("show", f"refs/heads/{BRANCH}:{path}")
        return shown.stdout if shown.returncode == 0 else None

    def read(self, path):
        """An installed file where it now lives: the default branch, the checkout on `pulsar-init`,
        or that branch's last commit when the person works on another one."""
        if self.installed():
            return repositories.read_at_default(self.base, path)
        if self.branch() == BRANCH:
            file = self.root / path
            return file.read_text() if file.is_file() else None
        return self.on_branch(path)

    def config(self):
        try:
            return tomllib.loads(self.read(CONFIG) or "")
        except ValueError as error:
            raise Stop(f"{CONFIG} is not valid TOML: {error}. Correct it, or delete it and run this again") from None

    def save(self, **changes):
        self.record.update(changes)
        self.folder.mkdir(parents=True, exist_ok=True)
        files.write_whole(self.record_file, json.dumps(self.record, indent=1) + "\n")

    def refuse_old(self):
        """An install of another version is an update, which this program does not do."""
        if (self.root / ".pulsar").is_dir():
            common.die("this repository has an old `.pulsar/` folder. `/pulsar:init` moves it: this is an update, not a setup")
        have = self.merged_config().get("version")
        if have and common.version_key(have) > common.version_key(common.VERSION):
            common.die(f"the repository's pulsar files are version {have} and this program is {common.VERSION}: update the plugin")
        unfinished = self.record.get("answers") and not self.record.get("ready")
        if have and common.version_key(have) < common.version_key(common.VERSION) and not unfinished:
            common.die(f"pulsar {have} is installed here, and this is {common.VERSION}. `/pulsar:init` updates it; setup changes nothing")

    # the proposal

    def protection(self, branch):
        """GitHub's answer for a branch, None when it has no protection; NoPlan when it cannot have one."""
        try:
            return self.api(f"branches/{branch}/protection")
        except RuntimeError as error:
            said = str(error)
            if "not protected" in said.lower() or ("404" in said and "Upgrade" not in said):
                return None
            if "Upgrade" in said:
                raise NoPlan("GitHub gives no branch protection to a private repository on a free plan. With their own GitHub App "
                             "the agents cannot write code by themselves, and pulsar holds the branches. "
                             "Or make the repository public, or use a paid plan", "you") from None
            raise Stop(f"GitHub did not give the protection of {branch}: {first_line(error)}") from None

    @property
    def azimuth(self):
        return (self.root / ".skills/azimuth/azimuth.toml").is_file()

    def propose(self, about):
        """Every value of the setup with a good default, and where those come from that could be wrong."""
        eco, ci, sources = ecosystem(self.root), ci_commands(self.root), {}
        if self.azimuth:
            checks, sources["checks"] = {}, "azimuth's own check command"
        elif ci:
            checks = named([(kind, command) for kind, command, _ in ci])
            if eco["venv"]:  # the CI has its tools on the PATH; here they are in the environment the setup makes
                checks = {k: re.sub(r"^(python3? |pytest|ruff|mypy|flake8|pyright)", r".venv/bin/\1", c) for k, c in checks.items()}
            sources["checks"] = "the CI: " + ", ".join(sorted({f for _, _, f in ci}))
        elif eco["checks"]:
            checks, sources["checks"] = named(eco["checks"]), eco["source"]
        else:
            checks, sources["checks"] = {"whitespace": "git show --check --format= HEAD"}, NOTHING
        sources["environment"] = eco["source"] or "nothing to build"
        reads = ["~/.gitconfig"] + [p for p in ("~/.config/git",) if Path(p).expanduser().exists()] + eco["reads"]
        for command in [*checks.values(), eco["setup"]]:
            where = tool_in_home(first_word(command))
            if where and not installing.opens_tools(os.path.dirname(where)):
                top = where.split("/")[1]
                reads.append(f"~/{top}" if top in TOOL_HOMES else os.path.dirname(where))
        reads = [r for r in dict.fromkeys(reads) if not installing.opens_tools(r)]
        account = accounts.account_file(self.repo)
        if account.is_file():
            told = account.read_text().strip()
            account = str(the_agent().default_account()) if told == "default" else told
            sources["account"] = "set with `pulsar account`"
        else:
            here, ready = the_agent().session_account(), the_agent().accounts()
            account = str(here if here in ready or not ready else ready[0])
            sources["account"] = "this session's account" if Path(account) == here else "an account with a login; this session's has none"
        people = []
        if (about.get("owner") or {}).get("type") == "Organization":
            me = json.loads(run("gh", "api", "user").stdout or "{}").get("login")
            people = [me] if me else []
        answers = {
            "checks": checks,
            "environment": {"setup": eco["setup"], "setup_roles": ["code", "review"]},
            "sandbox": {"allowed_domains": list(dict.fromkeys(["github.com", "api.github.com"] + eco["hosts"])),
                        "deny_read": ["~"], "allow_read": reads, "allow_write": []},
            "protect": {"paths": ([".github/workflows/"] if (self.root / ".github/workflows").is_dir() else [])
                        + [p for p in PROTECT if (self.root / p).is_file()]},
            "review": {"scope": "agents"},
            "trust": {"people": people, "control": []},
            "ci": {"runs_checks": False},
            "second_person": self.pushers() > 1,
            "timezone": time_zone(),
            "schedules": constellations(),
            "account": account,
        }
        return answers, sources

    def pushers(self):
        """How many people can push to the repository, 1 when GitHub does not say."""
        try:
            return len(doctor.who_pushes(self.api("collaborators?per_page=100")))
        except (RuntimeError, OSError, TypeError, ValueError):
            return 1

    # the plan

    def bound(self):
        """(commit, settings) of the default branch, whoever wrote them and whatever the repository says of itself: a yes
        to the plan is a yes to them on this computer."""
        if self.empty:
            return "", {}
        try:
            commit = consent.head_of(self.fetch())
            return commit, consent.binding(self.base, commit)
        except consent.Unknown as error:
            common.die(f"the settings on the default branch cannot be read: {error}")

    def environment(self):
        """`[environment]` of the config.toml that will run: a `pulsar-init` that is here already goes before the default branch."""
        try:
            return (self.merged_config() if self.read(CONFIG) is None else self.config()).get("environment", {})
        except Stop as stop:
            common.die(str(stop))

    def boxed(self):
        """Whether the setup command runs in its sandbox: no answer of the setup switches it off."""
        return self.environment().get("setup_sandbox", True) is not False

    def unaccepted(self):
        """What binds this computer on the default branch, as far as it did not accept it: lines for the person. Nothing of
        the checkout runs before they were shown."""
        if self.empty:
            return []
        try:
            return consent.shown(self.repo, self.fetch())[2]
        except consent.Unknown as error:
            common.die(f"the settings on the default branch cannot be read: {error}")

    def labels(self):
        return ["ci"] + ([] if self.azimuth else list(states.WORK_STATES))

    def plan(self, given):
        """Checks the answers and writes the plan: the exact changes, under a number made from them."""
        try:
            about = self.api() or {}
        except (RuntimeError, OSError) as error:
            common.die(f"GitHub cannot be read: {first_line(error)}. Run `gh auth login`")
        if not about.get("default_branch"):
            common.die("GitHub gives no default branch for this repository")
        self.refuse_old()
        if not self.empty and (foreign := consent.foreign_guard(self.repo, self.fetch())):
            common.die(f"{foreign}.\nThis computer did not accept this repository yet, so nothing goes on, and nothing of it ran. Look at who wrote that, "
                  "take it out of the default branch, then run `pulsar setup` again")
        answers, sources = self.propose(about)
        account = answers["account"]
        if self.record.get("answers"):
            answers, sources = {"second_person": answers["second_person"], **self.record["answers"]}, {}
        if self.installed():  # the repository has its values, and this computer its account: they stay as they are
            config = self.merged_config()
            answers.update(account=account, schedules=self.constellations())
            for part in SECTIONS:
                answers[part] = {k: config.get(part, {}).get(k, UNSET.get(k, type(v)())) for k, v in answers[part].items()}
            answers["checks"] = config.get("checks", {})
            answers["timezone"] = config.get("schedule", {}).get("timezone") or answers["timezone"]
            sources = {}
        problems = problems_of(given, answers)
        if not problems:
            answers = merge(answers, given)
            problems = value_problems(answers, self.root)
        if problems:
            common.die("the answers are refused; nothing changed:\n" + "\n".join(f"- {p}" for p in problems))
        sources = {key: source for key, source in sources.items() if key not in given}
        protect = []
        try:
            protect = protections(self, AN_APP, answers)
        except Stop as stop:
            if not isinstance(stop, NoPlan):
                common.die(str(stop))
        # A yes is for exactly this runner and exactly these settings, so both are part of the number.
        runner, settings, unaccepted = package.digest(common.ROOT), self.bound()[1], self.unaccepted()
        number = digest([common.VERSION, runner, self.url, answers, settings, [(branch, then) for branch, _, then in protect], self.labels()])[:10]
        notes = self.notes(answers, sources, about)
        plan = {"given": given, "answers": answers, "text": self.plan_text(number, answers, sources, notes, protect, runner, settings, unaccepted), "short": self.short_text(answers, protect, about, unaccepted),
                "unaccepted": unaccepted, "notes": len(notes), "protect": {branch: digest(then) for branch, _, then in protect}}
        files.write_whole(self.folder / f"plans/{number}.json", json.dumps(plan, indent=1))
        return number, plan["text"]

    def notes(self, a, sources, about):
        """What the person should read before the yes."""
        issues, hidden = about.get("open_issues_count") or 0, hidden_tools(a)
        return list(filter(None, [
            "No test command was found: the agents check only spaces at the end of a line until you name one in `[checks]`."
            if sources.get("checks") == NOTHING else "",
            f"Open issues and pull requests: {issues}. The planner puts your issues with no milestone in {states.BUCKET}. "
            "It closes an issue that the code has overtaken, with its evidence." if issues else "",
            f"The sandbox hides {', '.join(hidden)}: the setup will tell you what to run." if hidden else "",
            "The guard of the repository, .skills/pulsar/hooks/guard.py, is not the one that pulsar ships: "
            f"{consent.guard_changed(repositories.read_at_default(self.base, '.skills/pulsar/hooks/guard.py'), str(self.merged_config().get('version', '0')))}."
            if self.installed() and consent.guard_changed(repositories.read_at_default(self.base, ".skills/pulsar/hooks/guard.py"), str(self.merged_config().get("version", "0"))) else ""]))

    def persons_part(self):
        app = [] if github_app.has_app(self.repo) else ["press \"Create\" and \"Install\" on GitHub, for the agents' app"]
        return app + ([] if self.installed() else ["merge the pull request"]) or ["nothing"]

    def short_text(self, a, protect, about, unaccepted=()):
        """What the yes is for, in 10 lines at most. `details` shows the plan itself."""
        starts, branch = sum(bool(s) for s in a["schedules"].values()), self.default()
        issues = about.get("open_issues_count") or 0
        checks = ", ".join(a["checks"].values()) or "azimuth's checks"
        return "\n".join(filter(None, [
            f"Pulsar for {self.owner}/{self.name}: agents work here on a timer, and you merge what they make.\n",
            f"- Checks that must pass: {line_of(checks, 80)}",
            f"- Before each session, this runs{'' if self.boxed() else ' outside any sandbox'}: {line_of(a['environment']['setup'], 160)}" if a["environment"]["setup"] else "",
            f"- The sandbox opens to read: {line_of(', '.join(a['sandbox']['allow_read']) or 'nothing', 160)}. To write: {line_of(', '.join(a['sandbox']['allow_write']) or 'nothing', 120)}",
            "- READ FIRST: the repository holds settings that this computer did not accept yet, and they decide what runs here. They stand below, and in `details`" if unaccepted else "",
            f"- This computer: the runner and {starts} timers. They run while you are logged out, on your {the_agent().name} plan",
            "- GitHub: what is missing of the labels, the agents' branch and the protection" if self.installed() else
            f"- GitHub: labels, the branch `{BRANCH}`{f', a first commit on `{branch}`' if self.empty else ''} and a pull request",
            f"- After your merge: you change `{branch}` only through pull requests{', which another person approves' if a['second_person'] else ''}" if protect else
            f"- After your merge: pulsar holds `{branch}`. GitHub protects no branch of a private repository on a free plan",
            "- You: " + ", then ".join(self.persons_part()),
            f"- Your open issues, {issues} with the pull requests: the planner sorts them, and closes what the code has overtaken" if issues else ""]))

    def plan_text(self, number, a, sources, notes, protect, runner, settings, unaccepted=()):
        def source(key):
            return f"   (from: {line_of(sources[key], 160)})" if key in sources else ""
        branch, out = self.default(), []
        say = out.append
        say(f"Pulsar setup for {self.owner}/{self.name}, plan {number}\n")
        say("Scheduled agents will work on this repository. Their work waits on `agents/pulsar/main` until you take it.\n")
        say("What the agents get")
        for name, command in a["checks"].items() or [("checks", "azimuth's")]:
            say(f"- check {name}: {command}{source('checks')}")
        say(f"- setup of a fresh copy: {a['environment']['setup'] or 'none'}{source('environment')}")
        if a["environment"]["setup"]:
            say("    It runs before each session, in a sandbox of its own: it writes in the copy, and sees no login" if self.boxed() else
                "    It runs before each session, outside any sandbox and with your logins (`setup_sandbox = false`)")
            for key, does in (("setup_reads", "reads"), ("setup_writes", "writes in")) if self.boxed() else ():
                if opened := workcopy.strings(self.environment().get(key)):
                    say(f"    It also {does}: {', '.join(opened)}")
        say(f"- network: only {', '.join(a['sandbox']['allowed_domains'])}")
        hidden = ", ".join(a["sandbox"]["deny_read"]) or "only your logins and keys"
        say(f"- hidden files: {hidden}; open to read: {', '.join(a['sandbox']['allow_read']) or 'nothing'}")
        say(f"- writes outside their copy: {', '.join(a['sandbox']['allow_write']) or 'none'}")
        say(f"- files only you change: pulsar's own{''.join(', ' + p for p in a['protect']['paths'])}")
        say(f"- people they listen to: you{''.join(', ' + p for p in a['trust']['people'])}")
        if a["trust"].get("control"):
            say(f"- people who start and set them from the page: you, {', '.join(a['trust']['control'])}")
        if unaccepted:
            say("\nThis is in the repository already, and this computer did not accept it yet. It decides what runs here. Your yes accepts it:")
            for line in unaccepted:
                say(f"    {line}")
            say("")
        roles = [clean(f"{name[6:-5]} {value}") for name, value in settings.items() if name.startswith("agent ") and name.endswith(": can")]
        if roles:
            say(f"- agents of the repository, and what each may do: {', '.join(roles)}")
        say("- your own pull requests: " + ("no review; a small workflow passes them" if a["review"]["scope"] == "agents"
                                            else "the reviewer decides them too; a pause stops them"))
        starts = [f"{n} {s}" for n, s in a["schedules"].items() if s]
        say(f"- starts, {a['timezone']}: {'; '.join(starts) or 'none'}")
        say(f"- by hand only: {', '.join(n for n, s in a['schedules'].items() if not s) or 'none'}")
        say(f"- {the_agent().account_word}: {a['account']}{source('account')}")
        say("- GitHub identity: their own GitHub App")
        say("\nOn this computer")
        say(f"- install the runner {common.VERSION} in {common.INSTALLED}. The SHA-256 of its files: {runner}")
        say(f"- run the checks once in the sandbox, on your {the_agent().name} plan; then make {len(starts)} timers")
        say("- let the timers run while you are logged out (linger)")
        if the_agent().skill_commands() and not installing.plugin_copies():
            say(f"- add pulsar's skills to {the_agent().name}")
        say("\nNothing changes in the repository: it has pulsar already" if self.installed()
            else f"\nIn the repository, on the new branch `{BRANCH}`")
        if not self.installed():
            say(f"- add .skills/pulsar/ and {', '.join(compare.SINGLE.values())}")
            say("- add a section to CLAUDE.md and two hooks to .claude/settings.json; everything else in them stays")
        say("\nOn GitHub")
        if self.empty:
            say(f"- push: the first commit of `{branch}`, with no file in it")
        say(f"- labels: create the labels {', '.join(self.labels())}, and the milestone {states.BUCKET}")
        if self.installed():
            say(f"- push: make the branch `{repositories.COLLECT}` when it is missing")
        else:
            say(f"- push: push `{BRANCH}`, and after your merge make the branch `{repositories.COLLECT}`")
            say(f"- pr: open a pull request from `{BRANCH}` into `{branch}`")
        say("- protect: set branch protection, after your merge. You then change "
            f"`{branch}` only through pull requests, administrators too" if protect else
            "- protect: nothing. GitHub protects no branch of a private repository on a free plan, so pulsar holds the lock:\n"
            "    the agents' login reads code and writes none, and the runner checks each push and merge.\n"
            f"    Only you merge into `{branch}`. Nothing on GitHub stops a mistake of your own there")
        if protect and a["second_person"]:
            say(f"    More than one person can push here, so another person approves each pull request into `{branch}`,\n"
                "    and a new commit takes the approval back. Who pushed the last commit cannot approve it. `\"second_person\": false` in the answers leaves this out")
        for name, now, then in protect:
            say(f"    now  {name}: {json.dumps(now) if any(now.values()) else 'no protection'}")
            say(f"    then {name}: {json.dumps(then)}")
        if notes:
            say("\nRead this\n" + "\n".join(f"- {n}" for n in notes))
        say("\nYour part after the yes\n" + "\n".join(f"- {part}" for part in self.persons_part()))
        if not self.installed():
            say("The setup waits for your merge and goes on by itself")
        return "\n".join(clean(line) for line in "\n".join(out).split("\n"))

    # the yes

    def accept(self, number, yes=""):
        """Take a plan as accepted. In a coding agent's session the yes is the answer to the question that the
        plugin's hook shows; in a terminal the program asks. A caller with neither is refused."""
        try:
            given = json.loads((self.folder / "plans" / f"{number}.json").read_text())["given"]
        except (OSError, ValueError, KeyError, TypeError):
            common.die(f"there is no plan {number} here: run `pulsar setup plan`")
        fresh, text = self.plan(given)  # made again: the file is only where the given answers were kept
        if fresh != number:
            common.die(f"something changed since plan {number} was shown. Run `pulsar setup plan` and show the new one")
        plan = json.loads((self.folder / "plans" / f"{number}.json").read_text())
        if terminal.in_agent_session():
            note = self.folder / "plans" / f"{number}.asked"
            try:
                shown = json.loads(note.read_text())
                note.unlink()
                good = (0 <= time.time() - shown["at"] < ASKED_SECONDS and bool(yes) and hashlib.sha256(yes.encode()).hexdigest() == shown["yes"]
                        and hashlib.sha256(text.encode()).hexdigest() == shown["text"])
            except (OSError, ValueError, KeyError, TypeError):
                good = False
            if not good:
                common.die("the person was not asked about this plan as it is now, or did not say yes, so nothing changed. The plugin's hook shows it "
                      f"when this command runs by itself in {the_agent().shell_tool}. Or the person runs, in a terminal:\n"
                      f"cd {shlex.quote(str(self.root))} && {common.INSTALLED if common.INSTALLED.is_file() else common.RUNNER} "
                      f"setup apply --plan {number}")
        else:
            if not sys.stdin.isatty():
                common.die("a person must say yes to this plan: run this command in a terminal")
            print("\n" + plan["short"])
            if plan.get("unaccepted"):  # they run here after the yes, so they are not behind the word `details`
                print("\nIn the repository already, and not accepted on this computer yet:\n" + "\n".join(f"  {line}" for line in plan["unaccepted"]))
            more = f"details ({plan['notes']} to read)" if plan["notes"] else "details"
            while (said := input(paint.text(f"\nStart? [Y/n], or {more}: ")).strip().lower()) == "details":
                print("\n" + text)
            if said not in ("", "y", "yes"):
                common.die("nothing changed")
        commit, settings = self.bound()
        if self.installed():  # the number holds these settings, so the yes was for them
            consent.keep(self.repo, commit, settings)
        # A branch or a check that was good stays good: only the measured state counts.
        self.save(answers=plan["answers"], accepted=number, seen=digest(settings), ready="", protect=plan["protect"])

    # the files

    def config_gaps(self, have):
        """(section, key) -> value for each line of config.toml that is not as the answers say; None takes a check out."""
        a = self.record["answers"]
        want = {(section, key): value for section in SECTIONS for key, value in a[section].items()}
        want["schedule", "timezone"] = a["timezone"]
        want.update({("checks", name): None for name in have.get("checks", {}) if name not in a["checks"]})
        if github_app.has_app(self.repo):
            try:
                want["identity", "github_app"] = github_app.app_identity(self.repo)["slug"]
            except (github_app.AppError, KeyError, OSError):
                pass  # the identity gate says what is wrong
        return {(section, key): value for (section, key), value in want.items() if have.get(section, {}).get(key, [] if key == "control" else None) != value}  # no `control` line names nobody

    def templates(self):
        """Installed path -> template."""
        return {path: template for template, path in compare.template_files().items()}

    def shared(self, path, text):
        """The file the repository shares with others, with pulsar's part added; `text` is None when
        there is no such file. Everything that was in it stays."""
        if path == "CLAUDE.md":
            section = (TEMPLATES / "CLAUDE.section.md").read_text()
            if text and compare.block_of(text, "## pulsar"):
                return text
            return section if not (text or "").strip() else text.rstrip("\n") + "\n\n" + section
        template = json.loads((TEMPLATES / "claude/settings.json").read_text())
        try:
            have = json.loads(text) if (text or "").strip() else {}
            present = compare.hooks_of(json.dumps(have))
        except (ValueError, AttributeError, TypeError) as error:
            raise Stop(f"{path} cannot be read as {the_agent().name} settings: {error}. Correct it; it is not changed", "you") from None
        now = {compare.old_hook(h["command"]): h["command"] for entries in template["hooks"].values() for entry in entries for h in entry["hooks"]}
        renewed = False
        for hook in (h for entries in have.get("hooks", {}).values() for entry in entries for h in entry.get("hooks", [])):
            if hook.get("command") and hook["command"] in now:  # the guard's hook of an earlier version
                hook["command"], renewed = now[hook["command"]], True
        present = compare.hooks_of(json.dumps(have))
        missing = [(event, entry) for event, entries in template["hooks"].items() for entry in entries
                   if any((event, entry.get("matcher", ""), h["command"]) not in present for h in entry["hooks"])]
        if not missing and not renewed:
            return text
        for event, entry in missing:
            have.setdefault("hooks", {}).setdefault(event, []).append(entry)
        return json.dumps(have, indent=2, ensure_ascii=False) + "\n"

    SHARED = ("CLAUDE.md", ".claude/settings.json")

    def managed(self):
        return [*self.templates(), *self.SHARED]


# --- answers ---------------------------------------------------------------------------------

WORDS = {str: "a text", bool: "true or false", list: "a list of texts"}


def problems_of(given, proposed, where=""):
    """Unknown keys and wrong types, one line each with the fix. The proposal has every key, and a value of its type."""
    if not isinstance(given, dict):
        return [f"{where.rstrip('.') or 'the answers'}: must be an object"]
    out = []
    for key, value in given.items():
        usual = "" if where == "checks." else proposed.get(key)  # a check has any name
        if usual is None:
            out.append(f"{where}{key}: unknown. Use {', '.join(proposed)}")
        elif isinstance(usual, dict):
            out += problems_of(value, usual, f"{where}{key}.")
        elif type(value) is not type(usual) or isinstance(value, list) and not all(isinstance(v, str) and v.strip() for v in value):
            out.append(f"{where}{key}: must be {WORDS[type(usual)]}")
    return out


def merge(proposed, given):
    """The answers over the proposal. `checks` is replaced whole; `schedules` name by name."""
    out = json.loads(json.dumps(proposed))
    for key, value in given.items():
        if isinstance(value, dict) and key != "checks":
            out[key].update(value)
        else:
            out[key] = value
    return out


def value_problems(a, root):
    out = []
    def one_line(name, text):
        if not text.strip() or re.search(r"[\x00-\x1f\x7f]", text):
            out.append(f"{name}: must be one line of text")
            return False
        return True
    if not a["checks"] and not (root / ".skills/azimuth/azimuth.toml").is_file():
        out.append("checks: name one command that must pass, such as {\"test\": \"pytest -q\"}")
    for name, command in a["checks"].items():
        if not re.fullmatch(r"[A-Za-z0-9_-]+", name):
            out.append(f"checks.{name}: a name has letters, digits, - and _ only")
        elif one_line(f"checks.{name}", command):
            out += [f"checks.{name}: {p}" for p in command_problems(command, root, a["environment"]["setup"])]
    if a["environment"]["setup"] and one_line("environment.setup", a["environment"]["setup"]):
        out += [f"environment.setup: {p}" for p in command_problems(a["environment"]["setup"], root, "")]
    out += [f"environment.setup_roles: {r} is no role. Use {', '.join(github_app.ROLES)}" for r in a["environment"]["setup_roles"] if r not in github_app.ROLES]
    domains = a["sandbox"]["allowed_domains"]
    out += [f"sandbox.allowed_domains: {d} is no host name. Give a name such as pypi.org, with no address or path" for d in domains
            if not re.fullmatch(r"(\*\.)?([a-z0-9]([a-z0-9-]*[a-z0-9])?\.)+[a-z][a-z0-9-]*", d)]
    out += [f"sandbox.allowed_domains: {d} is missing, and no agent works without it" for d in ("github.com", "api.github.com") if d not in domains]
    out += places.problems(a["sandbox"])
    def strings(value):
        if isinstance(value, (dict, list)):
            for one in [*value, *(value.values() if isinstance(value, dict) else ())]:
                yield from strings(one)
        elif isinstance(value, str):
            yield value
    out += [f"{text!r} holds a sign that cannot be shown. Take it out" for text in dict.fromkeys(strings(a)) if not text.isprintable()]  # it could hide a line of the plan
    for path in a["protect"]["paths"]:
        if path.startswith(("/", "~")) or ".." in Path(path).parts:
            out.append(f"protect.paths: {path} must be a path from the top of the repository")
    out += [f"trust.{key}: {p} is no GitHub login. Write it as `login` or `login:id`" for key in ("people", "control") for p in a["trust"].get(key, [])
            if not re.fullmatch(r"[A-Za-z0-9-]+(:[1-9][0-9]*)?", p)]
    if a["review"]["scope"] not in ("agents", "all"):
        out.append(f"review.scope: {a['review']['scope']} is not one of agents, all")
    try:
        zoneinfo.ZoneInfo(a["timezone"])
    except (ValueError, OSError, zoneinfo.ZoneInfoNotFoundError):
        out.append(f"timezone: {a['timezone']!r} is no time zone. Give a name such as Europe/Paris")
    for name, schedule in a["schedules"].items():
        problem = connectors.timer().schedule_problem(schedule) if schedule else ""
        if problem:
            out.append(f"schedules.{name}: {problem}. An example: *-*-* 01:00:00")
    account = Path(a["account"]).expanduser()
    if not account.is_dir():
        out.append(f"account: {a['account']} is not a folder. Give the {the_agent().name} configuration folder, {the_agent().default_account()} by default")
    return out


def command_problems(command, root, setup):
    word = first_word(command)
    if not word:
        return []
    if "/" in word:  # a file the setup makes, such as .venv/bin/pytest, is not here yet
        there = (root / word).exists() if not word.startswith(("/", "~")) else Path(word).expanduser().exists()
        return [] if there or setup else [f"there is no {word} in the repository, and no setup command makes it"]
    return [] if shutil.which(word) else [f"`{word}` is not on this computer. Install it, or use the command that this repository has"]


# --- TOML and front matter, one line at a time, so comments and the rest of a file stay --------

def set_toml(text, section, key, value):
    """`text` with `key` of `[section]` set; None takes it out."""
    out = settings.edit_toml(text, section, key, value)
    try:
        good = tomllib.loads(out).get(section, {}).get(key) == value
    except ValueError:
        good = False
    if not good:
        raise Stop(f"`{key}` under `[{section}]` cannot be set by program. Write by hand: {key} = {json.dumps(value)}", "you")
    return out


def set_schedule(text, schedule):
    line = f"schedule = {json.dumps(schedule)}" if schedule else ""
    out, there = re.subn(r"(?m)^schedule *=.*$", lambda _: line, text)
    return out if there else f"{text.rstrip()}\n{line}\n"


def set_front(text, key, value):
    return re.sub(rf"(?m)^{key}:.*$", f"{key}: {value}", text, count=1)


# --- branch protection -------------------------------------------------------------------------

AN_APP = "<the agents' app>"  # in a plan, which can come before the app
FLAGS = ("required_linear_history", "allow_force_pushes", "allow_deletions", "block_creations",
         "required_conversation_resolution", "lock_branch", "allow_fork_syncing")


def names_of(holders):
    return {"users": [u["login"] for u in holders.get("users", [])], "teams": [t["slug"] for t in holders.get("teams", [])],
            "apps": [a["slug"] for a in holders.get("apps", [])]}


def protection_body(now, source=None, admins=False, second=False):
    """What to send GitHub: the protection as it is, with what pulsar needs. GitHub replaces all of it, so
    each setting that is there now is sent again. `source` is the app that must post the review, -1
    for any; None gives the protection as it is. `second`: another person approves the last commit."""
    now = now or {}
    status = now.get("required_status_checks") or {}
    checks = [{"context": c["context"], "app_id": -1 if c.get("app_id") is None else c["app_id"]}
              for c in status.get("checks") or [{"context": c} for c in status.get("contexts", [])]]
    if source is not None:
        checks = [c for c in checks if c["context"] != states.REVIEW] + [{"context": states.REVIEW, "app_id": source}]
    checks.sort(key=lambda c: c["context"])
    reviews = now.get("required_pull_request_reviews")
    if reviews is not None:
        kept = {k: reviews[k] for k in ("dismiss_stale_reviews", "require_code_owner_reviews", "required_approving_review_count",
                                        "require_last_push_approval") if k in reviews}
        kept.update({k: names_of(reviews[k]) for k in ("dismissal_restrictions", "bypass_pull_request_allowances") if reviews.get(k)})
        reviews = kept
    elif source is not None:
        reviews = {"required_approving_review_count": 0}
    if second:  # the last push too: who pushes the last commit cannot be the one who approves it
        reviews.update(required_approving_review_count=max(1, reviews.get("required_approving_review_count") or 0), dismiss_stale_reviews=True,
                       require_last_push_approval=True)
    limits = now.get("restrictions")
    body = {"required_status_checks": {"strict": bool(status.get("strict")), "checks": checks} if checks or status else None,
            "enforce_admins": admins or bool((now.get("enforce_admins") or {}).get("enabled")),
            "required_pull_request_reviews": reviews, "restrictions": names_of(limits) if limits else None}
    body.update({k: bool(now[k].get("enabled")) for k in FLAGS if isinstance(now.get(k), dict)})
    return body


# --- the gates ---------------------------------------------------------------------------------
#
# Each check returns the detail to show, or raises Stop with what is wrong. `do`, when there is one,
# makes it so; then the check runs again. `needs` names the gates without which it is not tried.

def gate_tools(s):
    agent = the_agent()
    tools = ["git", "gh", *agent.sandbox_tools, "openssl"]
    lacks_packages(*tools)
    if not shutil.which(agent.program):
        raise Stop(f"{agent.name} is not installed", "you", agent.install_command())
    hidden = [] if s.installed() else hidden_tools(s.record["answers"])
    if hidden:
        raise Stop(f"the sandbox hides {', '.join(hidden)}, which a check needs", "you",
                   ["sudo", "install", "-m", "755", *(str(Path(h).expanduser().resolve()) for h in hidden), "/usr/local/bin/"])
    return ", ".join([agent.program, *tools])


def gate_github(s):
    lacks_github_login()
    try:
        about = s.api() or {}
    except (RuntimeError, OSError) as error:
        raise Stop(f"{first_line(error)}. Run: gh auth login", "you") from None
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


def gate_branch(s):
    if s.installed():
        return "the files are on the default branch"
    if s.branch() != BRANCH:
        if tomllib.loads(s.on_branch(CONFIG) or "").get("sandbox", {}).get("verified"):
            return f"`{BRANCH}` is committed"
        raise Stop(f"the checkout is on `{s.branch() or 'no branch'}`, not on `{BRANCH}`")
    # Only pulsar's files may be changed here: the commit must hold nothing of the person's.
    managed = {*compare.template_files().values(), *s.SHARED}
    changed = [f[3:].strip('"') for f in s.git("status", "--porcelain", "-uall").stdout.splitlines()]
    others = [f for f in changed if f not in managed]
    if others:
        raise Stop(f"files that are not pulsar's are changed: {', '.join(others[:5])}. Commit them on your own branch, "
                   "or put them away: git stash -u", "you")
    return BRANCH


@contextmanager
def persons_files():
    """What is written in the person's checkout has the modes that their own programs give it."""
    before = os.umask((common.PERSONS_UMASK or [0o022])[0])
    try:
        yield
    finally:
        os.umask(before)


@persons_files()
def do_branch(s):
    if s.branch() == BRANCH:
        return
    if s.git("status", "--porcelain").stdout.strip():
        raise Stop("the checkout has changes that are not committed. Commit them, or put them away: git stash -u", "you")
    if s.git("rev-parse", "--verify", "-q", f"refs/heads/{BRANCH}").returncode == 0:
        done = s.git("switch", "-q", BRANCH)
    else:
        default = s.default()
        got = s.git("fetch", "-q", "origin", f"+refs/heads/{default}:refs/remotes/origin/{default}")
        if got.returncode != 0:
            raise Stop(f"git could not fetch {default}: {last_line(got)}")
        if digest(consent.binding(s.root, f"refs/remotes/origin/{default}")) != s.record.get("seen"):
            raise Stop(f"somebody changed on `{default}` what binds this computer, after your yes. Run `pulsar setup` again: it shows it", "you")
        done = s.git("switch", "-q", "--no-track", "-c", BRANCH, f"refs/remotes/origin/{default}")
    if done.returncode != 0:
        raise Stop(f"git could not go to `{BRANCH}`: {last_line(done)}")


def guard_works(s):
    """The guard's own test: it must refuse an agent's edit of the rules, exit 2. The plugin's file is what runs, never
    the repository's: that one must be equal."""
    if s.installed() or s.branch() != BRANCH:
        return True
    mine = TEMPLATES / "pulsar/hooks/guard.py"
    if s.read(".skills/pulsar/hooks/guard.py") != mine.read_text():
        return False
    event = json.dumps({"tool_name": "Edit", "tool_input": {"file_path": ".skills/pulsar/RULES.md"}})
    env = {k: v for k, v in os.environ.items() if k != "PULSAR_HUMAN"} | {"CLAUDE_PROJECT_DIR": str(s.root), "PULSAR_CAN": "code"}
    return subprocess.run([sys.executable, "-I", str(mine)], input=event, env=env, cwd=s.root,
                          capture_output=True, text=True).returncode == 2


def file_changes(s):
    """Path -> text of each file that is not as the setup needs it. What a person wrote stays: a file that is there
    is changed in the lines of the answers alone, and one that others share only gets pulsar's part."""
    out = {path: (TEMPLATES / template).read_text() for path, template in s.templates().items() if s.read(path) is None}
    def set_to(path, text):
        if text != s.read(path):
            out[path] = text
    config = out.get(CONFIG) or s.read(CONFIG)
    for (section, key), value in reversed(s.config_gaps(s.config() or tomllib.loads(config)).items()):  # a new line goes to the top of its section
        config = set_toml(config, section, key, value)
    set_to(CONFIG, config)
    for name, schedule in s.record["answers"]["schedules"].items():
        path = f".skills/pulsar/constellations/{name}.toml"
        text = out.get(path) or s.read(path)
        if text and tomllib.loads(text).get("schedule", "") != schedule:
            set_to(path, set_schedule(text, schedule))
    for path in s.SHARED:  # last: from the settings on, the guard is on
        set_to(path, s.shared(path, s.read(path)))
    return out


def gate_files(s):
    if s.installed():
        return "on the default branch"
    changes = [*file_changes(s)]
    if changes:
        raise Stop(f"{len(changes)} files are not as the plan says, such as {changes[0]}")
    if not guard_works(s):
        raise Stop("the guard does not refuse an agent's edit of the rules, or .skills/pulsar/hooks/guard.py is not the plugin's")
    return f"{len(s.templates())} files, and the guard refuses an agent's edit"


@persons_files()
def do_files(s):
    do_branch(s)
    changes = file_changes(s)
    for path in changes:  # before anything is written
        place_in(s.root, s.root / path)
    for path, text in changes.items():
        new = not (s.root / path).exists() and path in s.templates()
        write_in(s.root, s.root / path, text, stat.S_IMODE((TEMPLATES / s.templates()[path]).stat().st_mode) if new else None)


def place_in(root, path):
    """Where a file of the repository is: a link to another file of the repository stays a link, as `AGENTS.md` often
    is. One that leads out of it, or into git's own folder, is refused: git runs what lies there."""
    top, real = root.resolve(), path.resolve()
    if not real.is_relative_to(top) or ".git" in real.relative_to(top).parts:
        raise Stop(f"{path.relative_to(root)} is a link to a place outside the repository's files. Make it a file", "you")
    return top, real


def write_in(root, path, text, mode=None):
    top, real = place_in(root, path)
    files.write_whole(real, text, mode, inside=top)


def gate_labels(s):
    have = {label.get("name") for label in trust.gh_all(s.root, f"repos/{s.owner}/{s.name}/labels")}
    missing = [n for n in s.labels() if n not in have]
    if missing:
        raise Stop("labels are missing: " + ", ".join(missing))
    bucket = bucket_of(s)
    if not bucket or bucket.get("state") == "closed":
        raise Stop(f"the milestone {states.BUCKET} is " + ("closed" if bucket else "missing"))
    return f"{len(s.labels())} labels, and the milestone {states.BUCKET}"


def bucket_of(s):
    return next((m for m in s.api("milestones?state=all&per_page=100") or [] if (m.get("title") or "").lower() == states.BUCKET.lower()), None)


def do_labels(s):
    have = {label.get("name") for label in trust.gh_all(s.root, f"repos/{s.owner}/{s.name}/labels")}
    for name in s.labels():
        if name not in have:
            s.api("labels", "POST", {"name": name, "color": "5319e7" if name != "ci" else "0e8a16", "description": "pulsar"})
    bucket = bucket_of(s)
    if not bucket:
        s.api("milestones", "POST", {"title": states.BUCKET, "description": states.ISSUELESS})
    elif bucket.get("state") == "closed":
        s.api(f"milestones/{bucket['number']}", "PATCH", {"state": "open"})


def gate_identity(s):
    if not github_app.has_app(s.repo):
        raise Stop("the agents have no GitHub App yet. `pulsar app` shows the steps: the browser, then your terminal", "you")
    wrong = [f"{item}: {detail}" if detail else item for ok, item, detail in rights.app_checks(s.repo, s.url) if not ok]
    if wrong:
        raise Stop("; ".join(wrong) + ". Then run: pulsar app", "you")
    if not s.installed() and ("identity", "github_app") in s.config_gaps(s.config()):
        raise Stop("config.toml does not name the app yet. Run: pulsar setup apply")
    return github_app.app_identity(s.repo)["login"]


def do_identity(s):
    if newapp.app_by_program():
        newapp.make_app(s.repo, s.url)
    if github_app.has_app(s.repo) and not s.installed():
        do_files(s)  # config.toml names the app


def proof_of(s, config):
    return doctor.proof_of(config, s.read(".skills/azimuth/azimuth.toml") is not None)


def gate_verify(s):
    proof, config = s.record.get("proof", {}), s.config()
    if proof.get("of") != proof_of(s, config) or not config.get("sandbox", {}).get("verified"):
        raise Stop("the checks and the login did not run in a session yet, or the settings changed since")
    return f"checks and login passed in a session on {proof['on']}, {proof['minutes']} min"


def do_verify(s):
    """Reached only when every gate before it passes: the one place that writes the date. It runs the setup
    command, so of a repository that has pulsar already it takes the accepted commit only."""
    if s.installed():
        do_settings(s)
        gate_settings(s)
        accepted = consent.kept(s.repo)["commit"]
    before = proof_of(s, s.config())
    with tempfile.TemporaryDirectory(prefix="pulsar-setup-") as folder:
        place = s.root
        if s.installed():  # what will run, not what the person has open
            place = Path(folder) / "copy"
            made = s.git("worktree", "add", "-q", "--detach", str(place), accepted, cwd=s.base)
            if made.returncode != 0:
                raise Stop(f"git could not make a copy to verify: {last_line(made)}")
        else:
            do_branch(s)
        print("      the checks and the login run in real sessions now; this takes as long as the checks take", file=sys.stderr, flush=True)
        # The person's yes to the plan covers what this setup wrote and nobody merged yet.
        done = run(common.INSTALLED, "verify", place, *([] if s.installed() else ["--plan", s.record["accepted"]]))
    s.git("worktree", "prune", cwd=s.fetch())
    if done.returncode != 0:
        said = [line for line in (done.stdout + done.stderr).splitlines() if line.strip()]
        fails = [line for line in said if line.startswith("FAIL")] or said[-6:]
        raise Stop("`pulsar verify` failed:\n" + "\n".join(fails[:12]))
    took = re.search(r"^the checks take .*check_minutes = (\d+)", done.stdout, re.M)
    minutes, today = int(took.group(1)) if took else 0, dt.date.today().isoformat()
    if not s.installed():
        for agent, limits in limits_for(minutes, s.record["answers"]["ci"]["runs_checks"]).items():
            file = s.root / f".skills/pulsar/agents/{agent}.md"
            for key, value in limits.items():
                write_in(s.root, file, set_front(file.read_text(), key, value))
        text = set_toml((s.root / CONFIG).read_text(), "ci", "check_minutes", minutes)
        write_in(s.root, s.root / CONFIG, set_toml(text, "sandbox", "verified", today))
    s.save(proof={"of": before, "on": today, "minutes": minutes})


def limits_for(minutes, ci_runs):
    """Longer sessions for checks over 10 minutes: each task pays for the checks at least twice."""
    if minutes <= 10:
        return {}
    return {"builder": {"max_minutes": 60 + 3 * minutes, "max_tasks": 1 if minutes > 30 else 2},
            "reviewer": {"max_minutes": 60 if ci_runs else 30 + 2 * minutes}}


def uncommitted(s):
    changed = s.branch() == BRANCH and s.git("status", "--porcelain", "-uall", "--", *s.managed()).stdout.strip()
    return changed or [p for p in s.managed() if s.on_branch(p) is None]


def commit(s):
    do_branch(s)
    ignored = s.git("check-ignore", *s.managed()).stdout.split()
    if ignored:
        raise Stop(f"git ignores {', '.join(ignored[:3])}, and the agents need it in the repository. Take it out of .gitignore", "you")
    for path in s.SHARED:  # the person's own unsaved change to a shared file never goes into this commit
        before = s.git("show", f"HEAD:{path}")
        old = before.stdout if before.returncode == 0 else None
        if (s.root / path).read_text() != s.shared(path, old):
            raise Stop(f"{path} has a change that is not pulsar's. Commit that change on your own branch first", "you")
    s.git("add", "-A", "--", *s.managed())
    done = s.git("commit", "-q", "-m", "Set up pulsar", "--", *s.managed())
    if done.returncode != 0:
        raise Stop(f"git could not commit: {last_line(done)}")


def remote_sha(s, branch):
    return (s.git("ls-remote", "origin", f"refs/heads/{branch}").stdout.split() or [""])[0]


def on_github(s):
    """Whether the branch of the setup is on GitHub as it is here."""
    return remote_sha(s, BRANCH) == s.git("rev-parse", f"refs/heads/{BRANCH}").stdout.strip()


def setup_pull(s):
    return next(iter(s.api(f"pulls?state=open&head={s.owner}:{BRANCH}&base={s.default()}") or []), None)


def gate_pr(s):
    if s.installed():
        return "merged"
    if uncommitted(s):
        raise Stop("pulsar's files are not committed")
    if not on_github(s):
        raise Stop(f"`{BRANCH}` is not on GitHub as it is here")
    pull = setup_pull(s)
    if not pull:
        raise Stop("no pull request is open")
    return pull.get("html_url") or f"#{pull['number']}"


def do_pr(s):
    if uncommitted(s):
        commit(s)
    if not on_github(s):
        done = s.git("push", "-q", "origin", f"refs/heads/{BRANCH}:refs/heads/{BRANCH}")
        if done.returncode != 0:
            raise Stop(f"git could not push `{BRANCH}`: {last_line(done)}")
    if setup_pull(s):
        return
    last = next(iter(s.api(f"pulls?state=closed&head={s.owner}:{BRANCH}&base={s.default()}") or []), None)
    if last and not last.get("merged_at"):
        raise Stop(f"you closed the pull request {last.get('html_url', '')}. Open it again there to go on", "you")
    s.api("pulls", "POST", {"title": "Set up pulsar", "head": BRANCH, "base": s.default(), "body": (
        "Pulsar's files, made by `pulsar setup`.\n\n"
        "- The agents start only after you merge this.\n"
        "- `.skills/pulsar/config.toml` holds the settings. Change them here before you merge, or later in a pull request.\n"
        "- After the merge, the setup goes on by itself: it protects the branches and makes the timers. "
        "When it does not run any more, run `pulsar setup apply`.")})


def gate_merged(s):
    if not s.installed():
        pull = setup_pull(s)
        raise Stop(f"merge the pull request: {(pull or {}).get('html_url') or 'the one from ' + BRANCH}. Then run: pulsar setup apply", "you")
    return f"on {s.default()}"


def do_merged(s):
    """Wait for the person's merge. It asks GitHub twice a minute, for some hours, then it stops with the next command."""
    pull = setup_pull(s) or {}
    end = time.monotonic() + WAIT_SECONDS
    if pull and WAIT_SECONDS:
        print(f"wait  merge the pull request: {pull.get('html_url')}\n      The setup goes on by itself after it.", flush=True)
        terminal.open_here(pull.get("html_url"))
    while time.monotonic() < end:
        time.sleep(min(LOOK_SECONDS, max(0, end - time.monotonic())))
        s.base = None  # fetched again
        try:
            if s.installed():
                return
            now = s.api(f"pulls/{pull['number']}") if pull else {}
        except (RuntimeError, OSError, SystemExit):
            continue  # the line is down for a moment
        if now.get("state") == "closed" and not now.get("merged_at"):
            raise Stop(f"you closed the pull request {now.get('html_url', '')}. Open it again there, then run: pulsar setup apply", "you")
    s.base = None


def gate_collection(s):
    if not remote_sha(s, repositories.COLLECT):
        raise Stop(f"the branch `{repositories.COLLECT}` is not there yet")
    return repositories.COLLECT


def do_collection(s):
    problem = repositories.follow_default(s.fetch(), repositories.COLLECT)
    if problem:
        raise Stop(problem)


def protections(s, app=None, answers=None):
    """(branch, its protection as it is, as it must be) for each branch that pulsar holds. `app` must post the
    review on the agents' branches: administrators stay free there, because the runner writes as the owner."""
    sources, second = {s.default(): -1}, bool((answers or s.record.get("answers") or {}).get("second_person"))
    app = app or github_app.has_app(s.repo) and github_app.app_identity(s.repo)["id"]
    if app:
        named = {r["target"] for r in routines.all_routines(s.repo) if repositories.collection(r.get("target") or "")}
        sources.update({branch: app for branch in sorted({repositories.COLLECT} | named)})
    out = []
    for branch, source in sources.items():
        now = s.protection(branch)
        out.append((branch, protection_body(now), protection_body(now, source, admins=source == -1, second=second and source == -1)))
    return out


def gate_protect(s):
    try:
        found = protections(s)
    except NoPlan as none:
        if rights.sessions_write(s.repo, s.url) is False:
            return "pulsar's lock: no session can write code on GitHub, and GitHub has no protection for this repository"
        raise none
    for branch, now, then in found:
        if not any(now.values()):
            raise Stop(f"{branch} has no protection")
        if now != then:
            raise Stop(f"{branch} is not protected as pulsar needs: {', '.join(k for k in then if now[k] != then[k])}")
    return ", ".join(branch for branch, _, _ in found)


def do_protect(s):
    agreed = s.record.get("protect") or {}
    seen = {branch: digest(then) for branch, _, then in protections(s, AN_APP)}  # as the plan showed it, before the app had an id
    for branch, now, then in protections(s):
        if now == then:
            continue
        if agreed.get(branch) != seen[branch]:
            raise Stop(f"the protection of {branch} is not what you saw when you said yes. Run `pulsar setup plan` again", "you")
        s.api(f"branches/{branch}/protection", "PUT", then)


def gate_settings(s):
    """What the default branch has now is what the person said yes to: the merge can hold more than the plan."""
    base = s.fetch()
    try:
        first = consent.kept(s.repo) is None
    except consent.Unknown as error:
        raise Stop(str(error), "you", [str(common.INSTALLED), "accept", s.repo]) from None
    if first:
        try:
            same = consent.binding(base, consent.head_of(base)) == consent.binding(s.root, f"refs/heads/{BRANCH}")
        except consent.Unknown:
            same = False
        if same:
            raise Stop("the merged settings are not marked as accepted here")  # `do_settings` does it
        why = "the merged settings are not those that this setup wrote, and they decide what runs here"
    else:
        why = consent.check(s.repo, base)
    if why:
        raise Stop(why.removesuffix(" Look at them and say yes in a terminal: pulsar accept"), "you", [str(common.INSTALLED), "accept", s.repo])
    return "what runs here is what you accepted"


def gate_workflows(s):
    why = rights.open_to_workflows(s.repo, s.fetch())
    if why:
        raise Stop(why.partition(" Run: ")[0], "you", rights.narrow_workflows(s.owner, s.name))
    return "no workflow changes the default branch by itself"


def do_settings(s):
    base = s.fetch()
    with suppress(consent.Unknown):  # the gate then says why, and offers the command
        commit = consent.head_of(base)
        settings = consent.binding(base, commit)
        if consent.kept(s.repo) is None and settings == consent.binding(s.root, f"refs/heads/{BRANCH}"):
            consent.keep(s.repo, commit, settings)


def gate_timers(s):
    if not s.record.get("ready"):
        raise Stop("the setup is not marked as finished")
    have = {r["constellation"] for r in routines.all_routines(s.repo) if r.get("constellation")}
    missing = [name for name in s.constellations() if name not in have]
    missing += [r["id"] for r in routines.all_routines(s.repo) if r.get("constellation") and r.get("schedule")
                and not connectors.timer().has(r["id"])]
    if missing:
        raise Stop("no timer for " + ", ".join(missing))
    timed = [r for r in routines.all_routines(s.repo) if r.get("constellation") and r.get("schedule")]
    return f"{len(timed)}. By hand only: {len(have) - len(timed)}"


def do_timers(s):
    s.save(ready=dt.datetime.now().isoformat(timespec="seconds"))  # `pulsar sync` makes the first timers only after this
    problem = sync.sync_quietly(s.repo, s.url)
    if problem:
        raise Stop(problem.removeprefix("pulsar: "))


def gate_health(s):
    done = run(common.INSTALLED, "doctor", s.root, "--plugin", common.RUNNER)
    if done.returncode != 0:
        fails = [line for line in done.stdout.splitlines() if line.startswith("FAIL")]
        raise Stop("`pulsar doctor`:\n" + "\n".join(fails or [last_line(done)]))
    return "`pulsar doctor` finds no fault"


# name, check, what makes it so, the gates it needs ("*": all before it)
GATES = (
    ("tools", gate_tools, None, ()),
    ("github", gate_github, None, ()),
    ("sandbox", gate_sandbox, None, ("tools",)),
    ("runner", gate_runner, do_runner, ()),
    ("account", gate_account, do_account, ("tools",)),
    ("linger", gate_linger, lambda _s: connectors.timer().let_outlive_login(), ()),
    ("branch", gate_branch, do_branch, ("github",)),
    ("files", gate_files, do_files, ("branch",)),
    ("labels", gate_labels, do_labels, ("github",)),
    ("identity", gate_identity, do_identity, ("files",)),
    ("verify", gate_verify, do_verify, "*"),
    ("pull request", gate_pr, do_pr, "*"),
    ("merge", gate_merged, do_merged, "*"),
    ("collection", gate_collection, do_collection, "*"),
    ("protection", gate_protect, do_protect, "*"),
    ("workflows", gate_workflows, None, "*"),
    ("settings", gate_settings, do_settings, "*"),
    ("timers", gate_timers, do_timers, "*"),
    ("health", gate_health, None, "*"),
)


def measure(step, s):
    """(state, detail, the Stop) of a check or an action: pass, you, or FAIL."""
    try:
        return "pass", step(s) or "", None
    except Stop as stop:
        return stop.who, str(stop), stop
    except (RuntimeError, OSError, KeyError, ValueError, github_app.AppError) as error:
        return "FAIL", first_line(error), None
    except SystemExit as stop:  # a helper of the runner that stops the program
        return "FAIL", str(stop.code).removeprefix("pulsar: "), None


def settle(s, check, do, change):
    """Check. With `change`, offer the person's command, or do what is missing, each once, and check again."""
    offered = []
    while True:
        state, detail, stop = measure(check, s)
        if stop and change:
            if stop.command not in offered and offer(stop):
                offered.append(stop.command)
                continue
            if do:
                action, do = do, None
                now, why, _ = measure(action, s)
                if now != "pass":
                    return now, why
                continue
        return "todo" if stop and state == "FAIL" and do else state, detail


def walk(s, change):
    """Go through the gates, and show each. Returns the state of each."""
    states = {}
    for name, check, do, needs in GATES:
        waits = [gate for gate, state in states.items() if state != "pass" and (needs == "*" or gate in needs)]
        states[name], detail = ("wait", f"after {waits[0]}") if waits else settle(s, check, do, change)
        if not waits or not change:
            print(f"{states[name]:5} {name}" + (f": {detail}" if detail else ""), flush=True)
    return states


def finish(states):
    """The last lines, and the exit code: 0 all pass, 3 the person's turn, 1 a fault."""
    passed = [*states.values()].count("pass")
    if passed == len(states):
        print("\nAll gates pass. The agents start at their next scheduled time.")
        return 0
    yours = ", ".join(gate for gate, state in states.items() if state == "you")
    print(f"\n{passed} of {len(states)} gates pass. " + (f"Waiting for you: {yours}. " if yours else "") + "Go on with: pulsar setup apply")
    return 1 if "FAIL" in states.values() else 3


def last_steps(s):
    """After the last gate, in a terminal: the skills, then the control page. Neither holds the agents up."""
    commands = the_agent().skill_commands()
    if commands and not installing.plugin_copies():
        done = [run(*command) for command in commands]
        print(f"pass  {the_agent().name} has pulsar's skills" if done[-1].returncode == 0 else
              f"note  {the_agent().name} did not take pulsar's skills. Run: " + " && ".join(shlex.join(c) for c in commands), flush=True)
    if not page.page_on(s.repo):
        me = json.loads(run("gh", "api", "user").stdout or "{}").get("login")
        full = f"{me}/{page.STATE_REPO}"
        if me and terminal.at_terminal() and terminal.says_yes("\nThe control page shows what the agents do, and takes your answers, on your phone too.\n"
                                                 f"What it shows is in a PRIVATE repository on GitHub, {full}. Set it up now?"):
            subprocess.run([str(common.INSTALLED), "page", "--repo", s.repo, "--create", full], cwd=s.root)
    print("\nThe agents work on milestones only. Write the first one: "
          + ("on the page, at Work, then New. Or" if page.page_on(s.repo) else "`pulsar page` sets up the page for it. Or")
          + f" in {the_agent().name}: `/pulsar:milestone`")


def main(argv):
    parser = argparse.ArgumentParser(prog="pulsar setup", description=__doc__, allow_abbrev=False,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("step", nargs="?", default="", choices=["", "plan", "apply", "status"])
    parser.add_argument("--path", default=".")
    parser.add_argument("--answers", default="", help="plan: a JSON file with what differs from the proposal")
    parser.add_argument("--plan", default="", help="apply: the number of the plan the person saw")
    parser.add_argument("--yes", default="", help=argparse.SUPPRESS)  # what the plugin's hook adds when the person said yes
    args = parser.parse_args(argv)
    if os.environ.get("PULSAR_CAN"):
        common.die("`pulsar setup` is the owner's; an agent session does not run it")
    if not args.step:
        prepare()
    s = Setup(args.path)
    if args.step == "plan":
        given = {}
        if args.answers:
            try:
                given = json.loads(Path(args.answers).read_text())
            except (OSError, ValueError) as error:
                common.die(f"{args.answers} cannot be read as JSON: {error}")
        number, text = s.plan(given)
        print(f"{text}\n\nTo start: pulsar setup apply --plan {number}")
        return 0
    if args.step == "status":
        if not s.record.get("answers"):
            common.die("no setup was started here: run `pulsar setup plan`")
        return finish(walk(s, change=False))
    s.folder.mkdir(parents=True, exist_ok=True)
    with open(s.folder / f"{s.repo}.lock", "w") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            common.die("another `pulsar setup` runs for this repository now")
        if args.step == "apply" and args.plan:
            s.accept(args.plan, args.yes)
        elif not s.record.get("accepted"):
            if args.step == "apply" or terminal.in_agent_session() or not sys.stdin.isatty():
                common.die("no plan was accepted here. Run `pulsar setup plan`: it prints the changes and the next command")
            number, _ = s.plan({})
            s.accept(number)
        s.first_commit()
        s.refuse_old()
        code = finish(walk(s, change=True))
    if code == 0:
        last_steps(s)
    return code
