"""The settings of a repository that decide what runs on this computer, as this computer accepted them.

Everybody who can merge changes those files, and a run reads them from the default branch. The person said yes
to them in `pulsar setup`. So each computer keeps what was accepted, and nothing starts on other settings,
with one exception: GitHub's own record says that the account of this computer's `gh` login pushed or
merged each change of them since. That is the person's yes, and a line tells what changed."""
import contextlib
import hashlib
import json
import os
import subprocess
import tempfile
import tomllib
from pathlib import Path

from . import hooks
from .bridge import core, load, trouble
from .bridge.plain import line_of

SECTIONS = ("environment", "checks", "sandbox", "trust", "identity", "protect", "budget", "limits", "merge", "review")
OWN = ".skills/pulsar/"
AGENTS = f"{OWN}agents/"
CONSTELLATIONS = ".skills/pulsar/constellations/"
CONFIG = ".skills/pulsar/config.toml"
GUARD = ".skills/pulsar/hooks/guard.py"
AGENT_KEYS = ("name", "can", "harness", "schedule", "model", "effort", "method", "max_minutes", "max_tasks")
NOTE_DAYS = 3  # how long the page shows what this computer took
KEY, TOLD = "settings", "settings-taken"
MOST_PAGES = 10  # of GitHub's record, 100 entries each


class Unknown(Exception):
    """It cannot be told whether the person made a change. That counts as no."""


def kept_file(repo):
    return core.STATE / "setup" / f"{repo}.accepted.json"


def paths_in(folder, ref):
    """[(mode, path)] of every file and link in a commit."""
    listed = git(folder, "ls-tree", "-r", "-z", ref)
    if listed.returncode != 0:
        raise Unknown(f"git cannot read commit {ref[:10]}")
    return [(about.split()[0], path) for about, _, path in (line.partition("\t") for line in listed.stdout.split("\0") if line)]


def refuse_links(listed):
    """No link, and no other repository, at a place that decides what runs here, inside one, or above one: a person
    would read the link and not what it leads to, and what it leads to could change without a yes."""
    names = {f for agent in core.connectors.AGENTS.values() for f in agent.started_folders}
    for mode, path in listed:
        if mode in ("120000", "160000") and (any(f"/{path}/".find(f"/{name}/") >= 0 for name in names) or any(
                f"{place}/".startswith(f"{path}/") or path.startswith(f"{place}/") for place in (OWN.rstrip("/"), *files(), *names))):
            raise Unknown(f"`{clean(path)}` is {'a link' if mode == '120000' else 'another repository'}, and what stands there decides what runs on "
                          "this computer. Put the files themselves there")


def files():
    """The files that count whole: what names programs that run outside the sandbox."""
    return [GUARD, *(f for agent in core.connectors.AGENTS.values() for f in agent.started_files)]


def folders(paths):
    """The folders that count whole, among the paths of a commit. A program in one runs outside the sandbox, a file
    beside it can stand in for a part that it imports, and an instruction file can name a program too."""
    return [str(Path(GUARD).parent), *(f for agent in core.connectors.AGENTS.values() for f in hooks.folders_in(paths, agent))]


def started(folder, ref, paths):
    """The scripts of the repository that the coding agents start by themselves (hooks), as {name: hash}: each with
    the whole folder it lies in."""
    found = {}
    with tempfile.TemporaryDirectory(prefix="pulsar-consent-") as made:
        for place in (*files(), *folders(paths)):
            for entry in filter(None, git(folder, "ls-tree", "-r", "-z", ref, "--", place).stdout.split("\0")):
                about, path = entry.split("\t", 1)
                if about.split()[0] in ("100644", "100755"):  # never a link
                    to = Path(made) / path
                    to.parent.mkdir(parents=True, exist_ok=True)
                    to.write_text(show(folder, ref, path) or "", errors="surrogateescape")
        commands = [c for agent in core.connectors.AGENTS.values() for c in agent.started_commands(made, hooks.folders_in(paths, agent))]
    for path in dict.fromkeys(p for c in commands for p in hooks.paths_of(c)):
        if kind := hash_at(folder, ref, path):
            place = os.path.dirname(path) if git(folder, "cat-file", "-t", kind).stdout.strip() == "blob" else path
            found[f"the folder {place}" if place else f"the file {path}"] = hash_at(folder, ref, place) if place else kind
    return found


def hash_at(folder, ref, path):
    """Git's own hash of a file or a whole folder in a commit, "" when it is not there."""
    done = git(folder, "rev-parse", "-q", "--verify", f"{ref}:{path}")
    return done.stdout.strip() if done.returncode == 0 else ""


def git(folder, *args):
    return subprocess.run(["git", *args], cwd=folder, capture_output=True, text=True, errors="surrogateescape")


def show(folder, ref, path):
    done = git(folder, "show", f"{ref}:{path}")
    return done.stdout if done.returncode == 0 else None


def binding(folder, ref):
    """Name -> value of each such setting in a commit. A file that cannot be read counts by its text."""
    if git(folder, "cat-file", "-e", f"{ref}^{{commit}}").returncode != 0:
        raise Unknown(f"commit {ref[:10]} is not on this computer")
    listed = paths_in(folder, ref)
    refuse_links(listed)
    paths = [path for _, path in listed]
    def in_folder(place, end):
        return [p for p in paths if p.startswith(place) and "/" not in p[len(place):] and p.endswith(end)]
    out, text = {}, show(folder, ref, CONFIG) or ""
    try:
        whole = tomllib.loads(text)
        for section in SECTIONS:
            table = whole.get(section, {})
            out.update({f"{section}.{key}": value for key, value in (table if isinstance(table, dict) else {"": table}).items()})
        out.pop("sandbox.verified", None)  # a date, and it proves nothing here
        out = json.loads(json.dumps(out, default=str))  # TOML has dates, and JSON has none
    except (ValueError, TypeError):
        out = {CONFIG: mark(text)}
    named = {}
    for path in in_folder(AGENTS, ".md"):
        meta, name = core.parse_agent(show(folder, ref, path) or "")[0], Path(path).stem
        other = named.setdefault(core.slug(meta.get("name") or name), path)
        if other != path:
            raise Unknown(f"{other} and {path} are one agent to pulsar: rename one of them")
        meta["can"] = meta.get("can") or "code"  # as a sync reads it: an agent without the line writes code
        out.update({f"agent {name}: {key}": meta[key] for key in AGENT_KEYS if meta.get(key)})
    for path in in_folder(CONSTELLATIONS, ".toml"):  # when this computer starts sessions, and how many
        with contextlib.suppress(ValueError):  # a file that is no TOML starts nothing
            spec = tomllib.loads(show(folder, ref, path) or "")
            out.update({f"constellation {Path(path).stem}: {key}": str(value) for key, value in spec.items() if key != "description"})
    out.update({f"the file {path}": mark(text) for path in files() if (text := show(folder, ref, path)) is not None})
    out.update({f"the folder {path}": found for path in folders(paths) if (found := hash_at(folder, ref, path))})
    return out | started(folder, ref, paths)


def config(folder, ref):
    """config.toml of one commit; {} without one."""
    return tomllib.loads(show(folder, ref, CONFIG) or "")


def accepted_config(checkout):
    """config.toml as this computer accepted it. Where nothing was accepted yet, nothing starts, and it is that of the
    default branch."""
    url = git(checkout, "remote", "get-url", "origin").stdout.strip()
    try:
        accepted = kept(core.repo_slug(url)) if url else None
    except Unknown:
        return {}  # it names nobody
    return config(core.STATE / "repos" / core.repo_slug(url) / "base", accepted["commit"]) if accepted else core.config_of(checkout)


def mark(text):
    return hashlib.sha256(text.encode(errors="surrogateescape")).hexdigest()


def whole(name):
    """The path of a setting that is a file or a folder and counts by its hash, else ""."""
    return name if name == CONFIG else name.split(" ", 2)[2] if name.startswith(("the file ", "the folder ")) else ""


def differs(old, new):
    """One line for each setting that is not as it was."""
    def said(values, name):
        return "nothing" if name not in values else json.dumps(values[name])
    names = [name for name in sorted({*old, *new}) if old.get(name) != new.get(name) or (name in old) != (name in new)]
    files_too = [whole(name) for name in names if name.startswith("the file ")]
    return [f"{name} {'changed' if name in old and name in new else 'is new' if name in new else 'is gone'}" if whole(name) else f"{name}: {said(old, name)} -> {said(new, name)}"
            for name in names if not (name.startswith("the folder ") and any(f.startswith(whole(name) + "/") for f in files_too))]


def head_of(base):
    done = git(base, "rev-parse", "--verify", "-q", f"origin/{core.default_branch(base)}^{{commit}}")
    if done.returncode != 0:
        raise Unknown("git cannot read the default branch")
    return done.stdout.strip()


def keep(repo, commit, settings):
    core.write_whole(kept_file(repo), json.dumps({"commit": commit, "settings": settings}, indent=1) + "\n")
    trouble.note(repo, KEY)


def kept(repo):
    """What was accepted here, None when nothing was yet."""
    if not kept_file(repo).exists():
        return None
    found = load(kept_file(repo), None)
    if not isinstance(found, dict) or not isinstance(found.get("settings"), dict) or not isinstance(found.get("commit"), str):
        raise Unknown(f"{kept_file(repo)} cannot be read")
    return found


def not_mine(base, old, head):
    """Who else changed these settings between two commits of the default branch, "" when only the account of
    this computer's own `gh` login did. It follows GitHub's record of pushes and merges back from `head`."""
    try:
        me, branch, at = (core.gh(base, "user") or {}).get("id"), core.default_branch(base), head
        if type(me) is not int or not me:
            raise Unknown("GitHub did not say whose login this computer has")
        for page in range(1, MOST_PAGES + 1):
            entries = core.gh(base, f"repos/{{owner}}/{{repo}}/activity?ref=refs/heads/{branch}&per_page=100&page={page}") or []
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
    except (*core.GH_FAULTS, AttributeError) as error:
        raise Unknown(f"GitHub did not say who changed them: {core.first_line(error)[:160]}") from None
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
        now, before = binding(base, head), kept(repo)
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
    record = load(core.STATE / "setup" / f"{repo}.json", {})
    return bool(isinstance(record, dict) and record.get("ready")) or any(r.get("constellation") for r in core.all_routines(repo))


TEXT_LINES = 400  # of one file, on the first yes


def texts(base, ref, paths):
    """The lines of each file in `paths`, for a yes to something that has no text before it."""
    out = []
    for entry in filter(None, git(base, "ls-tree", "-r", "-z", ref, "--", *paths).stdout.split("\0")):
        about, path = entry.split("\t", 1)
        text = show(base, ref, path) or ""
        if path.startswith(OWN) and about.startswith("100") and core.shipped(path, text, str(version_at(base, ref))):
            continue
        lines = [f"a link to {text}"] if about.startswith("120000") else ["another repository"] if about.startswith("160000") else text.splitlines()
        out += ["", f"{path}:", *(f"    {line}" for line in lines[:TEXT_LINES])]
        out += [f"    ... and {len(lines) - TEXT_LINES} more lines: git show {ref[:10]}:{path}"] if len(lines) > TEXT_LINES else []
    return out


def foreign_guard(repo, base):
    """Why no setup goes on here, or "": this computer accepted nothing of the repository yet, and its guard is not
    the one that pulsar ships. Each session starts that file outside the sandbox."""
    with contextlib.suppress(Unknown):
        if kept(repo) is not None:
            return ""
    head, folder = head_of(base), str(Path(GUARD).parent)
    if more := [n for n in git(base, "ls-tree", "-r", "--name-only", "-z", head, "--", folder).stdout.split("\0") if n and n != GUARD]:
        return f"{clean(', '.join(more[:5]))}: pulsar ships guard.py alone in that folder, and a file beside it can stand in for a part of Python"
    text = show(base, head, GUARD)
    changed = "" if text is None else core.guard_changed(text, str(version_at(base, head)))
    return "" if changed == "" else f"{GUARD}: {changed or 'the repository has a newer pulsar than this computer: update the plugin first'}"


def version_at(base, ref):
    try:
        return config(base, ref).get("version", "0")
    except ValueError:
        return "0"


def everything(folder, ref, settings):
    """All that binds and lies in a commit, for a person who accepted nothing of it yet: each setting, and the text
    of each file that counts whole or that pulsar owns, but those that are as pulsar ships them."""
    def as_shipped(name):
        """Whether an agent or a constellation is pulsar's own, untouched: its many settings say nothing new."""
        kind, _, which = name.partition(": ")[0].partition(" ")
        path = {"agent": f"{AGENTS}{which}.md", "constellation": f"{CONSTELLATIONS}{which}.toml"}.get(kind)
        return bool(path) and core.shipped(path, show(folder, ref, path) or "", str(version_at(folder, ref)))
    lines = [f"{name}: {json.dumps(value)}" for name, value in settings.items() if not whole(name) and not as_shipped(name)]
    places = [*(whole(name) for name in settings if whole(name)), *([] if CONFIG in settings else [OWN])]
    return lines + texts(folder, ref, list(dict.fromkeys(places)))


def shown(repo, base):
    """(commit, its settings, lines for the person): all that a yes would accept."""
    head = head_of(base)
    now = binding(base, head)
    try:
        before = kept(repo)
    except Unknown:
        before = None
    if before is None:
        lines = everything(base, head, now)
    else:
        old = before["settings"]
        lines, paths = differs(old, now), [whole(n) for n in sorted({*old, *now}) if whole(n) and old.get(n) != now.get(n)]
        if paths and git(base, "cat-file", "-e", f"{before['commit']}^{{commit}}").returncode == 0:
            lines += ["", *git(base, "diff", "--text", "--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "-U1", before["commit"], head, "--", *dict.fromkeys(paths)).stdout.splitlines()]
        elif paths:
            lines += texts(base, head, list(dict.fromkeys(paths)))
    return head, now, [clean(line) for line in lines]


def clean(line):
    """One line of a text that somebody else wrote, for a terminal: no sign in it moves the cursor or hides a line."""
    return "".join(c if c.isprintable() or c == "\t" else "?" for c in line)
