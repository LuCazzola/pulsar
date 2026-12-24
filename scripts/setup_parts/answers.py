"""Every value of the setup: a good default for each, and what is wrong with one that was given."""
import json
import os
import re
import shutil
import zoneinfo
from pathlib import Path

from pulsar_core import accounts, connectors, github_app, installing, names, places

from . import facts
from .steps import my_login, the_agent

NOTHING = "nothing found"
SECTIONS = ("checks", "environment", "sandbox", "protect", "review", "trust", "ci")  # answers that are parts of config.toml
UNSET = {"setup_roles": ["code", "review"], "scope": "agents"}  # what a missing line of config.toml means, when that is not empty


def propose(s, about):
    """Every value of the setup with a good default, and where those come from that could be wrong."""
    eco, ci, sources = facts.ecosystem(s.root), facts.ci_commands(s.root), {}
    if s.azimuth:
        checks, sources["checks"] = {}, "azimuth's own check command"
    elif ci:
        checks = facts.named([(kind, command) for kind, command, _ in ci])
        if eco["venv"]:  # the CI has its tools on the PATH; here they are in the environment the setup makes
            checks = {k: re.sub(r"^(python3? |pytest|ruff|mypy|flake8|pyright)", r".venv/bin/\1", c) for k, c in checks.items()}
        sources["checks"] = "the CI: " + ", ".join(sorted({f for _, _, f in ci}))
    elif eco["checks"]:
        checks, sources["checks"] = facts.named(eco["checks"]), eco["source"]
    else:
        checks, sources["checks"] = {"whitespace": "git show --check --format= HEAD"}, NOTHING
    sources["environment"] = eco["source"] or "nothing to build"
    reads = ["~/.gitconfig"] + [p for p in ("~/.config/git",) if Path(p).expanduser().exists()] + eco["reads"]
    for command in [*checks.values(), eco["setup"]]:
        where = facts.tool_in_home(facts.first_word(command))
        if where and not installing.opens_tools(os.path.dirname(where)):
            top = where.split("/")[1]
            reads.append(f"~/{top}" if top in facts.TOOL_HOMES else os.path.dirname(where))
    reads = [r for r in dict.fromkeys(reads) if not installing.opens_tools(r)]
    account = accounts.account_file(s.repo)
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
        me = my_login()
        people = [me] if me else []
    answers = {
        "checks": checks,
        "environment": {"setup": eco["setup"], "setup_roles": ["code", "review"]},
        "sandbox": {"allowed_domains": list(dict.fromkeys(["github.com", "api.github.com"] + eco["hosts"])),
                    "deny_read": ["~"], "allow_read": reads, "allow_write": []},
        "protect": {"paths": ([".github/workflows/"] if (s.root / ".github/workflows").is_dir() else [])
                    + [p for p in facts.PROTECT if (s.root / p).is_file()]},
        "review": {"scope": "agents"},
        "trust": {"people": people, "control": []},
        "ci": {"runs_checks": False},
        "second_person": s.pushers() > 1,
        "timezone": facts.time_zone(),
        "schedules": s.constellations(),
        "account": account,
    }
    return answers, sources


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


def new_names(answers):
    """Answers from before 0.3.19 can name one of pulsar's constellations by its old name."""
    if isinstance(answers.get("schedules"), dict):
        answers["schedules"] = {names.NEW.get(name, name): schedule for name, schedule in answers["schedules"].items()}
    return answers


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
    word = facts.first_word(command)
    if not word:
        return []
    if "/" in word:  # a file the setup makes, such as .venv/bin/pytest, is not here yet
        there = (root / word).exists() if not word.startswith(("/", "~")) else Path(word).expanduser().exists()
        return [] if there or setup else [f"there is no {word} in the repository, and no setup command makes it"]
    return [] if shutil.which(word) else [f"`{word}` is not on this computer. Install it, or use the command that this repository has"]
