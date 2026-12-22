"""The control page's loop on this computer (`pulsar page-look`, by a timer each minute), and its
setup (`pulsar page`)."""
import fcntl
import hashlib
import json
import os
import re
import sys
import time

from . import core, inbox, show, state, talks
from .statebox import BoxError, Moved, StateBox, agents_reach, ask_github, page_on, page_setup, setup_file

ALIVE_SECONDS = 8 * 60       # state.json is written again after this time, changed or not: the page shows the last sign of life
TALK_SECONDS = float(os.environ.get("PULSAR_TALK_LOOK") or 5)
PLANNER_QUIET = float(os.environ.get("PULSAR_PLANNER_QUIET") or 60)  # several answers in a row start one planner
SEND_BYTES = 24_000_000  # of new pictures in one commit, so that a slow line does not hold the state up
TIMER = "page"
STATE_REPO = "pulsar-state"  # the page looks for this name, in the account of its token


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
    """GitHub's part of the state, read again when something changed or it is old."""
    path, note = state.folder(repo) / "github.json", state.folder(repo) / "github.note"
    known, mark = state.load(note, {}), runs_mark(repo)
    if again or not path.exists() or known.get("runs") != mark or time.time() - known.get("at", 0) > ALIVE_SECONDS:
        state.save(path, state.read_github(repo, url))
        state.save(note, {"at": time.time(), "runs": mark})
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
    note.unlink(missing_ok=True)
    core.start_apart(f"answered-{planner['id']}", "run", planner["id"])
    return True


class Look:
    """One look at the state repository, for each repository of this computer that is on the page."""

    def __init__(self, box):
        self.box, self.file = box, core.STATE / "page" / core.slug(box.full) / "look.json"
        self.memory = state.load(self.file, {})

    def once(self, force=False):
        """Requests in, then state out. Returns whether to look again soon: a talk is open, or a request waits."""
        repos = [r for r in page_setup().get("repos", []) if full_of(url_of(r))]
        sha, etag = self.box.head("" if force else self.memory.get("etag", ""))
        asked = sha is not None and sha != self.memory.get("head") or self.memory.get("again")
        fresh = {}
        if asked:
            head = self.box.fetch()
            files = self.box.files(head)
            for repo in repos:
                full = full_of(url_of(repo))
                if any(p.startswith(f"{full}/requests/") for p in files):
                    policy = core.policy_of(core.base_clone(repo, url_of(repo)))
                    gone, fresh[repo] = inbox.handle(self.box, repo, url_of(repo), full, head, files, policy)
                    self.memory.setdefault("delete", []).extend(gone)
                    self.keep()
            self.memory["head"] = head
            self.memory["again"] = self.left(repos, files)
        near = False
        self.memory["more"] = False
        for repo in repos:
            near = talks.tend(repo, url_of(repo)) or near
            planner_soon(repo)
        self.write(repos, fresh, force)
        if sha is not None:  # an etag of a commit that was replaced meanwhile says nothing
            self.memory["etag"] = etag if self.memory.get("head") == sha else ""
        self.keep()
        return near or self.memory.get("again", False) or self.memory["more"]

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
            data = state.build(repo, full, github_part(repo, url_of(repo), force or fresh.get(repo, False)), talks.shown(repo))
            mark = digest(data)
            if due or marks.get(repo) != mark:
                built[full], marks[repo] = data, mark
                media[full] = {f"{full}/media/{name}": show.store(repo) / name for name in show.named_in(data)}
        gone = set(self.memory.get("delete", []))
        if not built and not gone:
            return
        stamp = state.utc()
        changes = {f"{full}/state.json": json.dumps(dict(data, written=stamp), ensure_ascii=False).encode() for full, data in built.items()}
        pictures = True
        for _ in range(6):
            head = self.box.fetch()
            files = self.box.files(head)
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
        waits = self.left(repos, files)
        self.memory.update(short=left, more=left)  # the rest goes with the next look, at once
        self.memory.update(head=commit, written=time.time(), marks=marks, delete=[], again=waits)
        self.keep()


def write_state(repo):
    """Write the state now, for the end of a run. Returns one line, and never raises."""
    held = lock_of("page.lock", wait=False)
    if held is None:
        return "the page's loop writes it"
    try:
        Look(StateBox(page_setup()["state_repo"])).once(force=True)
        return f"written to {page_setup()['state_repo']}"
    except (BoxError, core.ConnectorError, RuntimeError, ValueError, OSError, KeyError, TypeError, SystemExit) as error:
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
    try:
        while True:
            near = look.once()
            if not near or core.INSTALLED.resolve() != began and not any(thread.is_alive() for thread in talks.RUNNING.values()):
                return
            time.sleep(TALK_SECONDS)
    except (BoxError, core.ConnectorError, RuntimeError, ValueError, OSError, KeyError, TypeError) as error:
        core.die(f"the control page: {(str(error).splitlines() or ['no answer'])[0]}")


# --- setup --------------------------------------------------------------------

def yes_to_create(full, given):
    """The person's yes to a new repository, with its exact name in front of them."""
    if given:
        return given == full
    if not sys.stdin.isatty() or core.in_agent_session():
        return False
    return input(f"Create the PRIVATE repository {full} on GitHub? It holds what the page shows. Type yes: ").strip().lower() in ("yes", "y")


def write_setup(data):
    core.SECRETS.mkdir(parents=True, exist_ok=True)
    core.write_whole(setup_file(), json.dumps(data, indent=2) + "\n")


def cmd_page(args):
    """Set the control page up for the repository of this folder, or take it off."""
    if os.environ.get("PULSAR_CAN"):
        core.die("the control page is the owner's; an agent session does not set it up")
    repo, now = args.repo or core.repo_here(), page_setup()
    if args.address is not None:
        address = args.address.rstrip()
        if address and not re.fullmatch(r"https://[\w.-]+(:\d+)?(/[\w./~-]*)?", address):
            core.die("the address starts with https:// and holds no query")
        now["address"] = address
    if args.off:
        now["repos"] = [r for r in now.get("repos", []) if r != repo]
        write_setup(now)
        if not now["repos"]:
            core.connectors.timer().remove(TIMER)
        print(f"{repo}: the control page gets no more state and sends no more requests. "
              f"{now.get('state_repo') or 'No state repository'} stays on GitHub: delete it there if you want")
        return

    def step(ok, item, detail=""):
        print(("pass  " if ok else "FAIL  ") + item + (f": {detail}" if detail else ""))
        if not ok:
            sys.exit(1)

    url = url_of(repo)
    step(bool(full_of(url)), f"{repo} runs with pulsar here", "" if url else "run `pulsar setup` in the repository first")
    try:
        status, _, me = ask_github("user")
        step(status == 200 and bool(me), "the `gh` login of this computer", (me or {}).get("login") or "run `gh auth login`")
        full = f"{me['login']}/{STATE_REPO}"
        if full.lower() == full_of(url).lower():
            core.die(f"{full} is the page's own repository: it gets no agents")
        base = core.base_clone(repo, url)
        step(core.may(me, core.policy_of(base), "control"), "your login is trusted in this repository",
             "" if core.may(me, core.policy_of(base), "control") else f"name {me['login']} in `[trust] people` of .skills/pulsar/config.toml")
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
        repos = sorted({*(now.get("repos", []) if now.get("state_repo", full) == full else []), repo})
        write_setup({**now, "state_repo": full, "repos": repos})
        held = lock_of("page.lock", wait=True)
        try:
            Look(box).once(force=True)
        finally:
            held.close()
        step(repo in Look(box).memory.get("marks", {}), "the state is written", f"{full}/{full_of(url)}/state.json".replace(full + "/", "", 1))
        core.connectors.timer().install(TIMER, [core.INSTALLED, "page-look"], {"PATH": core.unit_path()}, "*-*-* *:*:00", exact=True)
        step(True, "this computer looks for requests each minute")
    except (BoxError, core.ConnectorError, core.AppError, RuntimeError, ValueError, OSError, KeyError, TypeError) as error:
        step(False, "the control page", (str(error).splitlines() or ["no answer"])[0])
    address = page_setup().get("address")
    if not address:
        print("\nThe page has no address yet. Host the folder `web/` at a web address that holds nothing else: another page there\n"
              "could read its token. docs/control-page.md says how. Then: `pulsar page --address https://<where it is>`")
    print(f"\n{'The page: ' + address if address else 'After that'}\nOne step is yours there: tap \"Open GitHub\", choose \"Only select repositories\" "
          f"and then {full} alone, and paste the token in the page.")


def doctor_lines(repo, url):
    """(ok, item, detail) for `pulsar doctor`; one note when the page is not set up."""
    if not page_on(repo):
        return [(None, "the control page", "not set up here: `pulsar page`")]
    out, full = [], page_setup()["state_repo"]
    box = StateBox(full)
    try:
        box.private()
        out.append((True, "the state repository is private", full))
        box.files(box.fetch())
        out.append((True, "the state repository holds pulsar's files only", ""))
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
    out.append((age is not None and age < 20, "the last state written", f"{age:.0f} minutes ago" if age is not None else "none yet"))
    address = page_setup().get("address")
    out.append((True if address else None, "the page's address", address or "not set: `pulsar page --address https://...`"))
    return out


__all__ = ["cmd_look", "cmd_page", "doctor_lines", "write_state", "page_on"]
