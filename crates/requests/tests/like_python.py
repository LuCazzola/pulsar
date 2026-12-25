"""The Python program does its part, for `shape.rs` and `handle.rs`. The part and its data come as JSON on standard input."""
import datetime as dt
import json
import sys

given = json.load(sys.stdin)
sys.path.insert(0, given["repository"])
from pulsar_core.bridge import inbox  # noqa: E402

OWNER = {"login": "acme", "id": 1, "type": "User"}


def read():
    """Why each request is refused, "" for one that is taken."""
    now, out = dt.datetime.fromisoformat(given["now"]), []
    for text in given["texts"]:
        try:
            inbox.check_age(inbox.read_shape(text.encode(), given["id"]), now, now)
            out.append("")
        except inbox.No as why:
            out.append(str(why))
    return out


class Box:
    """The state repository with these requests, each from the owner and alone in its commit."""

    def added_by(self, head, path, blob):
        return blob

    def pushes(self, wanted, since):
        return {f"sum {path}": (OWNER, given["now"]) for path in given["files"]}

    def read(self, blob):
        return given["files"][blob.removeprefix("sum ")].encode()

    def size(self, blob):
        return len(self.read(blob))


def handle():
    """One look."""
    files = {path: f"sum {path}" for path in given["files"]}
    return inbox.handle(Box(), "demo", "acme/demo", "head", files, {"owner": OWNER, "app": given.get("app", ""), "people": [], "control": []})


print("\n" + json.dumps({"read": read, "handle": handle}[given["part"]]()))
