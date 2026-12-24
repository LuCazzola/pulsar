"""The routines on this computer: a named, scheduled prompt for one repository. Their files, their timers, the
name of a repository here, and the agents of a constellation."""
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from . import accounts, common, connectors, files, local_settings, names


def agents_of(repo):
    """The connectors that the agents of a repository use, the default one when it has none yet."""
    used = {step.get("harness", "") for routine in all_routines(repo) if routine.get("constellation")
            for step in (in_constellation(m, routine["constellation"]) for m in members(routine))}
    return [connectors.agent(id_) for id_ in sorted(used)] or [connectors.agent()]


# The name of a repository here: its folder, its timers and its key files are under it. It is the
# repository's own name. A second one with that name and another owner is `<owner>-<name>`.
def name_file(repo):
    return common.STATE / "names" / repo


def owner_of(repo):
    """The GitHub repository that has the name `repo` here, as "owner/name", or "" when it is free."""
    try:
        return name_file(repo).read_text().strip()
    except OSError:
        pass
    base = common.STATE / "repos" / repo / "base"  # an install from before 0.2 has no note: its clone says it
    urls = [common.sh("git", "-C", str(base), "config", "--get", "remote.origin.url", check=False)] if base.is_dir() else []
    urls += [r["url"] for r in all_routines(repo)]
    return next(("/".join(common.github_name(u)) for u in urls if common.github_name(u)[0]), "")


def take_name(repo, url):
    """Note that `repo` is the name of this repository here."""
    full = "/".join(common.github_name(url))
    if full != "/" and owner_of(repo).lower() != full.lower() or full != "/" and not name_file(repo).is_file():
        name_file(repo).parent.mkdir(parents=True, exist_ok=True)
        name_file(repo).write_text(full + "\n")


def moved_to(old):
    """Where GitHub has a repository now: it follows a new name or a new owner. "" when it is gone."""
    try:
        done = subprocess.run(["gh", "api", f"repos/{old}"], capture_output=True, text=True, timeout=common.ASK_SECONDS)
    except subprocess.TimeoutExpired:
        common.die(f"it is not known whether this is {old} under a new name: GitHub gave no answer in time")
    if done.returncode != 0:
        if "HTTP 404" in done.stderr:
            return ""
        common.die(f"it is not known whether this is {old} under a new name: {common.last_line(done.stderr, 'GitHub gave no answer')}")
    return json.loads(done.stdout).get("full_name") or ""


def repo_slug(url):
    owner, name = common.github_name(url)
    short = common.slug(Path(url.removesuffix(".git")).name)
    if not owner:
        return short
    full, long = f"{owner}/{name}".lower(), common.slug(f"{owner}-{name}")
    if owner_of(long).lower() == full:
        return long
    here = owner_of(short)
    if here.lower() in ("", full):
        return short
    if moved_to(here).lower() == full:  # the same repository: it was renamed or given to another owner
        take_name(short, url)
        return short
    if owner_of(long):
        common.die(f"{owner}/{name} finds no name here: {here} is `{short}`, and {owner_of(long)} is `{long}`")
    return long


def routine_path(rid):
    return common.STATE / "routines" / f"{rid}.json"


def load_routine(rid):
    path = routine_path(rid)
    if not path.exists():
        # An old name of one of pulsar's constellations finds the new one, and the other way round.
        also = [r for r in all_routines() if any(rid == f"{r['repo']}-{name}" for name in names.others(r.get("constellation", "")))]
        if len(also) == 1:
            return also[0]
        common.die(f"no routine named '{rid}' (see `pulsar list`)")
    return read_routine(path) or common.die(f"{path} is damaged: `pulsar sync` in the repository writes it again")


def read_routine(path):
    try:
        found = json.loads(path.read_text())
        return found if isinstance(found, dict) and found.get("id") and found.get("repo") else None
    except (OSError, ValueError):
        return None


def all_routines(repo=None):
    """One damaged file holds up nothing but itself: it is named, and the next sync writes it again."""
    found = {path: read_routine(path) for path in sorted((common.STATE / "routines").glob("*.json"))}
    for path in (path for path, routine in found.items() if not routine):
        print(f"pulsar: {path} is damaged and was left out: `pulsar sync` in its repository writes it again", file=sys.stderr)
    return [r for r in found.values() if r and (repo is None or r["repo"] == repo)]


def unit_path():
    """The PATH a timer gets: the runner's folder, then this session's PATH without the folders
    that belong to one session or one version of a program. An update or a cleanup removes them,
    and the timer would go on naming them. A folder that is not named from the top would be one of the working
    copy of a session, and one that every user can write holds anybody's programs: neither is kept."""
    temporary = [Path(p).resolve() for p in {tempfile.gettempdir(), "/tmp", "/var/tmp", os.environ.get("XDG_RUNTIME_DIR", "")} if p]
    kept = [str(common.INSTALLED.parent)]
    for entry in os.environ.get("PATH", "").split(os.pathsep):
        folder = Path(entry).resolve() if entry.startswith("/") else None
        if not folder or not folder.is_dir() or folder.stat().st_mode & 0o002 or str(folder) in kept or entry in kept:
            continue
        if any(folder == t or t in folder.parents for t in temporary) or any(a.own_folder(folder) for a in connectors.AGENTS.values()):
            continue
        kept.append(entry)
    return os.pathsep.join(kept)


def save_routine(routine):
    """Write the routine file and what starts it, then (re)start the timer."""
    rid, agent = routine["id"], accounts.agent_of(routine)
    files.write_whole(routine_path(rid), json.dumps(routine, indent=2) + "\n")
    env = {"PATH": unit_path(), **agent.account_env(accounts.account_dir(routine["repo"], agent))}
    connectors.timer().install(rid, [common.INSTALLED, "run", rid], env, routine.get("schedule"), routine.get("enabled", True))


def delete_routine(rid):
    """Its file stays beside the others as `<id>.removed`: one made by hand is nowhere else."""
    connectors.timer().remove(rid)
    if routine_path(rid).exists():
        routine_path(rid).replace(routine_path(rid).with_suffix(".removed"))


def start_apart(name, *command):
    """Start the runner with `command` so that it outlives this process."""
    connectors.timer().start_detached(name, [common.INSTALLED, *command], {"PATH": unit_path()})


def cmd_account(args):
    """Show or set the account that a repository's sessions use."""
    repo = args.repo or repo_here()
    agent = connectors.agent(args.harness)
    if args.folder:
        folder = Path(args.folder).expanduser().resolve()
        if not folder.is_dir():
            common.die(f"{folder} is not a folder: give the {agent.name} configuration folder of the account "
                f"({agent.default_account()} by default)")
        accounts.set_account(repo, folder, agent)
        for routine in all_routines(repo):
            save_routine(routine)
    folder = accounts.account_dir(repo, agent)
    print(f"{repo}: pulsar's sessions use the {agent.account_word} in {folder}"
          + (f" ({agent.name}'s default)" if folder.resolve() == agent.default_account().resolve() else ""))
    print("pass  logged in" if agent.logged_in(folder) else f"FAIL  not logged in. {agent.login_step(folder)}")
    others = [p for p in agent.accounts() if p.resolve() != folder.resolve()]
    if others:
        print("other accounts on this machine: " + ", ".join(str(p) for p in others)
              + ". `pulsar account <folder>` moves the sessions to one")
    sys.exit(0 if agent.logged_in(folder) else 1)


def in_constellation(step, constellation):
    """An agent as this constellation runs it now. The file is read at each session, so a change
    holds from the next session on, also in a run that is going on. The more exact place wins:
    the agent in this constellation, then the agent, then the repository."""
    try:
        given = local_settings.local_settings(step["repo"])
    except SystemExit as stop:
        print(f"note: {stop.code}; the settings of the last sync stay", flush=True)
        return step
    name = common.slug(step["agent"])
    here = given["constellations"].get(common.slug(constellation or ""), {}).get("agents", {}).get(name, {})
    everywhere = given["agents"].get(name, {})
    # `local` has the repository's values. A method that the constellation's file names is the repository's too.
    repository = {**step.get("local", {}), **({"method": step["method"]} if step.get("named_method") else {})}
    return {**step, **repository, **everywhere, **here}


def repo_here():
    """The repository of the current folder: pulsar is set up per repository, so that is the default."""
    url = common.sh("git", "remote", "get-url", "origin", check=False)
    if not url:
        common.die("not inside a git repository with an origin; name the repository")
    return repo_slug(url)


def members(routine):
    """A constellation's agents as routines, in order. `builder:lion` picks the agent's method."""
    out = []
    for member in routine["agents"]:
        agent, _, method = member.partition(":")
        step = dict(load_routine(f"{routine['repo']}-{common.slug(agent)}"))
        if method:
            step["method"], step["named_method"] = method, True
        step["target"] = routine.get("target", "")
        out.append(step)
    return out


def pass_lock(rid, wait=False):
    """One constellation runs in one place at a time. Returns the held lock, or None when a
    pass of it is running and `wait` is off. The lock ends with this process."""
    return common.lock_of(f"{rid}.lock", wait)


def next_start(routine):
    """When the routine's timer fires next, as the system says it; "" without a timer."""
    return connectors.timer().next_start(routine["id"]) if routine.get("schedule") and routine.get("enabled", True) else ""


def repo_url(repo):
    # The URL as written, not as `insteadOf` rewrites it: the app needs the GitHub name.
    here = common.sh("git", "config", "--get", "remote.origin.url", check=False)
    if here and repo_slug(here) == repo:
        return here
    routines = all_routines(repo)
    return routines[0]["url"] if routines else ""


def planner_of(repo):
    """The planner as the page's settings have it: its model answers, its account pays."""
    plans = [r for r in all_routines(repo) if r.get("agent") and r.get("can") == "plan"]
    return next((r for r in plans if r["agent"] == "planner"), plans[0] if plans else {"repo": repo, "agent": "planner", "can": "plan"})
