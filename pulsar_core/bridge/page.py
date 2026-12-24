"""The control page's loop on this computer (`pulsar page-look`, by a timer each minute), and its
setup (`pulsar page`)."""
import contextlib
import fcntl
import hashlib
import json
import os
import re
import sys
import time

from .. import (
    common, connectors, consent, files, github_app, history, locks, pause, repositories, routines, spend, terminal,
    trust,
)
from . import folder, inbox, load, save, show, signin, site, state, statebox, talks, trouble, utc
from ..connectors import ConnectorError
from .plain import plain_text, why_of
from .statebox import BoxError, Moved, StateBox, agents_reach, ask_github, damaged, page_on, page_setup, setup_file

ALIVE_SECONDS = 8 * 60       # state.json is written again after this time, changed or not: the page shows the last sign of life
TALK_SECONDS = float(os.environ.get("PULSAR_TALK_LOOK") or 5)
PLANNER_QUIET = float(os.environ.get("PULSAR_PLANNER_QUIET") or 60)  # several answers in a row start one planner
SEND_BYTES = 24_000_000  # of new pictures in one commit, so that a slow line does not hold the state up
TIMER = "page"
LOOK_HOURS = 6  # one look at most, with the interview in it: then the timer starts a new one
STATE_REPO = "pulsar-state"  # the page looks for this name, in the account of its token
AGAIN_SECONDS = 5 * 60       # after a repository could not be read, the time to the next try
STRANGE_DAYS = 3             # so long the page says that somebody changed its state
SOON_SECONDS = 10 * 60       # so long a request that waits makes the loop look each few seconds; then each minute
# What can go wrong with one repository, or with GitHub. None of it may stop the others.
FAULTS = (BoxError, ConnectorError, github_app.AppError, RuntimeError, ValueError, OSError, KeyError, TypeError, AttributeError, SystemExit)


def its_own_end(error):
    """The system stops this process with a number, `die` ends a step with a text: only a text is a fault."""
    if isinstance(error, SystemExit) and not isinstance(error.code, str):
        raise error


def lock_of(name, wait):
    path = common.STATE / "locks" / name
    path.parent.mkdir(parents=True, exist_ok=True)
    handle = open(path, "w")
    try:
        fcntl.flock(handle, fcntl.LOCK_EX | (0 if wait else fcntl.LOCK_NB))
    except BlockingIOError:
        handle.close()
        return None
    return handle


def url_of(repo):
    routines_here = routines.all_routines(repo)
    return routines_here[0]["url"] if routines_here else ""


def full_of(url):
    owner, name = common.github_name(url)
    return f"{owner}/{name}" if owner else ""


def place_of(url):
    """This computer's own folder in the state repository, for one project: `<owner>.<id of the computer>/<name>`.
    Nobody else writes there but the page, with a request for this computer. A login has no dot, so
    the folder of a computer with 0.2, `<owner>/<name>`, is never the same one."""
    owner, name = common.github_name(url)
    return f"{owner}.{locks.this_computer()['id']}/{name}"


def computers_in(box, blob):
    """The computers that one state.json names."""
    try:
        return [c for c in json.loads(box.read(blob))["computers"] if isinstance(c, dict)] if blob else []
    except (ValueError, KeyError, TypeError):
        return []


def blob_of(data):
    """The name that git gives to this content."""
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


def digest(data):
    return hashlib.sha256(json.dumps(data, sort_keys=True).encode()).hexdigest()


def runs_mark(repo):
    """Changes when a session starts or ends, so GitHub's part is read again after each one. Also after an update:
    what an older pulsar kept has another form."""
    marks = [f"{r['id']}:{(history.run_dirs(r['id']) or [''])[-1]}:{(history.last_meta(r['id']) or {}).get('ended')}" for r in routines.all_routines(repo)]
    return digest([common.VERSION, *marks])


def answered_there(repo, known):
    """Whether a pull request that waits for the person's merge changed on GitHub: one call for each."""
    try:
        for ask in [a for a in known["asks"] if a["kind"] == "merge"]:
            pull = repositories.gh(common.STATE / "repos" / repo / "base", f"repos/{{owner}}/{{repo}}/pulls/{ask['id'].removeprefix('merge-')}")
            if pull["state"] != "open" or pull["head"]["sha"] != ask["head"]:
                return True
    except FAULTS:
        pass  # the next look asks again
    return False


def github_part(repo, url, again=False):
    """GitHub's part of the state, read again when something changed or it is old. What cannot be
    read now is as it was, and `troubles` says so."""
    path, note = folder(repo) / "github.json", folder(repo) / "github.note"
    known, mark = load(note, {}), runs_mark(repo)
    due = again or not path.exists() or known.get("runs") != mark or time.time() - known.get("at", 0) > ALIVE_SECONDS \
        or answered_there(repo, load(path, state.EMPTY))
    if due and (again or time.time() - known.get("failed", 0) > AGAIN_SECONDS):
        try:
            save(path, state.read_github(repo, url))
            save(note, {"at": time.time(), "runs": mark})
            trouble.note(repo, "github")
        except FAULTS as error:
            its_own_end(error)
            save(note, dict(known, failed=time.time()))
            trouble.note(repo, "github", f"This computer cannot read {full_of(url)}, so the tasks and questions here can be old. {why_of(error)}")
    found = load(path, state.EMPTY)  # a question that 0.3.16 read has no `head`, so no answer could name it: it waits for the next read
    if not isinstance(found.get("asks"), list) or not all(isinstance(ask, dict) for ask in found["asks"]):
        found = state.EMPTY
    return dict(found, asks=[ask for ask in found["asks"] if ask.get("head")])


def planner_soon(repo):
    """Start a planner session for the answers that came from the page: not in a pause, not while
    that agent works, not over the day's budget. Then it waits, and is not forgotten."""
    note = folder(repo) / "planner.json"
    since = load(note, {}).get("since")
    if since is None or time.time() - since < PLANNER_QUIET or pause.on(repo):
        return False
    planner = routines.planner_of(repo)
    if not planner.get("id") or spend.over(repo):
        return False
    held = lock_of(f"{planner['id']}.lock", wait=False)
    if held is None:
        return False
    held.close()
    routines.start_apart(f"answered-{planner['id']}", "run", planner["id"])
    note.unlink(missing_ok=True)  # only now: an answer whose start failed is taken at the next look
    return True


class Look:
    """One look at the state repository, for each repository of this computer that is on the page."""

    def __init__(self, box):
        self.box, self.file = box, common.STATE / "page" / common.slug(box.full) / "look.json"
        self.memory = load(self.file, {})

    def once(self, force=False):
        """Requests in, then state out. Returns whether to look again soon: a talk is open, or a request waits."""
        repos = [r for r in page_setup().get("repos", []) if full_of(url_of(r))]
        sha, etag = self.box.head("" if force else self.memory.get("etag", ""))
        asked = sha is not None and sha != self.memory.get("head") or self.memory.get("again")
        fresh = {}
        if asked:
            head = self.box.fetch()
            files = self.box.files(head, self.blobs())
            new = self.newcomers(repos, files)
            for repo in repos:
                place = place_of(url_of(repo))
                self.tell_odd(repo, files, new)
                if self.strange(files, place):
                    self.tell_strange(repo)
                    self.memory.get("marks", {}).pop(repo, None)  # so it is written again now
                if any(p.startswith(f"{place}/requests/") for p in files):
                    with self.apart(repo, "requests", f"Your requests for {full_of(url_of(repo))} wait"):
                        policy = trust.policy_of(repositories.base_clone(repo, url_of(repo)))
                        gone, fresh[repo] = inbox.handle(self.box, repo, place, head, files, policy)
                        self.memory.setdefault("delete", []).extend(gone)
                        self.keep()
            self.memory.update(head=head, blobs_at=head)
            self.waits(self.left(repos, files))
        near = False
        for repo in repos:
            with self.apart(repo, "talks", "An interview does not go on"):
                near = talks.tend(repo, url_of(repo)) or near
            with self.apart(repo, "planner", "Your answer waits, because the planner did not start"):
                planner_soon(repo)
        self.write(repos, fresh, force)
        if sha is not None:  # an etag of a commit that was replaced meanwhile says nothing
            self.memory["etag"] = etag if self.memory.get("head") == sha else ""
        self.keep()
        young = time.time() - self.memory.get("waits_since", 0) < SOON_SECONDS
        return near or self.memory.get("again", False) and young or self.memory.get("more", False)

    @contextlib.contextmanager
    def apart(self, repo, key, what):
        """A fault of one repository becomes a line on its page, and the others go on."""
        try:
            yield
        except FAULTS as error:
            its_own_end(error)
            trouble.note(repo, key, f"{what}: {why_of(error)}")
        else:
            trouble.note(repo, key)

    def waits(self, again):
        if again and not self.memory.get("again"):
            self.memory["waits_since"] = time.time()
        self.memory["again"] = again

    def left(self, repos, files):
        """Whether a request still waits: it came during the write, or GitHub does not name its sender yet."""
        ours = tuple(f"{place_of(url_of(r))}/requests/" for r in repos)
        return any(p.startswith(ours) and p not in self.memory.get("delete", []) for p in files) if ours else False

    def keep(self):
        save(self.file, self.memory)

    def ours(self):
        """{place: [blobs]} of each state.json as this computer wrote it, the last one at the end. A pulsar from
        before 0.3.17 writes too, and notes the commit alone: then nothing is known."""
        return self.memory.get("blobs", {}) if self.memory.get("blobs_at") == self.memory.get("head") else {}

    def strange(self, files, place):
        """Whether the state.json there is not the one that this computer wrote. The page's token may write in this
        repository, so who has it can change what the person reads."""
        known = self.ours().get(place)
        pictures = self.memory.get("pictures", {})
        return bool(known) and (files.get(f"{place}/state.json") not in known or any(
            files[p] != pictures[p] for p in files if p.startswith(f"{place}/media/") and p in pictures))

    def blobs(self):
        """Every blob of `ours`: one of them in the repository says that it is pulsar's."""
        return {blob for blobs in self.memory.get("blobs", {}).values() for blob in blobs}

    def newcomers(self, repos, files):
        """The places of a state.json that were not there before and are not this computer's: of another computer, or
        of a project that is not here."""
        there = {p.removesuffix("/state.json") for p in files if p.count("/") == 2 and p.endswith("/state.json")}
        before = self.memory.get("all_places")
        self.memory["all_places"] = sorted({*(before or []), *there})
        return sorted(there - {*(before or []), *(place_of(url_of(r)) for r in repos)}) if before is not None else []

    def tell_odd(self, repo, files, new):
        """What stands in the state repository and is not from pulsar, or from a computer that was not there before."""
        odd = self.box.odd
        trouble.note(repo, "odd", f"{self.box.full} holds {len(odd)} file{'s' * (len(odd) > 1)} that pulsar did not write, such as `{plain_text(odd[0])[:60]}`. "
                     "Pulsar leaves them alone. If you did not put them there, delete the tokens of the page on GitHub: " + signin.TOKENS if odd else "")
        if new:
            names = [plain_text(str(c.get("name") or ""))[:40] for p in new for c in computers_in(self.box, files.get(f"{p}/state.json"))]
            trouble.note(repo, "computer", f"A computer that was not there before writes to this page{': ' + ', '.join(names[:3]) if any(names) else ''}, "
                         f"for {', '.join(sorted({plain_text(re.sub(r'[.][0-9a-f]{32}/', '/', p))[:60] for p in new})[:3])}. If it is not yours, "
                         f"delete the tokens of the page on GitHub: {signin.TOKENS}", 1)

    def tell_strange(self, repo):
        trouble.note(repo, "strange", "Somebody else changed what this page showed, and this computer wrote it again. If it was not you, "
                     f"delete the tokens of the page on GitHub: {signin.TOKENS}", STRANGE_DAYS)

    def before(self, repos, files):
        """What this computer wrote where 0.2 kept its state. The same folder of another computer is left alone."""
        old = set()
        for full in {full_of(url_of(repo)) for repo in repos}:
            if locks.this_computer()["id"] in [c.get("id") for c in computers_in(self.box, files.get(f"{full}/state.json"))]:
                old |= {path for path in files if path.startswith(f"{full}/")}
        return old

    def picture(self, path, here):
        """The blob of a picture. Its name is the hash of what it holds, so the blob never changes."""
        known = self.memory.setdefault("pictures", {})
        if path not in known:
            known[path] = blob_of(here.read_bytes())
        return known[path]

    def new_files(self, files, media):
        """({path: bytes} of the pictures that the state names and the repository lacks or holds changed, whether more are left)."""
        new, room = {}, SEND_BYTES
        for path, here in ((p, h) for named in media.values() for p, h in sorted(named.items())):
            if not here.is_file() or path in files and files[path] == self.picture(path, here):
                continue
            if new and here.stat().st_size > room:
                return new, True
            new[path] = here.read_bytes()
            self.picture(path, here)
            room -= len(new[path])
        return new, False

    def write(self, repos, fresh, force):
        """state.json of each repository that changed, in one commit, with the handled requests gone."""
        due = force or self.memory.pop("more", False) or time.time() - self.memory.get("written", 0) > ALIVE_SECONDS
        for repo in repos if due else ():
            show.prune(repo)
        built, marks, media = {}, dict(self.memory.get("marks", {})), {}
        for repo in repos:
            full, place = full_of(url_of(repo)), place_of(url_of(repo))
            known = github_part(repo, url_of(repo), force or fresh.get(repo, False))
            for github, bare in ((known, False), (state.EMPTY, False), (state.EMPTY, True)):
                try:
                    data = state.build(repo, full, github, talks.shown(repo), bare)
                    break
                except FAULTS as error:  # a part has a form that nobody knew: the rest still goes out
                    its_own_end(error)
                    if bare:
                        raise
                    trouble.note(repo, "build", f"A part of this page is missing: {why_of(error)}")
            if github is known:
                trouble.note(repo, "build")
            mark = digest(data)
            if due or marks.get(repo) != mark:
                built[place], marks[repo] = data, mark
                media[place] = {f"{place}/media/{name}": show.store(repo) / name for name in show.named_in(data)}
        gone = set(self.memory.get("delete", []))
        if not built and not gone:
            return
        stamp = utc()
        changes = {f"{place}/state.json": json.dumps(dict(data, written=stamp, computers=[dict(c, seen=stamp) for c in data["computers"]]), ensure_ascii=False).encode()
                   for place, data in built.items()}
        pictures, known = True, dict(self.ours())
        sent = {place: self.box.store(changes[f"{place}/state.json"]) for place in built}
        for _ in range(6):
            head = self.box.fetch()
            files = self.box.files(head, self.blobs())
            came = self.newcomers(repos, files)  # since the look began
            for repo in repos:
                place = place_of(url_of(repo))
                self.tell_odd(repo, files, came)
                if self.strange(files, place):  # changed since the look began
                    self.tell_strange(repo)
                    files[f"{place}/state.json"] = known[place][-1]
            # Before the push, the one that is there and the one that goes out: a push that fails, a lost answer or a
            # stop in between makes neither a strange one.
            self.memory.update(blobs={**known, **{place: [files[f"{place}/state.json"], blob] for place, blob in sent.items() if place in known}},
                               blobs_at=self.memory.get("head"))
            self.keep()
            gone |= self.before(repos, files)
            new, left = self.new_files(files, media) if pictures else ({}, False)
            old = [path for place, named in media.items() for path in files if path.startswith(f"{place}/media/") and path not in named]
            try:
                commit = self.box.replace(head, files, {**changes, **new, **{path: None for path in [*gone, *old] if path in files}})
                break
            except Moved:
                continue  # a request came in between: read again, and keep it
            except BoxError:
                if not new:
                    raise
                pictures = False  # the state is worth more than its pictures: they go with a later one
        else:
            raise BoxError("the state repository moves all the time: the next look writes")
        self.waits(self.left(repos, files))
        # `more`: the rest of the pictures goes with the next look, at once.
        named = {path for of_place in media.values() for path in of_place}
        self.memory["pictures"] = {p: blob for p, blob in self.memory.get("pictures", {}).items() if p in named or not p.startswith(tuple(f"{place}/" for place in media))}
        self.memory.update(head=commit, blobs_at=commit, written=time.time(), marks=marks, delete=[], more=left,
                           blobs={**known, **{place: [blob] for place, blob in sent.items()}})
        self.keep()


def write_state(repo):
    """Write the state now, for the end of a run. Returns one line, and never raises."""
    held = lock_of("page.lock", wait=False)
    if held is None:
        return "the page's loop writes it"
    try:
        Look(StateBox(page_setup()["state_repo"])).once(force=True)
        return f"written to {page_setup()['state_repo']}"
    except FAULTS as error:
        return f"failed: {error}"
    finally:
        held.close()


def cmd_look(_args):
    """One look; while a talk is open, a look each few seconds. The timer starts it each minute."""
    if damaged():
        common.die(f"the control page: {setup_file()} cannot be read. Set up the page again with `pulsar page`")
    if not page_setup().get("repos"):
        return
    held = lock_of("page.lock", wait=False)
    if held is None:
        return
    began, look = common.INSTALLED.resolve(), Look(StateBox(page_setup()["state_repo"]))
    while True:
        try:
            near = look.once()
            renew_site()
            check_page()
            trouble.outage_file().unlink(missing_ok=True)
        except FAULTS as error:  # GitHub does not answer, most often
            its_own_end(error)
            trouble.outage(why_of(error))
            if not talking():
                common.die(f"the control page: {why_of(error)}")
            print(f"the control page: {why_of(error)}. It tries again, because an interview runs", file=sys.stderr, flush=True)
            near = True  # its session runs in this process: an end here would end it too
        if not near or common.INSTALLED.resolve() != began and not talking():
            return
        time.sleep(TALK_SECONDS)


def talking():
    return any(thread.is_alive() for thread in talks.RUNNING.values())


# --- setup --------------------------------------------------------------------
def a_person():
    """Whether somebody can answer a question here."""
    return terminal.at_terminal()


def yes_to_create(full, given):
    """The person's yes to a new repository, with its exact name in front of them."""
    if given:
        return given == full
    return a_person() and terminal.says_yes(f"Create the PRIVATE repository {full} on GitHub? It holds what the page shows.")


def write_setup(data):
    common.SECRETS.mkdir(parents=True, exist_ok=True)
    files.write_whole(setup_file(), json.dumps(data, indent=2) + "\n")


def step(ok, item, detail=""):
    print(("pass  " if ok else "FAIL  ") + item + (f": {detail}" if detail else ""), flush=True)
    if not ok:
        sys.exit(1)


def take_off(repo, now):
    """No page for this repository from this computer any more. Another computer can take it at once."""
    served = page_on(repo)
    now["repos"] = [r for r in now.get("repos", []) if r != repo]
    write_setup(now)
    if not now["repos"]:
        connectors.timer().remove(TIMER)
    if served:
        try:
            release(StateBox(now["state_repo"]), place_of(url_of(repo)))
        except FAULTS as error:
            print(f"note  this computer is still in the state on GitHub: {why_of(error)}. The page leaves it out after 30 days")
    print(f"{repo}: the control page gets no more state and sends no more requests. "
          f"{now.get('state_repo') or 'No state repository'} stays on GitHub: delete it there if you want")


def release(box, place):
    """Take this computer's own folder out of the state repository."""
    held = lock_of("page.lock", wait=True)
    try:
        for _ in range(6):
            head = box.fetch()
            look = Look(box)
            files = box.files(head, look.blobs())
            old = {path: None for path in files if path.startswith(f"{place}/")}
            if look.memory.get("blobs", {}).pop(place, None):  # it is gone by our own hand
                look.keep()
            try:
                return box.replace(head, files, old) if old else None
            except Moved:
                continue
        raise BoxError("the state repository moves all the time")
    finally:
        held.close()


def cmd_page(args):
    """Set the control page up for the repository of this folder, or take it off."""
    if os.environ.get("PULSAR_CAN"):
        common.die("the control page is the owner's; an agent session does not set it up")
    repo, now = args.repo or routines.repo_here(), page_setup()
    if args.address is not None:
        address = args.address.rstrip()
        if address and not re.fullmatch(r"https://[\w.-]+(:\d+)?(/[\w./~-]*)?", address):
            common.die("the address starts with https:// and holds no query")
        now = {**{k: v for k, v in now.items() if k != "site"}, "address": address}
    if args.off:
        return take_off(repo, now)
    url = url_of(repo)
    step(bool(full_of(url)), f"{repo} runs with pulsar here", "" if url else "run `pulsar setup` in the repository first")
    try:
        full = connect(args, repo, url, now)
        if args.address is None:
            own_site(args, repositories.base_clone(repo, url))
    except (*FAULTS[:-1], github_app.AppError) as error:
        step(False, "the control page", why_of(error))
    say_once_what_is_double(repo)
    address = page_setup().get("address") or site.SHARED
    print(f"\nThe page: {address}")
    if not a_person():
        print("Sign your phone in: run `pulsar page` in a terminal.")
        return
    try:
        ends = signin.sign_in(full, address, page_setup().get("sign_in_ends", ""))
    except BoxError as error:
        step(False, "the sign-in", why_of(error))
    write_setup({**page_setup(), "sign_in_ends": ends})


def name_it(wanted, box, files):
    """The name of this computer, that tells it from the person's others. Asked once; `--name` changes it."""
    mine, used = locks.this_computer(), set()
    for path in [p for p in files if p.endswith("/state.json")]:
        used |= {c.get("name") for c in computers_in(box, files[path]) if c.get("id") != mine["id"]}
    free = next((n for n in (mine["name"], *locks.NAMES) if n not in used), mine["name"])
    if not wanted and a_person() and not mine["chosen"]:
        wanted = input(f"The name of this computer on the page. People who can read the project see it too. [{free}] ").strip()
    wanted = wanted or free
    if not locks.PLAIN.fullmatch(wanted) or wanted in used:
        step(False, "the name of this computer", f"{wanted!r} is taken by another one of yours, or is not up to 40 letters, digits and spaces")
    return locks.this_computer(wanted)["name"]


def connect(args, repo, url, now):
    """The state repository, and this computer's loop. Returns the name of the state repository."""
    status, _, me = ask_github("user")
    step(status == 200 and bool(me), "the `gh` login of this computer", (me or {}).get("login") or "run `gh auth login`")
    full = f"{me['login']}/{STATE_REPO}"
    if full.lower() == full_of(url).lower():
        common.die(f"{full} is the page's own repository: it gets no agents")
    base = repositories.base_clone(repo, url)
    waits = consent.check(repo, base)  # the person's own change of `[trust]` is taken here
    trusted = trust.may(me, trust.policy_of(base), "control")
    step(trusted, "your login may control pulsar in this repository", "" if trusted else waits or f"name {me['login']} in `[trust] control` of .skills/pulsar/config.toml")
    box = StateBox(full)
    status, _, about = ask_github(f"repos/{full}")
    if status == 404:
        if not yes_to_create(full, args.create):
            print(f"\nNothing was made. The page needs one private repository, {full}, for what it shows.\n"
                  f"Pulsar makes it after your yes: `pulsar page --create {full}`")
            sys.exit(1)
        repositories.gh(base, "user/repos", "POST",
                {"name": STATE_REPO, "private": True, "has_issues": False, "has_wiki": False, "has_projects": False,
                 "description": "What pulsar's control page shows. Pulsar writes it; keep it private."})
    elif status == 200 and args.create and args.create != full:
        common.die(f"the state repository is {full}, not {args.create}")
    box.private()
    step(True, "the state repository is private", full)
    reach = agents_reach(repo, url, full)
    step(not reach, "no agent session reaches it", "" if not reach else f"the token of {', '.join(reach)} can read it, and it must open "
         "the project's repository alone: `pulsar app` checks the app")
    step(True, "the name of this computer on the page", name_it(args.name, box, box.files(box.fetch())))
    repos = sorted({*(now.get("repos", []) if now.get("state_repo", full) == full else []), repo})
    write_setup({**now, "state_repo": full, "repos": repos})
    held = lock_of("page.lock", wait=True)
    try:
        Look(box).once(force=True)
    finally:
        held.close()
    step(repo in Look(box).memory.get("marks", {}), "the state is written", f"{place_of(url)}/state.json")
    connectors.timer().install(TIMER, [common.INSTALLED, "page-look"], {"PATH": routines.unit_path()}, "*-*-* *:*:00", exact=True, hours=LOOK_HOURS)
    step(True, "this computer looks for requests each minute")
    return full


def own_site(args, here):
    """With `--site`: the page also at an address of one's own, which pulsar then keeps up to date."""
    org = args.site or page_setup().get("site")
    if not org:
        return
    there = site.publish(org, here, wait=site.WAIT_SECONDS if a_person() else 0)
    write_setup({**page_setup(), "site": org, "address": site.address_of(org), "site_files": site.stamp_of(site.files_of(org))})
    step(True, "the page has an address of its own", site.address_of(org) + ("" if there else " (GitHub shows it in a few minutes)"))


def renew_site():
    """After an update of pulsar, the page that pulsar hosts gets the new files, with no step of a person.
    Only the installed version does that: a checkout that somebody runs by hand publishes nothing alone."""
    now, clock = page_setup(), time.time()
    if not now.get("site"):
        return
    try:
        stamp = site.stamp_of(site.files_of(now["site"]))
        old = stamp != now.get("site_files") and common.ME == common.INSTALLED
        if clock - now.get("site_looked", 0) < (3600 if old else 86400):
            return
        write_setup({**now, "site_looked": clock})
        if old:
            site.publish(now["site"], common.STATE)
            write_setup({**page_setup(), "site_files": stamp})
            said = ""
        else:  # once a day: whether the page is still alone at its address
            said = site.problem(now["site"])
    except FAULTS as error:
        its_own_end(error)
        said = f"The page at {now.get('address')} was not brought up to date: {why_of(error)}"
    for repo in now.get("repos", []):
        trouble.note(repo, "site", said)


def live_file():
    return common.STATE / "page" / "live.json"


def check_page():
    """Once a day: whether the page that this computer's phones open holds the files of this version. Who can
    change them could read the token. A first difference is looked at again after an hour, because GitHub
    can show the old files for some minutes. Without an answer, nothing is said, and it tries again after an hour."""
    now, known, clock = page_setup(), load(live_file(), {}), time.time()
    address = now.get("address") or site.SHARED
    known = known if known.get("address") == address and known.get("version") == common.VERSION else {}
    if os.environ.get("PULSAR_NO_PAGE_CHECK") or clock - known.get("at", 0) < (86400 if known.get("sure") else 3600):
        return
    found = {"address": address, "version": common.VERSION, "at": clock, "sure": False, "said": known.get("said", ""), "other": known.get("other", ""), "seen": known.get("seen", False)}
    save(live_file(), found)  # first: a fault does not make each look try again
    try:
        odd, other = site.changed(address, now.get("site") or (site.SHARED_BY if address == site.SHARED else ""))
    except Exception as error:  # noqa: BLE001 - no line, or a line that breaks: the look itself goes on
        print(f"the page at {address} was not compared: {why_of(error)}", file=sys.stderr)
        return
    said = (f"The page at {address} is not the one of pulsar {common.VERSION}: {signin.names(odd)} differ{'s' * (len(odd) == 1)}. Do not sign in there. "
            + ("If you did not change it, delete the page's tokens on GitHub: " + signin.TOKENS)) if odd and known.get("seen") else ""
    save(live_file(), dict(found, sure=not odd or bool(said), said=said, other=other, seen=bool(odd)))
    for repo in now.get("repos", []):
        trouble.note(repo, "live", said)


def say_once_what_is_double(repo):
    """The page's report needs no model, and the reporter's session does. Told once, never switched off."""
    note = folder(repo) / "reporter.told"
    double = [r["constellation"] for r in routines.all_routines(repo) if r.get("constellation") and r.get("schedule") and r.get("enabled", True)
              and [m.split(":")[0] for m in r.get("agents", [])] == ["reporter"]]
    if double and not note.exists():
        note.touch()
        print(f"\nThe page shows a report that costs nothing. {double[0]} still runs a paid session each day for its own report, and the page does not show that one.\n"
              f"Nothing was switched off. To stop it: `pulsar set {double[0]}.enabled off`")


def doctor_lines(repo, url):
    """(ok, item, detail) for `pulsar doctor`; one note when the page is not set up."""
    if not page_on(repo):
        return [(None, "the control page", "not set up here: `pulsar page`")]
    out, full = [], page_setup()["state_repo"]
    try:
        login = full.split("/")[0]
        good = trust.may(ask_github("user")[2], trust.policy_of(repositories.base_clone(repo, url)), "control")
        out.append((good, "your login may control pulsar in this repository", "" if good else f"the page's requests are refused. Name {login} in `[trust] control` of .skills/pulsar/config.toml"))
    except FAULTS as error:
        its_own_end(error)
        out.append((None, "your login may control pulsar in this repository", f"not known: {why_of(error)}"))
    box = StateBox(full)
    try:
        box.private()
        out.append((True, "the state repository is private", full))
        files = box.files(box.fetch())
        out.append((True, "the state repository holds pulsar's files only", ""))
        out.append((f"{place_of(url)}/state.json" in files, "this computer is on the page", locks.this_computer()["name"]))
    except BoxError as error:
        out.append((False, "the state repository", str(error)))
    try:
        reach = agents_reach(repo, url, full)
        out.append((not reach, "no agent session reaches the state repository", f"the token of {', '.join(reach)} can read it" if reach else ""))
    except (BoxError, github_app.AppError) as error:
        out.append((False, "no agent session reaches the state repository", str(error)))
    out.append((connectors.timer().has(TIMER), "this computer looks for the page's requests", "" if connectors.timer().has(TIMER) else "run `pulsar page`"))
    written = Look(box).memory.get("written")
    age = (time.time() - written) / 60 if written else None
    failed = load(trouble.outage_file(), {}).get("why")
    out.append((age is not None and age < 20, "the last state written", (f"{age:.0f} minutes ago" if age is not None else "none yet") + (f". Since then: {failed}" if failed else "")))
    address, org = page_setup().get("address"), page_setup().get("site")
    if org:
        try:
            out.append((not site.problem(org), "nothing else is at the page's address", site.problem(org)))
        except BoxError as error:
            out.append((False, "nothing else is at the page's address", f"not known: {error}"))
    out.append((True, "the page's address", address or site.SHARED))
    live = load(live_file(), {})
    out.append((False if live.get("said") else True if live.get("sure") and not live.get("other") else None, "the page has the files of this version",
                live.get("said") or (f"it is of pulsar {live['other']}, and this computer has {common.VERSION}: it cannot be compared" if live.get("other") else
                                     "" if live.get("sure") else "not compared yet")))
    return out


def publish_state(repo):
    """Write what the control page shows. Returns a one-line outcome and never raises: a failed
    publish must not fail a run."""
    try:
        return write_state(repo) if statebox.page_on(repo) else "off"
    except (Exception, SystemExit) as error:  # noqa: BLE001 - reported, never fatal
        return f"failed: {error}"


def cmd_publish(args):
    repo = args.repo or routines.repo_here()
    outcome = publish_state(repo)
    print(f"{repo}: state {outcome}")
    sys.exit(1 if outcome.startswith("failed") else 0)
