"""A picture, a clip or a chart that an agent shows a person: `pulsar show`.

The session writes into its own working copy and nowhere else. After the session the runner takes
each file from there, trusts nothing that is written beside it, and checks all of it again. Only
what passes goes to the state repository, and only the runner sends it."""
import contextlib
import fcntl
import hashlib
import json
import os
import re
import stat
import time
from pathlib import Path

from . import core
from .plain import plain_text, sentence_faults

FILE_MB, FILES_MOST, DAYS = 8, 20, 7
FILE_BYTES = FILE_MB * 1_000_000
KEPT_BYTES = 300_000_000  # of one repository on this computer; the oldest go first
TITLE_WORDS, TITLE_CHARS = 10, 80
POINTS_MOST, BARS_MOST, SERIES_MOST, NAME_CHARS, UNIT_CHARS = 200, 30, 6, 40, 12
NAME = re.compile(r"[0-9a-f]{64}\.(png|jpg|webp|gif|mp4|webm)")
NOTE = re.compile(r"\d{10,20}-[0-9a-f]{16}\.json")
NOTE_BYTES = 200_000
VIDEO = ("mp4", "webm")
KEYS = {"video": {"file"}, "image": {"file"}, "compare": {"before", "after"}, "chart": {"chart"}}
FOLDER = "show"  # in the session's scratch folder
# What a browser plays inside an MP4 file. Others give a black picture and no error.
PLAYS = {b"avc1", b"avc3", b"av01", b"vp08", b"vp09"}


class Fault(Exception):
    """Why something is not shown, in one sentence."""


# --- the type of a file, from its bytes ---------------------------------------

def png(data):
    at = 8
    while at + 12 <= len(data):
        at, kind = at + 12 + int.from_bytes(data[at:at + 4], "big"), data[at + 4:at + 8]
        if kind == b"IEND":
            return at == len(data)
    return False


def mp4(data):
    """Whole boxes from the first byte to the last, and a picture track that a browser plays."""
    at, seen, movie = 0, [], b""
    while at < len(data):
        size, kind, head = int.from_bytes(data[at:at + 4], "big"), data[at + 4:at + 8], 8
        if size == 1:
            size, head = int.from_bytes(data[at + 8:at + 16], "big"), 16
        elif size == 0:
            size = len(data) - at
        if size < head or at + size > len(data):
            return False
        movie, at = movie or (data[at + head:at + size] if kind == b"moov" else b""), at + size
        seen.append(kind)
    if not movie or b"mdat" not in seen:
        return False
    if not PLAYS & set(re.findall(rb"stsd.{12}(.{4})", movie, re.S)):
        raise Fault("a browser does not play this video: write it as H.264, VP9 or AV1")
    return True


def webm(data):
    """The header of a WebM file, then one segment that ends with the file."""
    def size(at):
        length = 9 - data[at].bit_length() if at < len(data) and data[at] else 9
        value = int.from_bytes(data[at:at + length], "big") & ((1 << 7 * length) - 1)
        return at + length, None if value == (1 << 7 * length) - 1 else value
    at, long = size(4)
    if long is None or not re.search(rb"\x42\x82[\x84-\x88]webm", data[at:at + long]) or data[at + long:at + long + 4] != b"\x18S\x80g":
        return False
    at, long = size(at + long + 4)
    return long is None or at + long == len(data)  # a stream that was written live names no length


def kind_of(data):
    """The ending that the bytes earn, "" for any other content. It walks the file's structure to
    its end, so a text behind a picture's first bytes is no picture, and neither is half a file."""
    if data[:8] == b"\x89PNG\r\n\x1a\n" and data[12:16] == b"IHDR":
        return "png" if png(data) else ""
    if data[:3] == b"\xff\xd8\xff":
        return "jpg" if data.rstrip(b"\0")[-2:] == b"\xff\xd9" else ""
    if data[:6] in (b"GIF87a", b"GIF89a"):
        return "gif" if data[-1:] == b";" else ""
    if data[:4] == b"RIFF" and data[8:12] == b"WEBP":
        return "webp" if len(data) == int.from_bytes(data[4:8], "little") + 8 else ""
    if data[4:8] == b"ftyp" and re.match(rb"iso|mp4|avc1|M4V |dash|MSNV", data[8:12]):
        return "mp4" if mp4(data) else ""
    if data[:4] == b"\x1aE\xdf\xa3":
        return "webm" if webm(data) else ""
    return ""


def checked(data, name):
    """(name to serve it under, bytes) of a file's content, or a Fault."""
    if len(data) > FILE_BYTES:
        raise Fault(f"{name} is larger than {FILE_MB} MB: make it smaller or shorter")
    ending = kind_of(data)
    if not ending:
        raise Fault(f"{name} is not a whole png, jpg, webp, gif, mp4 or webm file, whatever its name says")
    return f"{hashlib.sha256(data).hexdigest()}.{ending}"


def read_plain(name, folder=None):
    """The bytes of a plain file, read once: no link, no pipe, and no more than the largest size."""
    try:
        handle = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=folder)
    except OSError as error:
        raise Fault(f"{Path(name).name} cannot be read ({error.strerror}); a link is not taken") from None
    with os.fdopen(handle, "rb") as file:
        about = os.fstat(handle)
        if not stat.S_ISREG(about.st_mode) or about.st_nlink != 1:
            raise Fault(f"{Path(name).name} is not a plain file with one name")
        return file.read(FILE_BYTES + 1)


# --- what is shown ------------------------------------------------------------

def a_text(value, most, least=1):
    return isinstance(value, str) and least <= len(value.strip()) and len(value) <= most and not re.search(r"[\x00-\x1f\x7f]", value)


def a_number(value):
    return type(value) in (int, float) and -1e15 < value < 1e15  # not a NaN either


def chart_fault(chart):
    """What is wrong with the numbers of a chart, or ""."""
    if not isinstance(chart, dict) or set(chart) != {"type", "unit", "x", "series"}:
        return "a chart is an object with `type`, `unit`, `x` and `series`"
    if chart["type"] not in ("line", "bar"):
        return "the chart's `type` is `line` or `bar`"
    if not a_text(chart["unit"], UNIT_CHARS, 0):
        return f"the chart's `unit` is a text of {UNIT_CHARS} characters at most"
    most, x, series = POINTS_MOST if chart["type"] == "line" else BARS_MOST, chart["x"], chart["series"]
    if not isinstance(x, list) or not 2 <= len(x) <= most or not all(a_text(v, NAME_CHARS, 0) for v in x):
        return f"the chart's `x` is a list of 2 to {most} short texts for a {chart['type']} chart: take fewer points"
    if not isinstance(series, list) or not 1 <= len(series) <= SERIES_MOST:
        return f"the chart's `series` is a list of 1 to {SERIES_MOST}"
    for one in series:
        if not isinstance(one, dict) or not {"name", "values"} <= set(one) <= {"name", "values", "main"} or type(one.get("main", False)) is not bool:
            return "each of the chart's `series` has a `name`, `values`, and `main` as true or false"
        if not a_text(one["name"], NAME_CHARS, 0 if len(series) == 1 else 1):
            return f"the `name` of a series is a text of {NAME_CHARS} characters at most"
        values = one["values"]
        if not isinstance(values, list) or len(values) != len(x) or not all(map(a_number, values)):
            return f"the `values` of a series are {len(x)} numbers, one for each `x`"
    if len({one["name"] for one in series}) != len(series) or sum(one.get("main", False) for one in series) > 1:
        return "the chart's `series` have different names, and one is `main` at most"
    return ""


def item_fault(item):
    """What is wrong with one shown thing, but for its files, or "". The session and the runner both ask."""
    kind = item.get("kind") if isinstance(item, dict) else None
    if not isinstance(kind, str) or kind not in KEYS or set(item) != {"task", "title", "text", "kind"} | KEYS[kind]:
        return "it has the wrong keys"
    if type(item["task"]) is not int or not 0 < item["task"] < 10**9:
        return "`--task` is the number of an issue or a pull request"
    if not a_text(item["title"], TITLE_CHARS) or len(item["title"].split()) > TITLE_WORDS:
        return f"the title is one line of {TITLE_WORDS} words and {TITLE_CHARS} characters at most"
    wrong = sentence_faults(item["text"])
    if wrong:
        return f"the text {wrong[0]}"
    if kind == "chart":
        return chart_fault(item["chart"])
    names = [item[key] for key in KEYS[kind]]
    if not all(isinstance(n, str) and NAME.fullmatch(n) for n in names):
        return "a file has a wrong name"
    if any((n.rsplit(".", 1)[1] in VIDEO) != (kind == "video") for n in names):
        return "`--before` compares two pictures: a video goes alone" if kind == "compare" else "a file has a wrong type"
    return ""


def id_of(item):
    return hashlib.sha256(json.dumps(item, sort_keys=True, ensure_ascii=False).encode()).hexdigest()[:16]


def in_project(given, work):
    """The real path of a file that an agent names, inside its working copy."""
    path, work = Path(given).resolve(), work.resolve()
    if not path.is_relative_to(work):
        raise Fault(f"{given} is outside the working copy: only a file of this project is shown")
    if not path.is_file():
        raise Fault(f"{given} is not a file")
    return path


def read_chart(path):
    """The numbers of a chart as an agent wrote them, in the form that state.json carries."""
    if path.stat().st_size > NOTE_BYTES:
        raise Fault(f"{path.name} is too large for a chart: take fewer points")
    try:
        chart = json.loads(path.read_text())
    except ValueError:
        raise Fault(f"{path.name} is not readable JSON") from None
    if isinstance(chart, dict):
        chart = {"unit": "", **chart}
        if isinstance(chart.get("x"), list):
            chart["x"] = [f"{v:g}" if a_number(v) else v for v in chart["x"]]
        for one in chart["series"] if isinstance(chart.get("series"), list) else []:
            if isinstance(one, dict) and isinstance(one.get("values"), list):
                one["values"] = [float(f"{v:.6g}") if a_number(v) else v for v in one["values"]]
    return chart


def shown_here(work):
    """[(id, item)] that this working copy holds, oldest first. A session wrote it: no proof of anything."""
    out = []
    for note in sorted((work / core.SCRATCH / FOLDER).glob("*.json")):
        try:
            out.append((note.stem.split("-")[1], json.loads(note.read_text())))
        except (OSError, ValueError, IndexError):
            continue
    return out


def files_of(item):
    return [item[key] for key in ("file", "before", "after") if key in item]


def cmd_show(args):
    """An agent's way to show a picture, a video or numbers with a task."""
    note = os.environ.get("PULSAR_SESSION")
    if not note:
        core.die("`pulsar show` works in an agent session, and this is not one")
    work = Path(note).parent / "work"
    try:
        if bool(args.file) == bool(args.chart):
            raise Fault("give one file, or --chart with a file of numbers")
        if args.before and args.chart:
            raise Fault("--before goes with a picture: a chart shows the two as two series")
        item, data = {"task": args.task, "title": plain_text(args.title), "text": plain_text(args.text)}, {}
        for key, given in (("file", args.file), ("before", args.before)):
            if given:
                content = read_plain(in_project(given, work))
                item[key] = checked(content, given)
                data[item[key]] = content
        if args.chart:
            item.update(kind="chart", chart=read_chart(in_project(args.chart, work)))
        elif args.before:
            item.update(kind="compare", after=item.pop("file"))
        else:
            item["kind"] = "video" if item["file"].rsplit(".", 1)[1] in VIDEO else "image"
        wrong = item_fault(item)
        if wrong:
            raise Fault(wrong)
        core.refuse_mention(f"{item['title']} {item['text']}")
        known, name = shown_here(work), id_of(item)
        if name not in [i for i, _ in known]:
            if sum(max(1, len(files_of(i))) for _, i in known) + max(1, len(data)) > FILES_MOST:
                raise Fault(f"this run has shown {FILES_MOST} files, the most there can be")
            here = Path.cwd()
            about = core.gh(here, f"repos/{{owner}}/{{repo}}/issues/{args.task}")
            if not core.may(about.get("user"), core.policy_of(here), "queue"):
                raise Fault(f"#{args.task} was opened by somebody who is not trusted")
            folder = work / core.SCRATCH / FOLDER
            folder.mkdir(parents=True, exist_ok=True)
            for file, content in data.items():
                (folder / file).write_bytes(content)
            (folder / f"{time.time_ns()}-{name}.json").write_text(json.dumps(item, ensure_ascii=False))
    except Fault as why:
        core.die(f"nothing is shown: {why}")
    except (RuntimeError, ValueError, OSError, KeyError, TypeError) as error:
        core.die(f"nothing is shown: {(str(error).splitlines() or ['no answer'])[0]}")
    print(f"it goes on the page with #{args.task} after this session. The page shows the last one of each task")


# --- after the session --------------------------------------------------------

def store(repo):
    path = core.STATE / "page" / repo / "media"  # no session reads this folder
    path.mkdir(parents=True, exist_ok=True)
    return path


@contextlib.contextmanager
def held(repo):
    """Two sessions can end at the same moment."""
    with open(store(repo) / "lock", "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def index(repo):
    """{id: item with `at` and `by`}, oldest first, without what is over its days."""
    try:
        found = json.loads((store(repo) / "index.json").read_text())
    except (OSError, ValueError):
        return {}
    return {name: item for name, item in found.items() if time.time() - item["at"] < DAYS * 86400}


def prune(repo):
    with held(repo):
        keep(repo, index(repo))


def keep(repo, items):
    """Write the index, and delete each file that nothing names: too old, over the room, or a task's
    earlier picture that no question carries."""
    where, last, room, kept = store(repo), {item["task"]: name for name, item in items.items()}, KEPT_BYTES, {}
    for name, item in reversed(items.items()):
        if last[item["task"]] != name and not item["asked"]:
            continue
        room -= sum((where / file).stat().st_size for file in files_of(item) if (where / file).is_file())
        if room < 0:
            break
        kept[name] = item
    kept = dict(reversed(kept.items()))
    core.write_whole(where / "index.json", json.dumps(kept, ensure_ascii=False))
    named = {file for item in kept.values() for file in files_of(item)}
    for file in where.iterdir():
        if NAME.fullmatch(file.name) and file.name not in named:
            file.unlink(missing_ok=True)


def collect(repo, work, by=""):
    """Take what a finished session showed. Returns (how many, [why each other one was refused])."""
    with held(repo):
        return take(repo, work, by)


def take(repo, work, by):
    opened, items, taken, refused, files = [], index(repo), 0, [], 0
    try:
        for part in (work, core.SCRATCH, FOLDER):  # each by its own handle: a link in the way is not followed
            opened.append(os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=opened[-1] if opened else None))
        folder = opened[-1]
        for note in sorted(n for n in os.listdir(folder) if NOTE.fullmatch(n)):
            try:
                text = read_plain(note, folder)
                item = json.loads(text) if len(text) <= NOTE_BYTES else None
                asked = bool(item.pop("asked", False)) if isinstance(item, dict) else False
                wrong = item_fault(item)
                if wrong:
                    raise Fault(wrong)
                files += max(1, len(files_of(item)))
                if files > FILES_MOST:
                    refused.append(f"more than {FILES_MOST} files")
                    break
                data = {name: read_plain(name, folder) for name in files_of(item)}
                for name, content in data.items():
                    if checked(content, name) != name:
                        raise Fault(f"{name[:12]} is another file than its name says")
            except (Fault, ValueError, RecursionError) as why:
                refused.append(f"{note}: {why}")
                continue
            for name, content in data.items():
                if not (store(repo) / name).exists():
                    part = store(repo) / (name + ".new")
                    part.write_bytes(content)
                    part.replace(store(repo) / name)
            before = items.pop(id_of(item), {})
            items[id_of(item)] = {**item, "at": before.get("at") or time.time(), "by": by, "asked": asked or before.get("asked", False)}
            taken += 1
    except FileNotFoundError:
        return 0, []  # nothing was shown
    except OSError as error:
        return 0, [f"its folder cannot be read: {error.strerror}"]
    finally:
        for handle in opened:
            os.close(handle)
    keep(repo, items)
    return taken, refused


def attach(work, task):
    """The id of what this session last showed with a task, for a question about that task. The note
    says so, and the runner then keeps it as long as the question can wait."""
    notes = sorted((work / core.SCRATCH / FOLDER).glob("*.json"), reverse=True)
    for note in notes:
        try:
            item = json.loads(note.read_text())
            if item.get("task") == task and not item_fault({k: v for k, v in item.items() if k != "asked"}):
                note.write_text(json.dumps(dict(item, asked=True), ensure_ascii=False))
                return note.stem.split("-")[1]
        except (OSError, ValueError, AttributeError, IndexError):
            continue
    return ""


def medium(items, name):
    """One entry of `media` in state.json, or None."""
    item = items.get(name or "")
    if not item:
        return None
    return {"kind": item["kind"], "alt": f"{item['title'].rstrip('.')}. {item['text']}", **{key: item[key] for key in KEYS[item["kind"]]}}


def named_in(state):
    """The files that a built state names."""
    media = [ask.get("media") for ask in state["asks"]] + [i["media"] for part in state["report"] for i in part["items"]]
    return {file for one in media if one for file in files_of(one)}
