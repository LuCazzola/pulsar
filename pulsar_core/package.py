"""The runner as one thing: `<root>/bin/pulsar`, the folder `<root>/pulsar_core/`, and what lies beside them.

`pulsar install` copies a root to `<state>/bin/versions/<version>-<hash>/` and then moves one link,
`<state>/bin/pulsar`, onto it. That move is a single step, so a session, a timer or a hook that names
`<state>/bin/pulsar` gets the old runner or the new one, and never a mix. The versions are inside
`<state>/bin/` because that is the folder a running session's sandbox already lets it read."""
import hashlib
import importlib.util
import marshal
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

# What `pulsar setup` installs in a repository, and the control page: with them, the installed copy
# needs no plugin and no coding agent.
BESIDE = ("scripts", "templates", "templates.lock.json", "web")
START_SECONDS = 60  # a slow computer needs less, a runner that hangs does not hold the install for ever
KEEP = 3  # versions that stay on the disk: a process that just started may still read an older one


def root_of(runner):
    """The root that a runner's file, or a link to it, belongs to."""
    return Path(runner).resolve().parents[1]


def files(root):
    """The files of the runner under `root`, by their relative paths."""
    root = Path(root)
    found = [p for name in ("pulsar_core", *BESIDE) for p in ([root / name] if (root / name).is_file() else (root / name).rglob("*"))]
    return ["bin/pulsar"] + sorted(str(p.relative_to(root)) for p in found if p.is_file() and "__pycache__" not in p.parts)


def cache_differs(source):
    """Whether Python would run other code than `source` holds, out of a `__pycache__`. The caches stay, because
    a guard starts twice as fast with them. One that this Python passes over counts for nothing."""
    text = source.read_bytes()
    for level, name in enumerate(("", 1, 2)):  # as Python names them: plain, -O and -OO
        cache = Path(importlib.util.cache_from_source(source, optimization=name))
        if not cache.is_file():
            continue
        data, about = cache.read_bytes(), source.stat()
        stamp = (int(about.st_mtime) & 0xFFFFFFFF).to_bytes(4, "little") + (about.st_size & 0xFFFFFFFF).to_bytes(4, "little")
        if data[:4] != importlib.util.MAGIC_NUMBER or data[4:8] == bytes(4) and data[8:16] != stamp:
            continue
        try:
            if marshal.loads(data[16:]) != compile(text, str(source), "exec", dont_inherit=True, optimize=level):
                return True
        except (ValueError, EOFError, TypeError, SyntaxError):
            return True
    return False


def digest(root):
    """A hash of every file of the runner, and of each cache with other code than its file. "" when it cannot be read."""
    whole = hashlib.sha256()
    try:
        for name in files(root):
            data = (Path(root) / name).read_bytes()
            whole.update(f"{name}\0{len(data)}\0".encode() + data)
            if name.endswith(".py") and cache_differs(Path(root) / name):
                whole.update(b"a changed cache")
    except OSError:
        return ""
    return whole.hexdigest()


def same(runner, other):
    """Whether two runners are equal in every file."""
    mine = digest(root_of(runner))
    return bool(mine) and mine == digest(root_of(other))


def starts(place):
    """Try a copy before anything uses it: an OSError says why it does not start."""
    env = {k: v for k, v in os.environ.items() if k not in ("PULSAR_SESSION", "PULSAR_STARTED_AGAIN")}  # with these it starts as another one
    try:
        done = subprocess.run([sys.executable, "-I", str(place / "bin/pulsar"), "--help"], env=env, capture_output=True, text=True, timeout=START_SECONDS)
        fault = done.returncode and ((done.stderr.strip().splitlines() or [""])[-1] or f"it ends with {done.returncode}")
    except subprocess.TimeoutExpired:
        fault = f"no answer after {START_SECONDS} seconds"
    if fault:
        raise OSError(f"the new runner does not start, so what was there stays: {fault}")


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
    starts(place)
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
