"""What ran, and what runs now: the records under `runs/`, the note of the agent at work, and `pulsar stop`."""
import atexit
import datetime as dt
import fcntl
import json

from . import common, files, routines
from .bridge.plain import LINE_CHARS, line_of


def run_dirs(rid):
    return sorted(p for p in (common.STATE / "runs" / rid).glob("*") if p.is_dir())


def last_meta(rid):
    for run in reversed(run_dirs(rid)):
        meta_file = run / "meta.json"
        if meta_file.exists():
            return json.loads(meta_file.read_text())
    return None


def new_record(rid, started):
    """The folder of one run. Two runs can start within the same second."""
    folder = common.STATE / "runs" / rid / started.strftime("%Y%m%d-%H%M%S")
    while folder.exists():
        folder = folder.with_name(folder.name + "x")
    folder.mkdir(parents=True)
    return folder


def record_pass(routine, started, outcome, lines, sessions=(), **more):
    """What `pulsar logs` and the page say of one run of a constellation."""
    (new_record(routine["id"], started) / "meta.json").write_text(json.dumps({
        "id": routine["id"], "started": started.isoformat(timespec="seconds"), "ended": dt.datetime.now().isoformat(timespec="seconds"),
        "outcome": outcome, "summary": "\n".join(lines), **more, "sessions": list(sessions),
        "cost_usd": round(sum(s["cost_usd"] or 0 for s in sessions), 2)}, indent=2) + "\n")


def record_stop(routine, problems, outcome):
    record_pass(routine, dt.datetime.now(), outcome, problems)


def active_file(rid):
    return common.STATE / "active" / f"{rid}.json"


def set_active(rid, **info):
    """What a constellation is doing now, for the page: which run of how many, or until when."""
    active_file(rid).parent.mkdir(parents=True, exist_ok=True)
    active_file(rid).write_text(json.dumps(info))


def stop_file(rid):
    return common.STATE / "stop" / f"{rid}.json"


def stop_constellation(routine):
    """End its run after the present session. False when it does not run."""
    if not active_now(routine):
        return False
    files.write_whole(stop_file(routine["id"]), "{}")
    return True


def ends_with(rid):
    """A run begins: an old wish to stop is over, and so is a new one when the run ends."""
    stop_file(rid).unlink(missing_ok=True)
    atexit.register(lambda: stop_file(rid).unlink(missing_ok=True))


def cmd_stop(args):
    repo = args.repo or routines.repo_here()
    routine = routines.load_routine(f"{repo}-{common.slug(args.constellation)}")
    if not routine.get("constellation") or not stop_constellation(routine):
        common.die(f"'{args.constellation}' does not run now")
    print(f"{args.constellation} stops after its present session")


def cmd_logs(args):
    routines.load_routine(args.id)
    for run in run_dirs(args.id)[-args.n:]:
        meta_file = run / "meta.json"
        if not meta_file.exists():
            print(f"{run.name}  (running or interrupted)")
            continue
        meta = json.loads(meta_file.read_text())
        print(f"{run.name}  {meta['outcome']:12} session {meta.get('session_id') or '-'}")
        if meta.get("summary"):
            print("    " + "\n    ".join(common.plain_line(line) for line in meta["summary"].split("\n")))
    print(f"\nrun records: {common.STATE / 'runs' / args.id}")


ENDED_OUTSIDE = "the run ended in the middle: the computer or the system stopped it. What was pushed is safe, and the next start goes on"


def active_now(routine):
    """What a constellation is doing at this moment (which run of how many, or a restless run
    and its end), or None. A note left by a run that died is told by its free lock."""
    note = active_file(routine["id"])
    if not note.exists():
        return None
    lock_path = common.STATE / "locks" / f"{routine['id']}.lock"
    try:
        with open(lock_path, "a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            note.unlink()  # nobody holds the constellation: the run ended without a word, with the computer or by a kill
    except BlockingIOError:
        pass
    except OSError:  # also: another reader was here first, and told it
        return None
    else:
        record_stop(routine, [ENDED_OUTSIDE], "error")
        return None
    try:
        return json.loads(note.read_text())
    except ValueError:
        return None


NUMBERS = ("No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten")
LINES = (("merged", "{} change{s} merged."), ("waits", "{} task{s} wait{v} for you."), ("in-review", "{} change{s} in review."),
         ("in-progress", "{} task{s} in progress."), ("stopped", "{} task{s} stopped."))


def in_words(items):
    """What is in the items, one short sentence for each state."""
    states, said = [i["state"] for i in items], []
    for state, line in LINES:
        n = states.count(state)
        if n:
            said.append(line.format(NUMBERS[n] if n < len(NUMBERS) else n, s="s" * (n > 1), v="s" * (n == 1)))
    return " ".join(said)


def run_line(meta, most=LINE_CHARS):
    """One sentence on a run: what stopped it, else what its last agent with work did."""
    sessions = meta.get("sessions") or []
    if meta.get("outcome") not in ("success", None):
        bad = next((s for s in sessions if s.get("outcome") not in ("success", "busy")), None)
        said = [part for part in (meta.get("summary") or "").splitlines() if part.startswith("budget: ")]
        text = f"{bad['agent']}: {bad.get('line') or bad.get('outcome')}" if bad else said[0].removeprefix("budget: ") if said else meta.get("summary")
        return line_of(text, most)
    worked = [s for s in sessions if s.get("line") and not s["line"].lower().startswith("nothing to do")]
    return line_of(worked[-1]["line"]) if worked else "Nothing to do."
