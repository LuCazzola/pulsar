"""The settings of a repository that decide what runs on this computer, as this computer accepted them.

Everybody who can merge changes those files, and a run reads them from the default branch. The person said yes
to them in `pulsar setup`. So each computer keeps what was accepted, and nothing starts on other settings,
with one exception: GitHub's own record says that the account of this computer's `gh` login pushed or
merged each change of them since. That is the person's yes, and a line tells what changed. Agents,
constellations and the guard are not among them: a repository's are never used (`team.py`)."""
import contextlib
import hashlib
import json
import subprocess
import tomllib

from . import common, files, repositories, routines
from .bridge import load, trouble
from .bridge.plain import line_of

SECTIONS = ("environment", "checks", "sandbox", "trust", "identity", "protect", "budget", "limits", "merge", "review")
ZONE = "schedule.timezone"  # it moves each start
OWN = ".skills/pulsar/"
CONFIG = ".skills/pulsar/config.toml"
NOTE_DAYS = 3  # how long the page shows what this computer took
KEY, TOLD = "settings", "settings-taken"
MOST_PAGES = 10  # of GitHub's record, 100 entries each


class Unknown(ValueError):
    """It cannot be told whether the person made a change. That counts as no."""


def kept_file(repo):
    return common.STATE / "setup" / f"{repo}.accepted.json"


def paths_in(folder, ref):
    """[(mode, path)] of every file and link in a commit."""
    listed = git(folder, "ls-tree", "-r", "-z", ref)
    if listed.returncode != 0:
        raise Unknown(f"git cannot read commit {ref[:10]}")
    return [(about.split()[0], path) for about, _, path in (line.partition("\t") for line in listed.stdout.split("\0") if line)]


def refuse_links(listed):
    """No link, and no other repository, at a place that decides what runs here, inside one, or above one: a person
    would read the link and not what it leads to, and what it leads to could change without a yes."""
    for mode, path in listed:
        if mode in ("120000", "160000") and (OWN.startswith(f"{path}/") or path.startswith(OWN)):
            raise Unknown(f"`{common.plain_line(path)}` is {'a link' if mode == '120000' else 'another repository'}, and what stands there decides what runs on "
                          "this computer. Put the files themselves there")


def git(folder, *args):
    return subprocess.run(["git", *args], cwd=folder, capture_output=True, text=True, errors="surrogateescape")


def show(folder, ref, path):
    done = git(folder, "show", f"{ref}:{path}")
    return done.stdout if done.returncode == 0 else None


def binding(folder, ref):
    """Name -> value of each such setting in a commit. A file that cannot be read counts by its text."""
    if git(folder, "cat-file", "-e", f"{ref}^{{commit}}").returncode != 0:
        raise Unknown(f"commit {ref[:10]} is not on this computer")
    refuse_links(paths_in(folder, ref))
    out, text = {}, show(folder, ref, CONFIG) or ""
    try:
        whole = tomllib.loads(text)
        for section in SECTIONS:
            table = whole.get(section, {})
            out.update({f"{section}.{key}": value for key, value in (table if isinstance(table, dict) else {"": table}).items()})
        out.pop("sandbox.verified", None)  # a date, and it proves nothing here
        if zone := whole.get("schedule", {}).get("timezone"):
            out[ZONE] = zone
        return json.loads(json.dumps(out, default=str))  # TOML has dates, and JSON has none
    except (ValueError, TypeError):
        return {CONFIG: mark(text)}


def shared(settings):
    """Those of the settings that still bind. An acceptance from before 0.3.19 also names agents, constellations and the guard."""
    return {name: value for name, value in settings.items() if name in (CONFIG, ZONE) or name.partition(".")[0] in SECTIONS}


def config(folder, ref):
    """config.toml of one commit; {} without one."""
    return tomllib.loads(show(folder, ref, CONFIG) or "")


def accepted_at(checkout):
    """(clone, commit) of the settings that this computer accepted. Where nothing was accepted yet, nothing starts, and
    it is the default branch. Raises Unknown when that cannot be read."""
    url = git(checkout, "remote", "get-url", "origin").stdout.strip()
    accepted = kept(routines.repo_slug(url)) if url else None
    if not accepted:
        return checkout, f"refs/remotes/origin/{repositories.default_branch(checkout)}"
    base = common.STATE / "repos" / routines.repo_slug(url) / "base"
    if git(base, "cat-file", "-e", f"{accepted['commit']}^{{commit}}").returncode != 0:
        raise Unknown(f"commit {accepted['commit'][:10]}, whose settings were accepted here, is not on this computer. Run in a terminal: pulsar accept")
    return base, accepted["commit"]


def accepted_config(checkout):
    """config.toml as this computer accepted it."""
    return config(*accepted_at(checkout))


def config_or_nobody(checkout):
    """The same for who is trusted: when it is not known, it names nobody."""
    try:
        return accepted_config(checkout)
    except Unknown:
        return {}


def mark(text):
    return hashlib.sha256(text.encode(errors="surrogateescape")).hexdigest()


def differs(old, new):
    """One line for each setting that is not as it was."""
    def said(values, name):
        return "nothing" if name not in values else json.dumps(values[name])
    old, new = shared(old), shared(new)
    names = [name for name in sorted({*old, *new}) if old.get(name) != new.get(name) or (name in old) != (name in new)]
    return [f"{name} {'changed' if name in old and name in new else 'is new' if name in new else 'is gone'}" if name == CONFIG else f"{name}: {said(old, name)} -> {said(new, name)}"
            for name in names]


def head_of(base):
    done = git(base, "rev-parse", "--verify", "-q", f"refs/remotes/origin/{repositories.default_branch(base)}^{{commit}}")
    if done.returncode != 0:
        raise Unknown("git cannot read the default branch")
    return done.stdout.strip()


def keep(repo, commit, settings):
    """Write down what is accepted now. A runner from before 0.3.19 can still finish its pass, and it also compares the
    agents that it accepted: their lines stay, with the commit that they came from (`crossing.accepted_commit`)."""
    try:
        before = kept(repo) or {}
    except Unknown:
        before = {}
    old = {name: value for name, value in before.get("settings", {}).items() if name not in shared({name: value})}
    agents_at = {"agents_at": before.get("agents_at") or before["commit"]} if old else {}
    # The time zone stands beside the settings: that older runner would take a new line among them for a change.
    zone, settings = settings.get(ZONE, ""), {name: value for name, value in {**old, **settings}.items() if name != ZONE}
    files.write_whole(kept_file(repo), json.dumps({"commit": commit, "settings": settings, "timezone": zone, **agents_at}, indent=1) + "\n")
    trouble.note(repo, KEY)


def kept(repo):
    """What was accepted here, None when nothing was yet."""
    if not kept_file(repo).exists():
        return None
    found = load(kept_file(repo), None)
    if not isinstance(found, dict) or not isinstance(found.get("settings"), dict) or not isinstance(found.get("commit"), str):
        raise Unknown(f"{kept_file(repo)} cannot be read")
    return found


def accepted(repo, folder):
    """`kept`, with its time zone. An acceptance from before 0.3.19 names none: it is the one of that commit, so there is no
    question about it."""
    before = kept(repo)
    if before:
        zone = before.get("timezone")
        if zone is None:
            with contextlib.suppress(Unknown):
                zone = binding(folder, before["commit"]).get(ZONE)
        before["settings"].update({ZONE: zone} if zone else {})
    return before


def not_mine(base, old, head):
    """Who else changed these settings between two commits of the default branch, "" when only the account of
    this computer's own `gh` login did. It follows GitHub's record of pushes and merges back from `head`."""
    try:
        me, branch, at = (repositories.gh(base, "user") or {}).get("id"), repositories.default_branch(base), head
        if type(me) is not int or not me:
            raise Unknown("GitHub did not say whose login this computer has")
        for page in range(1, MOST_PAGES + 1):
            entries = repositories.gh(base, f"repos/{{owner}}/{{repo}}/activity?ref=refs/heads/{branch}&per_page=100&page={page}") or []
            for entry in entries:
                if at == head and entry["after"] != head:
                    continue  # it came after this computer's last fetch
                if entry["after"] != at:
                    raise Unknown(f"GitHub's record of `{branch}` has a gap at commit {at[:10]}")
                who = entry.get("actor") or {}
                if who.get("id") != me and binding(base, entry["before"]) != binding(base, entry["after"]):
                    return line_of(str(who.get("login") or "somebody unknown"), 60)
                at = entry["before"]
                if at == old:
                    return ""
            if len(entries) < 100:
                break
    except (*common.GH_FAULTS, AttributeError) as error:
        raise Unknown(f"GitHub did not say who changed them: {common.first_line(error)[:160]}") from None
    if at == head:
        raise Unknown(f"GitHub's record does not show commit {head[:10]} yet")
    raise Unknown(f"GitHub's record of `{branch}` does not go back to commit {old[:10]}, which was accepted here")


def refusal(changes, why):
    return (f"{why}, and you did not accept that on this computer: {line_of('; '.join(changes), 300)}. They decide what runs here, "
            "so nothing starts. Look at them and say yes in a terminal: pulsar accept")


def check(repo, base):
    """"" when the settings on the default branch are accepted on this computer, else why nothing may start."""
    try:
        head = head_of(base)
        now, before = binding(base, head), accepted(repo, base)
        if before is None:
            if not lived_here(repo):
                return "the repository's settings are not accepted on this computer yet. Run in a terminal: pulsar accept"
            before = {"commit": head, "settings": now}
            keep(repo, head, now)
        changes = differs(before["settings"], now)
        if not changes:
            if before["commit"] != head:
                keep(repo, head, now)
            trouble.note(repo, KEY)
            return ""
    except Unknown as error:
        return f"the settings that decide what runs here could not be compared: {error}. Nothing starts. Try again, or run in a terminal: pulsar accept"
    try:
        who = not_mine(base, before["commit"], head)
        why = f"{who} changed settings of the repository" if who else ""
    except Unknown as error:
        why = f"settings of the repository changed, and it is not known by whom ({error})"
    if why:
        trouble.note(repo, KEY, refusal(changes, why))
        return refusal(changes, why)
    keep(repo, head, now)
    told = f"This computer took the settings that you changed: {line_of('; '.join(changes), 300)}"
    trouble.note(repo, TOLD, told, NOTE_DAYS)
    print(told)
    return ""


def lived_here(repo):
    """An install from before this check: its setup ended on this computer, or its routines are here. It takes
    the settings that it finds once. A setup of today writes what was accepted before it is ready."""
    record = load(common.STATE / "setup" / f"{repo}.json", {})
    return bool(isinstance(record, dict) and record.get("ready")) or any(r.get("constellation") for r in routines.all_routines(repo))


TEXT_LINES = 400  # of config.toml, when it cannot be read as settings


def everything(folder, ref, settings):
    """All that binds in a commit, for a person who accepted nothing of it yet: each setting, or the text of the file."""
    if CONFIG not in settings:
        return [f"{name}: {json.dumps(value)}" for name, value in settings.items()]
    lines = (show(folder, ref, CONFIG) or "").splitlines()
    return [f"{CONFIG}:", *(f"    {line}" for line in lines[:TEXT_LINES]),
            *([f"    ... and {len(lines) - TEXT_LINES} more lines: git show {ref[:10]}:{CONFIG}"] if len(lines) > TEXT_LINES else [])]


def shown(repo, base):
    """(commit, its settings, lines for the person): all that a yes would accept."""
    head = head_of(base)
    now = binding(base, head)
    try:
        before = accepted(repo, base)
    except Unknown:
        before = None
    lines = everything(base, head, now) if before is None else differs(before["settings"], now)
    if before is not None and lines and CONFIG in now:
        lines += ["", *everything(base, head, now)]
    return head, now, [common.plain_line(line) for line in lines]
