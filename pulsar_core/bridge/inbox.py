"""Requests of the control page: a fixed list, checked key by key, each run once.

A request can ask only for what is in `SHAPES`. Nothing in it is a command, a path or a setting's
name that is not in a list here. Who asked comes from GitHub's record of pushes, never from the
request or from the commit's author."""
import argparse
import contextlib
import datetime as dt
import io
import json
import re

from .. import (
    common, connectors, constellations, files, history, lines, milestones, names, pause, repositories, routines, settings, states,
    stopping, trust,
)
from ..jobs import asked as job_asked, store as jobs
from . import about, ask, folder, job_talks, load, save, signin, state, talks, trouble, utc
from .plain import line_of
from .statebox import BoxError

LARGEST = 20_000  # bytes of one request
HOURS_VALID = 24
RESTLESS_HOURS = 7 * 24  # the longest restless run that the page can start
RESULTS_KEPT, LOG_KEPT = 50, 1000  # of the requests: on the page, and on this computer
REFUSED_KEPT, REFUSED_LOG_KEPT = 10, 100  # of the files that were no request, beside those: they push none of them out
REFUSED_DAYS = 3
UUID = re.compile(r"[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}")


class No(Exception):
    """Why a request is not done, for the person."""


# --- the shape of a request -------------------------------------------------
def text(most, least=1):
    return lambda v: isinstance(v, str) and least <= len(v.strip()) and len(v) <= most and not re.search(r"[\x00-\x08\x0b-\x1f\x7f]", v)


def number(low, high):
    return lambda v: type(v) is int and low <= v <= high


def matching(pattern):
    return lambda v: isinstance(v, str) and bool(re.fullmatch(pattern, v))


def a_day(v):
    try:
        return v == "" or bool(isinstance(v, str) and re.fullmatch(r"\d{4}-\d\d-\d\d", v) and dt.date.fromisoformat(v))
    except ValueError:
        return False


def or_none(check):
    return lambda v: v is None or check(v)


NAME, ISSUE = matching(r"[a-z0-9][a-z0-9-]{0,80}"), number(1, 10**9)
AGENTS = lambda v: isinstance(v, list) and len(v) <= 12 and all(map(NAME, v)) and len(set(v)) == len(v)  # noqa: E731
TALK, JOB = matching(UUID.pattern), matching(r"j[0-9a-f]{8}")
AGENT_SET = {"harness": NAME, "model": matching(r"[A-Za-z0-9][\w.:/\[\]-]{0,80}"), "effort": matching(r"[a-z]{1,12}"),
             "method": matching(r"[A-Za-z0-9][\w-]{0,60}"), "max_minutes": number(5, 24 * 60), "max_tasks": number(1, 100)}
SCHEDULE = matching(r"([\w*][\w*:,.~/ -]{0,79})?")
CONSTELLATION_SET = {"on": lambda v: type(v) is bool, "schedule": SCHEDULE}
SET = {**AGENT_SET, **CONSTELLATION_SET}
SHAPES = {
    "pause": {}, "resume": {},
    "answer": {"ask": matching(r"(issue|merge)-[1-9]\d{0,8}"), "value": text(4000), "head": matching(r"[0-9a-f]{40,64}")},  # `head`: what the person saw
    "set": {"constellation": NAME, "agent": or_none(NAME), "key": lambda v: isinstance(v, str) and v in SET, "value": lambda v: True},
    "run-once": {"constellation": NAME},
    "restless": {"constellation": NAME, "until": lambda v: moment(v) is not None, "prefer": lambda v: v is None or isinstance(v, str) and f"*{v}" in milestones.ORDERS or ISSUE(v)},
    "stop": {"constellation": NAME}, "stop-round": {"constellation": NAME}, "stop-undo": {"constellation": NAME},
    "constellation-add": {"constellation": matching(r"[a-z0-9][a-z0-9-]{0,39}"), "does": text(200, 0), "schedule": SCHEDULE, "agents": lambda v: bool(v) and AGENTS(v)},
    "constellation-agents": {"constellation": NAME, "agents": lambda v: AGENTS(v)},
    "constellation-remove": {"constellation": NAME}, "constellation-back": {"constellation": NAME},
    "task-line": {"number": ISSUE, "mark": matching(r"([a-z0-9][a-z0-9-]{0,39})?")},
    "rank": {"order": lambda v: isinstance(v, list) and 0 < len(v) <= 100 and all(isinstance(g, list) and g and all(map(ISSUE, g)) for g in v)
             and len(all_ := [n for g in v for n in g]) == len(set(all_))},
    "milestone-close": {"number": ISSUE},
    "milestone-due": {"number": ISSUE, "due": a_day},
    "talk-start": {"talk": TALK, "about": lambda v: v == "new" or ISSUE(v) or matching(r"[1-9]\d{0,8}")(v), "wish": text(2000)},
    "talk-answer": {"talk": TALK, "count": number(0, 1000), "value": text(4000)},
    "talk-create": {"talk": TALK}, "talk-cancel": {"talk": TALK},
    "ask-about": {"item": matching(r"(issue|pull)-[1-9]\d{0,8}"), "text": text(4000), "at": or_none(lambda v: type(v) in (int, float) and 0 <= v <= 86400)},
    "job-stop": {"job": JOB}, "job-ask": {"job": JOB, "text": text(2000)},
}


def twice(pairs):
    found = dict(pairs)
    if len(found) != len(pairs):
        raise ValueError("a key is there twice")
    return found


def read_shape(data, name):
    """The request in `data`, or No with what is wrong with it."""
    try:
        given = json.loads(data.decode(), object_pairs_hook=twice)
        json.dumps(given, ensure_ascii=False).encode()  # half a sign of UTF-16 can be written in JSON, and saved nowhere
    except (ValueError, RecursionError):
        raise No("The request is not readable JSON.") from None
    if not isinstance(given, dict) or type(given.get("v")) is not int or given["v"] != 1:
        raise No("The request is not of version 1.")
    if given.get("id") != name:
        raise No("The request's id is not the name of its file.")
    shape = SHAPES.get(given.get("do")) if isinstance(given.get("do"), str) else None
    if shape is None:
        raise No("Pulsar does not know this request.")
    wanted = {"v", "id", "made", "do"} | shape.keys()
    if given.keys() < wanted:
        raise No("The page is older than pulsar on this computer. Load the page again, then send it once more.")
    if given.keys() != wanted:
        odd = sorted(given.keys() ^ wanted)[0]
        raise No(f"The request has the wrong keys: {str(odd)[:40]}.")
    wrong = next((key for key, check in shape.items() if not check(given[key])), None)
    if wrong is None and given["do"] == "set":
        fits = AGENT_SET if given["agent"] else CONSTELLATION_SET
        wrong = "key" if given["key"] not in fits else "value" if not fits[given["key"]](given["value"]) else None
    if wrong:
        raise No(f"The request's {wrong} is not valid.")
    return given


def moment(text):
    try:
        found = dt.datetime.fromisoformat(text)
        return found if found.tzinfo else None
    except (TypeError, ValueError):
        return None


def check_age(given, pushed, now):
    """Both times count: GitHub's, of the push, and the page's, so an old request that somebody
    sends again stays old."""
    made = moment(given["made"])
    if made is None:
        raise No("The request has no valid time.")
    if now - min(made, pushed) > dt.timedelta(hours=HOURS_VALID):
        raise No("The request is older than 24 hours, so it was dropped. Send it again.")
    if made - now > dt.timedelta(minutes=15):
        raise No("The request comes from the future: check the clock of the phone or of the computer.")


# --- from the state repository ----------------------------------------------
def waiting(box, head, files, prefix, policy):
    """Look at each request under `prefix`. Yields (path, id, request or None, login or "", why not).
    A request whose push GitHub does not name yet is left out: a later look takes it, for as long as it is valid."""
    found = [p for p in files if p.startswith(prefix)]
    if not found:
        return
    now = dt.datetime.now(dt.timezone.utc)
    commits = {path: box.added_by(head, path, files[path]) if files[path] else "" for path in found}
    pushes = box.pushes({c for c in commits.values() if c}, utc(now - dt.timedelta(hours=HOURS_VALID + 1)))
    rows = []

    def made_at(path, pushed):
        """The page's own time, which orders its requests; the push's when it has none."""
        try:
            return box.size(files[path]) <= LARGEST and moment(json.loads(box.read(files[path])).get("made")) or pushed
        except (ValueError, AttributeError, RecursionError, BoxError):
            return pushed

    for path in found:
        commit = commits[path]
        user, stamp = pushes.get(commit, ({}, ""))
        pushed = moment(stamp) or now
        rows.append((made_at(path, pushed), pushed, path, commit, user, stamp))
    for _, pushed, path, commit, user, stamp in sorted(rows, key=lambda r: r[:3]):
        name = path.removeprefix(prefix).removesuffix(".json")
        if not UUID.fullmatch(name) or not path.endswith(".json"):
            yield path, "", None, "", "Its name is not an id."
            continue
        if commit and not stamp:
            made = moment(box.out("log", "-1", "--format=%cI", commit))
            if made and now - made < dt.timedelta(hours=HOURS_VALID):
                continue
            yield path, name, None, "", "GitHub did not say for 24 hours who sent this request, so it was dropped. Send it again."
            continue
        try:
            if not commit:
                raise No("The request did not come alone in one commit, so nobody can say who sent it.")
            if not trust.may(user, policy, "control"):
                raise No("The request was not sent by a person who may control pulsar here. The owner names such a person in `[trust] control` of config.toml.")
            if box.size(files[path]) > LARGEST:
                raise No("The request is too long.")
            given = read_shape(box.read(files[path]), name)
            check_age(given, pushed, now)
        except No as why:
            yield path, name, None, user.get("login") or "", str(why)
            continue
        except Exception:  # noqa: BLE001 - it goes away like any other: one that stays would stop all that come after it
            yield path, name, None, user.get("login") or "", "The request could not be read."
            continue
        yield path, name, given, user["login"], ""


# --- the actions ------------------------------------------------------------
class Actions:
    """Each action calls the function of the command that a person would type."""

    def __init__(self, repo, login, policy):
        self.repo, self.login, self.policy = repo, login, policy
        self.github = False  # whether GitHub's part of the state changed

    def base(self):
        return common.STATE / "repos" / self.repo / "base"

    def there(self):
        return [*(common.slug(r["constellation"]) for r in routines.all_routines(self.repo) if r.get("constellation")), *constellations.constellations_removed(self.repo)]

    def constellation(self, name):
        path = routines.routine_path(f"{self.repo}-{name}")
        routine = json.loads(path.read_text()) if path.is_file() else {}
        if not routine.get("constellation"):
            raise No(f"There is no constellation {name} here.")
        return routine

    def pause(self, _):
        pause.put(self.repo)
        return "Paused. A session that runs now ends its work."

    def resume(self, _):
        if why := pause.lift(self.repo):  # who has the page's token is not known to be the person
            raise No(f"Pulsar itself stopped here: {why}")
        return "Resumed."

    def set(self, given):
        self.constellation(given["constellation"])
        key, value, where = given["key"], given["value"], [given["constellation"], given["agent"]]
        name = lambda k: ".".join([part for part in where if part] + [k])  # noqa: E731
        if key == "harness":
            return self.harness(given, name)
        if key == "model" or key == "effort":
            self.offered(given, key, value)
        setting = "enabled" if key == "on" else key
        settings.set_local(argparse.Namespace(repo=self.repo, setting=name(setting), unset=False,
                                          value={True: "on", False: "off"}[value] if key == "on" else str(value)))
        if key == "on":
            return f"{given['constellation']} is {'on' if value else 'off'}."
        return f"{name(key)} is {value or 'empty: it starts by hand only'}."

    def agent_now(self, given):
        """The agent as this constellation runs it now."""
        for step in routines.members(self.constellation(given["constellation"])):
            if common.slug(step["agent"]) == given["agent"]:
                return routines.in_constellation(step, given["constellation"])
        raise No(f"{given['constellation']} does not run an agent {given['agent']}.")

    def offers(self, harness):
        found = next((a for a in state.available(self.repo)["agents"] if a["id"] == harness), None)
        if not found or not found["ready"]:
            raise No(f"{harness} is not ready on this computer" + (f": {found['why_not']}" if found and found["why_not"] else "") + ".")
        return [m["id"] for m in found["models"]], found["efforts"]

    def offered(self, given, key, value):
        models, efforts = self.offers(self.agent_now(given).get("harness") or connectors.DEFAULT_AGENT)
        if value not in (models if key == "model" else efforts):
            raise No(f"This computer does not offer the {key} {value}.")

    def harness(self, given, name):
        """Another coding agent. `pulsar set` gives it a model and an effort that it has, in the same step."""
        self.offers(given["value"])
        before = self.agent_now(given)
        settings.set_local(argparse.Namespace(repo=self.repo, setting=name("harness"), unset=False, value=given["value"]))
        now = self.agent_now(given)
        said = [f"{key} {now[key]}" for key in ("model", "effort") if now.get(key) and now.get(key) != before.get(key)]
        return f"{name('harness')} is {given['value']}" + (f", now with {' and '.join(said)}" if said else "") + "."

    def startable(self, given):
        routine = self.constellation(given["constellation"])
        if pause.on(self.repo):
            raise No("Pulsar is paused here. Resume it first.")
        if history.active_now(routine):
            raise No(f"{given['constellation']} runs already.")
        return routine

    def run_once(self, given):
        routines.start_apart(f"once-{self.startable(given)['id']}", "run", f"{self.repo}-{given['constellation']}")
        return f"{given['constellation']} starts now."

    def restless(self, given):
        routine, prefer = self.startable(given), []
        until = moment(given["until"])
        hours = (until - dt.datetime.now(dt.timezone.utc)).total_seconds() / 3600
        if not 0 < hours <= RESTLESS_HOURS:
            raise No("That end is over already. Choose a later one." if hours <= 0 else f"A restless run ends within {RESTLESS_HOURS // 24} days. Choose an earlier end.")
        if isinstance(given["prefer"], str):
            prefer = [f"--prefer=*{given['prefer']}"]
        elif given["prefer"]:
            prefer = ["--prefer=" + repositories.gh(self.base(), f"repos/{{owner}}/{{repo}}/milestones/{given['prefer']}")["title"]]
        routines.start_apart(f"restless-{routine['id']}", "restless", given["constellation"], "--repo", self.repo, "--hours", f"{hours:.3f}", *prefer)
        return f"{given['constellation']} runs until {until.astimezone():%d %B, %H:%M}."

    def stop(self, given, after="session"):
        return self.told(*stopping.stop(self.constellation(given["constellation"]), after))

    def stop_round(self, given):
        return self.stop(given, "round")

    def stop_undo(self, given):
        return self.told(*stopping.undo(self.constellation(given["constellation"])))

    @staticmethod
    def told(done, said):
        if not done:
            raise No(said)
        return said

    def constellation_add(self, given):
        constellations.change_constellations(self.repo, "add", given["constellation"], given["agents"], given["does"].strip(), given["schedule"])
        return f"{given['constellation']} is there, on this computer."

    def constellation_agents(self, given):
        """Other agents, or another order. With no agent, the repository's again."""
        constellations.change_constellations(self.repo, "agents", given["constellation"], given["agents"])
        return f"{given['constellation']} has its new agents from its next pass."

    def constellation_remove(self, given):
        constellations.change_constellations(self.repo, "remove", given["constellation"])
        return f"{given['constellation']} is removed on this computer."

    def constellation_back(self, given):
        constellations.change_constellations(self.repo, "back", given["constellation"])
        return f"{given['constellation']} is back."

    def rank(self, given):
        milestones.set_ranks(self.base(), given["order"])
        self.github = True
        return "The ranking is saved. The agents follow it from their next session."

    def task_line(self, given):
        """A task goes to another line: another label on its issue."""
        try:
            lines.move(self.repo, self.base(), given["number"], given["mark"])
        except ValueError as why:
            raise No(f"{str(why)[:1].upper()}{str(why)[1:]}.") from None
        self.github = True
        return f"#{given['number']} is on the other line now."

    def milestone_close(self, given):
        moved = milestones.close_milestone(self.base(), given["number"])
        self.github = True
        return "The milestone is closed." + (f" Its {moved} open task{'s' * (moved > 1)} went to {states.BUCKET}." if moved else "")

    def milestone_due(self, given):
        milestones.milestone_due(self.base(), given["number"], given["due"])
        self.github = True
        return f"The milestone is due on {given['due']}." if given["due"] else "The milestone has no due date now."

    def answer(self, given):
        kind, _, n = given["ask"].partition("-")
        self.github = True
        if kind == "merge":
            return self.merge(n, given["value"], given["head"])
        issue, base = repositories.gh(self.base(), f"repos/{{owner}}/{{repo}}/issues/{n}"), self.base()
        human = lines.labels_at(base)["ready-for-human"]
        if issue.get("state") != "open" or human not in [label["name"] for label in issue.get("labels", [])]:
            raise No(f"#{n} does not wait for an answer any more.")
        if trust.changed_by(lambda *a: repositories.gh(base, *a), issue, self.policy)[0]:
            raise No(f"Somebody who is not trusted changed #{n}. Read it on GitHub.")
        now = ask.waiting_ask(state.shown_issue(issue, self.policy), trust.comments_of(base, n), self.policy)
        if not now:
            raise No(f"#{n} has an answer already.")
        if ask.sum_of(now) != given["head"]:
            raise No(f"The question on #{n} changed after you saw it, so your answer was not given. Read it again.")
        ask.post_answer(base, n, given["value"].strip(), self.login, self.policy)
        return f"Your answer is on #{n}. " + self.planner_soon()

    def ask_about(self, given):
        """The person's question about something in the report, as a comment there. An agent replies."""
        kind, _, n = given["item"].partition("-")
        about_it = repositories.gh(self.base(), f"repos/{{owner}}/{{repo}}/{'pulls' if kind == 'pull' else 'issues'}/{n}")
        ours = trust.pull_kind(about_it, self.policy) == "agent" if kind == "pull" else trust.may(about_it.get("user"), self.policy, "queue")
        if not ours:
            raise No(f"#{n} is not the agents' work.")
        ask.post_as_person(self.base(), n, about.question_text(given["text"].strip(), given["at"], self.login), self.policy)
        about.note(self.repo, int(n), True, dt.datetime.now().timestamp())
        self.github = True
        return f"Your question is on #{n}. " + self.planner_soon()

    def planner_soon(self):
        """The planner takes the person's words, when `page.planner_soon` can start it."""
        save(folder(self.repo) / "planner.json", {"since": dt.datetime.now().timestamp()})
        return "The planner takes it when you resume pulsar." if pause.on(self.repo) else "The planner takes it in a few minutes."

    def merge(self, n, value, head):
        """A no is kept until there is new work. A yes is never taken from the page: what reaches the
        default branch is merged by the person, on GitHub, with the person's own login there."""
        if value != "no":
            raise No(f"Pulsar never merges into the default branch. Open #{n} on GitHub and merge it there.")
        declined = folder(self.repo) / "declined.json"
        pull = repositories.gh(self.base(), f"repos/{{owner}}/{{repo}}/pulls/{n}")
        if pull["head"]["sha"] != head:
            raise No(f"#{n} has newer work than you saw. Look at it again.")
        save(declined, {**load(declined, {}), n: pull["head"]["sha"]})
        return f"#{n} stays open. Pulsar asks again when it has new work."

    def job(self, given):
        """The job that a request names: one of this project, on this computer."""
        found = jobs.load(given["job"])
        if not found or found["repo"] != self.repo:
            raise No("This computer has no such job of this project.")
        return found

    def job_stop(self, given):
        """As `pulsar job stop`: no agent takes part, and it works in a pause too."""
        return job_asked.stop(self.job(given), "the person stopped it on the page") + "."

    def job_ask(self, given):
        return job_talks.ask(self.repo, self.job(given), given["text"].strip())

    def talk_start(self, given):
        return talks.start(self.repo, given["talk"], str(given["about"]), given["wish"].strip())

    def talk_answer(self, given):
        return talks.answer(self.repo, given["talk"], given["count"], given["value"].strip())

    def talk_create(self, given):
        self.github = True
        return talks.create(self.repo, self.base(), given["talk"])

    def talk_cancel(self, given):
        return talks.cancel(self.repo, given["talk"])


def act(actions, given):
    """(ok, one sentence) of a request. Whatever goes wrong is an answer, never a crash."""
    try:
        with contextlib.redirect_stdout(io.StringIO()):
            if given.get("constellation") and given["do"] != "constellation-add":  # a page from before the new names
                given = dict(given, constellation=names.among(given["constellation"], actions.there()))
            return True, getattr(actions, given["do"].replace("-", "_"))(given)
    except (No, talks.No) as why:
        return False, str(why)
    except SystemExit as stop:
        return False, line_of(str(stop.code).removeprefix("pulsar: "), 300)
    except Exception as error:  # noqa: BLE001 - told to the person
        return False, "It did not work: " + line_of(str(error) or type(error).__name__, 250)


def log_file(repo):
    return folder(repo) / "requests.log"


def note_request(repo, one):
    """One line for each request, kept on this computer: who has the page's token cannot change it."""
    path = log_file(repo)
    lines = path.read_text().splitlines() if path.exists() else []
    lines.append("  ".join([one["when"], one["by"] or "nobody", one["do"] or "unknown", "done" if one["ok"] else "refused", line_of(one["text"], 200)]))
    files.write_whole(path, "\n".join(newest(lines, lambda line: line.split("  ")[2:3] != ["unknown"], LOG_KEPT, REFUSED_LOG_KEPT)) + "\n")


def newest(rows, real, most, most_others):
    """The last rows: `most` of the real requests, and `most_others` of the rest, in their order."""
    kinds = [bool(real(row)) for row in rows]
    return [row for n, row in enumerate(rows) if kinds[n:].count(kinds[n]) <= (most if kinds[n] else most_others)]


def last_requests(repo, most=10):
    """The last lines of that log, for `pulsar status`."""
    try:
        return log_file(repo).read_text().splitlines()[-most:]
    except OSError:
        return []


def rows_of(path):
    """The results that are kept, also those of an older pulsar, which has fewer keys. What is no row is left out."""
    found = load(path, [])
    return [row for row in found if isinstance(row, dict)] if isinstance(found, list) else []


def is_request(row):
    """Whether a result is of a request, and not of a file that was refused unread. A row from before 0.3.17 has no `do`."""
    return bool(row.get("do", "unknown"))


def handle(box, repo, place, head, files, policy):
    """Run each request of one repository that waits. Returns ([paths to delete], whether GitHub's
    part changed). An id is written down before it runs: a crash never runs it twice."""
    where = folder(repo)
    seen, results = load(where / "seen.json", {}), rows_of(where / "results.json")
    gone, github = [], False
    old = dt.datetime.now().timestamp() - 3 * 86400
    seen = {k: v for k, v in seen.items() if v["at"] > old}
    refused = []

    def result(path, name, ok, said, login, do=""):
        """`sum` is git's hash of the request's file. The page compares it with what it sent: somebody else can put
        another request in its place, under the same id."""
        results.append({"id": name, "ok": ok, "text": said, "when": utc(), "by": login, "do": do, "sum": files[path] or "-"})
        return results[-1]

    def keep(line):
        """Note what was done. A fault here holds up no request: this one is done, and the next one can be a pause."""
        for step in (lambda: note_request(repo, line), lambda: save(where / "results.json", newest(results, is_request, RESULTS_KEPT, REFUSED_KEPT))):
            try:
                step()
            except Exception as error:  # noqa: BLE001 - told to the person
                with contextlib.suppress(Exception):
                    trouble.note(repo, "results", f"A request was done, and its result could not be saved: {line_of(str(error), 120)}", REFUSED_DAYS)

    def tell(*one):
        keep(result(*one))

    for path, name, given, login, why in waiting(box, head, files, f"{place}/requests/", policy):
        gone.append(path)
        if name in seen:
            if not seen[name]["done"]:
                tell(path, name, False, "The computer stopped during this request. Look at the state before you send it again.", login, (given or {}).get("do", ""))
        elif not given:
            refused.append((path, name, why, login))
            continue
        else:
            seen[name] = {"at": dt.datetime.now().timestamp(), "done": False}
            save(where / "seen.json", seen)
            actions = Actions(repo, login, policy)
            tell(path, name, *act(actions, given), login, given["do"])
            github = github or actions.github
        seen[name] = {"at": dt.datetime.now().timestamp(), "done": True}
        save(where / "seen.json", seen)
    if refused:  # one line for all of them: a thousand files hide no request
        for path, name, why, login in [one for one in refused if one[1]][-REFUSED_KEPT:]:
            result(path, name, False, why, login)
        said = f"{len(refused)} files among the requests were refused, the first one because: {refused[0][2]}" if len(refused) > 1 else refused[0][2]
        keep({"when": utc(), "by": refused[0][3], "do": "", "ok": False, "text": said})
        trouble.note(repo, "refused", f"A request of this page was refused unread. {said} If you did not send it, delete the tokens of the page on GitHub: {signin.TOKENS}", REFUSED_DAYS)
        seen.update({name: {"at": dt.datetime.now().timestamp(), "done": True} for _, name, _, _ in refused if name})  # last: a stop before it tells them again
        save(where / "seen.json", seen)
    return gone, github
