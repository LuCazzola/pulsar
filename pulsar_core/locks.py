"""Who works on what, when several computers work on one project.

A lock is a reference on the project itself, `refs/pulsar/locks/<kind>-<id>`: one for an issue, for a
pull request under review, for the planning round. Each change of it is a push that names the value it
replaces, so GitHub lets one computer win and tells the others. It points at a commit with no files,
whose message says who holds it. The holder gives a new sign every few minutes. Nobody compares the
clocks of two computers: a lock is over when THIS computer saw the same sign for LEASE_SECONDS.
The runner does all of it with its own token. A session only asks the desk, or is told no."""
import contextlib
import json
import re
import tempfile
import time
import uuid

from . import common, github_app
from .bridge import load, save, trouble, utc
from .connectors import ConnectorError
from .remote import Declined, Hands, Moved, No, git

PLACE = "refs/pulsar/locks/"
SIGN_SECONDS, LEASE_SECONDS, LEFT_SECONDS = 5 * 60, 30 * 60, 3 * 86400  # a new sign; over after; swept away after
NAMES = ("Vega", "Rigel", "Altair", "Deneb", "Mira", "Capella", "Sirius", "Spica", "Antares", "Polaris", "Bellatrix", "Castor")
PLAIN = re.compile(r"[\w][\w .-]{0,39}")
FAULTS = (No, github_app.AppError, ConnectorError, RuntimeError, OSError, ValueError, KeyError, TypeError)


class Taken(No):
    """Another agent has it, here or on another computer."""


def this_computer(name=""):
    """{"id", "name"} of this computer. The person names it at `pulsar page`; until then it has a star's
    name. It is never the host name: people who read the project can read it."""
    file = common.STATE / "page/computer.json"
    known = load(file, {})
    if not known.get("id") or name:
        known = {"id": known.get("id") or uuid.uuid4().hex, "name": name or known.get("name", "")}
        file.parent.mkdir(parents=True, exist_ok=True)
        save(file, known)
    return {"id": known["id"], "chosen": bool(known.get("name")), "name": known.get("name") or NAMES[int(known["id"], 16) % len(NAMES)]}


@contextlib.contextmanager
def box():
    with tempfile.TemporaryDirectory(prefix="pulsar-locks-") as folder:
        git(folder, "init", "-q", "--bare")
        yield folder


def listed(repo, hands, folder):
    """{name: {"sha", "owner", "computer", "person", "age"}} of each lock. `age`: for how long this computer sees this same sign."""
    hands.remote(folder, "fetch", "-q", "--no-tags", spec=f"+{PLACE}*:{PLACE}*")
    file, now, found = common.STATE / "locks" / f"{repo}.seen.json", time.time(), {}
    seen = load(file, {})
    for line in git(folder, "for-each-ref", "--format=%(objectname) %(refname:lstrip=3) %(contents:subject)", PLACE).splitlines():
        sha, name, said = (*line.split(" ", 2), "")[:3]
        try:
            said = dict(json.loads(said))
        except (ValueError, TypeError):
            said = {}
        since = seen[name][1] if seen.get(name, [""])[0] == sha and seen[name][1] <= now else now
        found[name] = {"sha": sha, "owner": str(said.get("owner")), "age": now - since,
                       **{k: v if isinstance(v := said.get(k), str) and PLAIN.fullmatch(v) else "" for k in ("computer", "person")}}
    with contextlib.suppress(OSError):  # two runs write it at one moment: a time that is lost makes a lock last longer
        save(file, {name: [lock["sha"], now - lock["age"]] for name, lock in found.items()})
    return found


class Locks:
    """The locks of one agent on this computer. It runs once at a time, so a lock in its name is its own, also after a crash."""

    def __init__(self, routine):
        self.routine, self.repo, self.computer = routine, routine["repo"], this_computer()
        self.owner = f"{self.computer['id']}/{routine['id']}"
        self.mine, self.lost, self.signed = {}, set(), time.time()  # {name: the sign as it was given last}

    def hands(self):
        return Hands(self.routine)

    def held(self, hands):
        """{name: the computer} of what others work on now."""
        with box() as folder:
            return {n: self.whose(k) for n, k in listed(self.repo, hands, folder).items()
                    if k["owner"] != self.owner and k["age"] < LEASE_SECONDS}

    def whose(self, lock):
        """Who holds a lock, in words."""
        if lock["owner"].split("/")[0] == self.computer["id"]:
            return f"another agent of this computer ({common.slug(lock['owner'].split('/', 1)[-1])[:60]})"
        return "another computer" + (f" ({lock['computer']})" if lock["computer"] else "")

    def take(self, name, hands):
        """Take a lock or give a new sign of it. Raises No when it is another's, or was lost meanwhile."""
        with box() as folder:
            found = listed(self.repo, hands, folder).get(name)
            ours = found and found["owner"] == self.owner
            if name in self.lost or name in self.mine and not ours:
                self.lose(name)
                raise Taken(f"{said_of(name)} went to another agent, because this one gave no sign for a while. Leave it, and take the next one")
            if found and not ours and found["age"] < LEASE_SECONDS:
                raise Taken(f"{said_of(name)} is taken by {self.whose(found)}. Take the next one")
            try:
                self.sign(name, found["sha"] if found else "", hands, folder)
            except Moved:
                raise Taken(f"{said_of(name)} is taken by another agent at this moment. Take the next one") from None

    def sign(self, name, old, hands, folder):
        """The one change of a lock: from the value `old` ("": there is none) to a new sign of ours."""
        note = {"owner": self.owner, "computer": self.computer["name"], "at": utc(), "sign": uuid.uuid4().hex,
                "person": load(common.SECRETS / "page.json", {}).get("state_repo", "").split("/")[0]}
        sha = git(folder, "-c", "user.name=pulsar", "-c", "user.email=pulsar@localhost", "commit-tree", "-m", json.dumps(note),
                  git(folder, "hash-object", "-t", "tree", "-w", "/dev/null"))
        try:
            hands.push(folder, f"{sha}:{PLACE}{name}", old)
        except Declined as why:  # one computer alone works well without locks, so this stops nobody
            return trouble.note(self.repo, "locks", f"GitHub takes no locks here, so two computers can do one task twice. {why}")
        trouble.note(self.repo, "locks")
        self.mine[name] = sha

    def lose(self, name):
        self.lost.add(name)
        self.mine.pop(name, None)

    def renew(self):
        """A new sign of each lock when it is time. Without the network it is tried again: the lock is ours until another takes it."""
        if not self.mine or abs(time.time() - self.signed) < SIGN_SECONDS:
            return
        self.signed = time.time()
        with contextlib.suppress(*FAULTS), self.hands() as hands:
            for name in list(self.mine):
                with contextlib.suppress(*FAULTS):
                    self.take(name, hands)

    def free(self):
        """At the end of a session. What cannot be freed now is over after LEASE_SECONDS."""
        with contextlib.suppress(*FAULTS):
            if self.mine:
                with self.hands() as hands, box() as folder:
                    for name, sha in self.mine.items():
                        with contextlib.suppress(No):
                            hands.push(folder, f":{PLACE}{name}", sha)
        self.mine = {}

    def still(self, names):
        """Whether a cut session may go on: nobody took over what it worked on. Else its other locks are freed."""
        self.mine, self.signed = dict(names), 0
        self.renew()
        if self.lost:
            self.free()
        return not self.lost


def said_of(name):
    return "the planning round" if name == "plan-round" else "#" + name.split("-", 1)[-1]


def sweep(repo, hands):
    """Take away what a computer that never came back left."""
    with box() as folder:
        for name, lock in listed(repo, hands, folder).items():
            if lock["age"] > LEFT_SECONDS:
                with contextlib.suppress(No):
                    hands.push(folder, f":{PLACE}{name}", lock["sha"])


def workers(repo, url):
    """{lock: who holds it} for the page: a computer of this person by its name, another person's with the login."""
    me = load(common.SECRETS / "page.json", {}).get("state_repo", "").split("/")[0]
    with contextlib.suppress(*FAULTS), Locks({"id": "page", "repo": repo, "url": url, "can": "plan"}).hands() as hands, box() as folder:
        return {name: ", ".join(filter(None, [k["person"] if k["person"] != me else "", k["computer"]])) or "another computer"
                for name, k in listed(repo, hands, folder).items() if k["age"] < LEASE_SECONDS}
    return {}


def trial(repo, url):
    """(ok, item, detail) for `pulsar doctor`: one lock, taken and freed for real."""
    held, item = Locks({"id": "doctor", "repo": repo, "url": url, "can": "code"}), "two computers never take one task"
    name = f"doctor-{held.computer['id'][:8]}"
    try:
        with held.hands() as hands:
            held.take(name, hands)
    except FAULTS as error:
        return False, item, f"a lock could not be taken: {common.first_line(error)[:200]}"
    took = name in held.mine
    held.free()
    return took, item, "GitHub keeps a lock for each task" if took else "GitHub takes no locks here, so let one computer alone work on this repository"
