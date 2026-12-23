"""Why something does not run, for the person: `troubles` in state.json. A stop is never silent.

Most of it is read from the runs, so it goes away by itself when the next run works. What the
page's loop meets itself is noted here, and the note goes when the same step works again."""
import json
import time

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


# --- the loop itself ------------------------------------------------------------

OUTAGE_SECONDS = 30 * 60  # so long may GitHub, the line or the state repository fail before the person hears of it


def outage_file():
    return core.STATE / "page" / "outage.json"


def outage(why, repos):
    """The loop could not write the page's state, so the page cannot say it. After half an hour a
    notice does, for a repository that asks for notices, and again each half hour that it lasts
    without having been sent."""
    now = time.time()
    known = state.load(outage_file(), {}) or {"since": now, "tried": 0, "told": False}
    known["why"] = why
    if now - known["since"] >= OUTAGE_SECONDS and not known["told"] and now - known["tried"] >= OUTAGE_SECONDS:
        known["tried"] = now
        repo = next((r for r in repos if core.push_on(r)), None)
        known["told"] = bool(repo) and not core.notify(repo, f"{repo}: the control page gets no news from this computer: {why[:200]}")
    outage_file().parent.mkdir(parents=True, exist_ok=True)
    state.save(outage_file(), known)
