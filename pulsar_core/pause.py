"""The pause of a repository on this computer: one file, which each start and each write on GitHub looks for.

A person's pause is an empty file. When the runner itself stops a repository because a guarantee is broken, the
reason is in it, and only a person at a terminal ends such a pause: who has the page's token cannot."""
import contextlib
import fcntl

from . import common, files, routines


def flag(repo):
    return common.STATE / "paused" / repo


def on(repo):
    return flag(repo).exists()


def why(repo):
    """The guarantee that is broken, "" for a person's own pause and for none."""
    try:
        return flag(repo).read_text(errors="replace").strip()
    except FileNotFoundError:
        return ""


@contextlib.contextmanager
def alone(repo):
    """One change at a time: a resume must not take away a pause that comes at the same moment."""
    path = common.STATE / "locks" / f"{repo}.pause.lock"
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def put(repo, reason=""):
    with alone(repo):
        if reason or not on(repo):  # a person's pause does not hide the runner's
            files.write_whole(flag(repo), f"{reason}\n" if reason else "")


def lift(repo, person=False):
    """End the pause. One of the runner itself stays, and its reason comes back, unless `person` is at a terminal."""
    with alone(repo):
        if why(repo) and not person:
            return why(repo)
        flag(repo).unlink(missing_ok=True)
        return ""


def known(name=""):
    """The repository that a person means: its short name here or `owner/name`, in any case of the letters. With no
    name it is that of the present folder. A name that is not known stops the command: nothing would be paused."""
    repos = sorted({routine["repo"] for routine in routines.all_routines()})
    asked = (name or routines.repo_here()).lower()
    found = [repo for repo in repos if asked in (repo.lower(), routines.owner_of(repo).lower())]
    if len(found) != 1:
        common.die(f"no repository `{asked}` on this computer, so nothing changed. " + (f"There is: {', '.join(repos)}" if repos else "There is none yet"))
    return found[0]
