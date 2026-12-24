"""What every module uses: the places on this computer, what the environment sets, and small helpers.

Name a value of this module as `common.STATE`, and do not import the name itself: a test starts with another
environment, and reads this module again."""
import contextlib
import fcntl
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

from . import VERSION  # noqa: F401 - named as common.VERSION, as the rest

ROOT = Path(__file__).resolve().parents[1]  # holds this version alone: an update makes another folder
RUNNER = ROOT / "bin/pulsar"
STATE = Path(os.environ.get("PULSAR_HOME") or Path.home() / ".local/share/pulsar")
INSTALLED = STATE / "bin" / "pulsar"  # a link into bin/versions/, which `pulsar install` moves in one step
SECRETS = Path(os.environ.get("PULSAR_CONFIG") or Path.home() / ".config/pulsar")  # the app's key, and this computer's settings
# What a hook, a session and a timer call. The installed runner is named by its stable path, so a
# session that is running goes on with the next version.
ME = INSTALLED if ROOT.parent == INSTALLED.parent.resolve() / "versions" else RUNNER

GITHUB_API = os.environ.get("PULSAR_GITHUB_API", "https://api.github.com")
RENEW_SECONDS = int(os.environ.get("PULSAR_RENEW_SECONDS") or 45 * 60)  # a token ends after 60 minutes
SIZE_SECONDS = float(os.environ.get("PULSAR_SIZE_SECONDS") or 120)
TURN_SECONDS = float(os.environ.get("PULSAR_TURN_SECONDS") or 5)  # between two looks whether an agent is free
FETCH_RETRIES = [int(s) for s in os.environ.get("PULSAR_FETCH_RETRIES", "2,5").split(",") if s]  # waits, in seconds
# Waits after a failed session in restless mode, in seconds: a spent usage limit comes back with time.
BACKOFF = [int(s) for s in os.environ.get("PULSAR_BACKOFF", "300,600,900").split(",")]

SCRATCH = ".pulsar-run"  # in the working copy, ignored by git: a session's notes, and its report
LOGIN = "gh"  # beside the working copy, never in it: a session's GitHub login, for as long as it runs
KEEP_RUN_DIRS = 3
MAX_RESUMES = 3  # times a cut session is taken up again before the work starts fresh
GRACE_MINUTES = 5
# Limits for what waits for GitHub: a call that hangs would hold up all that waits for it, also a pause from the page.
ASK_SECONDS, FETCH_SECONDS, CLONE_SECONDS = 120, 1800, 3 * 3600
STALLED = {"GIT_HTTP_LOW_SPEED_LIMIT": "1", "GIT_HTTP_LOW_SPEED_TIME": "300"}  # git itself ends a transfer in which nothing comes


def die(message):
    sys.exit(f"pulsar: {message}")


def sh(*args, cwd=None, check=True, seconds=None):
    """The output of a program. `seconds`: the longest it may take, for one that asks GitHub."""
    try:
        result = subprocess.run(args, cwd=cwd, capture_output=True, text=True, timeout=seconds, env={**STALLED, **os.environ} if seconds else None)
    except subprocess.TimeoutExpired:
        die(f"`{' '.join(map(str, args[:2]))}` had no end after {seconds // 60} minutes, and was stopped")
    if check and result.returncode != 0:
        die(f"`{' '.join(map(str, args))}` failed: {result.stderr.strip()}")
    return result.stdout.strip()


GH_FAULTS = (RuntimeError, ValueError, OSError, KeyError, TypeError)  # `gh` failed, or its answer has another form


def first_line(error):
    """The first line of what went wrong, for a message of one line."""
    return (str(error).removeprefix("pulsar: ").strip().splitlines() or [type(error).__name__])[0]


def last_line(said, otherwise="no answer"):
    """The last line that a program said: git and gh give the reason there."""
    return (said.strip().splitlines() or [otherwise])[-1][:200]


def slug(text):
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")


def version_key(version):
    return [int(n) for n in re.findall(r"\d+", str(version))]


def github_name(url):
    """(owner, name) of a GitHub remote, or ("", "") for another host."""
    match = re.search(r"github\.com[:/]+([^/]+)/([^/]+?)(?:\.git)?/*$", url or "")
    return match.groups() if match else ("", "")


def plain_line(text):
    """A line that others wrote, for a terminal: a control character there can hide or change what is shown."""
    return "".join(c if c.isprintable() or c == "\t" else "?" for c in str(text))


def from_top(path, place):
    """Whether a changed file touches `place`: it is that file or folder, it is in it, or it stands where
    a folder above it was, as a link does. Without the case, because some disks do not tell it apart."""
    path, place = path.casefold(), place.casefold().rstrip("/")
    return path == place or path.startswith(place + "/") or place.startswith(path + "/")


def path_matches(path, pattern):
    """As in the guard: a name with no `/` is that file at any depth; a single name ending in
    `/` is that folder at any depth; anything else is one path, or one folder, from the top."""
    if "/" not in pattern:
        return path.casefold().split("/")[-1] == pattern.casefold()
    if pattern.endswith("/") and "/" not in pattern[:-1]:
        return pattern[:-1].casefold() in path.casefold().split("/")
    return from_top(path, pattern)


def digest(value):
    """A hash of a value that JSON can hold."""
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def lock_of(name, wait):
    """A lock of this computer, held until it is closed or this process ends. None when another process has it and
    `wait` is off."""
    path = STATE / "locks" / name
    path.parent.mkdir(parents=True, exist_ok=True)
    handle = open(path, "w")
    try:
        fcntl.flock(handle, fcntl.LOCK_EX | (0 if wait else fcntl.LOCK_NB))
    except BlockingIOError:
        handle.close()
        return None
    return handle


PERSONS_UMASK = []  # for what `pulsar setup` writes in the person's own checkout


def own_folders():
    """The runner's state and its keys are this person's alone, whatever umask the shell or the timer has."""
    PERSONS_UMASK[:] = [os.umask(0o077)]
    for folder in (STATE, SECRETS):
        with contextlib.suppress(OSError):
            if folder.is_dir() and not folder.is_symlink() and folder.stat().st_mode & 0o077:
                folder.chmod(0o700)
