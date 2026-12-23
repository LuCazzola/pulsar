"""pulsar setup: the part of the setup that must not go wrong, as a program.

`bin/pulsar` loads this file for `pulsar setup`. It stays in the plugin, beside the templates it
installs: a scheduled run never needs it.

  pulsar setup                         in a terminal: show the plan, ask for one yes, do it to the end
  pulsar setup facts                   what the repository and this computer say, as JSON; changes nothing
  pulsar setup plan [--answers FILE]   check the answers, print the exact changes and the plan's number
  pulsar setup apply --plan N --allow labels,push,pr,protect
                                       do the plan, after the person's yes
  pulsar setup apply                   go on where it stopped; no new yes
  pulsar setup status [--json]         measure every gate; changes nothing in the repository or on GitHub

A gate is one thing that must be true. Its check measures the real state each time, so a gate
passes because it is so, never because somebody said it. `apply` goes through the gates in
order, does what is missing, and leaves what depends on a gate that does not pass. The answers
file holds only what differs from the proposal of `facts`.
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
import subprocess
import sys
import tempfile
import time
import tomllib
import zoneinfo
from contextlib import redirect_stdout
from functools import cached_property
from io import StringIO
from pathlib import Path

PLUGIN = Path(__file__).resolve().parents[1]
TEMPLATES = PLUGIN / "templates"
BRANCH = "pulsar-init"
CONFIG = ".skills/pulsar/config.toml"
P = None  # the runner's module, given by `main`

_spec = importlib.util.spec_from_file_location("pulsar_compare", PLUGIN / "scripts/compare.py")
compare = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(compare)

WAIT_SECONDS = float(os.environ.get("PULSAR_SETUP_WAIT") or 12 * 3600)  # for the merge
LOOK_SECONDS = float(os.environ.get("PULSAR_SETUP_LOOK") or 30)
ACTIONS = ("labels", "push", "pr", "protect")  # what reaches GitHub: each needs its name in --allow
ASKED_SECONDS = 3600  # how long a question shown by the plugin's hook counts for its plan
ISSUELESS = ("Every open issue that no other milestone claims. Its goal is its name: no open issue left. Always open; "
             "the planner fills it, questions its oldest issues against the code, and moves an issue out when another "
             "milestone needs it.")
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
    """A gate that cannot pass now. `who` is "you" when only the person can go on."""
    def __init__(self, message, who="FAIL"):
        super().__init__(message)
        self.who = who


class NoPlan(Stop):
    """GitHub has no branch protection for this repository."""


def run(*args, cwd=None):
    return subprocess.run([str(a) for a in args], cwd=cwd, capture_output=True, text=True)


def offer(command, why):
    """Run a command that only the person may run: shown first, after a yes, in their own terminal, where
    it can ask for a password or a code. False when nobody is there or the answer is no."""
    if not P.at_terminal() or not command:
        return False
    shown = command[-1] if command[:2] == ["bash", "-c"] else shlex.join(map(str, command))
    print(f"\n{why}:\n\n{shown}\n", flush=True)
    if not P.says_yes("Run it now?"):
        return False
    return subprocess.run([str(c) for c in command]).returncode == 0


def last_line(result):
    return ((result.stderr.strip() or result.stdout.strip()).splitlines() or ["no answer"])[-1][:200]


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def write(path, text):
    """Whole or not at all, so a stop in the middle leaves the old file. A link stays a link."""
    path = path.resolve()
    path.parent.mkdir(parents=True, exist_ok=True)
    part = path.with_name(path.name + ".pulsar-new")
    part.write_text(text)
    if path.exists():
        shutil.copymode(path, part)
    os.replace(part, path)


# --- this computer ---

def packages_command():
    missing = [PACKAGES[t] for t in ("git", "gh", *the_agent().sandbox_tools, "openssl") if not shutil.which(t) and t in PACKAGES]
    return ["sudo", "apt", "install", "-y", *missing] if missing and shutil.which("apt") else []


def prepare():
    """In a terminal, before the plan: the tools and the GitHub login without which there is no plan."""
    if not P.at_terminal():
        return
    offer(packages_command(), "This computer lacks some packages")
    if shutil.which("gh") and run("gh", "auth", "status", "-h", "github.com").returncode != 0:
        offer(["gh", "auth", "login", "-h", "github.com", "-p", "https", "-w", "-s", "workflow"], "Log in to GitHub")


def calendar_problem(schedule):
    try:
        P.check_schedule(schedule)
    except SystemExit as stop:
        return str(stop.code).removeprefix("pulsar: ")
    return ""


def the_agent():
    """The coding agent that a new setup uses. `pulsar set <constellation>.<agent>.harness` changes it later."""
    return P.connectors.agent()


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
    """What the manifests say: the checks, the setup command, the hosts and the caches."""
    checks, setups, hosts, caches, reads, sources = [], [], [], [], [], []
    def text(name):
        return (root / name).read_text(errors="replace") if (root / name).is_file() else ""
    project, needs = text("pyproject.toml"), text("requirements.txt") + text("requirements-dev.txt")
    venv = False
    if project or needs or text("setup.py"):
        sources.append("the Python manifest")
        hosts += ["pypi.org", "files.pythonhosted.org"]
        if text("uv.lock"):
            before = "uv run "
            setups.append("uv sync --locked")
            caches.append("~/.cache/uv")
            reads += [p for p in ("~/.local/share/uv/python",) if Path(p).expanduser().is_dir()]
        elif text("poetry.lock"):
            before = "poetry run "
            setups.append("poetry install")
            caches.append("~/.cache/pypoetry")
        else:
            before, venv = ".venv/bin/", True
            wants = [f"-r {n}" for n in ("requirements.txt", "requirements-dev.txt") if text(n)]
            if not wants or "[build-system]" in project:
                extra = next((e for e in ("dev", "test", "tests") if re.search(rf"(?m)^{e}\s*=", project)), "")
                wants.append(f"-e '.[{extra}]'" if extra else "-e .")
            tools = [t for t in ("pytest", "ruff") if t in project + needs or (t == "pytest" and (root / "tests").is_dir())]
            setups.append("python3 -m venv .venv && echo .venv >> .git/info/exclude && .venv/bin/pip install -q "
                          + " ".join(wants + tools))
            caches.append("~/.cache/pip")
        if "pytest" in project + needs or (root / "pytest.ini").is_file() or list(root.glob("tests/test_*.py")):
            checks.append(("test", before + "pytest -q"))
        if "ruff" in project + needs or (root / "ruff.toml").is_file():
            checks.append(("lint", before + "ruff check"))
    if text("package.json"):
        sources.append("package.json")
        try:
            scripts = json.loads(text("package.json")).get("scripts", {})
        except ValueError:
            scripts = {}
        tool = "pnpm" if text("pnpm-lock.yaml") else "yarn" if text("yarn.lock") else "npm"
        setups.append({"npm": "npm ci" if text("package-lock.json") else "npm install",
                       "pnpm": "pnpm install --frozen-lockfile", "yarn": "yarn install --frozen-lockfile"}[tool])
        hosts.append("registry.yarnpkg.com" if tool == "yarn" else "registry.npmjs.org")
        caches.append({"npm": "~/.npm", "pnpm": "~/.cache/pnpm", "yarn": "~/.cache/yarn"}[tool])
        checks += [(kind, f"{tool} run {name}") for name, kind in
                   (("test", "test"), ("lint", "lint"), ("typecheck", "types"), ("build", "build"))
                   if name in scripts and "no test specified" not in scripts[name]]
    if text("Cargo.toml"):
        sources.append("Cargo.toml")
        checks.append(("test", "cargo test"))
        setups.append("cargo fetch")
        hosts += ["index.crates.io", "static.crates.io"]
        caches += ["~/.cargo/registry", "~/.cargo/git"]
    if text("go.mod"):
        sources.append("go.mod")
        checks += [("test", "go test ./..."), ("lint", "go vet ./...")]
        setups.append("go mod download")
        hosts += ["proxy.golang.org", "sum.golang.org"]
        caches += ["~/go/pkg/mod", "~/.cache/go-build"]
    if not checks:
        for name in ("test", "check"):
            if re.search(rf"(?m)^{name}:", text("Makefile")):
                checks.append(("test", f"make {name}"))
                sources.append("the Makefile")
                break
    return {"checks": checks, "setup": " && ".join(setups), "hosts": hosts, "caches": caches, "reads": reads,
            "venv": venv, "source": " and ".join(sources)}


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
                   if where and P.opens_tools(os.path.dirname(where))})


# --- the setup of one repository ---------------------------------------------------------------

class Setup:
    def __init__(self, path):
        top = run("git", "rev-parse", "--show-toplevel", cwd=path)
        if top.returncode != 0:
            P.die(f"{path} is not in a git repository. Make one with a GitHub remote, then run this again")
        self.root = Path(top.stdout.strip())
        self.url = run("git", "config", "--get", "remote.origin.url", cwd=self.root).stdout.strip()
        self.owner, self.name = P.github_name(self.url)
        if not self.owner:
            P.die(f"the remote `origin` must be on GitHub, and it is {self.url or 'not set'}")
        self.repo = P.repo_slug(self.url)
        self.folder = P.STATE / "setup"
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
        return P.gh(self.root, f"repos/{self.owner}/{self.name}/{path}".rstrip("/"), method, data)

    def fetch(self):
        """The runner's own clone, with the default branch as it is on GitHub now."""
        if self.base is None:
            self.base = P.base_clone(self.repo, self.url)
        return self.base

    @cached_property
    def empty(self):
        """No branch on GitHub, and no commit here."""
        there = self.git("ls-remote", "--heads", "origin")
        if there.returncode != 0 or there.stdout.strip():
            return False
        if self.git("rev-parse", "--verify", "-q", "HEAD").returncode == 0:
            P.die("the repository is empty on GitHub, and it has commits here. Push them, then run this again: git push -u origin HEAD")
        return True

    def first_commit(self):
        """After the yes: a commit with no file, so nothing of the person's goes out unseen."""
        if not self.empty:
            return
        if "push" not in self.record["grants"]:
            P.die("the repository has no commit, and `push` is not in --allow: make the first commit yourself and push it")
        branch = self.default()
        tree = run("git", "hash-object", "-t", "tree", "-w", "/dev/null", cwd=self.root).stdout.strip()
        made = self.git("commit-tree", tree, "-m", "chore: start the repository")
        done = made if made.returncode else self.git("push", "-q", "origin", f"{made.stdout.strip()}:refs/heads/{branch}")
        if done.returncode != 0:
            P.die(f"the first commit did not go out: {last_line(done)}")
        self.git("fetch", "-q", "origin")
        self.git("update-ref", f"refs/heads/{branch}", made.stdout.strip())
        self.empty = False

    def default(self):
        return self.branch() if self.empty else P.default_branch(self.fetch())

    def branch(self):
        return self.git("symbolic-ref", "--short", "-q", "HEAD").stdout.strip()

    def merged_config(self):
        """config.toml on the default branch, or {}."""
        if self.empty:
            return {}
        try:
            return tomllib.loads(P.read_at_default(self.fetch(), CONFIG) or "")
        except ValueError:
            return {}

    def installed(self):
        """The setup's files are on the default branch: nothing in the repository is left to do."""
        return bool(self.merged_config().get("sandbox", {}).get("verified"))

    def on_branch(self, path):
        """A file as committed on `pulsar-init`, or None."""
        shown = self.git("show", f"refs/heads/{BRANCH}:{path}")
        return shown.stdout if shown.returncode == 0 else None

    def read(self, path):
        """An installed file where it now lives: the default branch, the checkout on `pulsar-init`,
        or that branch's last commit when the person works on another one."""
        if self.installed():
            return P.read_at_default(self.base, path)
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
        write(self.record_file, json.dumps(self.record, indent=1) + "\n")

    def refuse_old(self):
        """An install of another version is an update, which this program does not do."""
        if (self.root / ".pulsar").is_dir():
            P.die("this repository has an old `.pulsar/` folder. `/pulsar:init` moves it: this is an update, not a setup")
        have = self.merged_config().get("version")
        if have and P.version_key(have) > P.version_key(P.VERSION):
            P.die(f"the repository's pulsar files are version {have} and this program is {P.VERSION}: update the plugin")
        unfinished = self.record.get("answers") and not self.record.get("ready")
        if have and P.version_key(have) < P.version_key(P.VERSION) and not unfinished:
            P.die(f"pulsar {have} is installed here, and this is {P.VERSION}. `/pulsar:init` updates it; setup changes nothing")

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
                             "(\"identity\": \"app\") the agents cannot write code by themselves, and pulsar holds the branches. "
                             "Or make the repository public, or use a paid plan", "you") from None
            raise Stop(f"GitHub did not give the protection of {branch}: {said.splitlines()[0][:160]}") from None

    def siblings(self):
        return {"azimuth": (self.root / ".skills/azimuth/azimuth.toml").is_file(),
                "parallax": (self.root / "docs/parallax/parallax.toml").is_file()}

    def propose(self, about):
        """Every value of the setup with a good default, and where each came from."""
        eco, ci, sources, look, notes = ecosystem(self.root), ci_commands(self.root), {}, [], []
        if self.siblings()["azimuth"]:
            checks, sources["checks"] = {}, "azimuth's own check command"
        elif ci:
            checks = named([(kind, command) for kind, command, _ in ci])
            if eco["venv"]:  # the CI has its tools on the PATH; here they are in the environment the setup makes
                checks = {k: re.sub(r"^(python3? |pytest|ruff|mypy|flake8|pyright)", r".venv/bin/\1", c) for k, c in checks.items()}
            sources["checks"] = "the CI: " + ", ".join(sorted({f for _, _, f in ci}))
        elif eco["checks"]:
            checks, sources["checks"] = named(eco["checks"]), eco["source"]
        else:
            checks, sources["checks"] = {"whitespace": "git show --check --format= HEAD"}, "nothing found"
            look.append({"key": "checks", "why": "No test, lint or build command was found. Read the repository and give "
                         "the commands that must pass. The proposed check sees only spaces at the end of a line."})
            notes.append("No test command was found: the agents check only spaces until you name one in `[checks]`.")
        sources["environment.setup"] = eco["source"] or "nothing to build"
        reads = ["~/.gitconfig"] + [p for p in ("~/.config/git",) if Path(p).expanduser().exists()] + eco["caches"] + eco["reads"]
        for command in [*checks.values(), eco["setup"]]:
            where = tool_in_home(first_word(command))
            if where and not P.opens_tools(os.path.dirname(where)):
                top = where.split("/")[1]
                reads.append(f"~/{top}" if top in TOOL_HOMES else os.path.dirname(where))
        reads = [r for r in dict.fromkeys(reads) if not P.opens_tools(r)]
        account = P.account_file(self.repo)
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
            sources["trust.people"] = "you: the owner is an organization"
        sources.update({"sandbox": "the home folder is hidden; the package caches are open", "timezone": "this computer",
                        "schedules": "pulsar's defaults", "protect.paths": "the CI and the files that set the checks"})
        answers = {
            "checks": checks,
            "environment": {"setup": eco["setup"], "setup_roles": ["code", "review"]},
            "sandbox": {"allowed_domains": list(dict.fromkeys(["github.com", "api.github.com"] + eco["hosts"])),
                        "deny_read": ["~"], "allow_read": reads, "allow_write": eco["caches"]},
            "protect": {"paths": ([".github/workflows/"] if (self.root / ".github/workflows").is_dir() else [])
                        + [p for p in PROTECT if (self.root / p).is_file()]},
            "review": {"scope": "agents"},
            "trust": {"people": people},
            "ci": {"runs_checks": False},
            "timezone": time_zone(),
            # The control page shows a report that no model writes: the reporter's daily session is there, by hand.
            "schedules": {**constellations(), "morning-report": ""},
            "method": "lion",
            "account": account,
            "identity": "app",
        }
        return answers, sources, look, notes

    def facts(self):
        """Read-only: nothing is written, not even in the runner's own folder."""
        errors = []
        try:
            about = self.api() or {}
        except (RuntimeError, OSError) as error:
            about = {}
            errors.append(f"GitHub cannot be read: {str(error).splitlines()[0] if str(error) else 'no answer'}")
        branch = about.get("default_branch", "")
        answers, sources, look, notes = self.propose(about)
        look += [dict(zip(("key", "why"), p.split(": ", 1))) for p in value_problems(answers, self.root)]
        protection = "not read"
        if branch:
            try:
                protection = "protected" if self.protection(branch) else "none"
            except Stop as stop:
                protection = str(stop)
        def count(kind):
            try:
                return len([i for i in self.api(f"{kind}?state=open&per_page=100") or [] if "pull_request" not in i])
            except (RuntimeError, OSError):
                return None
        text = self.git("show", f"origin/{branch}:{CONFIG}").stdout if branch else ""
        have = re.search(r'(?m)^version\s*=\s*"([^"]+)"', text)
        scopes = P.gh_scopes() if shutil.which("gh") else None
        return {
            "repository": {"name": f"{self.owner}/{self.name}", "path": str(self.root), "default_branch": branch,
                           "branch": self.branch(), "clean": not self.git("status", "--porcelain").stdout.strip(),
                           "private": about.get("private"), "owner_type": (about.get("owner") or {}).get("type"),
                           "you_are_admin": (about.get("permissions") or {}).get("admin"),
                           "protection": protection, "open_issues": count("issues") if about else None,
                           "open_milestones": count("milestones") if about else None, "source": "git and GitHub"},
            "computer": {"tools": {t: bool(shutil.which(t)) for t in (the_agent().program, *PACKAGES)},
                         "sandbox": the_agent().sandbox_problem() or "works" if shutil.which("bwrap") else "bwrap is missing",
                         "linger": P.connectors.timer().outlives_login(),
                         "gh_can_push_workflows": None if scopes is None else "workflow" in scopes,
                         "accounts": [str(p) for p in the_agent().accounts()],
                         **P.on_this_computer(Path(answers["account"]).expanduser()),
                         "runner": P.file_version(P.INSTALLED) or "not installed", "source": "this computer"},
            "existing": {"pulsar": have.group(1) if have else "old .pulsar folder" if (self.root / ".pulsar").is_dir() else None,
                         **self.siblings(), "setup": "finished" if self.record.get("ready") else
                         "started" if self.record.get("answers") else "not started"},
            "proposed": answers, "sources": sources, "look": look, "notes": notes, "errors": errors}

    # the plan

    def labels(self):
        return ["ci"] + ([] if self.siblings()["azimuth"] else list(P.WORK_STATES))

    def plan(self, given):
        """Checks the answers and writes the plan: the exact changes, under a number made from them."""
        try:
            about = self.api() or {}
        except (RuntimeError, OSError) as error:
            P.die(f"GitHub cannot be read: {str(error).splitlines()[0] if str(error) else 'no answer'}. Run `gh auth login`")
        if not about.get("default_branch"):
            P.die("GitHub gives no default branch for this repository")
        self.refuse_old()
        answers, sources, _, notes = self.propose(about)
        old = self.record.get("answers")
        if old:
            answers, sources, notes = old, {}, []
        if self.installed():  # the repository has its values: a new computer takes them as they are
            config = self.merged_config()
            answers["checks"] = config.get("checks", {})
            answers["environment"] = {"setup": config.get("environment", {}).get("setup", ""),
                                      "setup_roles": config.get("environment", {}).get("setup_roles", ["code", "review"])}
            for part in ("sandbox", "protect", "trust"):
                answers[part] = {k: config.get(part, {}).get(k, []) for k in SCHEMA[part]}
            answers["review"]["scope"] = config.get("review", {}).get("scope", "all")
            answers["timezone"] = config.get("schedule", {}).get("timezone") or answers["timezone"]
            answers["identity"] = "app" if config.get("identity", {}).get("github_app") else "tokens"
            sources, notes = {}, []
        problems = problems_of(given, answers)
        if not problems:
            answers = merge(answers, given)
            problems = value_problems(answers, self.root)
        if problems:
            P.die("the answers are refused; nothing changed:\n" + "\n".join(f"- {p}" for p in problems))
        for key in given:
            sources.pop(key, None)
            for part in given[key] if isinstance(given[key], dict) else ():
                sources.pop(f"{key}.{part}", None)
        if "checks" in given:
            notes = [n for n in notes if "test command" not in n]
        branch = self.default()
        app, default_now, collect_now, protect = answers["identity"] == "app" or P.has_app(self.repo), None, None, {}
        try:
            default_now, collect_now = self.protection(branch), self.protection(P.COLLECT)
            protect[branch] = protection_body(default_now, -1, True)
        except Stop as stop:
            if not (app and isinstance(stop, NoPlan)):
                P.die(str(stop))
        if app and protect:
            protect[P.COLLECT] = protection_body(collect_now, "<the agents' app>", False)
        number = digest([P.VERSION, self.url, answers, protect, self.labels()])[:10]
        text = self.plan_text(number, answers, sources, notes, protect, {branch: default_now, P.COLLECT: collect_now}, about)
        plans = self.folder / "plans"
        plans.mkdir(parents=True, exist_ok=True)
        write(plans / f"{number}.json", json.dumps({
            "number": number, "repo": self.repo, "root": str(self.root), "answers": answers, "text": text, "short": self.short_text(answers, protect, about), "notes": len(notes),
            "protect": {b: digest(body) for b, body in protect.items()}}, indent=1))
        return number, text

    def short_text(self, a, protect, about):
        """What the yes is for, in 8 lines at most. `details` shows the plan itself."""
        starts, branch = sum(bool(s) for s in a["schedules"].values()), self.default()
        issues = about.get("open_issues_count") or 0
        checks = ", ".join(a["checks"].values()) or "azimuth's checks"
        return "\n".join(filter(None, [
            f"Pulsar for {self.owner}/{self.name}: agents work here on a timer, and you merge what they make.\n",
            f"- Checks that must pass: {checks[:80]}{'...' if len(checks) > 80 else ''}",
            f"- This computer: the runner and {starts} timers. They run while you are logged out, on your {the_agent().name} plan",
            f"- GitHub: labels, the branch `{BRANCH}`{f', a first commit on `{branch}`' if self.empty else ''} and a pull request",
            f"- After your merge: you change `{branch}` only through pull requests" if protect else
            f"- After your merge: pulsar holds `{branch}`. GitHub protects no branch of a private repository on a free plan",
            "- You: " + ("press two buttons for the agents' app" if a["identity"] == "app" else "save two tokens") + ", then merge the pull request",
            f"- Your open issues, {issues} with the pull requests: the planner sorts them, and closes what the code has overtaken" if issues else ""]))

    def plan_text(self, number, a, sources, notes, protect, now, about):
        def source(key):
            return f"   (from: {sources[key]})" if key in sources else ""
        branch, out = self.default(), []
        say = out.append
        say(f"Pulsar setup for {self.owner}/{self.name}, plan {number}\n")
        say("Scheduled agents will work on this repository. Their work waits on `agents/pulsar/main` until you take it.\n")
        say("What the agents get")
        for name, command in a["checks"].items() or [("checks", "azimuth's")]:
            say(f"- check {name}: {command}{source('checks')}")
        say(f"- setup of a fresh copy: {a['environment']['setup'] or 'none'}{source('environment.setup')}")
        say(f"- network: only {', '.join(a['sandbox']['allowed_domains'])}")
        hidden = ", ".join(a["sandbox"]["deny_read"]) or "only your logins and keys"
        say(f"- hidden files: {hidden}; open to read: {', '.join(a['sandbox']['allow_read']) or 'nothing'}")
        say(f"- writes outside their copy: {', '.join(a['sandbox']['allow_write']) or 'none'}")
        say(f"- files only you change: pulsar's own{''.join(', ' + p for p in a['protect']['paths'])}")
        say(f"- people they listen to: you{''.join(', ' + p for p in a['trust']['people'])}")
        say("- your own pull requests: " + ("no review; a small workflow passes them" if a["review"]["scope"] == "agents"
                                            else "the reviewer decides them too; a pause stops them"))
        starts = [f"{n} {s}" for n, s in a["schedules"].items() if s]
        say(f"- starts, {a['timezone']}: {'; '.join(starts) or 'none'}")
        say(f"- by hand only: {', '.join(n for n, s in a['schedules'].items() if s == '') or 'none'}")
        say(f"- builder's method: {a['method']}")
        say(f"- {the_agent().account_word}: {a['account']}{source('account')}")
        say("- GitHub identity: " + ("their own GitHub App" if a["identity"] == "app" else "your personal tokens, one for each role"))
        say("\nOn this computer")
        say(f"- install the runner {P.VERSION} in {P.INSTALLED}")
        say(f"- run the checks once in the sandbox, on your {the_agent().name} plan; then make {len(starts)} timers")
        say("- let the timers run while you are logged out (linger)")
        if the_agent().skill_commands() and not P.plugin_copies():
            say(f"- add pulsar's skills to {the_agent().name}")
        say("\nNothing changes in the repository: it has pulsar already" if self.installed()
            else f"\nIn the repository, on the new branch `{BRANCH}`")
        if not self.installed():
            say(f"- add .skills/pulsar/ and {', '.join(compare.SINGLE.values())}")
            say("- add a section to CLAUDE.md and two hooks to .claude/settings.json; everything else in them stays")
        say("\nOn GitHub")
        if self.empty:
            say(f"- push: the first commit of `{branch}`, with no file in it")
        say(f"- labels: create the labels {', '.join(self.labels())}, and the milestone {P.BUCKET}")
        say(f"- push: push `{BRANCH}`, and after your merge make the branch `{P.COLLECT}`")
        say(f"- pr: open a pull request from `{BRANCH}` into `{branch}`")
        say("- protect: after your merge, set branch protection. You then change "
            f"`{branch}` only through pull requests, administrators too" if protect else
            "- protect: nothing. GitHub protects no branch of a private repository on a free plan, so pulsar holds the lock:\n"
            "    the agents' login reads code and writes none, and the runner checks each push and merge.\n"
            f"    Only you merge into `{branch}`. Nothing on GitHub stops a mistake of your own there")
        for name, body in protect.items():
            say(f"    now  {name}: {'no protection' if not now.get(name) else json.dumps(protection_body(now[name], None, False))}")
            say(f"    then {name}: {json.dumps(body)}")
        issues = about.get("open_issues_count") or 0
        if issues:
            notes = notes + [f"Open issues and pull requests: {issues}. The planner puts your issues with no milestone in "
                             f"{P.BUCKET}. It closes an issue that the code has overtaken, with its evidence."]
        if hidden_tools(a):
            notes = notes + [f"The sandbox hides {', '.join(hidden_tools(a))}: the setup will tell you what to run."]
        if notes:
            say("\nRead this\n" + "\n".join(f"- {n}" for n in notes))
        say("\nYour part after the yes")
        say("- " + ("the agents' GitHub App: press \"Create\", then \"Install\", on GitHub" if a["identity"] == "app" else
                    "save two tokens: `pulsar tokens` shows the steps"))
        say("- merge the pull request in the browser. The setup waits for it and goes on by itself")
        return "\n".join(out)

    # the yes

    def accept(self, number, allow, asked=False):
        """Take a plan as accepted. In a coding agent's session the yes is the answer to the question that the
        plugin's hook shows; in a terminal the program asks. A caller with neither is refused."""
        try:
            plan = json.loads((self.folder / "plans" / f"{number}.json").read_text())
        except (OSError, ValueError):
            P.die(f"there is no plan {number} here: run `pulsar setup plan`")
        if plan["repo"] != self.repo:
            P.die(f"plan {number} is for {plan['repo']}, and this is {self.repo}")
        fresh, _ = self.plan(plan["answers"])
        if fresh != number:
            P.die(f"something changed since plan {number} was shown. Run `pulsar setup plan` and show the new one")
        if P.in_agent_session():
            note = self.folder / "plans" / f"{number}.asked"
            try:
                shown = json.loads(note.read_text())
                good = sorted(shown["allow"]) == sorted(allow) and 0 <= time.time() - shown["at"] < ASKED_SECONDS
                note.unlink()
            except (OSError, ValueError, KeyError, TypeError):
                good = False
            if not good:
                P.die("no question was shown to the person for this plan, so nothing changed. The plugin's hook shows it "
                      f"when this command runs by itself in {the_agent().shell_tool}. Or the person runs, in a terminal:\n"
                      f"cd {shlex.quote(str(self.root))} && {P.INSTALLED if P.INSTALLED.is_file() else Path(P.__file__).resolve()} "
                      f"setup apply --plan {number} --allow {','.join(allow)}")
        elif not asked:
            if not sys.stdin.isatty():
                P.die("a person must say yes to this plan: run this command in a terminal")
            without = [a for a in ACTIONS if a not in allow]
            print("\n" + plan["short"] + (f"\n- Not allowed, so the setup waits there: {', '.join(without)}" if without else ""))
            more = f"details ({plan['notes']} to read)" if plan["notes"] else "details"
            while (said := input(f"\nStart? [Y/n], or {more}: ").strip().lower()) == "details":
                print("\n" + plan["text"])
            if said not in ("", "y", "yes"):
                P.die("nothing changed")
        # A branch or a check that was good stays good: only the measured state counts.
        self.save(answers=plan["answers"], version=P.VERSION, accepted=number, root=str(self.root), ready="",
                  grants={a: plan["protect"] if a == "protect" else True for a in allow})

    def allowed(self, action):
        if action not in self.record.get("grants", {}):
            raise Stop(f"not in --allow: `{action}`. Run `pulsar setup plan`, then apply it with `{action}` allowed", "you")

    # the files

    def wanted_config(self):
        """(section, key) -> value, from the answers and from what later steps found."""
        a = self.record["answers"]
        want = {("checks", k): v for k, v in a["checks"].items()}
        want.update({("sandbox", k): v for k, v in a["sandbox"].items()})
        want.update({("environment", k): v for k, v in a["environment"].items()})
        want.update({("protect", "paths"): a["protect"]["paths"], ("trust", "people"): a["trust"]["people"],
                     ("review", "scope"): a["review"]["scope"], ("ci", "runs_checks"): a["ci"]["runs_checks"],
                     ("schedule", "timezone"): a["timezone"]})
        if a["identity"] == "app" and P.has_app(self.repo):
            try:
                want["identity", "github_app"] = P.app_identity(self.repo)["slug"]
            except (P.AppError, KeyError, OSError):
                pass  # the identity gate says what is wrong
        return want

    def config_gaps(self):
        have = self.config()
        def value(section, key):
            return have.get(section, {}).get(key)
        # A key that is not written means its default: an empty text or list, and the two roles.
        unset = {("environment", "setup_roles"): ["code", "review"]}
        gaps = {(s, k): v for (s, k), v in self.wanted_config().items()
                if value(s, k) != v and not (value(s, k) is None and (v in ("", []) or unset.get((s, k)) == v))}
        extra = [k for k in have.get("checks", {}) if k not in self.record["answers"]["checks"]]
        return gaps, extra

    def templates(self):
        """Installed path -> template, without the constellations the answers leave out."""
        out = {t: s for s, t in compare.template_files().items()}
        gone = {n for n, s in self.record["answers"]["schedules"].items() if s is False}
        return {t: s for t, s in out.items() if not (s.startswith("pulsar/constellations/") and Path(s).stem in gone)}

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
            hooks = have.get("hooks", {})
            present = {(event, entry.get("matcher", ""), hook.get("command", ""))
                       for event, entries in hooks.items() for entry in entries for hook in entry.get("hooks", [])}
        except (ValueError, AttributeError, TypeError) as error:
            raise Stop(f"{path} cannot be read as {the_agent().name} settings: {error}. Correct it; it is not changed", "you") from None
        missing = [(event, entry) for event, entries in template["hooks"].items() for entry in entries
                   if any((event, entry.get("matcher", ""), h["command"]) not in present for h in entry["hooks"])]
        if not missing:
            return text
        for event, entry in missing:
            have.setdefault("hooks", {}).setdefault(event, []).append(entry)
        return json.dumps(have, indent=2, ensure_ascii=False) + "\n"

    SHARED = ("CLAUDE.md", ".claude/settings.json")

    def managed(self):
        return [*self.templates(), *self.SHARED]

    def left_out(self):
        """Constellation files that an earlier commit has and the answers now leave out."""
        return [p for p in compare.template_files().values() if p not in self.templates() and self.on_branch(p) is not None]


# --- answers ---------------------------------------------------------------------------------

STRINGS = "a list of texts"
SCHEMA = {
    "checks": dict, "environment": {"setup": str, "setup_roles": STRINGS},
    "sandbox": {"allowed_domains": STRINGS, "deny_read": STRINGS, "allow_read": STRINGS, "allow_write": STRINGS},
    "protect": {"paths": STRINGS}, "review": {"scope": str}, "trust": {"people": STRINGS}, "ci": {"runs_checks": bool},
    "timezone": str, "schedules": dict, "method": str, "account": str, "identity": str,
}
WORDS = {str: "a text", bool: "true or false", dict: "an object", STRINGS: STRINGS}


def problems_of(given, _proposed, schema=None, where=""):
    """Unknown keys and wrong types, one line each with the fix."""
    schema = SCHEMA if schema is None else schema
    if not isinstance(given, dict):
        return [f"{where or 'the answers'}: must be an object"]
    out = []
    for key, value in given.items():
        name = f"{where}{key}"
        if key not in schema:
            out.append(f"{name}: unknown. Use {', '.join(schema)}")
            continue
        kind = schema[key]
        if isinstance(kind, dict):
            out += problems_of(value, None, kind, f"{name}.")
        elif kind == STRINGS:
            if not isinstance(value, list) or not all(isinstance(v, str) and v.strip() for v in value):
                out.append(f"{name}: must be {STRINGS}, each with something in it")
        elif not isinstance(value, kind):
            out.append(f"{name}: must be {WORDS[kind]}")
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
        if not isinstance(text, str) or not text.strip() or re.search(r"[\x00-\x1f\x7f]", text):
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
    out += [f"environment.setup_roles: {r} is no role. Use {', '.join(P.ROLES)}" for r in a["environment"]["setup_roles"] if r not in P.ROLES]
    domains = a["sandbox"]["allowed_domains"]
    out += [f"sandbox.allowed_domains: {d} is no host name. Give a name such as pypi.org, with no address or path" for d in domains
            if not re.fullmatch(r"(\*\.)?([a-z0-9]([a-z0-9-]*[a-z0-9])?\.)+[a-z][a-z0-9-]*", d)]
    out += [f"sandbox.allowed_domains: {d} is missing, and no agent works without it" for d in ("github.com", "api.github.com") if d not in domains]
    secret = [*P.hidden_paths(), "~/.aws", "~/.gnupg", "~/.kube", "~/.docker", "~/.netrc", "~/.npmrc",
              *(str(folder) for agent in P.connectors.AGENTS.values() for folder in agent.private_folders())]
    for key in ("allow_read", "allow_write"):
        for path in a["sandbox"][key]:
            if not re.match(r"[~/]", path) or ".." in Path(path).parts:
                out.append(f"sandbox.{key}: {path} must start with ~/ or / and have no `..`")
            elif P.opens_tools(path):
                out.append(f"sandbox.{key}: {path} opens a folder of tools or keys that other programs use. Leave it out, or open a cache")
            elif any(covers(path, s) or covers(s, path) for s in secret):
                out.append(f"sandbox.{key}: {path} opens a login or a key. Leave it out")
    for path in a["protect"]["paths"]:
        if path.startswith(("/", "~")) or ".." in Path(path).parts:
            out.append(f"protect.paths: {path} must be a path from the top of the repository")
    out += [f"trust.people: {p} is no GitHub login" for p in a["trust"]["people"] if not re.fullmatch(r"[A-Za-z0-9-]+", p)]
    for key, value, good in (("review.scope", a["review"]["scope"], ("agents", "all")), ("identity", a["identity"], ("app", "tokens")),
                             ("method", a["method"], tuple(sorted(p.stem for p in (TEMPLATES / "pulsar/methods").glob("*.md"))))):
        if value not in good:
            out.append(f"{key}: {value} is not one of {', '.join(good)}")
    try:
        zoneinfo.ZoneInfo(a["timezone"])
    except (ValueError, OSError, zoneinfo.ZoneInfoNotFoundError):
        out.append(f"timezone: {a['timezone']!r} is no time zone. Give a name such as Europe/Paris")
    known = constellations()
    for name, schedule in a["schedules"].items():
        if name not in known:
            out.append(f"schedules.{name}: unknown. Use {', '.join(known)}")
        elif schedule is not False and not isinstance(schedule, str):
            out.append(f"schedules.{name}: give a schedule, \"\" for by hand only, or false to leave it out")
        elif schedule:
            problem = calendar_problem(schedule)
            if problem:
                out.append(f"schedules.{name}: {problem}. An example: *-*-* 01:00:00")
    if all(s is False for s in a["schedules"].values()):
        out.append("schedules: keep one constellation, or no agent ever runs")
    account = Path(a["account"]).expanduser()
    if not account.is_dir():
        out.append(f"account: {a['account']} is not a folder. Give the {the_agent().name} configuration folder, {the_agent().default_account()} by default")
    return out


def covers(outer, inner):
    outer, inner = (os.path.normpath(os.path.expanduser(p)) for p in (outer, inner))
    return outer == inner or inner.startswith(outer.rstrip("/") + "/")


def command_problems(command, root, setup):
    word = first_word(command)
    if not word:
        return []
    if "/" in word:  # a file the setup makes, such as .venv/bin/pytest, is not here yet
        there = (root / word).exists() if not word.startswith(("/", "~")) else Path(word).expanduser().exists()
        return [] if there or setup else [f"there is no {word} in the repository, and no setup command makes it"]
    return [] if shutil.which(word) else [f"`{word}` is not on this computer. Install it, or use the command that this repository has"]


# --- TOML and front matter, one line at a time, so comments and the rest of a file stay --------

def toml_value(value):
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, list):
        return "[" + ", ".join(toml_value(v) for v in value) + "]"
    return str(value) if isinstance(value, (int, float)) else json.dumps(value, ensure_ascii=False)


def set_toml(text, section, key, value):
    """`text` with `key` of `[section]` set ("" is the top); value None takes the key out. It takes the
    line of the key, else the template's commented example, else a new line at the section's end."""
    lines = text.splitlines()
    heads = [i for i, line in enumerate(lines) if re.match(r"\s*\[", line)]
    if section:
        start = next((i for i in heads if lines[i].split("#")[0].strip() == f"[{section}]"), None)
        if start is None:
            lines += ["", f"[{section}]"]
            start = len(lines) - 1
            heads.append(start)
        start += 1
    else:
        start = 0
    end = next((i for i in heads if i >= start), len(lines))
    new = f"{key} = {toml_value(value)}"
    live = next((i for i in range(start, end) if re.match(rf'\s*"?{re.escape(key)}"?\s*=', lines[i])), None)
    example = next((i for i in range(start, end) if re.match(rf"\s*#\s*{re.escape(key)}\s*=", lines[i])), None)
    if value is None:
        if live is not None:
            del lines[live]
    elif live is not None:
        lines[live] = new
    elif example is not None:
        lines[example] = new
    else:
        while end > start and not lines[end - 1].strip():
            end -= 1
        lines.insert(end, new)
    out = "\n".join(lines) + "\n"
    try:
        parsed = tomllib.loads(out)
        good = (parsed.get(section, {}) if section else parsed).get(key) == value
    except ValueError:
        good = False
    if not good:
        raise Stop(f"`{key}` under `[{section}]` cannot be set by program. Write by hand: {new}", "you")
    return out


def set_front(text, key, value):
    return re.sub(rf"(?m)^{key}:.*$", f"{key}: {value}", text, count=1)


# --- branch protection -------------------------------------------------------------------------

FLAGS = ("required_linear_history", "allow_force_pushes", "allow_deletions", "block_creations",
         "required_conversation_resolution", "lock_branch", "allow_fork_syncing")


def names_of(holders):
    return {"users": [u["login"] for u in holders.get("users", [])], "teams": [t["slug"] for t in holders.get("teams", [])],
            "apps": [a["slug"] for a in holders.get("apps", [])]}


def protection_body(now, source, admins):
    """What to send GitHub: the protection as it is, with what pulsar needs. GitHub replaces all of it, so
    each setting that is there now is sent again. `source` is the app that must post the review, -1
    for any; None keeps the protection as it is, to show it."""
    now = now or {}
    status = now.get("required_status_checks") or {}
    checks = [{"context": c["context"], "app_id": -1 if c.get("app_id") is None else c["app_id"]}
              for c in status.get("checks") or [{"context": c} for c in status.get("contexts", [])]]
    if source is not None:
        checks = [c for c in checks if c["context"] != P.REVIEW] + [{"context": P.REVIEW, "app_id": source}]
    reviews = now.get("required_pull_request_reviews")
    if reviews is not None:
        kept = {k: reviews[k] for k in ("dismiss_stale_reviews", "require_code_owner_reviews", "required_approving_review_count",
                                        "require_last_push_approval") if k in reviews}
        kept.update({k: names_of(reviews[k]) for k in ("dismissal_restrictions", "bypass_pull_request_allowances") if reviews.get(k)})
        reviews = kept
    elif source is not None:
        reviews = {"required_approving_review_count": 0}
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
    tools = [agent.program, "git", "gh", *agent.sandbox_tools, "openssl"]
    missing = [t for t in tools if not shutil.which(t)]
    fixes = []
    packages = [PACKAGES[t] for t in missing if t in PACKAGES]
    if packages:
        fixes.append("sudo apt install " + " ".join(packages) if shutil.which("apt") else "install " + ", ".join(packages))
    if agent.program in missing:
        fixes.append(agent.state(agent.default_account()).reason)
    hidden = [] if s.installed() else hidden_tools(s.record["answers"])
    fixes += [f"sudo install -m 755 {Path(h).expanduser().resolve()} /usr/local/bin/   (the sandbox hides {h})" for h in hidden]
    if fixes:
        raise Stop("; ".join(fixes), "you")
    return ", ".join(tools)


def do_tools(s):
    offer(packages_command(), "This computer lacks some packages")
    if not shutil.which(the_agent().program):
        offer(the_agent().install_command(), f"{the_agent().name} is not installed")
        there = Path.home() / ".local/bin"  # where an installer puts a program, and this process does not look yet
        if (there / the_agent().program).exists() and str(there) not in os.environ.get("PATH", "").split(os.pathsep):
            os.environ["PATH"] = f"{there}{os.pathsep}{os.environ.get('PATH', '')}"
    for hidden in [] if s.installed() else hidden_tools(s.record["answers"]):
        offer(["sudo", "install", "-m", "755", str(Path(hidden).expanduser().resolve()), "/usr/local/bin/"], f"The sandbox hides {hidden}, which a check needs")


def do_github(_s):
    scopes = P.gh_scopes()
    if scopes is not None and "workflow" not in scopes:
        offer(["gh", "auth", "refresh", "-h", "github.com", "-s", "workflow"], "Your GitHub login cannot push a workflow file")


def do_sandbox(_s):
    if shutil.which("apt") and Path("/etc/apparmor.d").is_dir():
        offer(["bash", "-c", APPARMOR], "Ubuntu keeps bubblewrap from making a sandbox. This allows it for bubblewrap alone")


def gate_github(s):
    try:
        about = s.api() or {}
    except (RuntimeError, OSError) as error:
        raise Stop(f"{str(error).splitlines()[0] if str(error) else 'no answer'}. Run: gh auth login", "you") from None
    if not (about.get("permissions") or {}).get("admin"):
        raise Stop(f"your GitHub login is no administrator of {s.owner}/{s.name}, so it cannot protect a branch. "
                   "Log in as one: gh auth login", "you")
    scopes = P.gh_scopes()
    if scopes is not None and "workflow" not in scopes:
        raise Stop("your login cannot push a workflow file. Run in a terminal: gh auth refresh -h github.com -s workflow", "you")
    if s.record["answers"]["identity"] == "app":
        with tempfile.TemporaryDirectory() as probe:  # where git would push, after insteadOf and pushInsteadOf
            s.git("init", "-q", probe)
            s.git("-C", probe, "remote", "add", "origin", f"https://github.com/{s.owner}/{s.name}.git")
            pushed_to = s.git("-C", probe, "remote", "get-url", "--push", "origin").stdout.strip()
        if not (pushed_to.startswith("https://github.com/") or Path(pushed_to).is_dir()):
            raise Stop(f"your git config sends pushes for https://github.com/ to {pushed_to}, so the agents would push as you. "
                       "Take that `insteadOf` line out of your git config, or answer \"identity\": \"tokens\"", "you")
    try:
        s.protection(s.default())
    except NoPlan:
        if s.record["answers"]["identity"] != "app" and not P.has_app(s.repo):
            raise
    return f"administrator of {s.owner}/{s.name}"


def gate_sandbox(_s):
    problem = the_agent().sandbox_problem()
    if problem:
        raise Stop(f"bubblewrap cannot make a sandbox: {problem}. On Ubuntu, run in a terminal:\n{APPARMOR}", "you")
    return "bubblewrap makes one"


def gate_runner(_s):
    if not P.INSTALLED.is_file():
        raise Stop("the runner is not installed")
    if not P.package.same(P.INSTALLED, P.__file__):
        raise Stop(f"{P.INSTALLED} is version {P.file_version(P.INSTALLED) or 'unknown'}, and the plugin is {P.VERSION}")
    return f"{P.VERSION}, {P.INSTALLED}"


def do_runner(_s):
    have = P.file_version(P.INSTALLED)
    if have and P.version_key(have) > P.version_key(P.VERSION):
        raise Stop(f"the runner on this computer is {have}, newer than this plugin ({P.VERSION}). Update the plugin", "you")
    if have == P.VERSION:
        raise Stop(f"{P.INSTALLED} has the plugin's version and other content: somebody changed it. To replace it, "
                   f"run in a terminal: {Path(P.__file__).resolve()} install", "you")
    with redirect_stdout(StringIO()):
        P.cmd_install(None)


def gate_account(s):
    want = Path(s.record["answers"]["account"]).expanduser()
    if not s.record.get("ready"):  # later the person may move it with `pulsar account`
        if not P.account_file(s.repo).is_file() or P.account_dir(s.repo).resolve() != want.resolve():
            raise Stop(f"the sessions do not use {want} yet")
    folder = P.account_dir(s.repo)
    agent = the_agent()
    if not agent.logged_in(folder):
        raise Stop(f"no login in {folder}. {agent.login_step(folder)}", "you")
    state = agent.state(folder, sandbox=False)  # the sandbox has its own gate
    if not state.ready:
        raise Stop(state.reason, "you")
    return str(folder)


def do_account(s):
    if not s.record.get("ready"):
        P.set_account(s.repo, Path(s.record["answers"]["account"]).expanduser())
    folder = P.account_dir(s.repo)
    if not the_agent().logged_in(folder):
        offer(the_agent().login_command(folder), f"No login in {folder}")


def gate_linger(_s):
    timer = P.connectors.timer()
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
        done = s.git("switch", "-q", "--no-track", "-c", BRANCH, f"origin/{default}")
    if done.returncode != 0:
        raise Stop(f"git could not go to `{BRANCH}`: {last_line(done)}")


def guard_works(s):
    """The guard's own test: it must refuse an agent's edit of the rules, exit 2."""
    if s.installed() or s.branch() != BRANCH:
        return True
    event = json.dumps({"tool_name": "Edit", "tool_input": {"file_path": ".skills/pulsar/RULES.md"}})
    env = {k: v for k, v in os.environ.items() if k != "PULSAR_HUMAN"} | {"CLAUDE_PROJECT_DIR": str(s.root), "PULSAR_CAN": "code"}
    return subprocess.run([sys.executable, str(s.root / ".skills/pulsar/hooks/guard.py")], input=event, env=env, cwd=s.root,
                          capture_output=True, text=True).returncode == 2


def gate_files(s):
    if s.installed():
        return "on the default branch"
    missing = [p for p, t in s.templates().items() if s.read(p) is None and t not in compare.DATA]
    if missing:
        raise Stop(f"{len(missing)} files are missing, such as {missing[0]}")
    for path in s.SHARED:
        text = s.read(path)
        if text is None or s.shared(path, text) != text:
            raise Stop(f"{path} has no part of pulsar's yet")
    gaps, extra = s.config_gaps()
    if gaps or extra:
        raise Stop("config.toml differs from the answers: " + ", ".join([f"[{x}] {k}" for x, k in gaps] + [f"[checks] {k}" for k in extra]))
    for name, schedule in s.record["answers"]["schedules"].items():
        text = s.read(f".skills/pulsar/constellations/{name}.toml") if schedule is not False else None
        if text is not None and tomllib.loads(text).get("schedule", "") != schedule:
            raise Stop(f"the schedule of {name} differs from the answers")
    method = P.parse_agent(s.read(".skills/pulsar/agents/builder.md"))[0].get("method")
    if method != s.record["answers"]["method"]:
        raise Stop(f"the builder's method is {method}")
    if not guard_works(s):
        raise Stop("the guard does not refuse an agent's edit of the rules: .skills/pulsar/hooks/guard.py is not the plugin's")
    return f"{len(s.templates())} files, and the guard refuses an agent's edit"


def do_files(s):
    if s.branch() != BRANCH:
        if s.git("status", "--porcelain").stdout.strip():
            raise Stop(f"the files are changed on `{BRANCH}`, and your checkout has other changes: git stash -u", "you")
        do_branch(s)
    for path in s.SHARED:  # first: a file that cannot be read stops the step before anything is written
        file = s.root / path
        if not file.resolve().is_relative_to(s.root.resolve()):
            raise Stop(f"{path} is a link to a file outside the repository. Make it a file", "you")
        s.shared(path, file.read_text() if file.is_file() else None)
    for path, template in s.templates().items():
        if not (s.root / path).exists():
            write(s.root / path, (TEMPLATES / template).read_text())
            shutil.copymode(TEMPLATES / template, s.root / path)
    gone = {n for n, v in s.record["answers"]["schedules"].items() if v is False}
    for name in gone:
        (s.root / f".skills/pulsar/constellations/{name}.toml").unlink(missing_ok=True)
    text = first = (s.root / CONFIG).read_text()
    gaps, extra = s.config_gaps()
    for (section, key), value in gaps.items():
        text = set_toml(text, section, key, value)
    for key in extra:
        text = set_toml(text, "checks", key, None)
    if text != first:
        have = tomllib.loads(text)
        if have.get("sandbox", {}).get("verified") and proof_of(s, have) != s.record.get("proof", {}).get("of"):
            text = set_toml(text, "sandbox", "verified", "")  # what was verified is not what is written now
        write(s.root / CONFIG, text)
    for name, schedule in s.record["answers"]["schedules"].items():
        file = s.root / f".skills/pulsar/constellations/{name}.toml"
        if schedule is not False and tomllib.loads(file.read_text()).get("schedule", "") != schedule:
            write(file, set_toml(file.read_text(), "", "schedule", schedule or None))
    builder = s.root / ".skills/pulsar/agents/builder.md"
    write(builder, set_front(builder.read_text(), "method", s.record["answers"]["method"]))
    for path in s.SHARED:  # last: from the settings on, the guard is on
        file = s.root / path
        have = file.read_text() if file.is_file() else None
        want = s.shared(path, have)
        if want != have:
            write(file, want)


def gate_labels(s):
    have = {label.get("name") for label in P.gh_all(s.root, f"repos/{s.owner}/{s.name}/labels")}
    missing = [n for n in s.labels() if n not in have]
    if missing:
        raise Stop("labels are missing: " + ", ".join(missing))
    bucket = bucket_of(s)
    if not bucket or bucket.get("state") == "closed":
        raise Stop(f"the milestone {P.BUCKET} is " + ("closed" if bucket else "missing"))
    return f"{len(s.labels())} labels, and the milestone {P.BUCKET}"


def bucket_of(s):
    return next((m for m in s.api("milestones?state=all&per_page=100") or [] if (m.get("title") or "").lower() == P.BUCKET.lower()), None)


def do_labels(s):
    have = {label.get("name") for label in P.gh_all(s.root, f"repos/{s.owner}/{s.name}/labels")}
    for name in s.labels():
        if name not in have:
            s.api("labels", "POST", {"name": name, "color": "5319e7" if name != "ci" else "0e8a16", "description": "pulsar"})
    bucket = bucket_of(s)
    if not bucket:
        s.api("milestones", "POST", {"title": P.BUCKET, "description": ISSUELESS})
    elif bucket.get("state") == "closed":
        s.api(f"milestones/{bucket['number']}", "PATCH", {"state": "open"})


def gate_identity(s):
    if s.record["answers"]["identity"] == "app" or P.has_app(s.repo):
        if not P.has_app(s.repo):
            raise Stop("the agents have no GitHub App yet. `pulsar app` shows the steps: the browser, then your terminal", "you")
        wrong = [f"{item}: {detail}" if detail else item for ok, item, detail in P.app_checks(s.repo, s.url) if not ok]
        if wrong:
            raise Stop("; ".join(wrong) + ". Then run: pulsar app", "you")
        if not s.installed() and ("identity", "github_app") in s.config_gaps()[0]:
            raise Stop("config.toml does not name the app yet. Run: pulsar setup apply")
        return P.app_identity(s.repo)["login"]
    problems = P.token_problems(s.repo)
    if not P.token_file(s.repo, "review").is_file():
        problems.append("the reviewer has no token of its own")
    problems += [f"the token for {t['who']}: {f}" for t in P.token_states(s.repo, s.url) for f in P.token_faults(t)]
    if problems:
        raise Stop("; ".join(problems) + ". `pulsar tokens` shows the steps", "you")
    return "two personal tokens"


def do_identity(s):
    if s.record["answers"]["identity"] == "app" and P.app_by_program():
        P.make_app(s.repo, s.url)
    if P.has_app(s.repo) and not s.installed():
        do_files(s)  # config.toml names the app


def proof_of(s, config):
    """What a passed `pulsar verify` is a proof of: the checks, the setup, the sandbox, and who the agents are."""
    sandbox = {k: v for k, v in config.get("sandbox", {}).items() if k != "verified"}
    return digest([config.get("checks", {}), config.get("environment", {}), sandbox, config.get("identity", {}),
                   s.read(".skills/azimuth/azimuth.toml") is not None])


def gate_verify(s):
    proof = s.record.get("proof", {})
    if proof.get("of") != proof_of(s, s.config()):
        raise Stop("the checks and the login did not run in a session yet, or the settings changed since")
    return f"checks and login passed in a session on {proof['on']}, {proof['minutes']} min"


def do_verify(s):
    before = proof_of(s, s.config())
    folder, place = None, s.root
    try:
        if s.installed() or s.branch() != BRANCH:  # what will run, not what the person has open
            folder = tempfile.mkdtemp(prefix="pulsar-setup-")
            place = Path(folder) / "copy"
            source, ref = (s.base, f"origin/{s.default()}") if s.installed() else (s.root, f"refs/heads/{BRANCH}")
            sha = s.git("rev-parse", ref, cwd=source).stdout.strip()
            for step in (("clone", "-q", "--no-checkout", str(source), str(place)), ("-C", str(place), "checkout", "-q", "--detach", sha),
                         ("-C", str(place), "remote", "set-url", "origin", s.url)):
                done = s.git(*step)
                if done.returncode != 0:
                    raise Stop(f"git could not make a copy to verify: {last_line(done)}")
        print("      the checks and the login run in real sessions now; this takes as long as the checks take", file=sys.stderr, flush=True)
        done = run(P.INSTALLED, "verify", place)
    finally:
        if folder:
            shutil.rmtree(folder, ignore_errors=True)
    if done.returncode != 0:
        said = [line for line in (done.stdout + done.stderr).splitlines() if line.strip()]
        fails = [line for line in said if line.startswith("FAIL")] or said[-6:]
        raise Stop("`pulsar verify` failed:\n" + "\n".join(fails[:12]))
    took = re.search(r"check_minutes = (\d+)", done.stdout)
    s.save(proof={"of": before, "on": dt.date.today().isoformat(), "minutes": int(took.group(1)) if took else 0})


def limits_for(minutes, ci_runs):
    """Longer sessions for checks over 10 minutes: each task pays for the checks at least twice."""
    if minutes <= 10:
        return {}
    return {"builder": {"max_minutes": 60 + 3 * minutes, "max_tasks": 1 if minutes > 30 else 2},
            "reviewer": {"max_minutes": 60 if ci_runs else 30 + 2 * minutes}}


def gate_verified(s):
    config = s.config()
    if not config.get("sandbox", {}).get("verified"):
        raise Stop("`[sandbox] verified` is empty")
    return config["sandbox"]["verified"]


def do_verified(s):
    """Reached only when every gate before it passes: the one place that writes the date."""
    if s.installed():
        return
    do_branch(s)
    proof = s.record["proof"]
    for agent, limits in limits_for(proof["minutes"], s.record["answers"]["ci"]["runs_checks"]).items():
        file = s.root / f".skills/pulsar/agents/{agent}.md"
        text = file.read_text()
        for key, value in limits.items():
            text = set_front(text, key, value)
        write(file, text)
    text = set_toml((s.root / CONFIG).read_text(), "ci", "check_minutes", proof["minutes"])
    write(s.root / CONFIG, set_toml(text, "sandbox", "verified", proof["on"]))


def gate_commit(s):
    if s.installed():
        return "on the default branch"
    if s.branch() == BRANCH and s.git("status", "--porcelain", "-uall", "--", *s.managed()).stdout.strip():
        raise Stop("pulsar's files are not committed")
    missing = [p for p in s.managed() if s.on_branch(p) is None] + s.left_out()
    if missing:
        raise Stop(f"not committed: {', '.join(missing[:3])}")
    return s.git("log", "-1", "--format=%h", f"refs/heads/{BRANCH}").stdout.strip()


def do_commit(s):
    do_branch(s)
    ignored = s.git("check-ignore", *s.managed()).stdout.split()
    if ignored:
        raise Stop(f"git ignores {', '.join(ignored[:3])}, and the agents need it in the repository. Take it out of .gitignore", "you")
    for path in s.SHARED:  # the person's own unsaved change to a shared file never goes into this commit
        before = s.git("show", f"HEAD:{path}")
        old = before.stdout if before.returncode == 0 else None
        if (s.root / path).read_text() != s.shared(path, old):
            raise Stop(f"{path} has a change that is not pulsar's. Commit that change on your own branch first", "you")
    paths = [*s.managed(), *s.left_out()]
    s.git("add", "-A", "--", *paths)
    done = s.git("commit", "-q", "-m", "Set up pulsar", "--", *paths)
    if done.returncode != 0:
        raise Stop(f"git could not commit: {last_line(done)}")


def remote_sha(s, branch):
    return (s.git("ls-remote", "origin", f"refs/heads/{branch}").stdout.split() or [""])[0]


def gate_push(s):
    if s.installed():
        return "on the default branch"
    if remote_sha(s, BRANCH) != s.git("rev-parse", f"refs/heads/{BRANCH}").stdout.strip():
        raise Stop(f"`{BRANCH}` is not on GitHub as it is here")
    return f"origin/{BRANCH}"


def do_push(s):
    done = s.git("push", "-q", "origin", f"refs/heads/{BRANCH}:refs/heads/{BRANCH}")
    if done.returncode != 0:
        raise Stop(f"git could not push `{BRANCH}`: {last_line(done)}")


def setup_pull(s):
    return next(iter(s.api(f"pulls?state=open&head={s.owner}:{BRANCH}&base={s.default()}") or []), None)


def gate_pr(s):
    if s.installed():
        return "merged"
    pull = setup_pull(s)
    if not pull:
        raise Stop("no pull request is open")
    return pull.get("html_url") or f"#{pull['number']}"


def do_pr(s):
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
        P.open_here(pull.get("html_url"))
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
    if not remote_sha(s, P.COLLECT):
        raise Stop(f"the branch `{P.COLLECT}` is not there yet")
    return P.COLLECT


def do_collection(s):
    problem = P.follow_default(s.fetch(), P.COLLECT)
    if problem:
        raise Stop(problem)


def protections(s):
    """Branch -> (the app that must post the review, administrators too)."""
    out = {s.default(): (-1, True)}
    if P.has_app(s.repo):
        out[P.COLLECT] = (P.app_identity(s.repo)["id"], False)
    return out


def protection_gap(now, source, admins):
    checks = (now or {}).get("required_status_checks") or {}
    found = [c for c in checks.get("checks") or [{"context": c} for c in checks.get("contexts", [])] if c.get("context") == P.REVIEW]
    if not now:
        return "has no protection"
    if not found:
        return f"does not require {P.REVIEW}"
    given = -1 if found[0].get("app_id") is None else found[0]["app_id"]
    if given != source:
        return f"takes {P.REVIEW} from " + ("any app" if given == -1 else f"app {given}") + ", not from " + ("any" if source == -1 else f"app {source}")
    if now.get("required_pull_request_reviews") is None:
        return "takes changes without a pull request"
    if admins and not (now.get("enforce_admins") or {}).get("enabled"):
        return "does not bind administrators"
    return ""


def gate_protect(s):
    for branch, (source, admins) in protections(s).items():
        try:
            gap = protection_gap(s.protection(branch), source, admins)
        except NoPlan as none:
            from pulsar_core import desk
            if desk.sessions_write(s.repo, s.url) is False:
                return "pulsar's lock: no session can write code on GitHub, and GitHub has no protection for this repository"
            raise none
        if gap:
            raise Stop(f"{branch} {gap}")
    return ", ".join(protections(s))


def do_protect(s):
    agreed = s.record["grants"]["protect"]
    for branch, (source, admins) in protections(s).items():
        now = s.protection(branch)
        if not protection_gap(now, source, admins):
            continue
        shown = protection_body(now, source if source == -1 else "<the agents' app>", admins)
        if agreed.get(branch) != digest(shown):
            raise Stop(f"the protection of {branch} is not what you saw when you said yes. Run `pulsar setup plan` again", "you")
        s.api(f"branches/{branch}/protection", "PUT", protection_body(now, source, admins))


def gate_timers(s):
    if not s.record.get("ready"):
        raise Stop("the setup is not marked as finished")
    have = {r["constellation"] for r in P.all_routines(s.repo) if r.get("constellation")}
    names = P.sh("git", "ls-tree", "--name-only", f"origin/{s.default()}", ".skills/pulsar/constellations/", cwd=s.fetch()).splitlines()
    missing = [Path(n).stem for n in names if n.endswith(".toml") and Path(n).stem not in have]
    missing += [r["id"] for r in P.all_routines(s.repo) if r.get("constellation") and r.get("schedule")
                and not P.connectors.timer().has(r["id"])]
    if missing:
        raise Stop("no timer for " + ", ".join(missing))
    timed = [r for r in P.all_routines(s.repo) if r.get("constellation") and r.get("schedule")]
    return f"{len(timed)}. By hand only: {len(have) - len(timed)}"


def do_timers(s):
    s.save(ready=dt.datetime.now().isoformat(timespec="seconds"))  # `pulsar sync` makes the first timers only after this
    problem = P.sync_quietly(s.repo, s.url)
    if problem:
        raise Stop(problem.removeprefix("pulsar: "))


def gate_health(s):
    done = run(P.INSTALLED, "doctor", s.root, "--plugin", Path(P.__file__).resolve())
    if done.returncode != 0:
        fails = [line for line in done.stdout.splitlines() if line.startswith("FAIL")]
        raise Stop("`pulsar doctor`:\n" + "\n".join(fails or [last_line(done)]))
    return "`pulsar doctor` finds no fault"


# name, check, what makes it so, the action it needs in --allow, the gates it needs ("*": all before it)
GATES = (
    ("tools", gate_tools, do_tools, "", ()),
    ("github", gate_github, do_github, "", ()),
    ("sandbox", gate_sandbox, do_sandbox, "", ("tools",)),
    ("runner", gate_runner, do_runner, "", ()),
    ("account", gate_account, do_account, "", ()),
    ("linger", gate_linger, lambda _s: P.connectors.timer().let_outlive_login(), "", ()),
    ("branch", gate_branch, do_branch, "", ("github",)),
    ("files", gate_files, do_files, "", ("branch",)),
    ("labels", gate_labels, do_labels, "labels", ("github",)),
    ("identity", gate_identity, do_identity, "", ("files",)),
    ("verify", gate_verify, do_verify, "", ("tools", "sandbox", "runner", "account", "files", "identity")),
    ("verified", gate_verified, do_verified, "", "*"),
    ("commit", gate_commit, do_commit, "", "*"),
    ("push", gate_push, do_push, "push", "*"),
    ("pull request", gate_pr, do_pr, "pr", "*"),
    ("merge", gate_merged, do_merged, "", "*"),
    ("collection", gate_collection, do_collection, "push", "*"),
    ("protection", gate_protect, do_protect, "protect", "*"),
    ("timers", gate_timers, do_timers, "", "*"),
    ("health", gate_health, None, "", "*"),
)


def walk(s, change):
    """Go through the gates. With `change`, do what is missing. Returns one result for each."""
    results, passed, before = [], set(), []
    for name, check, do, action, needs in GATES:
        needs = tuple(before) if needs == "*" else needs
        before.append(name)
        waits = [n for n in needs if n not in passed]
        if waits:
            results.append({"gate": name, "state": "wait", "detail": f"after {waits[0]}"})
            continue
        def measure():
            try:
                return "pass", check(s)
            except Stop as stop:
                return ("you" if stop.who == "you" else "todo" if do else "FAIL"), str(stop)
            except (RuntimeError, OSError, KeyError, ValueError, P.AppError) as error:
                return "FAIL", f"could not be measured: {(str(error).splitlines() or [type(error).__name__])[0][:200]}"
            except SystemExit as stop:  # a helper of the runner that stops the program
                return "FAIL", str(stop.code).removeprefix("pulsar: ")
        state, detail = measure()
        if state in ("todo", "you") and do and change:
            try:
                if action:
                    s.allowed(action)
                do(s)
                state, detail = measure()
                state = "FAIL" if state == "todo" else state
            except Stop as stop:
                state, detail = stop.who, str(stop)
            except (RuntimeError, OSError, KeyError, ValueError, P.AppError) as error:
                state, detail = "FAIL", (str(error).splitlines() or [type(error).__name__])[0][:300]
            except SystemExit as stop:
                state, detail = "FAIL", str(stop.code).removeprefix("pulsar: ")
        if state == "pass":
            passed.add(name)
        results.append({"gate": name, "state": state, "detail": detail or ""})
        if change:
            show(results[-1])
    return results


def show(result):
    print(f"{result['state']:5} {result['gate']}" + (f": {result['detail']}" if result["detail"] else ""), flush=True)


def finish(results):
    """The last lines, and the exit code: 0 all pass, 3 the person's turn, 1 a fault."""
    left = [r for r in results if r["state"] != "pass"]
    if not left:
        print("\nAll gates pass. The agents start at their next scheduled time.")
        return 0
    yours = [r for r in left if r["state"] == "you"]
    print(f"\n{len(results) - len(left)} of {len(results)} gates pass. "
          + ("Waiting for you: " + ", ".join(r["gate"] for r in yours) + ". " if yours else "")
          + "Go on with: pulsar setup apply")
    return 1 if any(r["state"] == "FAIL" for r in left) else 3


def last_steps(s):
    """After the last gate, in a terminal: the skills, then the control page. Neither holds the agents up."""
    from pulsar_core.bridge import page
    commands = the_agent().skill_commands()
    if commands and not P.plugin_copies():
        done = [run(*command) for command in commands]
        print(f"pass  {the_agent().name} has pulsar's skills" if done[-1].returncode == 0 else
              f"note  {the_agent().name} did not take pulsar's skills. Run: " + " && ".join(shlex.join(c) for c in commands), flush=True)
    if not page.page_on(s.repo):
        me = json.loads(run("gh", "api", "user").stdout or "{}").get("login")
        full = f"{me}/{page.STATE_REPO}"
        if me and P.at_terminal() and P.says_yes("\nThe control page shows what the agents do, and takes your answers, on your phone too.\n"
                                                 f"What it shows is in a PRIVATE repository on GitHub, {full}. Set it up now?"):
            subprocess.run([str(P.INSTALLED), "page", "--repo", s.repo, "--create", full], cwd=s.root)
    print("\nThe agents work on milestones only. Write the first one: "
          + ("on the page, at Work, then New. Or" if page.page_on(s.repo) else "`pulsar page` sets up the page for it. Or")
          + f" in {the_agent().name}: `/pulsar:milestone`")


def main(runner, argv):
    global P
    P = runner
    parser = argparse.ArgumentParser(prog="pulsar setup", description=__doc__, allow_abbrev=False,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("step", nargs="?", default="", choices=["", "facts", "plan", "apply", "status"])
    parser.add_argument("--path", default=".")
    parser.add_argument("--answers", default="", help="plan: a JSON file with what differs from the proposal")
    parser.add_argument("--plan", default="", help="apply: the number of the plan the person saw")
    parser.add_argument("--allow", default="", help=f"apply: what may reach GitHub, of {','.join(ACTIONS)}")
    parser.add_argument("--json", action="store_true", help="status: for a program")
    args = parser.parse_args(argv)
    if os.environ.get("PULSAR_CAN"):
        P.die("`pulsar setup` is the owner's; an agent session does not run it")
    if not args.step:
        prepare()
    s = Setup(args.path)
    if args.step == "facts":
        print(json.dumps(s.facts(), indent=1))
        return 0
    if args.step == "plan":
        given = {}
        if args.answers:
            try:
                given = json.loads(Path(args.answers).read_text())
            except (OSError, ValueError) as error:
                P.die(f"{args.answers} cannot be read as JSON: {error}")
        number, text = s.plan(given)
        print(f"{text}\n\nTo start: pulsar setup apply --plan {number} --allow {','.join(ACTIONS)}")
        return 0
    if args.step == "status":
        if not s.record.get("answers"):
            P.die("no setup was started here: run `pulsar setup plan`")
        results = walk(s, change=False)
        if args.json:
            print(json.dumps(results, indent=1))
            return 0 if all(r["state"] == "pass" for r in results) else 1
        for result in results:
            show(result)
        return finish(results)
    s.folder.mkdir(parents=True, exist_ok=True)
    with open(s.folder / f"{s.repo}.lock", "w") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            P.die("another `pulsar setup` runs for this repository now")
        if args.step == "apply" and args.plan:
            allow = [a for a in args.allow.split(",") if a]
            unknown = [a for a in allow if a not in ACTIONS]
            if unknown:
                P.die(f"--allow does not know {unknown[0]}: use {', '.join(ACTIONS)}")
            s.accept(args.plan, allow)
        elif args.allow:
            P.die("--allow needs --plan: the yes is for one plan")
        elif not s.record.get("accepted"):
            if args.step == "apply" or P.in_agent_session() or not sys.stdin.isatty():
                P.die("no plan was accepted here. Run `pulsar setup plan`: it prints the changes and the next command")
            number, _ = s.plan({})
            s.accept(number, list(ACTIONS))
        s.first_commit()
        s.refuse_old()
        code = finish(walk(s, change=True))
    if code == 0:
        last_steps(s)
    return code
