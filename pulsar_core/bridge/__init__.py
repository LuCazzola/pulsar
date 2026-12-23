"""The computer's side of the control page: state out, requests in, questions, milestone talks.

The runner binds itself here at its start; these modules call its functions through `core`."""
import datetime as dt
import json


class Core:
    """The runner's functions, looked up at each call."""
    def bind(self, names):
        self.__dict__["_names"] = names

    def __getattr__(self, name):
        try:
            return self.__dict__["_names"][name]
        except KeyError:
            raise AttributeError(f"the runner has no {name}") from None


core = Core()


def folder(repo):
    path = core.STATE / "page" / repo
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
    core.write_whole(path, json.dumps(data, ensure_ascii=False))


def utc(moment=None):
    return (moment or dt.datetime.now(dt.timezone.utc)).astimezone(dt.timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")


def iso(text):
    """A time the runner wrote (local, no zone) or GitHub's, as UTC; None when there is none."""
    try:
        return utc(dt.datetime.fromisoformat(text)) if text else None
    except (TypeError, ValueError):
        return None
