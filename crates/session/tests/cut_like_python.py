"""The Python program does its part on the same working copy or the same resume file, for `cut.rs`. The part and its data come
as JSON on standard input, and `PULSAR_HOME` names the state folder."""
import ast
import json
import sys
from pathlib import Path

given = json.load(sys.stdin)
repository = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(repository))
from pulsar_core import accounts, common, history, preflight, repositories, session, workcopy  # noqa: E402


def protected():
    return workcopy.guard_lists(given["settings"])


def note():
    workcopy.note_start(Path(given["work"]), given["settings"])


def left():
    """Why a new session starts, "" when the cut one goes on."""
    return workcopy.as_left(Path(given["work"]), Path(given["base"]))


def keep():
    """Write a resume file with the very expression of `do_run`, which is no function of its own."""
    tree = ast.parse((repository / "pulsar_core/session.py").read_text())
    calls = [node for node in ast.walk(tree) if isinstance(node, ast.Call) and ast.unparse(node.func) == "files.write_whole" and ast.unparse(node.args[0]) == "resume_file"]
    [call] = calls

    class Held:
        mine = given["locks"]
    text = eval(compile(ast.Expression(call.args[1]), "session.py", "eval"),  # noqa: S307
                {"json": json, "work": given["work"], "session_id": given["session"], "held": Held, "harness": given["harness"],
                 "resume": {"attempts": given["attempts"] - 1} if given["attempts"] else None})
    file = common.STATE / "resume" / "demo-ann.json"
    file.parent.mkdir(exist_ok=True)
    file.write_text(text)


def read():
    """The working copy that `do_run` takes up again, None when it starts a new session."""
    class Asked(Exception):
        pass

    def stop(work):
        raise Asked(work)
    repositories.base_clone = lambda repo, url: Path(given["work"])
    session.Locks = lambda routine: None
    history.new_record = lambda rid, started: common.STATE
    history.run_dirs = lambda rid: []
    workcopy.as_left = lambda work, base: stop(str(work))
    preflight.harness_problem = lambda routine: stop(None)
    accounts.agent_of = lambda routine: stop(None)
    try:
        session.do_run({"id": "demo-ann", "repo": "demo", "url": "x", "harness": given["harness"]})
    except Asked as asked:
        return asked.args[0]


print(json.dumps({"protected": protected, "note": note, "left": left, "keep": keep, "read": read}[given["part"]]()))
