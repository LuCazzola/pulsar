"""What each constellation did in the last 24 hours, from data alone: GitHub's issues and pull
requests, this computer's runs, and what the agents showed. No model takes part."""
import datetime as dt
import re

from . import core, load, show
from .plain import LINE_CHARS, cut, line_of, person_line, plain_text

HOURS, ITEMS_MOST = 24, 40
NUMBERS = ("No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten")
LINES = (("merged", "{} change{s} merged."), ("waits", "{} task{s} wait{v} for you."), ("in-review", "{} change{s} in review."),
         ("in-progress", "{} task{s} in progress."), ("stopped", "{} task{s} stopped."))
STATES = {"ready-for-human": "waits", "in-progress": "in-progress", "in-review": "in-review", "changes-requested": "in-progress", "blocked": "stopped"}
SAID_BY = re.compile(r"\*\*[\w .-]+\*\* · ([a-z0-9][a-z0-9-]*) \d{4}-\d\d-\d\d")  # the header line of a record


def moment(text):
    """A time of GitHub, or the runner's own without a zone."""
    try:
        return dt.datetime.fromisoformat(text).astimezone(dt.timezone.utc)
    except (TypeError, ValueError):
        return dt.datetime.fromtimestamp(0, dt.timezone.utc)


def recent(text):
    return dt.datetime.now(dt.timezone.utc) - moment(text) < dt.timedelta(hours=HOURS)


def fixes(pull):
    """The issue that a pull request is about, or None."""
    found = re.search(r"\bFixes #(\d+)", pull.get("body") or "") or re.search(r"/issue-(\d+)", pull["head"]["ref"])
    return int(found.group(1)) if found else None


def by_whom(comments, policy):
    """The constellation that wrote the last record among these comments."""
    for comment in sorted(comments, key=lambda c: c.get("created_at") or "", reverse=True):
        found = SAID_BY.match(comment.get("body") or "")
        if found and core.is_record(comment, policy):
            return found.group(1)
    return ""


def in_a_line(pull):
    """What a pull request means for the person, or "" when it does not say so."""
    return cut(plain_text(person_line(pull.get("body"))), 200)


def title_of(thing):
    """The title of an issue or a pull request, without the mark of a kind of commit (`fix(x): `)."""
    title = re.sub(r"^(feat|fix|docs|refactor|perf|tests?|build|ci|chore|style|revert)(\([^)]*\))?!?: *(?=\S)", "", plain_text(thing.get("title") or ""))
    return cut(title[:1].upper() + title[1:], 160)


def of_pull(pull, state):
    agent = re.match(r"agents/pulsar/([\w-]+)/", pull["head"]["ref"])
    return {"id": f"pull-{pull['number']}", "number": pull["number"], "issue": fixes(pull), "title": title_of(pull),
            "text": in_a_line(pull), "state": state, "when": pull.get("merged_at") or pull.get("updated_at") or "", "url": pull.get("html_url") or "",
            "agent": agent.group(1) if agent else "", "by": "", "say": []}


def of_issue(issue, state, by):
    return {"id": f"issue-{issue['number']}", "number": issue["number"], "issue": issue["number"], "title": title_of(issue), "text": "",
            "state": state, "when": issue.get("updated_at") or "", "url": issue.get("html_url") or "", "agent": "", "by": by, "say": []}


def candidates(issues, opened, closed, policy, asked=()):
    """One item for each task that changed on GitHub, newest first. `issues` holds (issue, its work
    state, who asked). A task that waits for the person comes before its open pull request, that one
    before a merged one, and all of them before one that was closed. What the person asked about
    (`asked`, by number) stays longer."""
    found = {}
    for pull in [p for p in opened + closed if core.pull_kind(p, policy) == "agent"]:
        item = of_pull(pull, "merged" if pull.get("merged_at") else "stopped" if pull.get("state") == "closed" else "in-review")
        key = item["issue"] or f"pull {item['number']}"
        if (recent(item["when"]) or item["number"] in asked) and (key not in found or found[key]["state"] == "stopped"):
            found[key] = item
    for issue, label, by in issues:
        state, number = STATES.get(label), issue["number"]
        if not state or not (recent(issue.get("updated_at")) or number in asked):
            continue
        if state == "waits" and number in found:
            found[number].update(state=state, by=by)
        elif number not in found or found[number]["state"] == "stopped":
            found[number] = of_issue(issue, state, by)
    return sorted(found.values(), key=lambda i: moment(i["when"]), reverse=True)


# --- this computer's part -------------------------------------------------------

def ran(routines):
    """({constellation: its last run}, {issue: the constellation that took it}) of the last 24 hours."""
    runs, took, since = {}, {}, f"{dt.datetime.now() - dt.timedelta(days=3):%Y%m%d}"  # a folder's name is its start
    names = {r["id"]: core.slug(r["constellation"]) for r in routines if r.get("constellation")}
    for routine in routines:
        for folder in [f for f in core.run_dirs(routine["id"]) if f.name[:8] >= since]:
            meta = load(folder / "meta.json", None)
            if not meta or not recent(meta.get("ended") or meta.get("started")):
                continue
            if routine["id"] in names:
                runs[names[routine["id"]]] = meta
            elif meta.get("by") in names:
                took.update((n, names[meta["by"]]) for n in meta.get("tasks") or [])
        if routine["id"] in names and core.active_now(routine):
            runs.setdefault(names[routine["id"]], {})
    return runs, took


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


def build(routines, work, media):
    """`report` of state.json. A task that no constellation of this computer did is left out."""
    runs, took = ran(routines)
    has = {core.slug(r["constellation"]): {s["agent"] for s in core.members(r)} for r in routines if r.get("constellation")}
    order = sorted(runs, key=lambda name: runs[name].get("ended") or "9", reverse=True) + [n for n in has if n not in runs]
    parts, last = {name: [] for name in order}, {item["task"]: name for name, item in media.items()}
    for item in [i for i in work if recent(i["when"])]:
        shown = last.get(item["number"]) or last.get(item["issue"])
        named = (took.get(item["issue"]), item["by"], media[shown]["by"] if shown else "")
        name = next((n for n in named if n in parts), None) or next((n for n in order if item["agent"] in has.get(n, ())), None)
        if not name or len(parts[name]) >= ITEMS_MOST:
            continue
        # What the agent said with a picture is plainer than an issue's title.
        said = media[shown] if shown and not item["text"] else item
        parts[name].append({"id": item["id"], "title": said["title"], "text": said["text"], "state": item["state"], "number": item["number"],
                            "url": item["url"], "media": show.medium(media, shown), "say": item["say"]})
    return [{"constellation": name, "line": in_words(parts[name]) or (run_line(runs[name]) if runs[name].get("outcome") else "It runs now."), "items": parts[name]}
            for name in order if parts[name] or name in runs]
