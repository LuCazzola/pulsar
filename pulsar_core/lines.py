"""The lines of a constellation, `[branches]` in its file: after the `first` agents, only a line with a ready task runs.

A line has agents of its own and a mark, a label on the issue. The one with no mark takes every other task. The
planner sets the mark, and a person can change it. (A branch is also a thing of git, so the code and the page say "line".)"""
import re

from . import common, github_app, locks, pause, remote, repositories, reviews, routines, states, trust

NAME = re.compile(r"[a-z0-9][a-z0-9-]{0,39}")  # of a line, and of its mark
TAKEN = ("ready-for-agent", "changes-requested", "in-progress", "in-review")  # of a task that waits for some agent of a line
QUEUED = ("ready-for-agent", "changes-requested", "blocked", "ready-for-human")  # no agent works on it, so a person can move it


def of(spec):
    """(the `first` agents, [{"name", "mark", "agents"}]) of a constellation's table. Without `[branches]`, all agents and no line."""
    if not spec.get("branches"):
        return spec.get("agents", []), []
    return spec.get("first", []), [{"name": name, "mark": table.get("mark", ""), "agents": table["agents"]} for name, table in spec["branches"].items()]


def everyone(first, lines):
    return list(dict.fromkeys([*first, *(agent for line in lines for agent in line["agents"])]))


def problem(spec, taken=()):
    """What is wrong with the lines of a constellation's table, or "". `taken`: the labels that the repository uses for a state."""
    table = spec.get("branches")
    if table is None:
        return "`first` needs `[branches.<name>]`" if "first" in spec else ""
    if not isinstance(table, dict) or not table or not all(isinstance(line, dict) and NAME.fullmatch(name) for name, line in table.items()):
        return "`branches` holds one table for each line, [branches.<name>], with a name of small letters, digits and `-`"
    if "agents" in spec or "loop" in spec:
        return "with `[branches]`, `agents` and `loop` go away: `first` names the agents before the lines, and each line repeats its own"
    for name, line in table.items():
        if set(line) - {"mark", "agents"} or not isinstance(line.get("agents"), list) or not line["agents"]:
            return f"[branches.{name}] holds `agents`, and a `mark` for all lines but one"
        mark = line.get("mark", "")
        if not isinstance(mark, str) or mark and (not NAME.fullmatch(mark) or mark in {*states.WORK_STATES, *states.AZIMUTH_DEFAULTS.values(), *taken, "ci"}):
            return f"[branches.{name}]: `mark` is a label of its own, with small letters, digits and `-`"
    marks = [line.get("mark", "") for line in table.values()]
    return "two lines have the same mark, or none: each task belongs to one line" if len(set(marks)) < len(marks) else ""


def reorder(first, lines, order):
    """The same constellation with the agents of `order`. One that is new to it goes where the agent before it is."""
    parts, now = [first, *(line["agents"] for line in lines)], 0
    out = [[] for _ in parts]
    for agent in order:
        named = [{m.split(":")[0]: m for m in part} for part in parts]  # with the method that the file picks
        now = next((i for i, part in enumerate(named) if agent in part), now)
        out[now].append(named[now].get(agent, agent))
    return out[0], [dict(line, agents=agents) for line, agents in zip(lines, out[1:]) if agents]


# --- the mark of a task -----------------------------------------------------
def all_lines(repo, on=False):
    """The lines of every constellation here. `on`: only of those that start."""
    return [line for r in routines.all_routines(repo) if not on or r.get("enabled", True) for line in r.get("lines", [])]


def marks(repo):
    """Every mark that is known here: a line without it leaves such a task alone."""
    return sorted({line["mark"] for line in all_lines(repo)} - {""})


def mark_of(routine):
    """The mark of the tasks that an agent takes, "" for those with none. A run names its line; an agent started alone has that of its own."""
    if "mark" in routine:
        return routine["mark"]
    name = common.slug(routine.get("agent") or "")
    own = {line["mark"] for line in all_lines(routine.get("repo", "")) if name in [common.slug(m.split(":")[0]) for m in line["agents"]]}
    return min(own, default="")


def mark_in(issue, known):
    return next((label["name"] for label in issue.get("labels", []) if label["name"] in known), "")


def told(routine):
    """What a session hears of the lines. Where no mark is known, nothing."""
    known, own = marks(routine["repo"]), mark_of(routine)
    if routine.get("can") == "plan":
        said = dict.fromkeys(f"`{line['name']}` ({', '.join(m.split(':')[0] for m in line['agents'])}) takes the tasks "
                             + (f"with the label `{line['mark']}`" if line["mark"] else "without such a label") for line in all_lines(routine["repo"], on=True))
        return f" You choose the line of each task: {'; '.join(said)}." if any("with the label" in s for s in said) else ""
    if own:
        return f" You take only tasks with the label `{own}`."
    return f" Leave the tasks with the label {' or '.join(f'`{m}`' for m in known)}: another line takes them." if known else ""


def make_marks(base, wanted):
    """The labels are there before somebody puts one on an issue."""
    if wanted - {""}:
        for mark in sorted(wanted - {"", *(label["name"] for label in trust.gh_all(base, "repos/{owner}/{repo}/labels"))}):
            repositories.gh(base, "repos/{owner}/{repo}/labels", "POST", {"name": mark, "color": "1d76db", "description": "pulsar: an open question"})


def move(repo, base, number, mark):
    """A person puts a task on another line."""
    known = marks(repo)
    if mark and mark not in known:
        raise ValueError(f"no constellation here takes tasks with the label {mark}")
    issue, labels = repositories.gh(base, f"repos/{{owner}}/{{repo}}/issues/{number}"), labels_at(base)
    names = [label["name"] for label in issue.get("labels", [])]
    if issue.get("state") != "open" or "pull_request" in issue or not {labels[s] for s in QUEUED} & set(names):
        raise ValueError(f"an agent works on #{number} now, or it is no open task: it stays on its line")
    make_marks(base, {mark})
    # One label at a time: a list of all of them would take away one that somebody adds now. The new mark comes first, so
    # that the task is never without one.
    if mark and mark not in names:
        repositories.gh(base, f"repos/{{owner}}/{{repo}}/issues/{number}/labels", "POST", {"labels": [mark]})
    for old in set(names) & set(known) - {mark}:
        repositories.gh(base, f"repos/{{owner}}/{{repo}}/issues/{number}/labels/{old}", "DELETE")


# --- which line runs ----------------------------------------------------
def labels_at(base):
    """State -> label as the default branch has it now; the cache clone's own files can be old."""
    return states.labels_of(repositories.read_at_default(base, ".skills/azimuth/azimuth.toml"))


def waiting(repo, url, base):
    """{mark: how many tasks its agents can take now}, as GitHub says it at this moment."""
    policy, labels, known, found = trust.policy_of(base), labels_at(base), marks(repo), {}
    mine, held = locks.this_computer()["name"], locks.workers(repo, url)
    for issue in trust.gh_all(base, "repos/{owner}/{repo}/issues?state=open"):
        mark, names = mark_in(issue, known), {label["name"] for label in issue.get("labels", [])}
        # A task of the line without a mark is in review as a pull request, which `pulls_waiting` counts.
        wanted = {labels[state] for state in (TAKEN if mark else TAKEN[:-1])}
        if "pull_request" not in issue and names & wanted and not trust.assigned(issue) and trust.may(issue.get("user"), policy, "queue") \
                and held.get(f"issue-{issue['number']}", mine) == mine:
            found[mark] = found.get(mark, 0) + 1
    return found


def pulls_waiting(routine, base):
    """What the line without a mark has besides its tasks: a pull request that no reviewer approved or that a check failed, and a red target branch."""
    policy, target = trust.policy_of(base), routine.get("target") or repositories.COLLECT
    for pull in trust.gh_all(base, "repos/{owner}/{repo}/pulls?state=open"):
        if trust.reviewable(pull, policy):
            review, checks = reviews.review_of(base, pull["head"]["sha"], policy)
            if review != "success" or checks == "failure":
                return True
    sha = common.sh("git", "rev-parse", "--verify", "--quiet", f"refs/remotes/origin/{target}", cwd=base, check=False)
    return bool(sha) and reviews.review_of(base, sha, policy)[1] == "failure"


def has_work(routine, line, base):
    """Whether a line starts. A session that was cut goes on in any case. Without an answer of GitHub the line starts,
    as a constellation without lines would: its agents then look for themselves."""
    if pause.on(routine["repo"]) or any((common.STATE / "resume" / f"{routine['repo']}-{common.slug(m.split(':')[0])}.json").exists() for m in line["agents"]):
        return True
    try:
        return bool(waiting(routine["repo"], routine["url"], base).get(line["mark"])) or not line["mark"] and pulls_waiting(routine, base)
    except (*remote.FAULTS, AttributeError, github_app.AppError):
        return True


def parts_of(routine):
    """What one pass runs, in order: [(line or None, its agents, those that run again)]."""
    everybody = routines.members(routine)
    if not routine.get("lines"):
        return [(None, everybody, [step for step in everybody if step["agent"] in routine.get("loop", [])])]
    steps = dict(zip(routine["agents"], everybody))
    out = [(None, [steps[m] for m in routine["first"]], [])] if routine["first"] else []
    for line in routine["lines"]:
        own = [dict(steps[m], mark=line["mark"]) for m in line["agents"]]
        out.append((line, own, own if len(own) > 1 else []))
    return out
