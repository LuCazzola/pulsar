"""The working copy of a session: its setup, the note about the session, the guard and the project's words that
the runner brings, and what a cut session may be taken up again with."""
import ast
import fnmatch
import hashlib
import json
import math
import os
import re
import shutil
import subprocess
from pathlib import Path

from . import common, connectors, consent, disk, files, places, repositories, setupbox, states, trust
from .bridge.plain import cut


def write_session(work, routine, config, tag, app, questions=()):
    """What the guard and `pulsar issue` need to know of a session, written where it cannot write.
    `app` is the login the session acts as, "" for one that only runs the checks."""
    trusted = trust.trust_settings(config)
    note = Path(work).parent / trust.SESSION_FILE
    note.write_text(json.dumps({
        "runner": str(common.RUNNER), "agent": routine.get("agent") or routine["id"], "can": routine.get("can", "code"), "tag": tag,
        "target": routine.get("target", ""), "repository": "/".join(filter(None, common.github_name(routine.get("url", "")))),
        **trusted, "app": app or trusted["app"], "me": trust.my_id(), "scope": config.get("review", {}).get("scope", "agents"), "labels": states.state_labels(work),
        "azimuth": (Path(work) / ".skills/azimuth/azimuth.toml").is_file(),
        "protect": strings(config.get("protect", {}).get("paths")), "max_tasks": routine.get("max_tasks"), "effort": routine.get("effort", ""), "questions": list(questions),
        **disk.limits_of(config)}))
    return note


def run_setup(config, work, env, log, repo):
    """Run `[environment] setup` in the working copy when this role needs it. False when it failed."""
    environment = config.get("environment", {})
    setup = environment.get("setup")
    # A session that only plans reads the code and does not need it built.
    if not setup or env["PULSAR_CAN"] not in environment.get("setup_roles", ["code", "review"]):
        return True
    # A hard link would let the session change the cached file through its environment.
    cache = common.STATE / "caches" / repo
    env = {**env, **places.caches_in(cache), "UV_LINK_MODE": "copy", "npm_config_package_import_method": "copy"}
    command, names, before = ["/bin/sh", "-c", setup], held_names(work, config), held_state(work, config)
    if environment.get("setup_sandbox", True) is not False:
        writes, reads = strings(environment.get("setup_writes")), strings(environment.get("setup_reads"))
        opened = strings(config.get("sandbox", {}).get("allow_read"))
        refused = [setupbox.problem()] if setupbox.problem() else [
            f"environment.{key}: {p} {why}" for key, given in (("setup_writes", writes), ("setup_reads", reads)) for p in given if (why := places.problem(p, key == "setup_writes"))]
        if refused:
            log.write_text("\n".join(refused) + "\n")
            return False
        env = {**env, "XDG_CACHE_HOME": str(cache / "xdg"), "TMPDIR": "/tmp"}
        env = {k: v for k, v in env.items() if k not in ("DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR", "DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY")}
        command = setupbox.command(setup, work, [cache, *writes], (*places.keys(), *strings(config.get("sandbox", {}).get("deny_read"))), [*reads, *(p for p in opened if not places.problem(p))], [work / n for n in names])
    result = subprocess.run(command, cwd=work, env=env, capture_output=True, text=True, errors="replace")
    after = held_state(work, config)
    changed = sorted(n for n in {*before, *after} if before.get(n) != after.get(n))
    log.write_text(result.stdout + result.stderr + (
        f"\npulsar: the setup command changed {', '.join(changed[:8])}. That binds the session or names programs that run outside its sandbox, "
        "so no session starts. A setup writes other files only: no hook, no git configuration, no protected file, no instruction file that git has\n" if changed else "") + (
        "\npulsar: submodules, git LFS and hooks of `pre-commit` or `husky` change git's own folder, which a setup may not do. Leave that step out of the setup\n"
        if (changed or result.returncode) and re.search(r"\b(submodules?|lfs|pre-commit|husky)\b", setup) else ""))
    return result.returncode == 0 and not changed


# In a fresh copy's git folder, a setup may add commits, notes and names of files to ignore.
GIT_FREE = ("info/exclude", "info/refs", "COMMIT_EDITMSG", "gc.log")


def held_names(work, config):
    """What the setup command may not change in the copy, as paths from its top: the guarded files, the instructions
    that git has, and what git takes programs from."""
    named = [name for agent in connectors.AGENTS.values() for name in (*agent.instruction_files, *agent.skill_files)]
    texts = sorted(path for path in repositories.session_git(work, "ls-files", "-z").stdout.split("\0")
                   if any(fnmatch.fnmatchcase(path, name) or path.rpartition("/")[2] == name for name in named))
    return [*guarded_names(work, config), *texts, ".git/config", ".git/hooks", ".git/info/attributes", ".git/commondir"]


def held_state(work, config):
    """{path: hash} of those as they are now, with all else in the git folder that is not a commit, and the
    commit that is checked out."""
    git = work / ".git"
    if git.is_symlink() or not git.is_dir():
        return {".git": f"link to {os.readlink(git)}" if git.is_symlink() else "none", **guarded_state(work, [n for n in held_names(work, config) if not n.startswith(".git/")])}
    rest = [f".git/{put.name}" for put in git.iterdir() if put.name not in GIT_KEEPS]
    found = guarded_state(work, list(dict.fromkeys(held_names(work, config) + rest)))
    return {**{n: h for n, h in found.items() if n.removeprefix(".git/") not in GIT_FREE}, "the commit": repositories.session_git(work, "rev-parse", "HEAD").stdout.strip()}


def strings(values):
    return [v for v in values if isinstance(v, str) and v] if isinstance(values, list) else []


GUARD_COPY = "repository-guard.py"  # beside the working copy, where no session writes


def bring_guard(work, folder, commit):
    """Put the repository's guard beside the working copy, with the text of the commit that this computer accepted.
    The session starts that one: nothing of its own files runs outside the sandbox."""
    text = consent.show(folder, commit, consent.GUARD)
    if text is None:
        raise RuntimeError(f"the repository has no {consent.GUARD}: `/pulsar:init` puts it back")
    files.write_whole(work.parent / GUARD_COPY, text.encode(errors="surrogateescape"))


def project_words(folder, commit, agent):
    """The part of the prompt that names the project's own instructions and skills: the coding agent takes no settings
    from the repository, so it loads neither of them. Text only, from the accepted commit."""
    there = sorted(path for mode, path in consent.paths_in(folder, commit) if mode.startswith("100") and re.fullmatch(r"[\w./ -]+", path))

    def named(patterns):
        return [path for pattern in patterns for path in there if fnmatch.fnmatchcase(path, pattern) and path.count("/") == pattern.count("/")]
    words, texts = "", named(agent.instruction_files)[:PROJECT_FILES]
    if texts:
        words = (f"\n\nBefore you start, read the project's own instructions: {', '.join(f'`{path}`' for path in texts)}. A line `@<path>` in one names another "
                 f"file to read. Where you work in a lower folder with a file of such a name, read that one too.")
    skills = []
    for path in named(agent.skill_files)[:PROJECT_FILES]:
        meta = repositories.parse_agent(consent.show(folder, commit, path) or "")[0]
        skills.append(common.plain_line(f"- {(meta.get('name') or path.split('/')[-2])[:60]} (`{path}`): {cut(meta.get('description') or 'no description', SKILL_CHARS)}"))
    return words + ("\n\nThe project has these skills. When one fits your work, read its file and follow it:\n" + "\n".join(skills) if skills else "")


PROJECT_FILES, SKILL_CHARS = 40, 300  # named in a prompt; signs of one description


def guard_lists(guard, config):
    """The patterns of every file that only a person changes: the lists in the text of the guard
    (pulsar's own files, the siblings') and `[protect] paths`."""
    try:
        tree = ast.parse(guard)
    except (SyntaxError, ValueError):
        tree = ast.Module([], [])
    paths = []
    for node in tree.body:
        if isinstance(node, ast.Assign) and [getattr(t, "id", "") for t in node.targets] in (["PROTECTED"], ["SIBLINGS"]):
            try:
                paths += [p for p in ast.literal_eval(node.value) if isinstance(p, str)]
            except ValueError:
                pass
    return paths + [p for p in config.get("protect", {}).get("paths", []) if isinstance(p, str) and p]


def guarded_names(work, config):
    """Those that name one path, as paths from the top of the working copy. A file name alone stays out: git
    could not check out a commit with another one, and the desk refuses its change at any depth."""
    patterns = dict.fromkeys(guard_lists((work.parent / GUARD_COPY).read_text(), config))
    return list(dict.fromkeys(p.rstrip("/") for p in patterns if "/" in p and not p.startswith(("/", "~")) and ".." not in p))


def guarded_paths(work, config):
    """Those that exist in this working copy, as absolute paths. The Bash sandbox denies writes to them
    too, so a command cannot change what a file-editing tool may not."""
    return [str(work / p) for p in guarded_names(work, config) if (work / p).exists()]


# What a cut session is taken up again with. The session could write in its working copy, and what
# starts there again acts outside the sandbox: git's configuration. And the rules bind the whole task.
def guarded_state(work, names):
    """{path: hash} of every guarded file. A link counts as what it is, and so does a link in place of a
    folder above: a folder that was moved away and made again shows. An empty file is what a
    sandbox can leave behind for a file that is not there: it counts as none."""
    found = {}

    def look(path, inside):
        if path.is_symlink():
            found[path.relative_to(work).as_posix()] = f"link to {os.readlink(path)}"
        elif path.is_dir():
            for one in sorted(path.iterdir()) if inside else []:
                if one.name != "__pycache__":  # a check that runs from there makes them
                    look(one, True)
        elif path.is_file():
            data = path.read_bytes()
            if data:
                found[path.relative_to(work).as_posix()] = hashlib.sha256(data).hexdigest()
        elif os.path.lexists(path):
            found[path.relative_to(work).as_posix()] = "no plain file"
    for name in names:
        parts = Path(name).parts
        above = [work.joinpath(*parts[:i]) for i in range(1, len(parts))]
        link = next((a for a in above if a.is_symlink()), None)
        look(link or work / name, True)
    return found


def note_start(work, config):
    """Write down, beside the working copy, what no session may change in it. A cut session is taken
    up again only when that is still so."""
    hold_git(work)
    names = guarded_names(work, config)
    shutil.copyfile(work / ".git/config", work.parent / "git-config")
    shutil.rmtree(work.parent / "git-hooks", ignore_errors=True)
    if (work / ".git/hooks").is_dir():
        shutil.copytree(work / ".git/hooks", work.parent / "git-hooks", symlinks=True)
    (work.parent / "guarded.json").write_text(json.dumps(
        {"names": names, "state": guarded_state(work, names),
         "start": repositories.session_git(work, "rev-parse", "HEAD").stdout.strip()}))


# What stays of a cut session's git folder: its work, and nothing that names a program or another folder.
GIT_KEEPS = {"HEAD", "ORIG_HEAD", "FETCH_HEAD", "MERGE_HEAD", "MERGE_MODE", "MERGE_MSG", "index", "objects", "refs", "packed-refs",
             "logs", "shallow", "rebase-merge", "rebase-apply"}


def hold_git(work):
    """`.git/commondir` names the folder that git takes its configuration from. The coding agent runs
    git there outside the sandbox. So the file is always there, it names this very folder, and the
    sandbox denies a change of it (`session_policy`)."""
    file = work / ".git/commondir"
    if (work / ".git").is_symlink():
        raise RuntimeError(f"{work / '.git'} is a link")
    if repositories.plain_file(work / ".git", "commondir", 100) != b".\n":  # never through a link
        files.write_in_place(file, b".\n")


def as_left(work, base):
    """Make a cut session's working copy safe to start in again, or say why it is not. Nothing of the
    copy is read or run before this. `base` is the runner's own clone, which no session reaches."""
    try:
        note = json.loads((work.parent / "guarded.json").read_text())
    except (OSError, ValueError):
        return "it was started by an earlier version of pulsar"
    if work.is_symlink() or (work / ".git").is_symlink() or not (work / ".git").is_dir():
        return "its git folder is not the one it started with"
    now = repositories.git_try(base, "rev-parse", f"refs/remotes/origin/{repositories.default_branch(base)}").stdout.strip()
    # The owner changed what binds the agents: the session would go on under the old rules.
    if not note["start"] or repositories.git_try(base, "diff", "--quiet", "--no-ext-diff", note["start"], now, "--", *note["names"]).returncode != 0:
        return "the files that bind the agents changed on the default branch since it started"
    if guarded_state(work, note["names"]) != note["state"]:
        return "it changed protected files in its working copy"
    # A repository inside the copy, on git's list of files: `git status` runs git in it too.
    listed = repositories.session_git(work, "ls-files", "-s", "-z")
    if listed.returncode != 0 or any(entry.startswith("160000 ") and os.path.lexists(work / entry.split("\t", 1)[-1] / ".git")
                                     for entry in listed.stdout.split("\0")):
        return "it has another repository on git's list of files"
    # The sandbox of a program that is left over holds this folder against writes: a new one would be free of that.
    hooks = {name.removeprefix("git-"): what for name, what in guarded_state(work.parent, ["git-hooks"]).items()}
    if guarded_state(work / ".git", ["hooks"]) != hooks:
        return "it changed git's hooks"
    git, ignored = work / ".git", repositories.plain_file(work / ".git", "info/exclude") or b""
    for put in git.iterdir():
        if put.name not in {*GIT_KEEPS, "hooks"} and not (put.name in ("config", "commondir") and put.is_file() and not put.is_symlink()):  # those are written in place
            shutil.rmtree(put) if put.is_dir() and not put.is_symlink() else put.unlink()
    (git / "info").mkdir()
    (git / "info/exclude").write_bytes(ignored)
    hold_git(work)
    files.write_in_place(git / "config", (work.parent / "git-config").read_bytes())
    return ""


def check_minutes(config):
    """How long the full checks take, from `[ci] check_minutes`; 0 when nobody measured it."""
    try:
        return max(0.0, float(config.get("ci", {}).get("check_minutes", 0) or 0))
    except (TypeError, ValueError):
        return 0.0


def command_minutes(config, at_least=10):
    """How long one shell command of a session may take. The checks of a repository can be slow, so
    1.5 times as long as they take, and never less than `at_least` minutes."""
    return max(at_least, math.ceil(check_minutes(config) * 1.5))


def check_commands(work, config):
    """The commands an agent runs as its checks: azimuth's, or `[checks]` without azimuth."""
    if (work / ".skills/azimuth/azimuth.toml").exists():
        return ["python3 .skills/azimuth/tools/check.py --full"]
    return [str(c) for c in config.get("checks", {}).values() if str(c).strip()]
