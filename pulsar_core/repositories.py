"""A repository on this computer: its cache clone, its default branch, the agents' branches, what pulsar's own
files say there, and git in a folder that a session could write."""
import fcntl
import json
import os
import re
import shutil
import stat
import subprocess
import tempfile
import time
import tomllib
from pathlib import Path

from . import common, pause, routines


def newer_files(base):
    """A line when the repository's pulsar files come from a later plugin version than this
    runner, else "". Such a runner can read a path or a setting that the files no longer use."""
    try:
        theirs = config_of(base).get("version")
    except ValueError:
        return ""
    if theirs and common.version_key(theirs) > common.version_key(common.VERSION):
        return (f"the repository's pulsar files are version {theirs} and this runner is {common.VERSION}: "
                "run `/pulsar:init` in the repository, or `pulsar install` from the plugin")
    return ""


def base_clone(repo_name, url):
    """A cache clone per repository, fetched before each use. It has no tags, and each branch in it is asked for by its
    whole name: git takes a tag `origin/main` before the branch. A run, a sync and a publish can
    reach it at the same moment, and two fetches of one clone fail on a locked ref: each takes
    the clone's lock for its fetch, and a fetch that still fails is tried again."""
    base = common.STATE / "repos" / repo_name / "base"
    base.parent.mkdir(parents=True, exist_ok=True)
    with open(base.parent / "fetch.lock", "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        ours, asked = routines.owner_of(repo_name), "/".join(common.github_name(url))
        if ours and asked != "/" and ours.lower() != asked.lower():
            common.die(f"`{repo_name}` is {ours} on this computer, not {asked}, so nothing was read or changed")
        routines.take_name(repo_name, url)
        if not base.exists():
            part = base.with_name("base.part")  # half a clone, after a stop, is no clone
            shutil.rmtree(part, ignore_errors=True)
            common.sh("git", "clone", "--quiet", "--no-tags", url, str(part), seconds=common.CLONE_SECONDS)
            part.rename(base)
            return base
        tags = common.sh("git", "tag", "--list", cwd=base).split()  # of a clone from before 0.3.17
        for n in range(0, len(tags), 500):  # a command line has a limit
            common.sh("git", "tag", "--delete", *tags[n:n + 500], cwd=base)
        for wait in common.FETCH_RETRIES:
            if git_try(base, "fetch", "--quiet", "--no-tags", "--prune", "origin", seconds=common.FETCH_SECONDS).returncode == 0:
                return base
            time.sleep(wait)
        common.sh("git", "fetch", "--quiet", "--no-tags", "--prune", "origin", cwd=base, seconds=common.FETCH_SECONDS)
    return base


def default_branch(clone):
    ref = common.sh("git", "symbolic-ref", "refs/remotes/origin/HEAD", cwd=clone, check=False)
    if not ref:  # the clone predates the remote's HEAD; ask the remote
        common.sh("git", "remote", "set-head", "origin", "--auto", cwd=clone, seconds=common.ASK_SECONDS)
        ref = common.sh("git", "symbolic-ref", "refs/remotes/origin/HEAD", cwd=clone)
    return ref.removeprefix("refs/remotes/origin/")


def moved_default(base):
    """The default branch on GitHub when it is not the one of this clone any more, else "". A fetch does not tell."""
    said = re.match(r"ref: refs/heads/(\S+)\tHEAD", git_try(base, "ls-remote", "--symref", "origin", "HEAD").stdout)
    return said[1] if said and said[1] != default_branch(base) else ""


def other_default(now, was):
    return (f"GitHub's default branch is `{now}` now, and this computer works with `{was}`: the settings and the protection of the two differ. "
            "Look at who changed it, then run `pulsar accept` in a terminal")


PREFIX = "agents/pulsar/"         # every branch of pulsar is under it
COLLECT = PREFIX + "main"         # where the agents' pull requests merge, unless a constellation names another


def collection(branch):
    """A collection branch, `agents/pulsar/<name>`: the agents' pull requests merge into it, and
    the owner merges it into the default branch. A work branch is one level down."""
    return branch.startswith(PREFIX) and "/" not in branch[len(PREFIX):]


def git_try(base, *args, seconds=None):
    """What git answered, also when it failed. A call past its time failed."""
    seconds = common.ASK_SECONDS if args[0] == "ls-remote" else seconds
    try:
        return subprocess.run(["git", *args], cwd=base, capture_output=True, text=True, timeout=seconds, env={**common.STALLED, **os.environ} if seconds else None)
    except subprocess.TimeoutExpired:
        return subprocess.CompletedProcess(args, 124, "", "no answer in time")


def plain_file(folder, name, most=50_000_000):
    """The bytes of the plain file `name` inside a folder that a session could write, or None. No part
    of the path under `folder` is a link, so what it reads is never a file from somewhere else."""
    try:
        at = os.open(folder, os.O_RDONLY | os.O_DIRECTORY)
        try:
            *folders, last = Path(name).parts
            for part in folders:
                inner = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=at)
                os.close(at)
                at = inner
            handle = os.open(last, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=at)
        finally:
            os.close(at)
        with os.fdopen(handle, "rb") as file:
            about = os.fstat(handle)
            # A second name of the file could be the name of the owner's own file.
            if not stat.S_ISREG(about.st_mode) or about.st_nlink != 1 or about.st_size > most:
                return None
            return file.read(most)
    except (OSError, ValueError):
        return None


def session_git(folder, *args):
    """Git's answer about a folder that a session could write: the only way for the runner to run
    git there. A repository's own configuration can name programs that git starts (`core.fsmonitor`,
    a filter, a hook, an ssh command), and here they would run as the owner, outside the sandbox.
    So git gets a git folder made for this one question, with no configuration in it. Only the
    session's objects, branches and list of files come from the session. It asks; it never writes,
    fetches or pushes. An answer that cannot be had is a returncode that is not 0."""
    folder = Path(folder).resolve()
    top = next((p for p in (folder, *folder.parents) if os.path.lexists(p / ".git")), None)
    fail = subprocess.CompletedProcess(args, 128, "", "no git repository that can be read safely")
    if top is None:
        return fail
    own = top / ".git"
    if own.is_file():  # a second working tree: `.git` names its folder, which names the common one
        named = re.fullmatch(rb"gitdir: (.+)\n?", plain_file(top, ".git", 10_000) or b"")
        if not named:
            return fail
        own = (top / os.fsdecode(named.group(1))).resolve()
    common = (own / os.fsdecode(plain_file(own, "commondir", 10_000) or b".").strip()).resolve()
    head = plain_file(own, "HEAD", 10_000)
    if head is None:
        return fail
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    with tempfile.TemporaryDirectory(prefix="pulsar-git-") as made:
        made = Path(made)
        (made / "config").write_text("[core]\n\trepositoryformatversion = 0\n\tbare = false\n")
        (made / "HEAD").write_bytes(head)
        for name in ("objects", "refs", "packed-refs", "logs", "shallow"):
            if (common / name).exists():
                (made / name).symlink_to(common / name)
        (made / "info").mkdir()
        (made / "info/exclude").write_bytes(plain_file(common, "info/exclude") or b"")
        index = plain_file(own, "index", 500_000_000)
        if index is not None:
            (made / "index").write_bytes(index)
            # Git trusts the size and time of a file that is older than the index. A copy is new, and
            # would hide a change made in the same moment: with a copy this old, git reads each file.
            os.utime(made / "index", (1, 1))
        env.update(GIT_DIR=str(made), GIT_WORK_TREE=str(top), GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                   GIT_ATTR_NOSYSTEM="1", GIT_OPTIONAL_LOCKS="0", GIT_NO_LAZY_FETCH="1", GIT_TERMINAL_PROMPT="0", GIT_PAGER="cat")
        # A repository inside the folder has a configuration of its own, which git would read there.
        quiet = ["--ignore-submodules=all"] if args[0] in ("status", "diff") else []
        try:
            return subprocess.run(["git", args[0], *quiet, *args[1:]], cwd=folder, env=env, capture_output=True, text=True,
                                  errors="surrogateescape", timeout=120)
        except (subprocess.TimeoutExpired, OSError):
            return fail


def follow_default(base, target):
    """Bring a collection branch in step with the default branch, which the owner works on.
    It is made from the default branch when it does not exist, moved forward when it is only
    behind, and given a merge commit when both moved. Returns "" or why it could not be done:
    the two changed the same lines, and a person merges them."""
    if pause.on(base.parent.name):
        return ""  # nothing goes to GitHub in a pause
    default = default_branch(base)
    ours, theirs = f"refs/remotes/origin/{target}", f"refs/remotes/origin/{default}"
    if git_try(base, "rev-parse", "--verify", "--quiet", ours).returncode != 0:
        sha = theirs
    elif git_try(base, "merge-base", "--is-ancestor", theirs, ours).returncode == 0:
        return ""
    elif git_try(base, "merge-base", "--is-ancestor", ours, theirs).returncode == 0:
        sha = theirs
    else:
        tree = git_try(base, "merge-tree", "--write-tree", ours, theirs)
        if tree.returncode != 0:
            files = sorted({line.split("\t")[-1] for line in tree.stdout.splitlines()[1:] if "\t" in line})
            return (f"`{target}` cannot take `{default}`: both changed {', '.join(files[:5]) or 'the same lines'}. "
                    f"Merge `{default}` into `{target}` by hand and push it; the agents start again after that")
        identity = [] if git_try(base, "config", "user.email").stdout.strip() else ["-c", "user.name=pulsar", "-c", "user.email=pulsar@localhost"]
        commit = git_try(base, *identity, "commit-tree", tree.stdout.split()[0], "-p", ours, "-p", theirs,
                         "-m", f"Merge {default} into {target}")
        if commit.returncode != 0:
            return f"could not merge `{default}` into `{target}`: {commit.stderr.strip()[:160]}"
        sha = commit.stdout.strip()
    pushed = git_try(base, "push", "--quiet", "origin", f"{sha}:refs/heads/{target}")
    if pushed.returncode != 0:
        return f"could not push `{target}`: {common.last_line(pushed.stderr)}"
    git_try(base, "fetch", "--quiet", "--no-tags", "origin", f"+refs/heads/{target}:refs/remotes/origin/{target}")
    return ""


def read_at_default(base, path):
    result = subprocess.run(
        ["git", "show", f"refs/remotes/origin/{default_branch(base)}:{path}"],
        cwd=base, capture_output=True, text=True,
    )
    return result.stdout if result.returncode == 0 else None


def config_of(base):
    """config.toml of the default branch; {} without one."""
    return tomllib.loads(read_at_default(base, ".skills/pulsar/config.toml") or "")


def config_at(base):
    """The same, and {} also when it is not valid."""
    try:
        return config_of(base)
    except ValueError:
        return {}


def names_at(base, folder, ending):
    """The files in a folder of .skills/pulsar/ on the default branch, as paths."""
    listed = common.sh("git", "ls-tree", "--name-only", f"refs/remotes/origin/{default_branch(base)}", f".skills/pulsar/{folder}/", cwd=base).splitlines()
    return [name for name in listed if name.endswith(ending)]


def parse_agent(text):
    """Split an agent file into its frontmatter (flat `key: value`) and body."""
    match = re.match(r"---\n(.*?)\n---\n?(.*)", text, re.S)
    if not match:
        return {}, text
    meta = {}
    for line in match.group(1).splitlines():
        if ":" in line and not line.lstrip().startswith("#"):
            key, value = line.split(":", 1)
            meta[key.strip()] = value.split(" #")[0].strip().strip("\"'")
    return meta, match.group(2)


def gh(checkout, path, method="GET", data=None, env=None):
    command = ["gh", "api", "-X", method, path]
    if data is not None:
        command += ["--input", "-"]
    try:
        result = subprocess.run(command, cwd=checkout, env=env, capture_output=True, text=True, timeout=common.ASK_SECONDS,
                                input=json.dumps(data) if data is not None else None)
    except subprocess.TimeoutExpired:
        raise RuntimeError(f"GitHub did not answer in {common.ASK_SECONDS // 60} minutes") from None
    if result.returncode != 0:
        raise RuntimeError(result.stderr.strip() or result.stdout.strip())
    return json.loads(result.stdout) if result.stdout.strip() else None
