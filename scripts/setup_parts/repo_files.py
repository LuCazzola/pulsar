"""Pulsar's files in the repository, on the branch of the setup. What a person wrote stays."""
import json
import os
import re
import stat
import subprocess
import sys
import tomllib
from contextlib import contextmanager

import compare
from pulsar_core import common, consent, files, github_app, settings

from . import answers
from .project import BRANCH, CONFIG
from .steps import Stop, last_line, the_agent

SHARED = ("CLAUDE.md", ".claude/settings.json")  # of the repository, with a part that is pulsar's


@contextmanager
def persons_files():
    """What is written in the person's checkout has the modes that their own programs give it."""
    before = os.umask((common.PERSONS_UMASK or [0o022])[0])
    try:
        yield
    finally:
        os.umask(before)


def templates(s):
    """Installed path -> template."""
    return {path: template for template, path in compare.template_files().items()}


def shared(s, path, text):
    """The file the repository shares with others, with pulsar's part added; `text` is None when
    there is no such file. Everything that was in it stays."""
    if path == "CLAUDE.md":
        section = (compare.TEMPLATES / "CLAUDE.section.md").read_text()
        if text and compare.block_of(text, "## pulsar"):
            return text
        return section if not (text or "").strip() else text.rstrip("\n") + "\n\n" + section
    template = json.loads((compare.TEMPLATES / "claude/settings.json").read_text())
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


def managed(s):
    return [*templates(s), *SHARED]


def config_gaps(s, have):
    """(section, key) -> value for each line of config.toml that is not as the answers say; None takes a check out."""
    a = s.record["answers"]
    want = {(section, key): value for section in answers.SECTIONS for key, value in a[section].items()}
    want["schedule", "timezone"] = a["timezone"]
    want.update({("checks", name): None for name in have.get("checks", {}) if name not in a["checks"]})
    if github_app.has_app(s.repo):
        try:
            want["identity", "github_app"] = github_app.app_identity(s.repo)["slug"]
        except (github_app.AppError, KeyError, OSError):
            pass  # the identity gate says what is wrong
    return {(section, key): value for (section, key), value in want.items() if have.get(section, {}).get(key, [] if key == "control" else None) != value}  # no `control` line names nobody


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


def gate_branch(s):
    if s.installed():
        return "the files are on the default branch"
    if s.branch() != BRANCH:
        if tomllib.loads(s.on_branch(CONFIG) or "").get("sandbox", {}).get("verified"):
            return f"`{BRANCH}` is committed"
        raise Stop(f"the checkout is on `{s.branch() or 'no branch'}`, not on `{BRANCH}`")
    # Only pulsar's files may be changed here: the commit must hold nothing of the person's.
    managed = {*compare.template_files().values(), *SHARED}
    changed = [f[3:].strip('"') for f in s.git("status", "--porcelain", "-uall").stdout.splitlines()]
    others = [f for f in changed if f not in managed]
    if others:
        raise Stop(f"files that are not pulsar's are changed: {', '.join(others[:5])}. Commit them on your own branch, "
                   "or put them away: git stash -u", "you")
    return BRANCH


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
        if common.digest(consent.binding(s.root, f"refs/remotes/origin/{default}")) != s.record.get("seen"):
            raise Stop(f"somebody changed on `{default}` what binds this computer, after your yes. Run `pulsar setup` again: it shows it", "you")
        done = s.git("switch", "-q", "--no-track", "-c", BRANCH, f"refs/remotes/origin/{default}")
    if done.returncode != 0:
        raise Stop(f"git could not go to `{BRANCH}`: {last_line(done)}")


def guard_works(s):
    """The guard's own test: it must refuse an agent's edit of the rules, exit 2. The plugin's file is what runs, never
    the repository's: that one must be equal."""
    if s.installed() or s.branch() != BRANCH:
        return True
    mine = compare.TEMPLATES / "pulsar/hooks/guard.py"
    if s.read(".skills/pulsar/hooks/guard.py") != mine.read_text():
        return False
    event = json.dumps({"tool_name": "Edit", "tool_input": {"file_path": ".skills/pulsar/RULES.md"}})
    env = {k: v for k, v in os.environ.items() if k != "PULSAR_HUMAN"} | {"CLAUDE_PROJECT_DIR": str(s.root), "PULSAR_CAN": "code"}
    return subprocess.run([sys.executable, "-I", str(mine)], input=event, env=env, cwd=s.root,
                          capture_output=True, text=True).returncode == 2


def file_changes(s):
    """Path -> text of each file that is not as the setup needs it. What a person wrote stays: a file that is there
    is changed in the lines of the answers alone, and one that others share only gets pulsar's part."""
    out = {path: (compare.TEMPLATES / template).read_text() for path, template in templates(s).items() if s.read(path) is None}
    def set_to(path, text):
        if text != s.read(path):
            out[path] = text
    config = out.get(CONFIG) or s.read(CONFIG)
    for (section, key), value in reversed(config_gaps(s, s.config() or tomllib.loads(config)).items()):  # a new line goes to the top of its section
        config = set_toml(config, section, key, value)
    set_to(CONFIG, config)
    for name, schedule in s.record["answers"]["schedules"].items():
        path = f".skills/pulsar/constellations/{name}.toml"
        text = out.get(path) or s.read(path)
        if text and tomllib.loads(text).get("schedule", "") != schedule:
            set_to(path, set_schedule(text, schedule))
    for path in SHARED:  # last: from the settings on, the guard is on
        set_to(path, shared(s, path, s.read(path)))
    return out


def gate_files(s):
    if s.installed():
        return "on the default branch"
    changes = [*file_changes(s)]
    if changes:
        raise Stop(f"{len(changes)} files are not as the plan says, such as {changes[0]}")
    if not guard_works(s):
        raise Stop("the guard does not refuse an agent's edit of the rules, or .skills/pulsar/hooks/guard.py is not the plugin's")
    return f"{len(templates(s))} files, and the guard refuses an agent's edit"


@persons_files()
def do_files(s):
    do_branch(s)
    changes = file_changes(s)
    for path in changes:  # before anything is written
        place_in(s.root, s.root / path)
    for path, text in changes.items():
        new = not (s.root / path).exists() and path in templates(s)
        write_in(s.root, s.root / path, text, stat.S_IMODE((compare.TEMPLATES / templates(s)[path]).stat().st_mode) if new else None)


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
