"""state.json: what the control page shows, from GitHub and from this computer, with no model."""
import re
import time

from .. import (
    common, connectors, constellations, history, lines, locks, merging, milestones, offers, pause, repositories, reviews,
    routines, states, stopping, team, trust,
)
from ..jobs import view as jobs
from . import about, folder, iso, load, report, save, show, trouble
from .ask import sum_of, waiting_ask
from .plain import LINE_CHARS, cut, line_of, words_of

MERGED_SHOWN, RUNS_SHOWN, TASKS_SHOWN = 20, 20, 100
OUTCOMES = {"success": "ok", "error": "failed", "timeout": "failed", "cut": "failed", "setup-failed": "failed", "preflight-failed": "failed",
            "blocked": "blocked", "budget": "blocked", "paused": "blocked"}


def collection_pulls(base, policy, opened=None):
    """The open pull requests that bring the agents' work into the default branch."""
    default = repositories.default_branch(base)
    return [p for p in (trust.gh_all(base, "repos/{owner}/{repo}/pulls?state=open") if opened is None else opened)
            if trust.pull_kind(p, policy) == "collection" and p["base"]["ref"] == default]


def gate_on(base, branch):
    """Whether GitHub refuses a merge into the branch without the review's status."""
    try:
        needs = repositories.gh(base, f"repos/{{owner}}/{{repo}}/branches/{branch}/protection").get("required_status_checks") or {}
        return states.REVIEW in needs.get("contexts", []) + [c.get("context") for c in needs.get("checks", [])]
    except (RuntimeError, ValueError, OSError, AttributeError):
        return False


TEST_FILE = re.compile(r"(?i:(^|[/_.-])(tests?|specs?)([/_.-]|$))|[a-z0-9](Test|Spec)s?\.\w+$")


def look_yourself(base, main, sha):
    """What a reviewer that is a model can let pass, from git and not from what an agent said: tests that
    go, and a changed CI. A sentence, or ""."""
    def files(*args):
        return [f for f in repositories.git_try(base, "diff", "--name-only", "--no-ext-diff", "-z", *args[:-1], f"refs/remotes/origin/{main}...{sha}", "--", args[-1]).stdout.split("\0") if f]
    said = []
    for what, found in (("deletes {n} test file{s}", [f for f in files("-M", "--diff-filter=D", ".") if TEST_FILE.search(f)]),
                        ("changes the CI", files("--no-renames", ".github/workflows/"))):
        if found:
            said.append(f"It {what.format(n=len(found), s='s' * (len(found) != 1))}: {', '.join(found[:3])}" + (f" and {len(found) - 3} more." if len(found) > 3 else "."))
    return " ".join([*said, "Look at that yourself."] if said else [])


def merge_ask(base, listed, declined, policy):
    """The question about one collection pull request, or None while a person can do nothing with it.
    Its context comes from data: which changes are in it, and that checks and review passed."""
    path = f"repos/{{owner}}/{{repo}}/pulls/{listed['number']}"
    pull = repositories.gh(base, path)
    sha, main = pull["head"]["sha"], pull["base"]["ref"]
    if pull.get("mergeable") is False or declined.get(str(pull["number"])) == sha:
        return None
    review, checks = reviews.review_of(base, sha, policy)
    if checks in ("failure", "pending") or checks == "none" and repositories.config_at(base).get("ci", {}).get("runs_checks"):
        return None  # with `runs_checks`, a commit without a check is one that GitHub did not come to yet
    inside = {commit["sha"] for commit in trust.gh_all(base, f"{path}/commits")}
    closed = repositories.gh(base, f"repos/{{owner}}/{{repo}}/pulls?state=closed&base={pull['head']['ref']}&sort=updated&direction=desc&per_page=100") or []
    changes = [p for p in closed if p.get("merged_at") and p.get("merge_commit_sha") in inside and trust.may(p.get("user"), policy, "queue")]
    count = len(changes)
    context = [f"The agents finished {count} change{'s' * (count != 1)} since your last merge into {main}." if count else
               f"The agents' branch has {pull.get('commits') or 0} commits in {pull.get('changed_files') or 0} files that {main} does not have."]
    if changes:
        names = [(report.in_a_line(p) or report.title_of(p)).rstrip(".") for p in changes]
        shown = []
        while names and sum(len(n.split()) for n in shown) + len(names[0].split()) <= 70:
            shown.append(names.pop(0))
        context.append("New: " + ". ".join(shown or [cut(names.pop(0), 300)]) + "." + (f" And {len(names)} more." if names else ""))
    context.append("All checks of this commit passed on GitHub." if checks == "success" else "No check ran on this commit on GitHub.")
    context += filter(None, [look_yourself(base, main, sha)])
    # Always looked at: everybody who can push can post the status that GitHub asks for.
    why = merging.vouch(base, pull)
    context.append("You merge it on GitHub: pulsar never does that itself." + (
        f" GitHub asks for your approval first, because {why}. Read it, then run `pulsar approve {pull['number']} {sha[:10]}` in a terminal." if why and review != "success" and gate_on(base, main)
        else f" Read it first: pulsar does not vouch for it, because {why}." if why else ""))
    context.append("Until you answer, the changes wait there and the agents go on.")
    return {"id": f"merge-{pull['number']}", "kind": "merge", "title": f"Merge the agents' work into {main}?", "context": context,
            "options": [{"text": "Yes, merge", "effect": f"You press Merge on GitHub. {main} gets {'this change' if count == 1 else f'all {count} changes' if count else 'the work'}. The next tasks start from it."},
                        {"text": "Not now", "effect": f"{main} stays as it is. Pulsar asks again when there is new work."}],
            "best": 0, "url": pull.get("html_url") or "", "asked": iso(pull.get("created_at")) or "", "head": sha, "media": None}


def shown_issue(issue, policy, changed=False):
    """The issue as the page may show it: without the words of somebody who is not trusted."""
    if trust.may(issue.get("user"), policy, "queue") and not changed:
        return issue
    return dict(issue, title=f"({'changed' if changed else 'opened'} by somebody who is not trusted)", body="")


def read_github(repo, url):
    """The part of the state that GitHub knows. It costs calls, so it is kept and read again when
    something changed (`core_state`)."""
    base = repositories.base_clone(repo, url)
    policy, labels, path = trust.policy_of(base), lines.labels_at(base), "repos/{owner}/{repo}"
    issues = [i for i in trust.gh_all(base, f"{path}/issues?state=open") if "pull_request" not in i]
    known = [i for i in issues if trust.may(i.get("user"), policy, "queue")]
    hands = trust.writers_of(lambda *a: repositories.gh(base, *a), known) if known else {}
    changed = {i["number"]: trust.changed_by(None, i, policy, hands.get(i["number"], []))[0] for i in known}
    names, marks = {label: state for state, label in labels.items()}, lines.marks(repo)
    held = locks.workers(repo, url)
    asks, tasks, moved = [], [], []
    for issue in issues:
        state = next((names[label["name"]] for label in issue.get("labels", []) if label["name"] in names), None)
        if not state:
            continue
        trusted = trust.may(issue.get("user"), policy, "queue") and not changed.get(issue["number"])
        issue = shown_issue(issue, policy, changed.get(issue["number"]))
        title = issue["title"]
        by = ""
        tasks.append({"number": issue["number"], "title": cut(title, LINE_CHARS), "state": state, "url": issue.get("html_url") or "",
                      "by": held.get(f"issue-{issue['number']}", ""), **({"mark": lines.mark_in(issue, marks)} if marks else {})})
        if state == "ready-for-human":
            comments = trust.comments_of(base, issue["number"]) if issue.get("comments", 1) else []
            ask = waiting_ask(issue, comments, policy)
            by = report.by_whom(comments, policy)
            if ask:
                asks.append(dict(ask, id=f"issue-{issue['number']}", asked=iso(ask["asked"]) or "", head=sum_of(ask), media=ask.get("media")))
            else:
                state = None  # answered: it waits for the planner, not for the person
        if trusted:
            moved.append((issue, state, by))
    declined = load(folder(repo) / "declined.json", {})
    opened = trust.gh_all(base, f"{path}/pulls?state=open")
    asks += filter(None, [merge_ask(base, pull, declined, policy) for pull in collection_pulls(base, policy, opened)])
    open_milestones = []
    for m in trust.gh_all(base, f"{path}/milestones?state=open"):
        if (m.get("title") or "").strip().lower() == states.BUCKET.lower():
            continue
        short, plain, proofs = words_of(m.get("title"), m.get("description"))
        open_milestones.append({"number": m["number"], "short": short, "title": m.get("title") or "", "plain": plain, "done_when": proofs,
                           "done": m.get("closed_issues") or 0, "total": (m.get("closed_issues") or 0) + (m.get("open_issues") or 0),
                           "due": (m.get("due_on") or "")[:10], "rank": milestones.rank_of(m), "url": m.get("html_url") or ""})
    open_milestones.sort(key=lambda m: (m["rank"] or 9999, m["due"] or "9999", m["number"]))
    closed = repositories.gh(base, f"{path}/pulls?state=closed&sort=updated&direction=desc&per_page=100") or []
    merged = sorted([{"number": p["number"], "title": cut(p["title"], LINE_CHARS), "when": iso(p["merged_at"]), "url": p.get("html_url") or ""}
                     for p in closed if p.get("merged_at")], key=lambda p: p["when"], reverse=True)[:MERGED_SHOWN]
    methods = list(team.files_of(repo, "methods"))
    asks.sort(key=lambda a: a["asked"])
    asked = about.notes(repo)
    work = report.candidates(moved, opened, closed, policy, asked)
    for number, known in asked.items():
        try:
            comments = trust.comments_of(base, number)
        except RuntimeError:
            continue  # one that is gone does not hold the state up
        if known["open"] and about.last_word(comments, policy) == "agent":
            about.note(repo, number, False)
        for item in [i for i in work if number in (i["number"], i["issue"])]:
            item["say"] = sorted(item["say"] + [dict(s, when=iso(s["when"]) or "") for s in about.said(comments, policy)], key=lambda s: s["when"])
            item["when"] = max([item["when"], *[s["when"] for s in item["say"]]], key=report.moment)
    return {"asks": asks, "milestones": open_milestones, "tasks": tasks[:TASKS_SHOWN], "merged": merged, "methods": methods, "work": work,
            "timezone": repositories.config_at(base).get("schedule", {}).get("timezone", "")}


def next_iso(routine):
    """When the timer fires next; the timer tells it in the computer's own time zone."""
    found = re.search(r"\d{4}-\d\d-\d\d \d\d:\d\d(:\d\d)?", routines.next_start(routine) or "")
    return iso(found.group(0)) if found else None


def split_zone(schedule):
    found = re.match(r"(.*\S)\s+([A-Za-z_]+/[A-Za-z_/+-]+|UTC)$", schedule or "")
    return found.groups() if found else (schedule or "", "")


def doing(can, tasks, mark=""):
    """What an agent does now, in one sentence, with its link: the task on GitHub says it."""
    state, does = {"code": ("in-progress", "Works on"), "review": ("in-review", "Reviews"), "research": ("in-progress", "Looks for the answer to"),
                   "challenge": ("in-review", "Tries to break the result of")}.get(can, ("", ""))
    task = next((t for t in reversed(tasks) if t["state"] == state and t.get("mark", "") == mark), None)
    if task:
        return f"{does} #{task['number']}: {cut(task['title'], 90)}", task["url"]
    return {"code": "Looks for its next task.", "review": "Looks for work to review.", "plan": "Reads the project and plans.",
            "research": "Looks for its next question.", "challenge": "Looks for a result to check."}.get(can, "Works."), ""


def running_now(routine, steps, tasks):
    active = history.active_now(routine)
    if not active:
        return None
    stops = stopping.planned(routine["id"], active)
    step = next((s for s in steps if s["agent"] == active.get("agent")), steps[0] if steps else {})
    mark = next((line["mark"] for line in routine.get("lines", []) if active.get("agent") in [m.split(":")[0] for m in line["agents"]]), "")
    does, url = ("Waits for its turn: another constellation runs it now.", "") if active.get("waits") else doing(step.get("can"), tasks, mark)
    return {"agent": active.get("agent") or "", "since": iso(active.get("agent_since") or active.get("started")) or "", "does": does, "url": url,
            "restless_until": iso(active.get("until")) if active.get("mode") == "restless" else None,
            "stopping": bool(stops), "stops": stops}  # a page from before 0.3.18 reads the first one


def runs_of(routines):
    out = []
    for routine in routines:
        if not routine.get("constellation"):
            continue
        active = history.active_now(routine)
        if active:
            out.append({"constellation": common.slug(routine["constellation"]), "started": iso(active.get("started")) or "", "ended": None, "outcome": "running",
                        "line": "", "cost_usd": None, "sessions": []})
        for run in history.run_dirs(routine["id"])[-RUNS_SHOWN:]:
            meta = load(run / "meta.json", None)
            if meta:
                out.append({"constellation": common.slug(routine["constellation"]), "started": iso(meta.get("started")) or "", "ended": iso(meta.get("ended")),
                            "outcome": OUTCOMES.get(meta.get("outcome"), "failed"), "line": history.run_line(meta), "cost_usd": meta.get("cost_usd"),
                            "sessions": [{"agent": s.get("agent") or "", "line": line_of(s.get("line")) or (s.get("outcome") or ""), "cost_usd": s.get("cost_usd")}
                                         for s in meta.get("sessions") or []]})
    return sorted(out, key=lambda r: (r["outcome"] == "running", r["started"]), reverse=True)[:RUNS_SHOWN]


def lines_of(routine):
    """For the page: who runs first, and the lines with their marks. A constellation without lines has neither key."""
    ids = lambda members: [common.slug(m.split(":")[0]) for m in members]  # noqa: E731
    return {"first": ids(routine["first"]), "lines": [{"id": line["name"], "mark": line["mark"], "agents": ids(line["agents"])} for line in routine["lines"]]} if routine.get("lines") else {}


def constellations_of(repo, routines_here, github):
    out = []
    for routine in routines_here:
        if not routine.get("constellation"):
            continue
        name = common.slug(routine["constellation"])
        steps = [routines.in_constellation(step, routine["constellation"]) for step in routines.members(routine)]
        when, zone = split_zone(routine.get("schedule"))
        out.append({
            "id": name, "own": bool(routine.get("own")), "changed": bool(routine.get("changed")), "does": line_of(routine.get("description")), "on": bool(routine.get("enabled", True)), "by_hand": not routine.get("schedule"),
            "schedule": when, "timezone": zone or github.get("timezone", ""), "next": next_iso(routine),
            "rounds": routine.get("max_rounds") or 1, "loop": routine.get("loop") or [], **lines_of(routine),
            "agents": [{"id": common.slug(s["agent"]), "harness": s.get("harness") or connectors.DEFAULT_AGENT, "model": s.get("model") or "", "effort": s.get("effort") or "",
                        "method": s.get("method") or "", "methods": github.get("methods", []) if s.get("method") else [],
                        "max_minutes": s.get("max_minutes"), "max_tasks": s.get("max_tasks")} for s in steps],
            "running": running_now(routine, steps, github.get("tasks", []))})
    return out


def crew(routines):
    """The agents that a new constellation can have. An agent's text starts with what it is for: "You keep …"."""
    said = lambda text: (lambda t: t[:1].upper() + t[1:])(re.sub(r"^You (?!are )", "", line_of(text)))  # noqa: E731
    return [{"id": common.slug(r["agent"]), "can": r.get("can") or "code", "does": said(r.get("about"))} for r in routines if r.get("agent")]


EMPTY = {"asks": [], "milestones": [], "tasks": [], "merged": [], "methods": [], "work": [], "timezone": ""}


def available(repo):
    """What this computer offers, measured again after 5 minutes: it starts programs, and a talk looks each few seconds."""
    path = folder(repo) / "available.json"
    known = load(path, {})
    if time.time() - known.get("at", 0) > 300:
        known = {"at": time.time(), "found": offers.available(repo)}
        save(path, known)
    return known["found"]


def build(repo, full, github, talks, bare=False, asked=None):
    """The whole of state.json but its times (`written`, and `seen` of the computer), so that two
    equal states compare equal. `bare`: without the constellations, when their files do not fit together.
    `asked`: what was said about each job."""
    here = locks.this_computer()
    routines_here, media = [] if bare else routines.all_routines(repo), show.index(repo)
    return {"v": 1, "written": "", "repo": full, "runner": common.VERSION, "paused": pause.on(repo),
            "computers": [{"id": here["id"], "name": here["name"], "serves": True}], "troubles": trouble.shown(repo, routines_here),
            "available": available(repo), "asks": [dict(a, media=show.medium(media, a["media"])) for a in github["asks"]],
            "constellations": constellations_of(repo, routines_here, dict(github, tasks=[t for t in github["tasks"] if t.get("by", "") in ("", here["name"])])), "crew": crew(routines_here), "removed": [] if bare else constellations.constellations_removed(repo),
            "milestones": github["milestones"], "tasks": github["tasks"],
            "merged": github["merged"], "runs": runs_of(routines_here),
            "report": report.build(routines_here, github.get("work", []), media), "talks": talks, "results": load(folder(repo) / "results.json", []),
            "jobs": jobs.for_page(repo, asked), "places": jobs.places_for_page(full)}
