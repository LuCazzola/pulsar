"""Why something does not run, for the person: `troubles` in state.json. A stop is never silent.

Most of it is read from the runs, so it goes away by itself when the next run works. What the
page's loop meets itself is noted here, and the note goes when the same step works again."""
import datetime as dt

from .. import common, history
from . import folder, iso, load, save, utc
from .plain import line_of

LONGEST = 400


def note_file(repo):
    return folder(repo) / "trouble.json"


def noted(repo):
    return {key: one for key, one in load(note_file(repo), {}).items() if one.get("until", "9") > utc()}


def note(repo, key, text="", days=0):
    """Keep a trouble under its key, or take it away with no text. Its time is that of its first sign. One
    that nothing here can take away goes after some days."""
    known = noted(repo)
    if text:
        end = {"until": utc(dt.datetime.now(dt.timezone.utc) + dt.timedelta(days=days))} if days else {}
        kept = dict(known, **{key: {"text": line_of(text, LONGEST), "since": known.get(key, {}).get("since") or utc(), **end}})
    else:
        kept = {k: v for k, v in known.items() if k != key}
    if kept != known:
        save(note_file(repo), kept)


def of_runs(routines):
    """The last run of each constellation that is on, when it did not work."""
    out = []
    for routine in routines:
        if not routine.get("constellation") or not routine.get("enabled", True) or history.active_now(routine):
            continue
        meta = history.last_meta(routine["id"]) or {}
        if meta.get("outcome") in (None, "success", "paused"):
            continue
        what = {"preflight-failed": "did not start", "budget": "stopped at the budget", "blocked": "is blocked"}.get(meta["outcome"], "stopped")
        out.append({"text": f"{'-'.join(w[:1].upper() + w[1:] for w in routine['constellation'].split('-'))} {what}: {history.run_line(meta, LONGEST)}", "since": iso(meta.get("started")) or ""})
    return out


def shown(repo, routines):
    return sorted([*({"text": n["text"], "since": n["since"]} for n in noted(repo).values()), *of_runs(routines)], key=lambda t: t["since"])


# --- the loop itself ------------------------------------------------------------
def outage_file():
    return common.STATE / "page" / "outage.json"


def outage(why):
    """The loop could not write the page's state, so the page cannot say why it gets old:
    `pulsar doctor` does."""
    outage_file().parent.mkdir(parents=True, exist_ok=True)
    save(outage_file(), {"why": why})
