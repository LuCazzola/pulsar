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

from . import core
from . import about, state, talks
from . import ask as asks
from .statebox import BoxError

LARGEST = 20_000  # bytes of one request
HOURS_VALID = 24
RESULTS_KEPT = 50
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
TALK = matching(UUID.pattern)
AGENT_SET = {"harness": NAME, "model": matching(r"[A-Za-z0-9][\w.:/\[\]-]{0,80}"), "effort": matching(r"[a-z]{1,12}"),
             "method": matching(r"[A-Za-z0-9][\w-]{0,60}"), "max_minutes": number(5, 24 * 60), "max_tasks": number(1, 100)}
CONSTELLATION_SET = {"on": lambda v: type(v) is bool, "schedule": lambda v: isinstance(v, str) and bool(re.fullmatch(r"([\w*][\w*:,.~/ -]{0,79})?", v))}
SET = {**AGENT_SET, **CONSTELLATION_SET}
SHAPES = {
    "pause": {}, "resume": {},
    "answer": {"ask": matching(r"(issue|merge)-[1-9]\d{0,8}"), "value": text(4000)},
    "set": {"constellation": NAME, "agent": or_none(NAME), "key": lambda v: isinstance(v, str) and v in SET, "value": lambda v: True},
    "run-once": {"constellation": NAME},
    "restless": {"constellation": NAME, "hours": number(1, 168), "prefer": or_none(ISSUE)},
    "stop": {"constellation": NAME},
    "milestone-due": {"number": ISSUE, "due": a_day},
    "talk-start": {"talk": TALK, "about": lambda v: v == "new" or ISSUE(v) or matching(r"[1-9]\d{0,8}")(v), "wish": text(2000)},
    "talk-answer": {"talk": TALK, "count": number(0, 1000), "value": text(4000)},
    "talk-create": {"talk": TALK}, "talk-cancel": {"talk": TALK},
    "ask-about": {"item": matching(r"(issue|pull)-[1-9]\d{0,8}"), "text": text(4000), "at": or_none(lambda v: type(v) in (int, float) and 0 <= v <= 86400)},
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
    except ValueError:
        raise No("The request is not readable JSON.") from None
    if not isinstance(given, dict) or type(given.get("v")) is not int or given["v"] != 1:
        raise No("The request is not of version 1.")
    if given.get("id") != name:
        raise No("The request's id is not the name of its file.")
    shape = SHAPES.get(given.get("do")) if isinstance(given.get("do"), str) else None
    if shape is None:
        raise No("Pulsar does not know this request.")
    wanted = {"v", "id", "made", "do"} | shape.keys()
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
    """Look at each request under `prefix`. Yields (path, id, request or None, login, why not).
    A request whose push GitHub does not name yet is left out: a later look takes it, for as long as it is valid."""
    found = [p for p in files if p.startswith(prefix)]
    if not found:
        return
    now = dt.datetime.now(dt.timezone.utc)
    commits = {path: box.added_by(head, path, files[path]) if files[path] else "" for path in found}
    pushes = box.pushes({c for c in commits.values() if c}, state.utc(now - dt.timedelta(hours=HOURS_VALID + 1)))
    rows = []

    def made_at(path, pushed):
        """The page's own time, which orders its requests; the push's when it has none."""
        try:
            return moment(json.loads(box.read(files[path])).get("made")) or pushed
        except (ValueError, AttributeError, BoxError):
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
            if core.standing(user, policy) not in core.MAY["control"]:
                raise No("The request was not sent by a person who is trusted in this repository.")
            if box.size(files[path]) > LARGEST:
                raise No("The request is too long.")
            given = read_shape(box.read(files[path]), name)
            check_age(given, pushed, now)
        except No as why:
            yield path, name, None, "", str(why)
            continue
        yield path, name, given, user["login"], ""


# --- the actions ------------------------------------------------------------

class Actions:
    """Each action calls the function of the command that a person would type."""

    def __init__(self, repo, url, login, policy):
        self.repo, self.url, self.login, self.policy = repo, url, login, policy
        self.github = False  # whether GitHub's part of the state changed

    def base(self):
        return core.STATE / "repos" / self.repo / "base"

    def constellation(self, name):
        path = core.routine_path(f"{self.repo}-{name}")
        routine = json.loads(path.read_text()) if path.is_file() else {}
        if not routine.get("constellation"):
            raise No(f"There is no constellation {name} here.")
        return routine

    def pause(self, _):
        core.cmd_pause(argparse.Namespace(command="pause", repo=self.repo))
        return "Paused. A session that runs now ends its work."

    def resume(self, _):
        core.cmd_pause(argparse.Namespace(command="resume", repo=self.repo))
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
        core.set_local(argparse.Namespace(repo=self.repo, setting=name(setting), unset=False,
                                          value={True: "on", False: "off"}[value] if key == "on" else str(value)))
        if key == "on":
            return f"{given['constellation']} is {'on' if value else 'off'}."
        return f"{name(key)} is {value or 'empty: it starts by hand only'}."

    def agent_now(self, given):
        """The agent as this constellation runs it now."""
        for step in core.members(self.constellation(given["constellation"])):
            if core.slug(step["agent"]) == given["agent"]:
                return core.in_constellation(step, given["constellation"])
        raise No(f"{given['constellation']} does not run an agent {given['agent']}.")

    def offers(self, harness):
        found = next((a for a in state.available(self.repo)["agents"] if a["id"] == harness), None)
        if not found or not found["ready"]:
            raise No(f"{harness} is not ready on this computer" + (f": {found['why_not']}" if found and found["why_not"] else "") + ".")
        return [m["id"] for m in found["models"]], found["efforts"]

    def offered(self, given, key, value):
        models, efforts = self.offers(self.agent_now(given).get("harness") or core.connectors.DEFAULT_AGENT)
        if value not in (models if key == "model" else efforts):
            raise No(f"This computer does not offer the {key} {value}.")

    def harness(self, given, name):
        """Another coding agent. `pulsar set` gives it a model and an effort that it has, in the same step."""
        self.offers(given["value"])
        before = self.agent_now(given)
        core.set_local(argparse.Namespace(repo=self.repo, setting=name("harness"), unset=False, value=given["value"]))
        now = self.agent_now(given)
        said = [f"{key} {now[key]}" for key in ("model", "effort") if now.get(key) and now.get(key) != before.get(key)]
        return f"{name('harness')} is {given['value']}" + (f", now with {' and '.join(said)}" if said else "") + "."

    def startable(self, given):
        routine = self.constellation(given["constellation"])
        if core.pause_flag(self.repo).exists():
            raise No("Pulsar is paused here. Resume it first.")
        if core.active_now(routine):
            raise No(f"{given['constellation']} runs already.")
        return routine

    def run_once(self, given):
        core.start_apart(f"once-{self.startable(given)['id']}", "run", f"{self.repo}-{given['constellation']}")
        return f"{given['constellation']} starts now."

    def restless(self, given):
        routine, prefer = self.startable(given), []
        if given["prefer"]:
            prefer = ["--prefer=" + core.gh(self.base(), f"repos/{{owner}}/{{repo}}/milestones/{given['prefer']}")["title"]]
        core.start_apart(f"restless-{routine['id']}", "restless", given["constellation"], "--repo", self.repo, "--hours", str(given["hours"]), *prefer)
        return f"{given['constellation']} runs for {given['hours']} hours."

    def stop(self, given):
        if not core.stop_constellation(self.constellation(given["constellation"])):
            raise No(f"{given['constellation']} does not run now.")
        return f"{given['constellation']} stops after its present session."

    def milestone_due(self, given):
        core.milestone_due(self.base(), given["number"], given["due"])
        self.github = True
        return f"The milestone is due on {given['due']}." if given["due"] else "The milestone has no due date now."

    def answer(self, given):
        kind, _, n = given["ask"].partition("-")
        self.github = True
        if kind == "merge":
            return self.merge(n, given["value"])
        issue, base = core.gh(self.base(), f"repos/{{owner}}/{{repo}}/issues/{n}"), self.base()
        human = state.labels_at(base)["ready-for-human"]
        if issue.get("state") != "open" or human not in [label["name"] for label in issue.get("labels", [])]:
            raise No(f"#{n} does not wait for an answer any more.")
        if not asks.waiting_ask(issue, core.gh_all(base, f"repos/{{owner}}/{{repo}}/issues/{n}/comments"), self.policy):
            raise No(f"#{n} has an answer already.")
        asks.post_answer(base, n, given["value"].strip(), self.login, self.policy)
        state.save(state.folder(self.repo) / "planner.json", {"since": dt.datetime.now().timestamp()})
        return f"Your answer is on #{n}. " + self.soon()

    def ask_about(self, given):
        """The person's question about something in the report, as a comment there. An agent replies."""
        kind, _, n = given["item"].partition("-")
        about_it = core.gh(self.base(), f"repos/{{owner}}/{{repo}}/{'pulls' if kind == 'pull' else 'issues'}/{n}")
        ours = core.pull_kind(about_it, self.policy) == "agent" if kind == "pull" else core.may(about_it.get("user"), self.policy, "queue")
        if not ours:
            raise No(f"#{n} is not the agents' work.")
        asks.post_as_person(self.base(), n, about.question_text(given["text"].strip(), given["at"], self.login), self.policy)
        about.note(self.repo, int(n), True, dt.datetime.now().timestamp())
        state.save(state.folder(self.repo) / "planner.json", {"since": dt.datetime.now().timestamp()})
        self.github = True
        return f"Your question is on #{n}. " + self.soon()

    def soon(self):
        return "The planner takes it when you resume pulsar." if core.pause_flag(self.repo).exists() else "The planner takes it in a few minutes."

    def merge(self, n, value):
        """Approve and merge the agents' collection pull request, at the commit the person saw."""
        if value == "no":
            declined = state.folder(self.repo) / "declined.json"
            pull = core.gh(self.base(), f"repos/{{owner}}/{{repo}}/pulls/{n}")
            state.save(declined, {**state.load(declined, {}), n: pull["head"]["sha"]})
            return f"#{n} stays open. Pulsar asks again when it has new work."
        if not re.fullmatch(r"[0-9a-f]{40}", value):
            raise No("This question takes a commit or no.")
        core.base_clone(self.repo, self.url)
        listed = next((p for p in state.collection_pulls(self.base(), self.policy) if p["number"] == int(n)), None)
        if not listed:
            raise No(f"#{n} is not an open pull request of the agents' work into the default branch.")
        if listed["head"]["sha"] != value:
            raise No(f"#{n} has new commits since the page showed it, so nothing was merged. Look at it again.")
        checks = core.review_of(self.base(), value)[1]
        if checks != "success":
            raise No(f"The checks of #{n} {'did not pass' if checks == 'failure' else 'still run'}, so nothing was merged.")
        core.approve_pull(self.base(), int(n), value, f"Approved by {self.login} on pulsar's control page")
        core.gh(self.base(), f"repos/{{owner}}/{{repo}}/pulls/{n}/merge", "PUT", {"merge_method": "merge", "sha": value})
        return f"#{n} is merged."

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
            return True, getattr(actions, given["do"].replace("-", "_"))(given)
    except (No, talks.No) as why:
        return False, str(why)
    except SystemExit as stop:
        return False, state.line_of(str(stop.code).removeprefix("pulsar: "), 300)
    except Exception as error:  # noqa: BLE001 - told to the person
        return False, "It did not work: " + state.line_of(str(error) or type(error).__name__, 250)


def handle(box, repo, url, full, head, files, policy):
    """Run each request of one repository that waits. Returns ([paths to delete], whether GitHub's
    part changed). An id is written down before it runs: a crash never runs it twice."""
    where = state.folder(repo)
    seen, results = state.load(where / "seen.json", {}), state.load(where / "results.json", [])
    gone, github = [], False
    old = dt.datetime.now().timestamp() - 3 * 86400
    seen = {k: v for k, v in seen.items() if v["at"] > old}

    def tell(name, ok, said):
        results.append({"id": name, "ok": ok, "text": said})
        state.save(where / "results.json", results[-RESULTS_KEPT:])

    for path, name, given, login, why in waiting(box, head, files, f"{full}/requests/", policy):
        gone.append(path)
        if not name:
            continue
        if name in seen:
            if not seen[name]["done"]:
                tell(name, False, "The computer stopped during this request. Look at the state before you send it again.")
        elif not given:
            tell(name, False, why)
        else:
            seen[name] = {"at": dt.datetime.now().timestamp(), "done": False}
            state.save(where / "seen.json", seen)
            actions = Actions(repo, url, login, policy)
            tell(name, *act(actions, given))
            github = github or actions.github
        seen[name] = {"at": dt.datetime.now().timestamp(), "done": True}
        state.save(where / "seen.json", seen)
    return gone, github


__all__ = ["BoxError", "handle"]
