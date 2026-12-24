"""How a person ends a run: what is planned, the way back, and the moment when the run takes it."""
import atexit
import datetime as dt
import json
import os

from . import common, files, history, routines


def wish_file(rid):
    return common.STATE / "stop" / f"{rid}.json"


def taken_file(rid):
    return common.STATE / "stop" / f"{rid}.taken"


def fresh_start(rid):
    """A run begins: an old wish to stop is over."""
    for path in (wish_file(rid), taken_file(rid)):
        path.unlink(missing_ok=True)


def over_with(rid):
    """What the person wished for this run ends with it."""
    atexit.register(fresh_start, rid)


def wish(rid):
    """"session", "round" or None. The file of a runner before 0.3.18 names none: it meant the session."""
    try:
        return json.loads(wish_file(rid).read_text()).get("after", "session")
    except FileNotFoundError:
        return None


def ends(rid, border):
    """The run asks this between two sessions (`border` "session") and between two rounds ("round").
    A yes takes the wish away in one step of the file system, and so does an undo. Only one of the two
    finds it: the run ends, or the person hears that it goes on."""
    if taken_file(rid).exists():
        return True
    if wish(rid) not in (("session", "round") if border == "round" else ("session",)):
        return False
    try:
        os.rename(wish_file(rid), taken_file(rid))
    except FileNotFoundError:
        return False
    return True


def planned(rid, active):
    """What ends this run by the person's wish: "session", "round", "now" when it is too late to undo it, or ""."""
    now = wish(rid) or ""
    return "now" if taken_file(rid).exists() or now == "session" and active.get("waits") else now


def words(rid, active):
    """The same in words, after the name of the constellation. The page says it the same way (`plan` in logic.js)."""
    after = f"the {active['agent']}'s" if active.get("agent") else "this"
    return {"session": f"stops after {after} session", "round": "ends after this round", "now": "ends now"}.get(planned(rid, active), "")


def stop(routine, after):
    """Plan the end of its run. Returns (whether it is planned, one sentence)."""
    name, active = routine["constellation"], history.active_now(routine)
    if not active:
        return False, f"{name} does not run now."
    files.write_whole(wish_file(routine["id"]), json.dumps({"after": after}))
    return True, f"{name} {words(routine['id'], active)}."


def undo(routine):
    """Take the plan back. Returns (whether the run goes on, one sentence)."""
    name, rid = routine["constellation"], routine["id"]
    try:
        wish_file(rid).unlink()
        found = True
    except FileNotFoundError:
        found = False
    active = history.active_now(routine)
    if not active:
        return False, f"It is too late: the run of {name} has ended."
    if taken_file(rid).exists():
        return False, f"It is too late: {name} ends now. Start it again after that."
    if not found:
        return False, f"No stop is planned for {name}, so there is nothing to undo."
    until = active.get("mode") == "restless" and active.get("until")
    return True, f"{name} goes on" + (f" until {dt.datetime.fromisoformat(until):%d %B, %H:%M}" if until else "") + "."


def cmd_stop(args):
    repo = args.repo or routines.repo_here()
    routine = routines.load_routine(f"{repo}-{common.slug(args.constellation)}")
    if not routine.get("constellation"):
        common.die(f"'{args.constellation}' is not a constellation of '{repo}'")
    done, said = undo(routine) if args.undo else stop(routine, args.after)
    if not done:
        common.die(said)
    print(said)
