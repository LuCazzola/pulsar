"""What came back from a place, taken as the work of an enemy: plain files alone, under names that lead nowhere else, up
to a limit, with no link and no right to run. Then the private words are cut out, or the file is held back."""
import errno
import os
import re
import tarfile
from pathlib import Path, PurePosixPath

from .. import files

class Unsafe(Exception):
    """Why nothing of an archive is taken, in words of our own."""


FILES_MOST, DEEP, TEXT_MOST = 50_000, 30, 20_000_000


class Member(tarfile.TarInfo):
    """A long name or an extra header is read into the memory whole, so its size has a limit."""

    def _proc_member(self, tar):
        if self.type in (tarfile.XHDTYPE, tarfile.XGLTYPE, tarfile.SOLARIS_XHDTYPE, tarfile.GNUTYPE_LONGNAME, tarfile.GNUTYPE_LONGLINK) and self.size > 100_000:
            raise tarfile.ReadError("a header of this archive is too long")
        return super()._proc_member(tar)


def path_in(name):
    """The parts of a safe path inside the results; [] for one that is not."""
    path = PurePosixPath(name)
    good = not path.is_absolute() and len(path.parts) <= DEEP and all(p != ".." and p.isprintable() and "\\" not in p and len(p.encode()) <= 200 for p in path.parts)
    return list(path.parts) if good else []


def unpack(archive, folder, names, most):
    """Write the files of `archive` into the new `folder`, with no private word in them. Returns {"files", "left": [what
    was not taken], "held": [the files that name something private]}. The held ones go into `held/` beside `folder`."""
    files.new_folder(folder)
    held_in, out, total = Path(folder).with_name("held"), {"files": 0, "left": [], "held": []}, 0
    files.new_folder(held_in)
    with tarfile.open(fileobj=archive, mode="r:", tarinfo=Member) as tar:
        for count, member in enumerate(tar):
            if count > FILES_MOST:
                raise Unsafe(f"the results have more than {FILES_MOST} files")
            parts = path_in(member.name)
            if member.isdir() or not member.name.strip("./"):
                continue
            total += member.size
            if member.size < 0 or total > most:
                raise Unsafe("the results are larger than the limit of this place")
            if not member.isreg() or not parts or names.clean(member.name) != member.name:
                out["left"].append(names.clean(re.sub(r"[^\x20-\x7e]", "?", member.name))[:200])
                continue
            to = Path(folder, *parts)
            try:
                to.parent.mkdir(parents=True, exist_ok=True)
                with tar.extractfile(member) as source, open(os.open(to, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600), "wb") as target:
                    while piece := source.read(4_000_000):
                        target.write(piece)
                if cleaned(to, names):
                    out["files"] += 1
                else:
                    to.replace(held_in / f"{len(out['held'])}.file")
                    out["held"].append(member.name[:200])
            except OSError as error:  # the same name twice, a file where a folder must be, a path that is too long: the others still come
                if error.errno in (errno.ENOSPC, errno.EDQUOT, errno.EIO):
                    raise
                out["left"].append(member.name[:200])
    return out


def cleaned(path, names):
    """Take the private words out of a text. False when the file holds one and is no text that can be changed."""
    if path.stat().st_size <= TEXT_MOST and b"\0" not in (data := path.read_bytes()):
        try:
            text = data.decode()
        except UnicodeDecodeError:
            pass
        else:
            if (clean := names.clean(text)) != text:
                path.write_bytes(clean.encode())
            return True
    return not names.in_file(path)
