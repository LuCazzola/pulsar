"""The computer's side of the control page: state out, requests in, questions, milestone talks.

Here is what those modules share: their files in the runner's state, and times."""
import datetime as dt
import json

from .. import common, files


class core:  # noqa: N801
    """For runner 0.3.17 alone: when an update moves the link while it starts, it calls this first, then sees
    that the versions differ, and starts again as the new one."""
    bind = staticmethod(lambda names: None)


def folder(repo):
    path = common.STATE / "page" / repo
    path.mkdir(parents=True, exist_ok=True)
    return path


def load(path, default):
    """What `save` wrote, or `default`: also when the file holds another kind of thing."""
    try:
        found = json.loads(path.read_text())
    except (OSError, ValueError):
        return default
    return found if default is None or isinstance(found, type(default)) else default


def save(path, data):
    files.write_whole(path, json.dumps(data, ensure_ascii=False))


def utc(moment=None):
    return (moment or dt.datetime.now(dt.timezone.utc)).astimezone(dt.timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")


def iso(text):
    """A time the runner wrote (local, no zone) or GitHub's, as UTC; None when there is none."""
    try:
        return utc(dt.datetime.fromisoformat(text)) if text else None
    except (TypeError, ValueError):
        return None
