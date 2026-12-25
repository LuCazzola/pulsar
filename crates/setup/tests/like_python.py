"""The Python program does its part of a setup, for `with_python.rs`. What to do and its data come as JSON on standard input."""
import json
import sys
import tomllib
from pathlib import Path
from types import SimpleNamespace

given = json.load(sys.stdin)
sys.path[:0] = [given["repository"], given["repository"] + "/scripts"]
from pulsar_core import github_app  # noqa: E402
from setup_parts import protection, repo_files  # noqa: E402
from setup_parts.project import CONFIG  # noqa: E402
from setup_parts.steps import Stop  # noqa: E402


def files():
    """The text of each file that a setup changes in a checkout, or why it changes none."""
    def read(path):
        file = Path(given["root"]) / path
        return file.read_text() if file.is_file() else None

    github_app.has_app = lambda repo: bool(given["app"])
    github_app.app_identity = lambda repo: {"slug": given["app"]}
    setup = SimpleNamespace(read=read, config=lambda: tomllib.loads(read(CONFIG) or ""), repo="demo", record={"answers": json.loads(given["answers"])})
    try:
        return repo_files.file_changes(setup)
    except Stop as stop:
        return str(stop)


def bodies():
    """What GitHub gets for the protection of a branch: as it is, for the default branch, with a second person, and for an agents' branch."""
    body = protection.protection_body
    return [[body(now), body(now, -1, admins=True), body(now, -1, admins=True, second=True), body(now, 7)] for now in given["now"]]


print(json.dumps({"files": files, "bodies": bodies}[given["part"]]()))
