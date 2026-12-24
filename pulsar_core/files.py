"""Files: JSON that may be damaged, and writing where others can write too. A repository can hold a link under any name, and a write through
it would land wherever the link leads: in a git hook, or in the home folder."""
import contextlib
import json
import os
import shutil
import stat
import tempfile
from pathlib import Path


class Linked(OSError):
    """A link stands on the way to the file."""


def link_to(folder, name):
    """The first link on the way from `folder` to `name` in it, the file itself too, or None."""
    at = Path(folder)
    for part in Path(name).parts:
        at = at / part
        if at.is_symlink():
            return at
    return None


def write_whole(path, content, mode=None, inside=None):
    """Replace a file in one step: a stop in the middle leaves the old one, and who reads it at that moment sees one
    of the two. A link at `path` is replaced and never followed. `inside`: the checkout that holds the file; then a
    link on the way to it is an error. `mode`: else that of the file that was there, or the usual one."""
    path = Path(path)
    if inside is not None and (link := link_to(inside, path.relative_to(inside))):
        raise Linked(f"{link} is a link")
    path.parent.mkdir(parents=True, exist_ok=True)
    if mode is None:
        there = os.lstat(path) if os.path.lexists(path) else None
        mode = stat.S_IMODE(there.st_mode) if there and stat.S_ISREG(there.st_mode) else 0o666 & ~umask()
    handle, part = tempfile.mkstemp(prefix=f".{path.name[:40]}.", dir=path.parent)  # a new name, never one that is there
    try:
        with os.fdopen(handle, "wb") as out:
            out.write(content if isinstance(content, bytes) else content.encode())
            os.fchmod(out.fileno(), mode)
        os.replace(part, path)
    except BaseException:
        with contextlib.suppress(OSError):
            os.unlink(part)
        raise


def write_in_place(path, content):
    """Write into the file that is there. A sandbox that still runs holds this very file against writes, and a new
    file under the name would be free of that. What is no plain file with one name is replaced: no sandbox holds it."""
    try:
        handle = os.open(path, os.O_WRONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except OSError:
        return write_whole(path, content)
    with os.fdopen(handle, "wb") as out:
        there = os.fstat(out.fileno())
        if stat.S_ISREG(there.st_mode) and there.st_nlink == 1:
            out.truncate()
            out.write(content)
            return None
    return write_whole(path, content)


def umask():
    now = os.umask(0o077)
    os.umask(now)
    return now


def new_folder(path):
    """An empty folder here, whatever stood there. A link goes, and what it led to stays."""
    path = Path(path)
    if os.path.lexists(path):
        if path.is_dir() and not path.is_symlink():
            shutil.rmtree(path)
        else:
            path.unlink()
    path.mkdir()


def load(path, default):
    """The JSON in a file, or `default`: also when the file holds another kind of thing."""
    try:
        found = json.loads(path.read_text())
    except (OSError, ValueError):
        return default
    return found if default is None or isinstance(found, type(default)) else default
