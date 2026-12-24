"""What a repository still has from before 0.3.19 and nobody with this version uses: taken out in one pull request,
which also brings the words that the project added for an agent. A person merges it."""
import json
import re
import tempfile
from pathlib import Path

import compare
from pulsar_core import common, crossing, files, routines, team, terminal

from .steps import last_line, run

BRANCH = "pulsar-clean"
TITLE = "Take pulsar's own files out of the repository"
PLACE = ".skills/pulsar/"
SETTINGS = ".claude/settings.json"
HOOKS = (".skills/pulsar/hooks/guard.py", '/pulsar" sync .')  # what a hook of pulsar's names


def old_files(root):
    folder = root / PLACE
    listed = [p for name in crossing.OLD_FOLDERS for p in sorted((folder / name).rglob("*")) if p.is_file() or p.is_symlink()]
    return [p.relative_to(root).as_posix() for p in [*listed, *(folder / name for name in crossing.OLD_FILES if (folder / name).is_file())]
            if "__pycache__" not in p.parts]


def without_hooks(text):
    """The settings of the coding agent without pulsar's hooks, or None when there is none in them."""
    try:
        have = json.loads(text or "{}")
        events = {event: [dict(entry, hooks=[h for h in entry["hooks"] if not any(name in h.get("command", "") for name in HOOKS)]) for entry in entries]
                  for event, entries in have.get("hooks", {}).items()}
    except (ValueError, KeyError, TypeError, AttributeError):
        return None  # another form: the person's own
    events = {event: kept for event, entries in events.items() if (kept := [entry for entry in entries if entry["hooks"]])}
    if events == have.get("hooks", {}):
        return None
    rest = {key: value for key, value in have.items() if key != "hooks"} | ({"hooks": events} if events else {})
    return json.dumps(rest, indent=2, ensure_ascii=False) + "\n" if rest else ""


def own_rules(text):
    """The project's rules out of an old RULES.md, in the form of today; None when it has that form already."""
    if "## Project rules" not in text:
        return None
    known, rows = crossing.shipped()["rows"], []
    for line in text.splitlines():
        row = re.match(r"^\|\s*`?([A-Za-z]+\d+|\d+)`?\s*\|", line)
        if row and crossing.mark(line.strip()) not in known.get(row[1], []):
            rows.append(line.strip())
    section = re.sub(r"(?s)<!--.*?-->", "", (compare.block_of(text, "## Project rules") or "").partition("\n")[2])
    words = "\n".join(line for line in section.splitlines() if not line.startswith("|")).strip()
    return (compare.TEMPLATES / "PROJECT_RULES.md").read_text() + "".join(f"{row}\n" for row in rows) + (f"\n{words}\n" if words else "")


def leftovers(root):
    """Every path that `clean` changes or takes out, but the notes that it brings."""
    changed = [path for path, new in ((SETTINGS, without_hooks), (compare.RULES, own_rules)) if (text := compare.text_of(root / path)) and new(text) is not None]
    return old_files(root) + changed


def clean(root):
    """Clean one checkout. Returns a line for each thing that it did."""
    url = run("git", "config", "--get", "remote.origin.url", cwd=root).stdout.strip()
    repo, out = routines.repo_slug(url) if url else "", []
    for name, text in (crossing.notes_taken(repo) if repo else {}).items():  # never a note that the person wrote: it is private
        path = root / team.NOTES / name
        if not path.exists():
            compare.put(root, path, text)
            out.append(f"add {team.NOTES}{name}: what this project adds for its {name[:-3]}")
    for path in old_files(root):
        if link := files.link_to(root, str(Path(path).parent)):
            common.die(f"{link} is a link, so nothing is taken out there")
        (root / path).unlink()
        for folder in (root / path).parents:
            if folder == root / PLACE or any(folder.iterdir()):
                break
            folder.rmdir()
        out.append(f"take out {path}")
    for path, new, what in ((SETTINGS, without_hooks, "without pulsar's hooks"), (compare.RULES, own_rules, "the project's own rules alone")):
        text = compare.text_of(root / path)
        if text and (now := new(text)) is not None:
            compare.put(root, root / path, now) if now else (root / path).unlink()
            out.append(f"{path}: {what}")
    return out


BODY = """Pulsar has its own files on each computer now, so a repository does not need them.

**Merge this when everybody who runs pulsar here has version {version} or later.** An older one takes its agents from the files that this takes out, and stops without them.

- Who runs here, with which model and which text, is each person's own choice now. A merge cannot change it.
- `.skills/pulsar/` keeps `config.toml` and the project's own rules, with `notes/<agent>.md` for what the project adds for one agent. Read the notes: they come from your old agent files.

{lines}
"""


def pull_request(s):
    """Open it, from a copy of its own: the person's checkout stays as it is. Returns its address, "" when nothing is left to clean."""
    base = s.fetch()
    crossing.once(s.repo, base)
    with tempfile.TemporaryDirectory(prefix="pulsar-clean-") as folder:
        copy = Path(folder) / "copy"

        def git(*args, cwd=copy):
            done = s.git(*args, cwd=cwd)
            if done.returncode != 0:
                common.die(f"nothing was opened: {last_line(done)}")
        git("worktree", "add", "-q", "--detach", str(copy), f"refs/remotes/origin/{s.default()}", cwd=base)
        try:
            lines = clean(copy)
            if not lines:
                return ""
            section = compare.block_of(compare.text_of(copy / "CLAUDE.md") or "", compare.SECTION[2])
            if section and compare.state_of(section, compare.SECTION[0]) == "update":
                text = (copy / "CLAUDE.md").read_text()
                compare.put(copy, copy / "CLAUDE.md", text.replace(section.strip(), (compare.TEMPLATES / compare.SECTION[0]).read_text().strip(), 1))
            compare.stamp(copy)
            git("add", "-A")
            git("commit", "-q", "-m", TITLE)
            print(f"This goes to GitHub, on the branch `{BRANCH}`:\n\n" + "\n".join(f"- {common.plain_line(line)}" for line in lines) + "\n")
            if waits := [name for name in crossing.left(s.repo)["waits"] if name.startswith("notes/")]:
                print(f"Not in it, because you did not say yes to the text yet (`pulsar accept`): {', '.join(waits)}\n")
            if not terminal.at_terminal():
                common.die("nothing was pushed: a person says yes to this. Run `pulsar setup clean` in a terminal")
            if not terminal.says_yes("Push it, and open the pull request?"):
                common.die("nothing was pushed")
            git("push", "-q", "--force", s.url, f"HEAD:refs/heads/{BRANCH}")
        finally:
            s.git("worktree", "remove", "--force", str(copy), cwd=base)
    there = next(iter(s.api(f"pulls?state=open&head={s.owner}:{BRANCH}&base={s.default()}") or []), None)
    body = BODY.format(version=crossing.SINCE, lines="\n".join(f"- {line}" for line in lines))
    pull = there or s.api("pulls", "POST", {"title": TITLE, "head": BRANCH, "base": s.default(), "body": body})
    return pull.get("html_url") or f"#{pull['number']}"
