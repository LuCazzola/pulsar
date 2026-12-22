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

from . import core, inbox, show, site, state, talks, trouble
from .statebox import BoxError, Moved, StateBox, agents_reach, ask_github, page_on, page_setup, setup_file

ALIVE_SECONDS = 8 * 60       # state.json is written again after this time, changed or not: the page shows the last sign of life
TALK_SECONDS = float(os.environ.get("PULSAR_TALK_LOOK") or 5)
PLANNER_QUIET = float(os.environ.get("PULSAR_PLANNER_QUIET") or 60)  # several answers in a row start one planner
SEND_BYTES = 24_000_000  # of new pictures in one commit, so that a slow line does not hold the state up
TIMER = "page"
STATE_REPO = "pulsar-state"  # the page looks for this name, in the account of its token
AGAIN_SECONDS = 5 * 60       # after a repository could not be read, the time to the next try
SOON_SECONDS = 10 * 60       # so long a request that waits makes the loop look each few seconds; then each minute
# What can go wrong with one repository, or with GitHub. None of it may stop the others.
FAULTS = (BoxError, core.ConnectorError, core.AppError, RuntimeError, ValueError, OSError, KeyError, TypeError, AttributeError, SystemExit)


def its_own_end(error):
    """The system stops this process with a number, `die` ends a step with a text: only a text is a fault."""
    if isinstance(error, SystemExit) and not isinstance(error.code, str):
        raise error


def why_of(error):
    return (str(error).removeprefix("pulsar: ").strip().splitlines() or [type(error).__name__])[0]


def lock_of(name, wait):
    path = core.STATE / "locks" / name
    path.parent.mkdir(parents=True, exist_ok=True)
    handle = open(path, "w")
    try:
        fcntl.flock(handle, fcntl.LOCK_EX | (0 if wait else fcntl.LOCK_NB))
    except BlockingIOError:
        handle.close()
        return None
    return handle


def url_of(repo):
    routines = core.all_routines(repo)
    return routines[0]["url"] if routines else ""


def full_of(url):
    owner, name = core.github_name(url)
    return f"{owner}/{name}" if owner else ""


def digest(data):
    return hashlib.sha256(json.dumps(data, sort_keys=True).encode()).hexdigest()


def runs_mark(repo):
    """Changes when a session starts or ends, so GitHub's part is read again after each one."""
    marks = [f"{r['id']}:{(core.run_dirs(r['id']) or [''])[-1]}:{(core.last_meta(r['id']) or {}).get('ended')}" for r in core.all_routines(repo)]
    return digest(marks)


def github_part(repo, url, again=False):
    """GitHub's part of the state, read again when something changed or it is old. What cannot be
    read now is as it was, and `troubles` says so."""
    path, note = state.folder(repo) / "github.json", state.folder(repo) / "github.note"
    known, mark = state.load(note, {}), runs_mark(repo)
    due = again or not path.exists() or known.get("runs") != mark or time.time() - known.get("at", 0) > ALIVE_SECONDS
    if due and (again or time.time() - known.get("failed", 0) > AGAIN_SECONDS):
        try:
            state.save(path, state.read_github(repo, url))
            state.save(note, {"at": time.time(), "runs": mark})
            trouble.note(repo, "github")
        except FAULTS as error:
            its_own_end(error)
            state.save(note, dict(known, failed=time.time()))
            trouble.note(repo, "github", f"This computer cannot read {full_of(url)}, so the tasks and questions here can be old. {why_of(error)}")
    return state.load(path, state.EMPTY)


def planner_soon(repo):
    """Start a planner session for the answers that came from the page: not in a pause, not while
    that agent works, not over the day's budget. Then it waits, and is not forgotten."""
    note = state.folder(repo) / "planner.json"
    since = state.load(note, {}).get("since")
    if since is None or time.time() - since < PLANNER_QUIET or core.pause_flag(repo).exists():
        return False
    planner = talks.planner_of(repo)
    if not planner.get("id") or core.over_budget(planner, 0):
        return False
    held = lock_of(f"{planner['id']}.lock", wait=False)
    if held is None:
        return False
    held.close()
    core.start_apart(f"answered-{planner['id']}", "run", planner["id"])
    note.unlink(missing_ok=True)  # only now: an answer whose start failed is taken at the next look
    return True


class Look:
    """One look at the state repository, for each repository of this computer that is on the page.
    One computer serves a repository's page: a repository that another one serves is left alone.
    `take` names those that this computer takes over, after the person's word."""

    def __init__(self, box, take=()):
        self.take = set(take)
        self.box, self.file = box, core.STATE / "page" / core.slug(box.full) / "look.json"
        self.memory = state.load(self.file, {})

    def once(self, force=False):
        """Requests in, then state out. Returns whether to look again soon: a talk is open, or a request waits."""
        repos = every = [r for r in page_setup().get("repos", []) if full_of(url_of(r))]
        sha, etag = self.box.head("" if force else self.memory.get("etag", ""))
        asked = sha is not None and sha != self.memory.get("head") or self.memory.get("again")
        fresh = {}
        if asked:
            head = self.box.fetch()
            files = self.box.files(head)
            self.learn(every, files)
            repos = self.ours(every)
            for repo in repos:
                full = full_of(url_of(repo))
                if any(p.startswith(f"{full}/requests/") for p in files):
                    with self.apart(repo, "requests", f"Your requests for {full} wait"):
                        policy = core.policy_of(core.base_clone(repo, url_of(repo)))
                        gone, fresh[repo] = inbox.handle(self.box, repo, url_of(repo), full, head, files, policy)
                        self.memory.setdefault("delete", []).extend(gone)
                        self.keep()
            self.memory["head"] = head
            self.waits(self.left(repos, files))
        near, repos = False, self.ours(every)
        self.memory["more"] = False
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
        return near or self.memory.get("again", False) and young or self.memory["more"]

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

    def learn(self, repos, files):
        """Which repositories another computer serves now, from their state.json. Losing one is told."""
        others = {}
        for repo in repos:
            blob = files.get(f"{full_of(url_of(repo))}/state.json")
            other = trouble.served_elsewhere(self.box.read(blob)) if blob and repo not in self.take else None
            if other:
                others[repo] = other
        for repo in others.keys() & self.memory.get("marks", {}).keys():  # it was this computer's until now
            self.memory["marks"].pop(repo)
            if core.push_on(repo):
                core.notify(repo, f"{repo}: the computer {others[repo]['name']} serves the control page now, not {trouble.this_computer()['name']}")
        self.memory["others"] = {**{r: o for r, o in self.memory.get("others", {}).items() if r not in repos}, **others}

    def ours(self, repos):
        return [r for r in repos if r not in self.memory.get("others", {})]

    def left(self, repos, files):
        """Whether a request still waits: it came during the write, or GitHub does not name its sender yet."""
        ours = tuple(f"{full_of(url_of(r))}/requests/" for r in repos)
        return any(p.startswith(ours) and p not in self.memory.get("delete", []) for p in files) if ours else False

    def keep(self):
        state.save(self.file, self.memory)

    def new_files(self, files, media):
        """({path: bytes} of the pictures that the state names and the repository lacks, whether more are left)."""
        new, room = {}, SEND_BYTES
        for path, here in ((p, h) for named in media.values() for p, h in sorted(named.items())):
            if path in files or not here.is_file():
                continue
            if new and here.stat().st_size > room:
                return new, True
            new[path] = here.read_bytes()
            room -= len(new[path])
        return new, False

    def write(self, repos, fresh, force):
        """state.json of each repository that changed, in one commit, with the handled requests gone."""
        due = force or self.memory.pop("short", False) or time.time() - self.memory.get("written", 0) > ALIVE_SECONDS
        for repo in repos if due else ():
            show.prune(repo)
        built, marks, media = {}, dict(self.memory.get("marks", {})), {}
        for repo in repos:
            full = full_of(url_of(repo))
            known = github_part(repo, url_of(repo), force or fresh.get(repo, False))
            try:
                data = state.build(repo, full, known, talks.shown(repo))
            except FAULTS as error:  # GitHub's part has a form that nobody knew: the rest still goes out
                trouble.note(repo, "build", f"A part of this page is missing: {why_of(error)}")
                data = state.build(repo, full, state.EMPTY, talks.shown(repo))
            else:
                trouble.note(repo, "build")
            mark = digest(data)
            if due or marks.get(repo) != mark:
                built[full], marks[repo] = data, mark
                media[full] = {f"{full}/media/{name}": show.store(repo) / name for name in show.named_in(data)}
        gone = set(self.memory.get("delete", []))
        if not built and not gone:
            return
        stamp = state.utc()
        changes = {f"{full}/state.json": json.dumps(dict(data, written=stamp, computers=[dict(c, seen=stamp) for c in data["computers"]]), ensure_ascii=False).encode()
                   for full, data in built.items()}
        names = {full_of(url_of(repo)): repo for repo in repos}
        pictures = True
        for _ in range(6):
            head = self.box.fetch()
            files = self.box.files(head)
            self.learn(repos, files)  # another computer took one over between the look and this write
            for full in [f for f in built if names[f] in self.memory["others"]]:
                changes.pop(f"{full}/state.json", None)
                media.pop(full, None)
                marks.pop(names[full], None)
            if not changes and not any(path in files for path in gone):
                self.memory["delete"] = []
                return
            new, left = self.new_files(files, media) if pictures else ({}, False)
            old = [path for full, named in media.items() for path in files if path.startswith(f"{full}/media/") and path not in named]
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
        self.waits(self.left(self.ours(repos), files))
        self.memory.update(short=left, more=left)  # the rest goes with the next look, at once
        self.memory.update(head=commit, written=time.time(), marks=marks, delete=[])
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
    if not page_setup().get("repos"):
        return
    held = lock_of("page.lock", wait=False)
    if held is None:
        return
    began, look = core.INSTALLED.resolve(), Look(StateBox(page_setup()["state_repo"]))
    while True:
        try:
            near = look.once()
            renew_site()
            trouble.outage_file().unlink(missing_ok=True)
        except FAULTS as error:  # GitHub does not answer, most often
            its_own_end(error)
            trouble.outage(why_of(error), page_setup().get("repos", []))
            if not talking():
                core.die(f"the control page: {why_of(error)}")
            print(f"the control page: {why_of(error)}. It tries again, because an interview runs", file=sys.stderr, flush=True)
            near = True  # its session runs in this process: an end here would end it too
        if not near or core.INSTALLED.resolve() != began and not talking():
            return
        time.sleep(TALK_SECONDS)


def talking():
    return any(thread.is_alive() for thread in talks.RUNNING.values())


# --- setup --------------------------------------------------------------------

def a_person():
    """Whether somebody can answer a question here."""
    return core.at_terminal()


def yes_to(question):
    return input(f"{question} Type yes: ").strip().lower() in ("yes", "y")


def yes_to_create(full, given):
    """The person's yes to a new repository, with its exact name in front of them."""
    if given:
        return given == full
    return a_person() and yes_to(f"Create the PRIVATE repository {full} on GitHub? It holds what the page shows.")


def write_setup(data):
    core.SECRETS.mkdir(parents=True, exist_ok=True)
    core.write_whole(setup_file(), json.dumps(data, indent=2) + "\n")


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
        core.connectors.timer().remove(TIMER)
    if served:
        try:
            release(StateBox(now["state_repo"]), full_of(url_of(repo)))
        except FAULTS as error:
            print(f"note  the state on GitHub still names this computer: {why_of(error)}. On another one, `pulsar page --take-over` works")
    print(f"{repo}: the control page gets no more state and sends no more requests. "
          f"{now.get('state_repo') or 'No state repository'} stays on GitHub: delete it there if you want")


def release(box, full):
    held = lock_of("page.lock", wait=True)
    try:
        for _ in range(3):
            head = box.fetch()
            files = box.files(head)
            blob = files.get(f"{full}/state.json")
            data = json.loads(box.read(blob)) if blob else None
            if not data or trouble.served_elsewhere(json.dumps(data)):
                return
            try:
                box.replace(head, files, {f"{full}/state.json": json.dumps(dict(data, computers=[]), ensure_ascii=False).encode()})
                return
            except Moved:
                continue
        raise BoxError("the state repository moves all the time")
    finally:
        held.close()


def cmd_page(args):
    """Set the control page up for the repository of this folder, or take it off."""
    if os.environ.get("PULSAR_CAN"):
        core.die("the control page is the owner's; an agent session does not set it up")
    repo, now = args.repo or core.repo_here(), page_setup()
    if args.address is not None:
        address = args.address.rstrip()
        if address and not re.fullmatch(r"https://[\w.-]+(:\d+)?(/[\w./~-]*)?", address):
            core.die("the address starts with https:// and holds no query")
        now = {**{k: v for k, v in now.items() if k != "site"}, "address": address}
    if args.off:
        return take_off(repo, now)
    url = url_of(repo)
    step(bool(full_of(url)), f"{repo} runs with pulsar here", "" if url else "run `pulsar setup` in the repository first")
    try:
        full = connect(args, repo, url, now)
        if args.address is None:
            give_address(args, core.base_clone(repo, url), full.split("/")[0])
    except (*FAULTS[:-1], core.AppError) as error:
        step(False, "the control page", why_of(error))
    say_once_what_is_double(repo)
    address = page_setup().get("address")
    if not address:
        print("\nThe page has no address yet. It needs one that holds nothing else, because another page there could read its token.\n"
              f"1. Make a free organization on GitHub, for the page alone: {site.new_org_page()}\n"
              "2. Run `pulsar page --site <its name>`. Pulsar does the rest.\n"
              "Or host the folder "
              f"{site.web()} yourself (docs/control-page.md), then run `pulsar page --address https://<where it is>`")
    print(f"\n{'The page: ' + address if address else 'After that'}\nOne step is yours there: tap \"Open GitHub\", choose \"Only select repositories\" "
          f"and then {full} alone, and paste the token in the page.")


def connect(args, repo, url, now):
    """The state repository, and this computer's loop. Returns the name of the state repository."""
    status, _, me = ask_github("user")
    step(status == 200 and bool(me), "the `gh` login of this computer", (me or {}).get("login") or "run `gh auth login`")
    full = f"{me['login']}/{STATE_REPO}"
    if full.lower() == full_of(url).lower():
        core.die(f"{full} is the page's own repository: it gets no agents")
    base = core.base_clone(repo, url)
    trusted = core.may(me, core.policy_of(base), "control")
    step(trusted, "your login is trusted in this repository", "" if trusted else f"name {me['login']} in `[trust] people` of .skills/pulsar/config.toml")
    box = StateBox(full)
    status, _, about = ask_github(f"repos/{full}")
    if status == 404:
        if not yes_to_create(full, args.create):
            print(f"\nNothing was made. The page needs one private repository, {full}, for what it shows.\n"
                  f"Pulsar makes it after your yes: `pulsar page --create {full}`")
            sys.exit(1)
        core.gh(base, "user/repos", "POST",
                {"name": STATE_REPO, "private": True, "has_issues": False, "has_wiki": False, "has_projects": False,
                 "description": "What pulsar's control page shows. Pulsar writes it; keep it private."})
    elif status == 200 and args.create and args.create != full:
        core.die(f"the state repository is {full}, not {args.create}")
    box.private()
    step(True, "the state repository is private", full)
    reach = agents_reach(repo, url, full)
    step(not reach, "no agent session reaches it", "" if not reach else f"the token of {', '.join(reach)} can read it: make that token again, "
         "for the project's repository alone (`pulsar tokens`)")
    files = box.files(box.fetch())
    blob = files.get(f"{full_of(url)}/state.json")
    other = trouble.served_elsewhere(box.read(blob)) if blob else None
    step(not other or args.take_over, "this computer serves the page of this repository", "" if not other or args.take_over else
         f"the computer {other['name']} serves it (last sign {other['seen'] or 'not known'}), and one computer does it at a time. "
         "To take it over here: `pulsar page --take-over`")
    repos = sorted({*(now.get("repos", []) if now.get("state_repo", full) == full else []), repo})
    write_setup({**now, "state_repo": full, "repos": repos})
    held = lock_of("page.lock", wait=True)
    try:
        Look(box, take=[repo]).once(force=True)
    finally:
        held.close()
    step(repo in Look(box).memory.get("marks", {}), "the state is written", f"{full_of(url)}/state.json")
    core.connectors.timer().install(TIMER, [core.INSTALLED, "page-look"], {"PATH": core.unit_path()}, "*-*-* *:*:00", exact=True)
    step(True, "this computer looks for requests each minute")
    return full


ORG_SECONDS = 15 * 60  # for the person to make the organization


def give_address(args, here, login):
    """The page's own address: made by program after the person's yes, and kept up to date by it."""
    now = page_setup()
    if now.get("address") and not now.get("site") and not args.site:
        return  # the person hosts it
    org = args.site or now.get("site") or ""
    if not org:
        if not a_person():
            return
        org = f"{login[:32]}-pulsar"
        print(f"\nThe page needs a web address that holds nothing else. A free GitHub organization gives one.\n"
              f"Pulsar then puts the page in the PUBLIC repository {org}/{org.lower()}.github.io. It holds no project data.")
        if not yes_to("Do that?"):
            return
        if not site.mine(org):
            print(f"\nMake the organization. Its name: {org}\n{site.new_org_page()}\nSkip each question about members. This program goes on when it is there.", flush=True)
            core.open_here(site.new_org_page())
            end = time.monotonic() + ORG_SECONDS
            while not site.mine(org):
                if time.monotonic() > end:
                    print(f"The organization {org} is not there yet. When it is, or with another name: `pulsar page --site <its name>`")
                    return
                time.sleep(TALK_SECONDS)
    there = site.publish(org, here, wait=site.WAIT_SECONDS if a_person() else 0)
    write_setup({**page_setup(), "site": org, "address": site.address_of(org), "site_files": site.stamp_of(site.files_of(org))})
    step(True, "the page has an address of its own", site.address_of(org) + ("" if there else " (GitHub shows it in a few minutes)"))


def renew_site():
    """After an update of pulsar, the page that pulsar hosts gets the new files, with no step of a person."""
    now, clock = page_setup(), time.time()
    if not now.get("site"):
        return
    try:
        stamp = site.stamp_of(site.files_of(now["site"]))
        old = stamp != now.get("site_files")
        if clock - now.get("site_looked", 0) < (3600 if old else 86400):
            return
        write_setup({**now, "site_looked": clock})
        if old:
            site.publish(now["site"], core.STATE)
            write_setup({**page_setup(), "site_files": stamp})
            said = ""
        else:  # once a day: whether the page is still alone at its address
            said = site.problem(now["site"])
    except FAULTS as error:
        its_own_end(error)
        said = f"The page at {now.get('address')} was not brought up to date: {why_of(error)}"
    for repo in now.get("repos", []):
        trouble.note(repo, "site", said)


def say_once_what_is_double(repo):
    """The page's report needs no model, and the reporter's session does. Told once, never switched off."""
    note = state.folder(repo) / "reporter.told"
    double = [r["constellation"] for r in core.all_routines(repo) if r.get("constellation") and r.get("schedule") and r.get("enabled", True)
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
    box, other = StateBox(full), None
    try:
        box.private()
        out.append((True, "the state repository is private", full))
        files = box.files(box.fetch())
        out.append((True, "the state repository holds pulsar's files only", ""))
        blob = files.get(f"{full_of(url)}/state.json")
        other = trouble.served_elsewhere(box.read(blob)) if blob else None
        out.append((not other, "this computer serves the page of this repository", "" if not other else
                    f"the computer {other['name']} does now. Take it over with `pulsar page --take-over`, or run `pulsar page --off` here"))
    except BoxError as error:
        out.append((False, "the state repository", str(error)))
    try:
        reach = agents_reach(repo, url, full)
        out.append((not reach, "no agent session reaches the state repository", f"the token of {', '.join(reach)} can read it" if reach else ""))
    except (BoxError, core.AppError) as error:
        out.append((False, "no agent session reaches the state repository", str(error)))
    out.append((core.connectors.timer().has(TIMER), "this computer looks for the page's requests", "" if core.connectors.timer().has(TIMER) else "run `pulsar page`"))
    written = Look(box).memory.get("written")
    age = (time.time() - written) / 60 if written else None
    failed = state.load(trouble.outage_file(), {}).get("why")
    out.append((age is not None and age < 20, "the last state written", (f"{age:.0f} minutes ago" if age is not None else "none yet") + (f". Since then: {failed}" if failed else "")))
    address, org = page_setup().get("address"), page_setup().get("site")
    if org:
        try:
            out.append((not site.problem(org), "nothing else is at the page's address", site.problem(org)))
        except BoxError as error:
            out.append((False, "nothing else is at the page's address", f"not known: {error}"))
    out.append((True if address else None, "the page's address", address or "not set: `pulsar page` gives it one"))
    return out


__all__ = ["cmd_look", "cmd_page", "doctor_lines", "write_state", "page_on"]
