"""The desk: a session asks here for what its own token may not do on GitHub, and the runner does it.

A session's token reads code and writes none, so no command of a session, however it is written,
puts code on GitHub. `pulsar push`, `pull`, `verdict`, `merge` and `drop` leave a request in the
working copy. The runner takes it outside the sandbox, checks it against GitHub and its own clone,
and acts with a token that lives for this one request and that no session can read. A request is
data from the session: nothing in it is run, no link is followed, and no git of the runner opens
the session's repository. Commits come as a git bundle, which the session makes in its sandbox."""
import contextlib
import datetime as dt
import json
import os
import re
import shlex
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from pathlib import Path

from . import pause
from .bridge import core, load, trouble
from .bridge.plain import cut

ASKS, ANSWERS = "asks", "answers"  # in the session's scratch folder; beside the working copy, where a session cannot write
WAIT_SECONDS = 240
BEGUN_SECONDS = 7 * 86400  # after it, work of another agent that nobody merged and that no pull request has stops nobody
DECISION_SECONDS = 600  # from the command that the guard saw to its request
BUNDLE_BYTES = 300_000_000
WORKFLOWS = ".github/workflows/"
SHA = re.compile(r"[0-9a-f]{40}")
FAULTS = (RuntimeError, ValueError, OSError, KeyError, TypeError, SystemExit, subprocess.SubprocessError)


class No(Exception):
    """Why the desk does not do it, and how to do it right."""


class Moved(No):
    """The reference on GitHub is not where the push expected it."""


class Declined(No):
    """GitHub itself does not take the push."""


def work_branch_of(agent):
    return f"{core.PREFIX}{core.slug(agent)}/"


# --- the session's side ------------------------------------------------------------------------

def session_folder(kind):
    note = os.environ.get("PULSAR_SESSION")
    if not note:
        core.die(f"`pulsar {kind}` is for an agent session. In your own session, use git and GitHub as you always do")
    return Path(note).parent


def served(work):
    """Whether the runner opened a desk for this working copy."""
    return (Path(work).parent / ANSWERS).is_dir()


def send(kind, bundle=None, **given):
    """Leave a request and wait for the runner. Returns its sentence, or stops with its refusal."""
    ok, text = exchange(session_folder(kind), kind, bundle, **given)
    return text if ok else core.die(text)


def exchange(beside, kind, bundle=None, wait=WAIT_SECONDS, **given):
    """(done, one text) of a request that is left for the runner beside `beside`."""
    name = str(uuid.uuid4())
    answer = beside / ANSWERS / f"{name}.json"
    # The session guard comes here too, outside the sandbox, while programs of the session run: each folder
    # is opened without following a link, and every write goes through that handle.
    try:
        at = os.open(beside / "work", os.O_RDONLY | os.O_DIRECTORY)
        for part in (core.SCRATCH, ASKS):
            with contextlib.suppress(FileExistsError):
                os.mkdir(part, dir_fd=at)
            inner = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=at)
            os.close(at)
            at = inner
    except OSError:
        return False, f"`{core.SCRATCH}` is a link or no folder: remove it, and make the folder again"
    try:
        if bundle:  # only a session's own command brings one, and git runs in its sandbox
            bundle(beside / "work" / core.SCRATCH / ASKS / f"{name}.bundle")
        with os.fdopen(os.open(f"{name}.part", os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=at), "w") as part:
            part.write(json.dumps(dict(given, do=kind)))
        os.rename(f"{name}.part", f"{name}.json", src_dir_fd=at, dst_dir_fd=at)
        end = time.monotonic() + wait
        while time.monotonic() < end:
            if answer.exists():
                said = json.loads(answer.read_text())
                return said["ok"], said["text"]
            time.sleep(0.1)
    finally:
        for ending in ("bundle", "part", "json"):
            with contextlib.suppress(OSError):
                os.unlink(f"{name}.{ending}", dir_fd=at)
        os.close(at)
    return False, ("the runner did not answer. Look at GitHub before you try again: it may be done")


def own_git(*args):
    """Git in the folder of the command, in the session's own sandbox."""
    return subprocess.run(["git", *args], capture_output=True, text=True)


def cmd_push(args):
    session_folder("push")
    here = own_git("symbolic-ref", "--short", "-q", "HEAD").stdout.strip()
    branch = args.branch or here
    if not branch:
        core.die("no branch is checked out here: write `pulsar push <branch>`")
    at = own_git("rev-parse", "-q", "--verify", f"refs/heads/{branch}^{{commit}}")
    if at.returncode != 0 and args.dry_run:  # a trial of the way itself: the runner takes a commit that changes nothing
        return print(send("push", branch=branch, sha="", was="", new=False, force=False, dry=True))
    if at.returncode != 0:
        core.die(f"there is no branch {branch} here")
    sha, known = at.stdout.strip(), f"refs/remotes/origin/{branch}"
    was = own_git("rev-parse", "-q", "--verify", known).stdout.strip()
    new = own_git("rev-list", "--max-count=1", sha, "--not", "--remotes=origin").stdout.strip()

    def bundle(path):
        own_git("update-ref", "refs/pulsar/push", sha)
        made = own_git("bundle", "create", str(path), "refs/pulsar/push", "--not", "--remotes=origin")
        if made.returncode != 0:
            core.die(f"git could not pack the commits: {core.last_line(made.stderr, 'no reason given')}")
    print(send("push", bundle=bundle if new else None, branch=branch, sha=sha, was=was, new=bool(new), force=args.force, dry=args.dry_run))
    if not args.dry_run:
        own_git("update-ref", known, sha)


def text_of(path):
    try:
        return Path(path).read_text().strip()
    except (OSError, ValueError) as error:
        core.die(f"{path} cannot be read: {error}")


def cmd_pull(args):
    branch = args.branch or own_git("symbolic-ref", "--short", "-q", "HEAD").stdout.strip()
    print(send("pull", branch=branch, title=args.title, body=text_of(args.body)))


def cmd_verdict(args):
    print(send("verdict", number=args.number, sha=args.commit, approve=args.approve, body=text_of(args.text)))


def cmd_merge(args):
    print(send("merge", number=args.number))


def cmd_drop(args):
    print(send("drop", branch=args.branch))


def comment(here, number, body):
    """Post a session's comment. GitHub may ask for more on a pull request than a session's token has:
    then the runner posts it."""
    try:
        core.gh(here, f"repos/{{owner}}/{{repo}}/issues/{number}/comments", "POST", {"body": body})
    except RuntimeError as error:
        if not re.search(r"HTTP 403|not accessible", str(error)):
            raise
        send("comment", number=number, body=body)


# --- the runner's side ---------------------------------------------------------------------------

class Hands:
    """What the runner acts with on GitHub for one request: a token made for it and ended after it."""

    def __init__(self, routine):
        self.routine = routine
        self.owner, self.name = core.github_name(routine["url"])

    def __enter__(self):
        self.token = core.app_token(self.routine["repo"], self.routine["url"], "runner")
        return self

    def __exit__(self, *_):
        with contextlib.suppress(core.AppError):
            core.github_call("/installation/token", self.token, "DELETE")

    def api(self, path, method="GET", data=None):
        return core.github_call(f"/repos/{self.owner}/{self.name}{path}", self.token, method, data)

    def every(self, path):
        return core.each_page(self.api, path)

    def remote(self, folder, *args, spec, check=True):
        """`git fetch` or `git push` between GitHub and the runner's own `folder`."""
        url, env = f"https://github.com/{self.owner}/{self.name}.git", core.session_env(self.routine)
        git(folder, "config", "remote.origin.url", url)
        core.straight(folder, self.owner, self.name)
        for key in core.OWNERS_LOGIN:
            env.pop(key, None)
        # By a file that only this user reads and that is gone after it: other programs of the user read the
        # environment and the arguments of each program.
        with tempfile.NamedTemporaryFile("w", prefix="login-", dir=private_folder()) as login:
            login.write(f"username=x-access-token\npassword={self.token}\n")
            login.flush()
            command = ["git", "-C", str(folder), "-c", f"core.hooksPath={os.devnull}", "-c", "credential.helper=", "-c",
                       f"credential.helper=!f() {{ cat {shlex.quote(login.name)}; }}; f"]
            done = subprocess.run([*command, *args, url, spec], env=dict(env, GIT_TERMINAL_PROMPT="0", LC_ALL="C"), capture_output=True, text=True, timeout=WAIT_SECONDS / 2)
        if check and done.returncode != 0:
            raise No(f"git {args[0]} failed: {core.last_line(done.stderr, 'no reason given')}")
        return done

    def push(self, folder, spec, lease, dry=False):
        """Push one ref of the runner's own `folder`, only if it is still at `lease` on GitHub."""
        ref = spec.split(":", 1)[1]
        done = self.remote(folder, "push", "-q", *(["--dry-run"] if dry else []), f"--force-with-lease={ref}:{lease}", spec=spec, check=False)
        if done.returncode != 0:
            if re.search(r"stale info|already exists|fetch first|cannot lock ref|incorrect old value|failed to update ref", done.stderr):
                raise Moved(f"`{ref.removeprefix('refs/heads/')}` changed on GitHub at the same moment. Run `git fetch origin`, look at it, then try again")
            said = [line.strip() for line in done.stderr.splitlines() if re.search(r"rejected|remote:|fatal:|error:", line)]
            raise (Declined if "[remote rejected]" in done.stderr else No)("GitHub refused the push: " + "; ".join(said[-3:] or ["no reason given"])[:400])


def private_folder():
    """In the runner's state, which no session reads with any tool."""
    folder = core.STATE / "desk"
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    return folder


def git(folder, *args, check=True, data=None):
    """Git in a folder that is the runner's own: its clone, or a `tray`. `data` is bytes for its input."""
    given = {} if data is None else {"input": data.decode(errors="surrogateescape")}
    done = subprocess.run(["git", "-C", str(folder), *args], capture_output=True, text=True, encoding="utf-8", errors="surrogateescape", timeout=WAIT_SECONDS / 2, **given)
    if not check:
        return done
    if done.returncode != 0:
        raise No(f"git {args[0]} failed: {core.last_line(done.stderr, 'no reason given')}")
    return done.stdout.strip()


def tip(folder, branch):
    """The commit of a branch on GitHub, as the clone knows it; "" when there is none."""
    return git(folder, "rev-parse", "-q", "--verify", f"refs/remotes/origin/{branch}", check=False).stdout.strip()


@contextlib.contextmanager
def tray(base):
    """A git repository of the runner's own for one request: it has the clone's commits and branches,
    and what a bundle brings stays out of the clone."""
    with tempfile.TemporaryDirectory(prefix="pulsar-desk-") as made:
        git(made, "init", "-q", "--bare")
        git(made, "remote", "add", "origin", git(base, "remote", "get-url", "origin"))
        common = git(base, "rev-parse", "--path-format=absolute", "--git-common-dir")
        (Path(made) / "objects/info/alternates").write_text(f"{common}/objects\n")
        (Path(made) / "packed-refs").write_text("".join(
            f"{line}\n" for line in git(base, "for-each-ref", "--format=%(objectname) %(refname)", "refs/remotes/origin").splitlines()
            if not line.endswith(" refs/remotes/origin/HEAD")))
        yield Path(made)


class Desk:
    """The runner's side for one session."""

    def __init__(self, work, routine, config, held=None):
        from .locks import Locks
        self.locks = held or Locks(routine)
        self.work, self.routine, self.config = Path(work), routine, config
        self.can, self.agent = routine.get("can", "code"), routine.get("agent") or routine["id"]
        self.target = routine.get("target", "")
        self.answers = self.work.parent / ANSWERS
        self.answers.mkdir(exist_ok=True)
        self.seen = set(self.names())  # what a session that was cut left behind is not done now
        self.stop = threading.Event()
        self.thread = threading.Thread(target=self.serve, daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *_):
        """The request that runs is ended first: a push is not left half done."""
        self.stop.set()
        self.thread.join(timeout=WAIT_SECONDS)

    def names(self):
        try:
            return [n[:-5] for n in os.listdir(self.work / core.SCRATCH / ASKS) if re.fullmatch(r"[0-9a-f-]{36}\.json", n)]
        except OSError:
            return []

    def serve(self):
        while not self.stop.wait(0.15):
            self.locks.renew()
            for name in sorted(set(self.names()) - self.seen):
                self.seen.add(name)
                ok, text = self.answer(name)
                try:
                    core.write_whole(self.answers / f"{name}.json", json.dumps({"ok": ok, "text": text}))
                except (OSError, ValueError) as error:  # a full disk ends no later request, nor the locks' signs
                    print(f"{self.routine['id']}: an answer could not be written: {core.first_line(error)}", file=sys.stderr)

    def answer(self, name):
        """(done, one text) of a request. Whatever goes wrong is an answer: a doubt does nothing."""
        try:
            given = json.loads(core.plain_file(self.work, f"{core.SCRATCH}/{ASKS}/{name}.json", 1_000_000) or b"")
            act = {"push": self.push, "pull": self.pull, "verdict": self.verdict, "merge": self.merge, "drop": self.drop,
                   "comment": self.comment, "take": self.take, "held": self.held, "log": self.log}[given["do"]]
            if pause.on(self.routine["repo"]) and not self.asked_for(given):
                raise No("pulsar is paused here, so nothing goes to GitHub: commit, write your report and end")
            base = core.base_clone(self.routine["repo"], self.routine["url"])
            with Hands(self.routine) as hands:
                return True, act(given, name, base, hands)
        except (No, core.Refused) as why:
            return False, str(why)
        except subprocess.TimeoutExpired:
            return False, "GitHub did not answer in time. Look at GitHub, then try again"
        except SystemExit as stop:
            return False, str(stop.code).removeprefix("pulsar: ")
        except Exception as error:  # noqa: BLE001 - told to the session, and nothing was assumed
            return False, f"it was not done: {core.first_line(error)[:300]}"

    def asked_for(self, given):
        """`pulsar review <n>` works in the person's own pause: the verdict and comments of that pull request, and what
        only reads or holds a lock. No merge: that waits for the end of the pause."""
        number = self.routine.get("asked_for")
        return bool(number) and not pause.why(self.routine["repo"]) and (
            given["do"] in ("take", "held", "log") or given["do"] in ("verdict", "comment") and str(given.get("number")) == str(number))

    # -- what each request must be

    def role(self, *cans):
        if self.can not in cans:
            raise No(f"a `{self.can}` session does not do this: it is for {' and '.join(f'`{c}`' for c in cans)} sessions")

    @contextlib.contextmanager
    def guard(self):
        """The session guard's rules and memory, held as for a tool call."""
        guard = core.Guard(self.work)
        try:
            yield guard
        finally:
            guard.save()
            guard.lock.close()

    def decided(self, act, given):
        """A decision counts only when the model itself typed it: the session guard, which runs outside the
        sandbox, noted that very command. The code under review runs in the same sandbox as the reviewer's
        commands and can leave a request here too, so a request alone decides nothing."""
        with self.guard() as guard:
            noted, read = guard.memory.pop("decision", None) or {}, guard.memory.get("read", [])
        if type(given["number"]) is not int or noted.get("act") != act or noted.get("number") != given["number"] \
                or act == "verdict" and noted.get("approve") is not given["approve"] \
                or not 0 <= time.time() - noted.get("at", 0) <= DECISION_SECONDS:
            raise No(f"nobody typed this decision. Write `pulsar {act} {given['number']} ...` as a command of its own, not in a script")
        return read

    def shut(self, base):
        """The branches that no request changes, whatever they are called."""
        return {core.default_branch(base), self.target, core.COLLECT, *core.merge_policy(base)["owner_branches"]}

    def own_branch(self, branch, base):
        """A work branch of this very agent, by its whole name."""
        mine = work_branch_of(self.agent)
        if not isinstance(branch, str) or not re.fullmatch(re.escape(mine) + r"[A-Za-z0-9_][\w.-]*", branch, re.A) \
                or ".." in branch or branch.endswith((".lock", ".")) or branch in self.shut(base):
            raise No(f"you push only to your own work branches, `{mine}<name>`, not to `{str(branch)[:100]}`. "
                     f"Make one: `git switch -c {mine}issue-<n>`")
        return branch

    def protected(self, folder, sha, base):
        """The files that a commit changes, and those of them that only a person changes. The rules come
        from the accepted commit. A file that is as it is on the default or the target branch is no change."""
        from . import consent
        main = tip(folder, core.default_branch(base))
        fork = git(folder, "merge-base", "--all", main, sha, check=False)
        if fork.returncode != 0:
            raise No("this branch has no commit in common with the default branch. Start it from your target branch")
        def differs(start):
            return set(filter(None, git(folder, "diff", "--name-only", "--no-renames", "--no-ext-diff", "-z", start, sha).split("\0")))
        # Two branches that were merged crosswise have several commits in common: a change since any of them counts.
        changed = set.union(*map(differs, fork.stdout.split()))
        for start in filter(None, [main, self.target and tip(folder, self.target)]):
            changed &= differs(start)
        rules = core.guard_lists(consent.show(*consent.accepted_at(base), consent.GUARD) or "", self.config)
        rules += [f for a in core.connectors.AGENTS.values() for f in a.started_files]
        return changed, sorted(f for f in changed if any(core.path_matches(f, r) for r in rules))

    def not_ours(self, folder, sha):
        """The first new commit that names another address than the agents' app, or "". A commit of somebody else that
        a rebase or a cherry-pick made again keeps its author and the time, so it is on GitHub too."""
        def named(*which):
            return [line.split("\0") for line in git(folder, "log", "--format=%h%x00%ce%x00%ae%x00%at", *which).splitlines()]
        ours = core.app_identity(self.routine["repo"])["email"]
        odd = [commit for commit in named(sha, "--not", "--remotes=origin") if commit[1:3] != [ours, ours]]
        there = {tuple(commit[2:]) for commit in named("--remotes=origin")} if odd else set()
        return next((commit[0] for commit in odd if commit[1] != ours or tuple(commit[2:]) not in there), "")

    # -- the requests

    def take(self, given, name, base, hands):
        """The lock of what the session starts on: an issue, or a pull request by its number, its branch or a commit of it.
        A reviewer checks out a commit by its whole number: a branch in the working copy can be old, and the code
        under review can move it."""
        wanted, pull = str(given["what"]), None
        if self.can == "review":
            pull = next((p for p in ours(hands.every("/pulls?state=open"), base)
                         if wanted in (str(p["number"]), p["head"]["ref"]) or len(wanted) > 6 and p["head"]["sha"].startswith(wanted)), None)
            if pull and not re.fullmatch(r"\d{1,9}|[0-9a-f]{40}", wanted):
                raise No(f"check #{pull['number']} out by its commit, so that your verdict is about what you read: git fetch origin && git checkout --detach {pull['head']['sha']}")
            wanted = pull["number"] if pull else ""
        if re.fullmatch(r"\d{1,9}", str(wanted)):
            if self.can == "code":
                self.not_begun(base, hands, wanted)
            self.locks.take(f"{'pull' if self.can == 'review' else 'issue'}-{wanted}", hands)
        return ""

    def begun(self, base):
        """{issue: [(branch, commit)]}: work of the project's other agents that is on GitHub and not in the target
        yet. A lock ends with its session, and the label can still say that the issue is free."""
        found, into = {}, [t for t in (self.target and tip(base, self.target), tip(base, core.default_branch(base))) if t]
        for line in git(base, "for-each-ref", "--format=%(objectname) %(committerdate:unix) %(refname:lstrip=3)", f"refs/remotes/origin/{core.PREFIX}").splitlines():
            sha, when, branch = line.split(" ", 2)
            issue = re.fullmatch(re.escape(core.PREFIX) + r"[\w.-]+/issue-(\d+)", branch)
            if issue and not branch.startswith(work_branch_of(self.agent)) and time.time() - int(when) < BEGUN_SECONDS \
                    and git(base, "rev-list", "--max-count=1", sha, "--not", *into):
                found.setdefault(issue.group(1), []).append((branch, sha))
        return found

    def not_begun(self, base, hands, issue):
        """Refuse an issue that another agent has under way. Its branch stays that agent's: it goes on with it."""
        there = self.begun(base).get(str(issue), [])
        opened = ours(hands.every("/pulls?state=open"), base)
        there += [(p["head"]["ref"], p["head"]["sha"]) for p in opened if re.fullmatch(re.escape(core.PREFIX) + rf"[\w.-]+/issue-{int(issue)}", p["head"]["ref"])
                  and not p["head"]["ref"].startswith(work_branch_of(self.agent))]
        for branch, sha in there:
            if any(p["head"]["ref"] == branch for p in opened) or not finished(hands, base, branch, sha, self.target):
                raise No(f"#{issue} is under way: the {branch.split('/')[-2]} has work for it on `{branch}`. Take the next one")

    def held(self, given, name, base, hands):
        """What other agents work on, here and on other computers: `pulsar issues` and `pulsar pulls` leave it out."""
        begun = {f"issue-{n}": work[0][0] for n, work in self.begun(base).items()} if self.can == "code" else {}
        return json.dumps({**begun, **self.locks.held(hands)})

    def log(self, given, name, base, hands):
        """The end of the log of each failed job of a run. The log lies on another host, which no session reaches."""
        if type(given["run"]) is not int:
            raise No("name the run by its id: `pulsar runs` lists them")
        run = hands.api(f"/actions/runs/{given['run']}")
        if not core.own_run(run, core.policy_of(base)):
            raise No("this run is of a fork or another repository, so its log is anybody's text: leave it")
        jobs = [j for j in hands.api(f"/actions/runs/{given['run']}/jobs?per_page=100").get("jobs", []) if j.get("conclusion") in ("failure", "timed_out")]
        out = []
        for job in jobs[:5]:
            text = core.github_file(f"/repos/{hands.owner}/{hands.name}/actions/jobs/{int(job['id'])}/logs", hands.token, 20_000_000)
            lines = [re.sub(r"^\S+Z ", "", line)[:400] for line in re.sub(r"\x1b\[[0-9;]*[A-Za-z]", "", text).splitlines()]
            out += [f"=== {job.get('name')}: {job.get('conclusion')}", *lines[-150:]]
        return "\n".join(out) or f"no job of this run failed: it is {run.get('conclusion') or run.get('status')}"

    def push(self, given, name, base, hands):
        self.role("code")
        branch, sha, was = self.own_branch(given["branch"], base), str(given["sha"]), str(given["was"])
        if not sha and given["dry"]:
            sha = tip(base, core.default_branch(base))
        if not SHA.fullmatch(sha) or was and not SHA.fullmatch(was):
            raise No("a push names whole commit ids")
        with tray(base) as folder:
            if given["new"]:
                data = core.plain_file(self.work, f"{core.SCRATCH}/{ASKS}/{name}.bundle", BUNDLE_BYTES)
                if data is None:
                    raise No(f"the commits did not arrive, or they are larger than {BUNDLE_BYTES // 1_000_000} MB. Take large files out of them")
                (folder / "in.bundle").write_bytes(data)
                # Git before 2.46 does not check the objects of a bundle that it fetches, so its pack is checked here.
                checked = git(folder, "index-pack", "--stdin", "--fix-thin", "--fsck-objects", check=False, data=data.partition(b"\n\n")[2])
                if checked.returncode != 0:
                    raise No("the commits cannot be taken: " + core.last_line(checked.stderr, "no reason given"))
                got = git(folder, "fetch", "-q", "--no-tags", str(folder / "in.bundle"), "refs/pulsar/push:refs/pulsar/new", check=False)
                if got.returncode != 0:
                    raise No("the commits cannot be taken: " + core.last_line(got.stderr, "no reason given")
                             + ". Run `git fetch origin`, then try again")
                if git(folder, "rev-parse", "refs/pulsar/new") != sha:
                    raise No("the commits that arrived are not the one that was named")
            elif git(folder, "cat-file", "-t", sha, check=False).stdout.strip() != "commit":
                raise No("GitHub does not have this commit. Run `git fetch origin`, then try again")
            if name := self.not_ours(folder, sha):
                raise No(f"commit {name} names somebody else as who made it. Commit with the name and the address that the session has: "
                         "`git rebase --exec 'git commit --amend --no-edit --reset-author' <the commit before it>`")
            if tip(folder, branch) != was:
                raise No(f"`{branch}` exists already: another session has this task. Take the next one" if not was else
                         f"`{branch}` changed on GitHub since you read it. Run `git fetch origin`, and bring its commits into yours")
            if was and not given["force"] and git(folder, "merge-base", "--is-ancestor", was, sha, check=False).returncode != 0:
                raise No("this push would drop commits that are on GitHub. After a rebase of your own branch, use `pulsar push --force`")
            touched = self.protected(folder, sha, base)[1]
            if touched:
                raise No("this branch changes protected files, which only the human changes: " + ", ".join(touched[:8])
                         + ". Take that change out: `git checkout origin/HEAD -- <file>`, then commit. To propose it, ask with `pulsar ask`")
            issue = re.search(r"/issue-(\d+)", branch)
            if issue and not given["dry"]:
                self.not_begun(base, hands, issue.group(1))
                self.locks.take(f"issue-{issue.group(1)}", hands)
                with self.guard() as guard:
                    guard.trusted_issue(issue.group(1), "claiming an issue")
                    guard.task(issue.group(1), False)
            hands.push(folder, f"{sha}:refs/heads/{branch}", was, given["dry"])
        return f"{branch} could go to GitHub" if given["dry"] else f"{branch} is at {sha[:10]} on GitHub"

    def pull(self, given, name, base, hands):
        """Open the pull request of a pushed branch, into the target, or give an open one its new text."""
        self.role("code")
        branch, title, body = self.own_branch(given["branch"], base), " ".join(str(given["title"]).split()), str(given["body"]).strip()
        if not self.target or self.target == core.default_branch(base):
            raise No("this session has no target branch of the agents, so it opens no pull request")
        sha = tip(base, branch)
        if not sha:
            raise No(f"`{branch}` is not on GitHub: `pulsar push` first")
        core.refuse_mention(f"{title}\n{body}")
        issue = re.search(r"/issue-(\d+)", branch)
        if issue:
            named = re.findall(r"\b(?:fix(?:es|ed)?|close[sd]?|resolve[sd]?) #(\d+)", body, re.I)
            if not re.match(rf"Fixes #{issue.group(1)}: \S", body) or set(named) != {issue.group(1)}:
                raise No(f"one pull request is for one issue. The text starts with `Fixes #{issue.group(1)}: <what fixed it>`, and closes no other issue")
        with self.guard() as guard:
            guard.pull_body(body, body)
        with tray(base) as folder:
            changed, touched = self.protected(folder, sha, base)
        if touched:
            raise No("this branch changes protected files: " + ", ".join(touched[:8]))
        if not changed:
            raise No("this branch changes nothing yet")
        ci = {f for f in changed if f.startswith(WORKFLOWS)}
        if ci and ci != changed:
            raise No(f"a change of the CI goes alone in its own pull request. Take {', '.join(sorted(ci)[:5])} out of this one")
        opened = [p for p in ours(hands.every("/pulls?state=open"), base) if p["head"]["ref"] == branch and p["base"]["ref"] == self.target]
        if opened:
            hands.api(f"/pulls/{opened[0]['number']}", "PATCH", {"title": title, "body": body})
            made = opened[0]
        else:
            made = hands.api("/pulls", "POST", {"title": title, "body": body, "head": branch, "base": self.target})
        if ci:
            hands.api(f"/issues/{made['number']}/labels", "POST", {"labels": ["ci"]})
        if issue:
            with self.guard() as guard:
                guard.memory.setdefault("pulls", {})[str(made["number"])] = issue.group(1)
        return f"#{made['number']} {'has the new text' if opened else 'is open'}: {made.get('html_url', '')}"

    def reviewed(self, given, hands, doing):
        """The pull request that a reviewer names, when it is one that the reviewer decides."""
        self.role("review")
        if type(given["number"]) is not int:
            raise No("name the pull request by its number")
        pull = hands.api(f"/pulls/{given['number']}")
        if pull.get("state") != "open":
            raise No(f"#{given['number']} is not open")
        with self.guard() as guard:
            guard.own_pull(pull, doing)
        self.locks.take(f"pull-{given['number']}", hands)
        return pull

    def verdict(self, given, name, base, hands):
        """The reviewer's decision, whole: the comment, the status on the commit that was read, and then
        the merge, or the issue back to the builder."""
        self.role("review")
        read = self.decided("verdict", given)
        pull, number = self.reviewed(given, hands, "posting its status"), given["number"]
        # Nothing of the working copy counts here, because the code under review runs there too. `read` are the
        # commits that the reviewer's own commands named, kept by the session guard where no session writes.
        sha = pull["head"]["sha"]
        if sha not in read or given.get("sha") and not sha.startswith(str(given["sha"]).lower()):
            raise No(f"#{number} is at {sha[:10]}, and you did not check that commit out in this session. "
                     f"Run `git fetch origin && git checkout --detach {sha}`, read that, then decide")
        if not str(given["body"]).strip():
            raise No("say in the text what you checked, or what must change")
        core.refuse_mention(given["body"])
        with self.guard() as guard:  # a status is the commit's, so it counts for each pull request with this head
            for other in ours(hands.api(f"/commits/{sha}/pulls"), base):
                if other.get("state") == "open" and other["head"]["sha"] == sha:
                    guard.own_pull(other, "posting its status")
        rules = core.merge_rules(self.routine, base, hands)
        agents = core.pull_kind(pull, rules["policy"]) == "agent"
        if given["approve"]:
            checks = core.checks_of(hands.api, sha)
            if checks in ("failure", "pending") or checks == "none" and rules["runs_checks"]:
                raise No({"failure": f"a check of #{number} failed: send it back", "pending": f"the checks of #{number} still run: ask again in 5 minutes",
                          "none": f"no check ran on #{number}, and `[ci] runs_checks` is true: leave it to the next review session"}[checks])
            if agents:
                with tray(base) as folder:
                    touched = self.protected(folder, sha, base)[1]
                if touched:
                    raise No(f"#{number} changes protected files ({', '.join(touched[:5])}), which no agent does: send it back")
        with self.guard() as guard:
            note = guard.session
        hands.api(f"/issues/{number}/comments", "POST", {"body": core.record_text(note, "", "", "", given["body"], dt.datetime.now())})
        hands.api(f"/statuses/{sha}", "POST", {"state": "success" if given["approve"] else "failure", "context": core.REVIEW,
                                              "description": core.approval(number, pull["base"]["ref"]) if given["approve"] else "The reviewer sent it back"})
        if given["approve"]:
            if pause.on(self.routine["repo"]):
                return f"#{number} is approved. Pulsar is paused, so nothing merges now"
            line = core.merge_one(rules, number)[1] if pull["base"]["ref"] == self.target else ""
            return line or f"#{number} is approved, and waits for the human to merge it"
        issue = re.search(r"/issue-(\d+)", pull["head"]["ref"])
        if agents and issue:
            move_issue(hands, note.get("labels", {}), issue.group(1), "changes-requested")
        return f"#{number} is sent back"

    def merge(self, given, name, base, hands):
        """Merge what the reviewer approved, at the approved commit."""
        self.role("review")
        self.decided("merge", given)
        self.reviewed(given, hands, "merging it")
        state, line = core.merge_one(core.merge_rules(self.routine, base, hands), given["number"])
        if state != "merged":
            raise No(line or f"#{given['number']} is not merged: its last commit has no approval of the reviewer (`pulsar verdict` gives it), or the human merges it")
        return line

    def drop(self, given, name, base, hands):
        """Delete a work branch: this agent's own, or one that is finished or was never used."""
        branch = given["branch"]
        if not isinstance(branch, str) or not re.fullmatch(re.escape(core.PREFIX) + r"[\w.-]+/[\w.-]+", branch, re.A) or branch in self.shut(base):
            raise No(f"only a work branch, `{core.PREFIX}<agent>/<name>`, can be deleted")
        now = tip(base, branch)
        if not now:
            return f"{branch} is not on GitHub"
        if not (self.can == "code" and branch.startswith(work_branch_of(self.agent))) and not finished(hands, base, branch, now, self.target):
            raise No(f"`{branch}` has work that is merged nowhere, or somebody touched its issue in the last hour. Leave it")
        delete_branch(hands, base, branch, now)
        return f"{branch} is deleted"

    def comment(self, given, name, base, hands):
        body = str(given["body"])
        if type(given["number"]) is not int or not core.RECORD_LINE.match(body):
            raise No("a comment starts with the header line: `pulsar record` writes it")
        core.refuse_mention(body)
        pull = hands.api(f"/pulls/{given['number']}")
        with self.guard() as guard:
            guard.own_pull(pull, "fetching it")  # any pull request but a stranger's
        hands.api(f"/issues/{given['number']}/comments", "POST", {"body": body})
        return f"commented on #{given['number']}"


def move_issue(hands, labels, number, state):
    """Give an issue one work state, as azimuth's own script does it."""
    ours = {labels.get(s, s) for s in core.WORK_STATES}
    now = [label["name"] for label in hands.api(f"/issues/{number}").get("labels", [])]
    hands.api(f"/issues/{number}", "PATCH", {"labels": [n for n in now if n not in ours] + [labels.get(state, state)]})


def ours(pulls, base):
    """Those that somebody trusted opened from a branch of this repository. A stranger's fork can use the name of
    any branch, and a stranger can open one from any branch that is there."""
    policy = core.policy_of(base) if pulls else {}
    return [p for p in pulls or [] if core.pull_kind(p, policy) not in core.STRANGERS]


def finished(hands, base, branch, sha, target):
    """Whether nothing is lost with a branch: its pull request ended at this very commit, and somebody trusted opened
    it, or it has no commit of its own and nobody touched its issue for an hour."""
    pulls = [p for p in ours(hands.api(f"/pulls?state=all&head={hands.owner}:{branch}&per_page=100"), base) if p["head"]["ref"] == branch]
    if any(p.get("state") == "open" for p in pulls):
        return False
    if any(p["head"]["sha"] == sha for p in pulls):
        return True
    tips = [t for t in (tip(base, b) for b in {target, core.default_branch(base)} if b) if t]
    issue = re.search(r"/issue-(\d+)", branch)
    if git(base, "rev-list", "--count", sha, "--not", *tips) != "0" or not issue:
        return False
    touched = dt.datetime.fromisoformat(hands.api(f"/issues/{issue.group(1)}")["updated_at"].replace("Z", "+00:00"))
    return dt.datetime.now(dt.timezone.utc) - touched > dt.timedelta(hours=1)


def delete_branch(hands, base, branch, sha):
    with tray(base) as folder:
        hands.push(folder, f":refs/heads/{branch}", sha)


def sweep(routine):
    """After a pass: delete each work branch whose pull request ended. No session has to remember it."""
    if not core.github_name(routine["url"])[0] or pause.on(routine["repo"]):
        return []
    from . import locks
    lines = []
    try:
        base = core.base_clone(routine["repo"], routine["url"])
        with Hands(routine) as hands:
            locks.sweep(routine["repo"], hands)
        tips = dict(line.split(" ") for line in git(base, "for-each-ref", "--format=%(refname:lstrip=3) %(objectname)", f"refs/remotes/origin/{core.PREFIX}").splitlines())
        work = {b: s for b, s in tips.items() if "/" in b.removeprefix(core.PREFIX) and b not in core.merge_policy(base)["owner_branches"]}
        if not work:
            return []
        with Hands(routine) as hands:
            ended = {(p["head"]["ref"], p["head"]["sha"]) for p in ours(hands.api("/pulls?state=closed&sort=updated&direction=desc&per_page=100"), base)}
            opened = {p["head"]["ref"] for p in ours(hands.every("/pulls?state=open"), base)}
            for branch, sha in work.items():
                if (branch, sha) in ended and branch not in opened:
                    delete_branch(hands, base, branch, sha)
                    lines.append(f"{branch} deleted: its pull request ended")
    except (No, core.AppError, *FAULTS) as error:
        lines.append(f"leftover branches were not looked at: {core.first_line(error)[:160]}")
    return lines


# --- the default branch, after the fact ----------------------------------------------------------

def open_to_workflows(repo, base):
    """Why no agent may start, or "": GitHub gives each workflow a login that writes code, and the agents' work starts
    workflows. A protected branch does not hold that login: it can post the status and merge. Only an approval that a
    person must give does. No answer on the login stops nothing here: `watch.look` looks afterwards."""
    owner, name = core.github_name(core.git_try(base, "remote", "get-url", "origin").stdout.strip())
    try:
        branch = core.default_branch(base)
        given = (core.gh(base, f"repos/{owner}/{name}/actions/permissions/workflow") or {}) if owner else {}
    except FAULTS:
        return ""
    if given.get("default_workflow_permissions") != "write":
        return ""
    with contextlib.suppress(*FAULTS, AttributeError, TypeError):
        reviews = core.gh(base, f"repos/{owner}/{name}/branches/{branch}/protection").get("required_pull_request_reviews") or {}
        if reviews.get("required_approving_review_count", 0) > 0 and given.get("can_approve_pull_request_reviews") is False:
            return ""
    return (f"GitHub gives each workflow a login that writes code, and no person must approve a change of `{branch}`, so the agents' work could change it. "
            f"Run: {' '.join(narrow_workflows(owner, name))}")


def narrow_workflows(owner, name):
    return ["gh", "api", "-X", "PUT", f"repos/{owner}/{name}/actions/permissions/workflow", "-f", "default_workflow_permissions=read"]


def writing_workflows(base):
    """The workflows of the default branch that ask for a login that writes code or statuses, but pulsar's own."""
    place, out = ".github/workflows/", []
    for path in core.git_try(base, "ls-tree", "-r", "--name-only", f"refs/remotes/origin/{core.default_branch(base)}", place).stdout.splitlines():
        text = re.sub(r"(?m)#.*$", "", core.read_at_default(base, path) or "")
        if path != f"{place}pulsar-owner.yml" and re.search(r"\b(contents|statuses|pull-requests)[\"']?\s*:\s*[\"']?write\b|\bpermissions\s*:\s*[\"']?write-all\b", text):
            out.append(path.removeprefix(place))
    return out


# --- the milestones, after the fact --------------------------------------------------------------

NOTE_DAYS = 3  # how long the page shows that a milestone changed


def milestones(routine):
    """{number: milestone} as they are on GitHub now, or None when that is not known."""
    if not core.github_name(routine["url"])[0]:
        return None
    try:
        return {m["number"]: m for m in core.gh_all(core.STATE / "repos" / routine["repo"] / "base", "repos/{owner}/{repo}/milestones?state=all")}
    except FAULTS:
        return None


def words_in(milestone):
    return [milestone.get("title") or "", (milestone.get("description") or "").replace("\r\n", "\n"), (milestone.get("due_on") or "")[:10], milestone.get("state") or "open"]


def person_wrote(milestone):
    """Keep what a person wrote with pulsar, here or on the page, so that it is not taken for a session's."""
    with contextlib.suppress(OSError):
        core.write_whole(core.STATE / "milestones" / f"{milestone.get('id')}.json", json.dumps(words_in(milestone)))


def changed_milestones(routine, before, folder):
    """One line for each milestone whose text changed since `before`. A session's login can change it, and
    GitHub does not say who did. A person can too, so nothing is put back: the old text is kept in
    `folder`, and the person is told. One that the agents' app made is certain, so it is closed."""
    after = milestones(routine) if before is not None else None
    lines, agent = [], routine.get("agent") or routine["id"]
    for number, old in before.items() if after is not None else ():
        new = after.get(number)
        if old.get("state") == "closed" and (not new or new.get("state") == "closed") or new and words_in(new) in (words_in(old), load(core.STATE / "milestones" / f"{old.get('id')}.json", None)):
            continue
        title, text, due, _ = words_in(old)
        if new and words_in(new)[:3] == [title, text, due]:
            lines.append((number, f"The milestone \"{cut(title, 60)}\" was closed while the {agent} worked. GitHub does not say who did it. If it was not you, open it again"))
            continue
        kept = folder / f"milestone-{number}.md"
        with contextlib.suppress(OSError):  # a full disk does not end the run, nor the telling
            kept.write_text(f"# {title}\n\nDue: {due or 'none'}\n\n{text}\n")
        lines.append((number, f"The milestone \"{cut(title, 60)}\" {'changed' if new else 'was deleted'} while the {agent} worked. GitHub does not say who did it. "
                              f"If it was not you, put the old text back. It is in {kept}"))
    for number in set(after or {}) - set(before or {}):
        with contextlib.suppress(core.AppError, *FAULTS):
            if after[number].get("state") != "closed" and core.standing(after[number].get("creator"), {"app": core.app_identity(routine["repo"])["login"]}) == "agents":
                core.gh(core.STATE / "repos" / routine["repo"] / "base", f"repos/{{owner}}/{{repo}}/milestones/{number}", "PATCH", {"state": "closed"})
                lines.append((number, f"The {agent} made the milestone \"{cut(words_in(after[number])[0], 60)}\". Only you make milestones, so pulsar closed it"))
    for number, line in lines:
        with contextlib.suppress(OSError):
            trouble.note(routine["repo"], f"milestone-{number}", line, NOTE_DAYS)
    return [line for _, line in lines]


# --- which lock holds a branch -------------------------------------------------------------------

def writes_code(owner, name, token):
    """Whether a token may write code: True, False, or None when unclear."""
    return core.may_post(f"/repos/{owner}/{name}/git/refs", token, {"ref": f"refs/heads/{core.PREFIX}probe/none", "sha": "0" * 40})


def sessions_write(repo, url):
    """The same for the sessions of a repository: True when one role may write code, False when none may."""
    owner, name = core.github_name(url)
    try:
        found = [writes_code(owner, name, core.app_token(repo, url, role)) for role in core.ROLES]
    except (core.AppError, *FAULTS):
        return None
    return True if True in found else None if None in found else False


def lock_line(branch, protected, writes):
    """(ok, item, detail) for one branch: whose lock keeps a session from changing it."""
    locks = (["GitHub's branch protection"] if protected else []) + (["pulsar's: no session token writes code"] if writes is False else [])
    return (bool(locks), f"a lock on {branch}", " and ".join(locks) or
            "none. GitHub does not protect it, and nothing shows that a session's token cannot write code: `pulsar app` checks the app")
