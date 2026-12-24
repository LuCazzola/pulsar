"""What the sessions of a repository cost, for `[budget]`: one line for each start, also of an interview and of an
agent that is gone since. A session that was cut tells no cost. It counts at the highest cost that its agent has
had here in KEPT_DAYS, else at the highest of the repository. With neither, no session starts until midnight, once that session ended or its time is over."""
import datetime as dt
import fcntl
import json
import uuid
from contextlib import contextmanager

from . import common, files, repositories

KEPT_DAYS = 14


def ledger(repo):
    return common.STATE / "spent" / f"{repo}.json"


def lines(repo):
    path = ledger(repo)
    found = json.loads(path.read_text()) if path.exists() else {}
    if not isinstance(found, dict) or not all(isinstance(line, dict) and isinstance(line.get("at"), str) for line in found.values()):
        raise ValueError("it is no list of sessions")
    return found


@contextmanager
def changing(repo):
    ledger(repo).parent.mkdir(parents=True, exist_ok=True)
    with open(ledger(repo).with_suffix(".lock"), "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        try:
            all_lines = lines(repo)
        except ValueError:  # `over` says so where a budget needs it; without one, no run ends for it
            yield {}
            return
        yield all_lines
        since = (dt.datetime.now() - dt.timedelta(days=KEPT_DAYS)).isoformat()
        files.write_whole(ledger(repo), json.dumps({key: line for key, line in all_lines.items() if line["at"] > since}))


def begin(repo, agent, seconds, by=""):
    """A session starts, for so many `seconds` at most. `by`: the constellation that started it. Returns the key of its line."""
    key = uuid.uuid4().hex
    with changing(repo) as found:
        found[key] = {"agent": agent, "by": by, "at": dt.datetime.now().isoformat(timespec="seconds"), "usd": None, "ended": False,
                      "until": (dt.datetime.now() + dt.timedelta(seconds=seconds)).isoformat(timespec="seconds")}
    return key


def end(repo, key, usd):
    """It ended. `usd` None: it told no cost."""
    with changing(repo) as found:
        if key in found:
            found[key].update(usd=usd, ended=True)


def spent(repo, since, by=None):
    """(dollars, whether a session's cost cannot be told at all), of the sessions since then."""
    found = list(lines(repo).values())
    total, unknown, now = 0.0, False, dt.datetime.now().isoformat(timespec="seconds")
    for line in found:
        if line["at"] < since.isoformat(timespec="seconds") or by is not None and line["by"] != by:
            continue
        usd = line["usd"]
        if usd is None:
            like = [one["usd"] for one in found if one["usd"] and one["agent"] == line["agent"]] or [one["usd"] for one in found if one["usd"]]
            usd = max(like, default=0)
            unknown = unknown or not like and (line["ended"] or "" < line.get("until", "") < now)  # past its time: it was killed
        total += usd
    return round(total, 2), unknown


def over(repo, run="", started=None):
    """The reason no further session may start, or "": the day's budget, and that of the run `run` since `started`.
    Costs are what the coding agent reports; on a subscription they are the price of the same use by the token."""
    base = common.STATE / "repos" / repo / "base"
    try:
        budget = repositories.config_of(base).get("budget", {})
    except (ValueError, OSError):
        return ""  # the sync says what is wrong with the file, and nothing starts then
    midnight = dt.datetime.combine(dt.date.today(), dt.time())
    try:
        for limit, since, by, reached in ((run and budget.get("run_usd"), started, run, "this run reached its budget"),
                                          (budget.get("daily_usd"), midnight, None, "today's budget is spent")):
            if limit:
                usd, unknown = spent(repo, since, by)
                if usd >= limit:
                    return f"{reached} (${usd:.2f} of ${limit:g})"
                if unknown:
                    return "a session ended today without its cost, and no earlier one tells what it can be: `[budget]` cannot hold until midnight"
    except (ValueError, KeyError, TypeError, AttributeError):
        return f"what was spent cannot be read, so `[budget]` cannot hold: look at {ledger(repo)}, and delete it to start at 0"
    return ""
