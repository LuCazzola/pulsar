"""The settings of a repository that decide what runs on this computer, as this computer accepted them.

Everybody who can merge changes those files, and a run reads them from the default branch. The person said yes
to them in `pulsar setup`. So each computer keeps what was accepted, and nothing starts on other settings,
with one exception: GitHub's own record says that the account of this computer's `gh` login pushed or
merged each change of them since. That is the person's yes, and a line tells what changed."""
import difflib
import hashlib
import json
import subprocess
import tomllib
from pathlib import Path

from .bridge import core, load, trouble
from .bridge.plain import line_of

SECTIONS = ("environment", "checks", "sandbox", "trust", "identity", "protect")
AGENTS = ".skills/pulsar/agents/"
CONFIG = ".skills/pulsar/config.toml"
GUARD = ".skills/pulsar/hooks/guard.py"
NOTE_DAYS = 3  # how long the page shows what this computer took
KEY, TOLD = "settings", "settings-taken"
MOST_PAGES = 10  # of GitHub's record, 100 entries each


class Unknown(Exception):
    """It cannot be told whether the person made a change. That counts as no."""


def kept_file(repo):
    return core.STATE / "setup" / f"{repo}.accepted.json"


def files():
    """The files that count whole: the guard, and what names programs that run outside the sandbox."""
    return [GUARD, *(f for agent in core.connectors.AGENTS.values() for f in agent.started_files)]


def git(folder, *args):
    return subprocess.run(["git", *args], cwd=folder, capture_output=True, text=True, errors="surrogateescape")


def show(folder, ref, path):
    done = git(folder, "show", f"{ref}:{path}")
    return done.stdout if done.returncode == 0 else None


def binding(folder, ref):
    """Name -> value of each such setting in a commit. A file that cannot be read counts by its text."""
    if git(folder, "cat-file", "-e", f"{ref}^{{commit}}").returncode != 0:
        raise Unknown(f"commit {ref[:10]} is not on this computer")
    listed = git(folder, "ls-tree", "--name-only", "-z", ref, AGENTS)
    if listed.returncode != 0:
        raise Unknown(f"git cannot read commit {ref[:10]}")
    out, text = {}, show(folder, ref, CONFIG) or ""
    try:
        whole = tomllib.loads(text)
        for section in SECTIONS:
            table = whole.get(section, {})
            out.update({f"{section}.{key}": value for key, value in (table if isinstance(table, dict) else {"": table}).items()})
        out.pop("sandbox.verified", None)  # a date, and it proves nothing here
        json.dumps(out)
    except (ValueError, TypeError):
        out = {CONFIG: mark(text)}
    for path in filter(lambda p: p.endswith(".md"), listed.stdout.split("\0")):
        meta, name = core.parse_agent(show(folder, ref, path) or "")[0], Path(path).stem
        out.update({f"agent {name}: {key}": meta[key] for key in ("name", "can", "harness") if meta.get(key)})
    out.update({f"the file {path}": mark(text) for path in files() if (text := show(folder, ref, path)) is not None})
    return json.loads(json.dumps(out))


def config(folder, ref):
    """config.toml of one commit; {} without one."""
    return tomllib.loads(show(folder, ref, CONFIG) or "")


def mark(text):
    return hashlib.sha256(text.encode(errors="surrogateescape")).hexdigest()


def differs(old, new):
    """One line for each setting that is not as it was."""
    def said(values, name):
        return "nothing" if name not in values else json.dumps(values[name])
    return [f"{name} changed" if name.startswith("the file ") and name in old and name in new or name == CONFIG else f"{name}: {said(old, name)} -> {said(new, name)}"
            for name in sorted({*old, *new}) if old.get(name) != new.get(name) or (name in old) != (name in new)]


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


def shown(repo, base):
    """(commit, its settings, lines for the person): all that a yes would accept."""
    head = head_of(base)
    now = binding(base, head)
    try:
        before = kept(repo)
    except Unknown:
        before = None
    if before is None:
        return head, now, [f"{name}: {json.dumps(value)}" for name, value in now.items()]
    lines = differs(before["settings"], now)
    for path in files():
        if before["settings"].get(f"the file {path}") == now.get(f"the file {path}"):
            continue
        try:
            binding(base, before["commit"])
            old = show(base, before["commit"], path) or ""
        except Unknown:
            old = ""
        new = show(base, head, path) or ""
        lines += ["", *difflib.unified_diff(old.splitlines(), new.splitlines(), f"{path}, accepted", f"{path}, now", lineterm="", n=1)]
    return head, now, ["".join(c if c.isprintable() or c == "\t" else "?" for c in line) for line in lines]
