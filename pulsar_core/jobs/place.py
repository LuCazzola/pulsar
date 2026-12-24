"""The person's file of a place, `~/.config/pulsar/places/<nickname>.toml`, read strictly: one doubt and the place is
not used. Nothing of a repository is read here, so no merge names, adds or widens a place."""
import dataclasses
import math
import os
import re
import stat
import tomllib
from pathlib import PurePosixPath

from .. import common

NICKNAME = r"[a-z][a-z0-9-]{0,30}"
ORDER = "order"  # places/order.toml: which place comes first. So no place has this nickname
BOXES = {"here": ("bwrap", "docker", "podman"), "ssh": ("bwrap", "docker", "podman"), "slurm": ("apptainer", "bwrap")}
DIGEST = r"(?:[\w.:/-]+@)?sha256:[0-9a-f]{64}"
PINNED = {"docker": DIGEST, "podman": DIGEST, "apptainer": r"(?:~|)(?:/[\w.+-]+)+@sha256:[0-9a-f]{64}"}
HOW_PINNED = {"apptainer": "<path of the .sif file>@sha256:<hash of the file>"}
# A value for a scheduler or for ssh: never an option, a space or a sign that a shell reads.
WORD = r"[A-Za-z0-9_][\w.@:-]*"
SHAPE = {
    "kind": "text", "projects": "texts", "about": "text", "public_log": "yes or no",
    "private": {"ssh": "text", "folder": "text", "account": "text", "partition": "text", "qos": "text", "hide": "texts"},
    "box": {"kind": "text", "network": "yes or no", "programs": "texts", "images": "named texts"},
    "data": "named texts",
    "limits": dict.fromkeys(("jobs", "hours", "gpus", "cpus", "memory_gb", "gpu_hours_week", "disk_gb", "result_gb"), "number"),
}


class Bad(Exception):
    """Why a place is not used, in one sentence for the person."""


@dataclasses.dataclass
class Place:
    name: str
    kind: str
    projects: list
    about: str
    private: dict
    box: dict
    data: dict
    limits: dict
    public_log: bool = False  # the end of a log goes on the issue of a public repository too

    def limit(self, key):
        """0 is no limit."""
        return self.limits.get(key, 0)

    def result_bytes(self):
        """What comes back always has a limit: 2 GB when the file names none."""
        return int((self.limit("result_gb") or 2) * 1e9)

    def digest(self):
        """What `pulsar place test` measured: another way in, box or folder needs another test."""
        return common.digest([self.kind, self.private, self.box, self.data])

    def serves(self, project):
        return project.lower() in [p.lower() for p in self.projects]


def folder():
    return common.SECRETS / "places"


def file_of(name):
    return folder() / f"{name}.toml"


def names():
    """The nicknames that have a file here."""
    return sorted(p.stem for p in folder().glob("*.toml") if p.stem != ORDER)


def private_text(path):
    """The text of a file that only this person can read or change."""
    for at, kind, mode in ((path.parent, stat.S_ISDIR, "700"), (path, stat.S_ISREG, "600")):
        try:
            found = os.lstat(at)
        except OSError:
            raise Bad(f"{at} is not there") from None
        if not kind(found.st_mode) or found.st_uid != os.getuid() or found.st_mode & 0o077:
            raise Bad(f"{at} must be yours alone and no link. Run: chmod {mode} {at}")
    return path.read_text()


def plain(value):
    return isinstance(value, str) and value.isprintable()


GOOD = {"text": plain, "texts": lambda v: isinstance(v, list) and all(plain(one) and one for one in v),
        "named texts": lambda v: isinstance(v, dict) and all(plain(one) and one and re.fullmatch(NICKNAME, name) for name, one in v.items()),
        "yes or no": lambda v: isinstance(v, bool), "number": lambda v: type(v) in (int, float) and math.isfinite(v) and v >= 0}


def shaped(found, shape, at=""):
    for key, value in found.items():
        if key not in shape:
            raise Bad(f"`{at}{key}` is no setting of a place. Known here: {', '.join(shape)}")
        if isinstance(shape[key], dict):
            if not isinstance(value, dict):
                raise Bad(f"`{at}{key}` must be a table")
            shaped(value, shape[key], f"{key}.")
        elif not GOOD[shape[key]](value):
            raise Bad(f"`{at}{key}` must be {shape[key]}" + (", each with a short name in lower case" if shape[key] == "named texts" else ""))


def checked_path(path, what):
    """A path that needs no quotes in any program: with `:` or `,` a box would read it as more than one."""
    if not re.fullmatch(r"(~|)(/[\w.+-]+)+", path, re.A) or ".." in PurePosixPath(path).parts:
        raise Bad(f"{what}: `{path}` must start with / or ~/, and hold only letters, digits and . _ + - /")


def read(name):
    """The place `name`, or Bad with what is wrong in its file."""
    if not re.fullmatch(NICKNAME, name) or name == ORDER:
        raise Bad(f"`{name}` is no nickname: use lower-case letters, digits and -, 31 at most, and not `{ORDER}`")
    try:
        found = tomllib.loads(private_text(file_of(name)))
    except ValueError as error:
        raise Bad(f"{file_of(name)} is no good TOML: {error}") from None
    shaped(found, SHAPE)
    place = Place(name, found.get("kind", ""), found.get("projects", []), found.get("about", ""),
                  *(found.get(key, {}) for key in ("private", "box", "data", "limits")), found.get("public_log", False))
    if place.kind not in BOXES:
        raise Bad(f"`kind` must be one of {', '.join(BOXES)}")
    if (place.kind == "here") == bool(place.private.get("ssh")):
        raise Bad("`private.ssh` names the computer: a place of kind `here` has none, each other one needs it")
    for key in ("ssh", "account", "partition", "qos"):
        if key in place.private and not re.fullmatch(WORD, place.private[key], re.A):
            raise Bad(f"`private.{key}` must be one word of letters, digits and . _ @ : -")
    if place.kind != "here" and not place.private.get("folder"):
        raise Bad("`private.folder` is missing: the folder there that pulsar uses for its jobs, and nothing else")
    if place.private.get("folder"):
        checked_path(place.private["folder"], "private.folder")
    kind, images = place.box.get("kind"), place.box.get("images", {})
    if kind not in BOXES[place.kind]:
        raise Bad(f"`box.kind` must be one of {', '.join(BOXES[place.kind])}: no job runs without a box")
    if (kind == "bwrap") == bool(images):
        raise Bad("`box.images`: a box of kind `bwrap` has none, each other one needs at least one")
    for image, pin in images.items():
        if not re.fullmatch(PINNED[kind], pin, re.A) or ".." in pin:
            raise Bad(f"`box.images.{image}` is not pinned. Write {HOW_PINNED.get(kind, '<name>@sha256:<digest>, or the id of the image, sha256:<id>')}")
    if place.box.get("programs") and kind != "bwrap":
        raise Bad("`box.programs` is for a box of kind `bwrap`: with an image, the programs are in it")
    for what, paths in (("box.programs", place.box.get("programs", [])), ("data", place.data.values())):
        for path in paths:
            checked_path(path, what)
    return place


def every(project=None):
    """([places], {nickname: what is wrong}), in the person's order. `project`: only what this `owner/name` may use."""
    good, bad, order = [], {}, []
    for name in names():
        try:
            good.append(read(name))
        except (Bad, OSError) as error:
            bad[name] = str(error)
    if os.path.lexists(file_of(ORDER)):
        try:
            found = tomllib.loads(private_text(file_of(ORDER)))
            by_project = found.get("projects") if isinstance(found.get("projects"), dict) else {}
            shaped(found, {"order": "texts", "projects": dict.fromkeys(by_project, "texts")})
            order = {k.lower(): v for k, v in by_project.items()}.get((project or "").lower()) or found.get("order", [])
        except (Bad, OSError, ValueError) as error:
            bad[ORDER] = str(error)
    good = [p for p in good if project is None or p.serves(project)]
    return sorted(good, key=lambda p: (order.index(p.name) if p.name in order else len(order), p.name)), bad


def at_home(path, home):
    """A path of the place, with the home folder that the place itself named."""
    return home + path[1:] if path.startswith("~") else path


def folders_here():
    """Where the jobs of this computer lie. Also from a file with a fault: what is private there stays private."""
    out = []
    for name in names():
        try:
            found = tomllib.loads(file_of(name).read_text())
            at = found["private"]["folder"] if found["kind"] == "here" else ""
        except (OSError, ValueError, KeyError, TypeError):
            continue
        out += [at] if isinstance(at, str) and at.startswith(("/", "~/")) else []
    return out
