"""Why something does not run, for the person: `troubles` in state.json. A stop is never silent.

Most of it is read from the runs, so it goes away by itself when the next run works. What the
page's loop meets itself is noted here, and the note goes when the same step works again."""
import json
import socket
import uuid

from . import core, state

LONGEST = 400


def note_file(repo):
    return state.folder(repo) / "trouble.json"


def note(repo, key, text=""):
    """Keep a trouble under its key, or take it away with no text. Its time is that of its first sign."""
    known = state.load(note_file(repo), {})
    if text:
        kept = dict(known, **{key: {"text": state.line_of(text, LONGEST), "since": known.get(key, {}).get("since") or state.utc()}})
    else:
        kept = {k: v for k, v in known.items() if k != key}
    if kept != known:
        state.save(note_file(repo), kept)


def of_runs(routines):
    """The last run of each constellation that is on, when it did not work."""
    out = []
    for routine in routines:
        if not routine.get("constellation") or not routine.get("enabled", True) or core.active_now(routine):
            continue
        meta = core.last_meta(routine["id"]) or {}
        if meta.get("outcome") in (None, "success", "paused"):
            continue
        what = {"preflight-failed": "did not start", "budget": "stopped at the budget", "blocked": "is blocked"}.get(meta["outcome"], "stopped")
        out.append({"text": f"{routine['constellation']} {what}: {state.run_line(meta, LONGEST)}", "since": state.iso(meta.get("started")) or ""})
    return out


def shown(repo, routines):
    return sorted([*state.load(note_file(repo), {}).values(), *of_runs(routines)], key=lambda t: t["since"])


# --- which computer serves a repository's page --------------------------------

def this_computer():
    """This computer as `computers` in state.json names it. The list has one entry today: the
    computer that serves the page. A later version can add others that work beside it."""
    file = core.STATE / "page" / "computer.json"
    known = state.load(file, {})
    if not known.get("id"):
        known = {"id": uuid.uuid4().hex}
        file.parent.mkdir(parents=True, exist_ok=True)
        state.save(file, known)
    return {"id": known["id"], "name": socket.gethostname()[:60] or "a computer", "serves": True}


def served_elsewhere(data):
    """{"name", "seen"} of another computer that serves the page of this state.json, or None."""
    try:
        listed = json.loads(data).get("computers") or []
        other = next((c for c in listed if c.get("serves") is True and c.get("id") != this_computer()["id"]), None)
        return {"name": state.line_of(str(other.get("name") or "another computer"), 60), "seen": str(other.get("seen") or "")[:30]} if other else None
    except (ValueError, AttributeError, TypeError):
        return None


# --- the loop itself ------------------------------------------------------------

def outage_file():
    return core.STATE / "page" / "outage.json"


def outage(why):
    """The loop could not write the page's state, so the page cannot say why it gets old:
    `pulsar doctor` does."""
    outage_file().parent.mkdir(parents=True, exist_ok=True)
    state.save(outage_file(), {"why": why})
