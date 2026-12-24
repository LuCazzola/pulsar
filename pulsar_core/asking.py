"""The session's side of the desk: `pulsar push`, `pull`, `verdict`, `merge` and `drop` leave a request in the
working copy and wait for the runner's answer. desk.py is the other side."""
import contextlib
import json
import os
import re
import subprocess
import time
import uuid
from pathlib import Path

from . import common, repositories
from .remote import WAIT_SECONDS

ASKS, ANSWERS = "asks", "answers"  # in the session's scratch folder; beside the working copy, where a session cannot write


def session_folder(kind):
    note = os.environ.get("PULSAR_SESSION")
    if not note:
        common.die(f"`pulsar {kind}` is for an agent session. In your own session, use git and GitHub as you always do")
    return Path(note).parent


def served(work):
    """Whether the runner opened a desk for this working copy."""
    return (Path(work).parent / ANSWERS).is_dir()


def send(kind, bundle=None, **given):
    """Leave a request and wait for the runner. Returns its sentence, or stops with its refusal."""
    ok, text = exchange(session_folder(kind), kind, bundle, **given)
    return text if ok else common.die(text)


def exchange(beside, kind, bundle=None, wait=WAIT_SECONDS, **given):
    """(done, one text) of a request that is left for the runner beside `beside`."""
    name = str(uuid.uuid4())
    answer = beside / ANSWERS / f"{name}.json"
    # The session guard comes here too, outside the sandbox, while programs of the session run: each folder
    # is opened without following a link, and every write goes through that handle.
    try:
        at = os.open(beside / "work", os.O_RDONLY | os.O_DIRECTORY)
        for part in (common.SCRATCH, ASKS):
            with contextlib.suppress(FileExistsError):
                os.mkdir(part, dir_fd=at)
            inner = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=at)
            os.close(at)
            at = inner
    except OSError:
        return False, f"`{common.SCRATCH}` is a link or no folder: remove it, and make the folder again"
    try:
        if bundle:  # only a session's own command brings one, and git runs in its sandbox
            bundle(beside / "work" / common.SCRATCH / ASKS / f"{name}.bundle")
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
        common.die("no branch is checked out here: write `pulsar push <branch>`")
    at = own_git("rev-parse", "-q", "--verify", f"refs/heads/{branch}^{{commit}}")
    if at.returncode != 0 and args.dry_run:  # a trial of the way itself: the runner takes a commit that changes nothing
        return print(send("push", branch=branch, sha="", was="", new=False, force=False, dry=True))
    if at.returncode != 0:
        common.die(f"there is no branch {branch} here")
    sha, known = at.stdout.strip(), f"refs/remotes/origin/{branch}"
    was = own_git("rev-parse", "-q", "--verify", known).stdout.strip()
    new = own_git("rev-list", "--max-count=1", sha, "--not", "--remotes=origin").stdout.strip()

    def bundle(path):
        own_git("update-ref", "refs/pulsar/push", sha)
        made = own_git("bundle", "create", str(path), "refs/pulsar/push", "--not", "--remotes=origin")
        if made.returncode != 0:
            common.die(f"git could not pack the commits: {common.last_line(made.stderr, 'no reason given')}")
    print(send("push", bundle=bundle if new else None, branch=branch, sha=sha, was=was, new=bool(new), force=args.force, dry=args.dry_run))
    if not args.dry_run:
        own_git("update-ref", known, sha)


def text_of(path):
    try:
        return Path(path).read_text().strip()
    except (OSError, ValueError) as error:
        common.die(f"{path} cannot be read: {error}")


def cmd_pull(args):
    branch = args.branch or own_git("symbolic-ref", "--short", "-q", "HEAD").stdout.strip()
    print(send("pull", branch=branch, title=args.title, body=text_of(args.body)))


def cmd_verdict(args):
    print(send("verdict", number=args.number, sha=args.commit, approve=args.approve, body=text_of(args.text)))


def cmd_challenge(args):
    print(send("challenge", number=args.number, body=text_of(args.text)))


def cmd_merge(args):
    print(send("merge", number=args.number))


def cmd_drop(args):
    print(send("drop", branch=args.branch))


def comment(here, number, body):
    """Post a session's comment. GitHub may ask for more on a pull request than a session's token has:
    then the runner posts it."""
    try:
        repositories.gh(here, f"repos/{{owner}}/{{repo}}/issues/{number}/comments", "POST", {"body": body})
    except RuntimeError as error:
        if not re.search(r"HTTP 403|not accessible", str(error)):
            raise
        send("comment", number=number, body=body)
