"""The runner as one thing: `<root>/bin/pulsar`, the folder `<root>/pulsar_core/`, and what lies beside them.

`pulsar install` copies a root to `<state>/bin/versions/<version>-<hash>/` and then moves one link,
`<state>/bin/pulsar`, onto it. That move is a single step, so a session, a timer or a hook that names
`<state>/bin/pulsar` gets the old runner or the new one, and never a mix. The versions are inside
`<state>/bin/` because that is the folder a running session's sandbox already lets it read."""
import hashlib
import os
import re
import shutil
import tempfile
from pathlib import Path

# What `pulsar setup` installs in a repository, and the control page: with them, the installed copy
# needs no plugin and no coding agent.
BESIDE = ("scripts", "templates", "templates.lock.json", "web")
KEEP = 3  # versions that stay on the disk: a process that just started may still read an older one


def root_of(runner):
    """The root that a runner's file, or a link to it, belongs to."""
    return Path(runner).resolve().parents[1]


def files(root):
    """The files of the runner under `root`, by their relative paths."""
    root = Path(root)
    beside = [p for name in BESIDE for p in ([root / name] if (root / name).is_file() else (root / name).rglob("*"))
              if p.is_file() and "__pycache__" not in p.parts and p.suffix != ".pyc"]
    return ["bin/pulsar"] + sorted(str(p.relative_to(root)) for p in [*(root / "pulsar_core").rglob("*.py"), *beside])


def digest(root):
    """A hash of every file of the runner, "" when it cannot be read."""
    whole = hashlib.sha256()
    try:
        for name in files(root):
            data = (Path(root) / name).read_bytes()
            whole.update(f"{name}\0{len(data)}\0".encode() + data)
    except OSError:
        return ""
    return whole.hexdigest()


def same(runner, other):
    """Whether two runners are equal in every file."""
    mine = digest(root_of(runner))
    return bool(mine) and mine == digest(root_of(other))


def install(root, installed, before=None):
    """Make `installed` the runner of `root`, in one step. Returns False when it was already. A runner
    of one file, from before 0.2, stays beside the new one for the sessions that it started; `before`
    is that file when `installed` is not it any more."""
    root, installed = Path(root), Path(installed)
    wanted = digest(root)
    if not wanted or not (root / "pulsar_core/__init__.py").is_file():
        raise OSError(f"{root} holds no whole runner: bin/pulsar and pulsar_core/ belong together")
    if installed.is_symlink() and digest(root_of(installed)) == wanted:
        return False
    versions = installed.parent / "versions"
    versions.mkdir(parents=True, exist_ok=True)
    found = re.search(rb'^VERSION = "([\w.-]+)"', (root / "bin/pulsar").read_bytes(), re.M)
    place = versions / f"{found.group(1).decode() if found else '0'}-{wanted[:12]}"
    if digest(place) != wanted:
        part = Path(tempfile.mkdtemp(prefix=".new-", dir=versions))
        try:
            for name in files(root):
                (part / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(root / name, part / name)
                if os.access(root / name, os.X_OK):
                    (part / name).chmod(0o755)
                with open(part / name, "rb") as copied:
                    os.fsync(copied.fileno())  # the computer may stop between the copy and the move
            part.chmod(0o755)
            (part / "bin/pulsar").chmod(0o755)
            if digest(part) != wanted:
                raise OSError(f"{root} changed while it was copied: install it again")
            if place.exists():  # its content was changed after it was installed: it stays, under its name
                place = Path(tempfile.mkdtemp(prefix=place.name + "-", dir=versions))
            try:
                os.replace(part, place)
            except OSError:  # another install made it at the same moment
                if digest(place) != wanted:
                    raise
        finally:
            shutil.rmtree(part, ignore_errors=True)
    before = before or (installed if installed.is_file() and not installed.is_symlink() else None)
    if before:
        shutil.copyfile(before, place / "bin/before-0.2")
    link = versions / f".link-{os.getpid()}"
    link.unlink(missing_ok=True)
    link.symlink_to(os.path.relpath(place / "bin/pulsar", installed.parent))
    os.replace(link, installed)
    os.utime(place)
    old = sorted((p for p in versions.iterdir() if p.is_dir() and not p.name.startswith(".") and p != place),
                 key=lambda p: p.stat().st_mtime, reverse=True)
    for folder in old[KEEP - 1:]:
        shutil.rmtree(folder, ignore_errors=True)
    return True
