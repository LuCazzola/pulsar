"""The private state repository on GitHub: one commit that is replaced, and who pushed what.

The runner writes it with the person's own `gh` login on this computer. That login already does
the runner's own work, so no new secret exists. No agent session reaches it: the sandbox hides
it, and a session's token names the project's repository only (`agents_reach` measures that)."""
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

from .. import common, files, github_app

BRANCH = "main"
README = ("# State of pulsar\n\nPulsar's runner writes this repository, and the control page reads it. Keep it private.\n"
          "Its history is replaced at each change: keep nothing of your own here.\n")
MARK = README.splitlines()[0]
GIT_SECONDS = 90
PAGES_MOST = 50  # of GitHub's record of pushes, 100 on each


class BoxError(Exception):
    pass


class Moved(BoxError):
    """Somebody pushed between the read and the write."""


def setup_file():
    return common.SECRETS / "page.json"  # no session reads this folder


def page_setup():
    """{"state_repo": "owner/name", "repos": [<slug>]}, or {} when the page is not set up here."""
    try:
        found = json.loads(setup_file().read_text())
        return found if isinstance(found, dict) and re.fullmatch(r"[\w.-]+/[\w.-]+", found.get("state_repo", "")) else {}
    except (OSError, ValueError):
        return {}


def damaged():
    """Whether there is a file of the page's setup that says nothing: that is not the same as no page."""
    return setup_file().exists() and not page_setup()


def page_on(repo):
    return repo in page_setup().get("repos", [])


def ask_github(path, etag=""):
    """(status, etag, answer) of one GET with the person's login. 304: nothing changed, and it
    does not count against GitHub's limit."""
    return ask_page(path, etag)[:3]


def ask_page(path, etag=""):
    """The same, and the path of the next page of a list, "" on the last one."""
    command = ["gh", "api", "-i", path] + (["-H", f"If-None-Match: {etag}"] if etag else [])
    try:
        done = subprocess.run(command, capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as error:
        raise BoxError(f"GitHub could not be asked: {error}") from None
    head, _, body = done.stdout.replace("\r\n", "\n").partition("\n\n")
    status = re.match(r"HTTP/\S+ (\d+)", head)
    if not status:
        raise BoxError((done.stderr.strip().splitlines() or ["GitHub gave no answer"])[-1][:200])
    tag = re.search(r"^etag: *(.+)$", head, re.M | re.I)
    try:
        answer = json.loads(body) if body.strip() else None
    except ValueError:
        answer = None
    after = re.search(r'^link:.*?<https?://[^/>]+/([^>]+)>; *rel="next"', head, re.M | re.I)
    return int(status.group(1)), tag.group(1).strip() if tag else "", answer, after.group(1) if after else ""


class StateBox:
    def __init__(self, full):
        self.full = full
        self.folder = common.STATE / "page" / common.slug(full) / "state.git"
        self.odd = []

    def git(self, *args, env=None, data=None, check=True):
        command = ["git", "-C", str(self.folder), "-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential", *args]
        try:
            done = subprocess.run(command, capture_output=True, input=data, timeout=GIT_SECONDS,
                                  env=dict(os.environ, GIT_TERMINAL_PROMPT="0", LC_ALL="C", **(env or {})))
        except subprocess.TimeoutExpired:
            raise BoxError("GitHub did not answer git in time") from None
        if check and done.returncode != 0:
            raise BoxError((done.stderr.decode(errors="replace").strip().splitlines() or ["git failed"])[-1][:200])
        return done

    def out(self, *args, **more):
        return self.git(*args, **more).stdout.decode(errors="replace").strip()

    def head(self, etag=""):
        """(commit of the branch or "" when the repository is empty, etag); (None, etag) when unchanged."""
        status, tag, answer = ask_github(f"repos/{self.full}/git/ref/heads/{BRANCH}", etag)
        if status == 304:
            return None, etag
        if status in (404, 409):  # 409: "Git Repository is empty"
            return "", ""
        if status != 200:
            raise BoxError(f"GitHub answered {status} for {self.full}")
        return answer["object"]["sha"], tag

    def wrote_here(self):
        """Whether this computer wrote into this very repository before, by its own note and GitHub's number of it.
        What lies in the repository now proves nothing: who has the page's token can replace it all."""
        try:
            noted = (self.folder.parent / "wrote").read_text().strip()
        except OSError:
            return False
        status, _, about = ask_github(f"repos/{self.full}")
        return status == 200 and isinstance(about, dict) and noted == str(about.get("id"))

    def private(self):
        """Raise unless GitHub says that the repository is private, now. Returns GitHub's number of it."""
        status, _, about = ask_github(f"repos/{self.full}")
        if status != 200 or not isinstance(about, dict):
            raise BoxError(f"{self.full} cannot be read (GitHub answered {status}), so nothing is written")
        if about.get("private") is not True:
            raise BoxError(f"{self.full} is not private, so nothing is written: make it private on GitHub")
        if (about.get("full_name") or "").lower() != self.full.lower():
            raise BoxError(f"{self.full} is now {about.get('full_name')}: give it its name again on GitHub")
        return about.get("id")

    def fetch(self):
        """The commit of the branch, with its history; "" when the repository is empty."""
        if not (self.folder / "HEAD").exists():
            self.folder.mkdir(parents=True, exist_ok=True)
            subprocess.run(["git", "init", "-q", "--bare", str(self.folder)], check=True, capture_output=True)
        url = f"https://github.com/{self.full}.git"
        listed = self.out("ls-remote", url, f"refs/heads/{BRANCH}")
        if not listed:
            return ""
        self.git("fetch", "-q", "--no-tags", url, f"+refs/heads/{BRANCH}:refs/state/{BRANCH}")
        return self.out("rev-parse", f"refs/state/{BRANCH}")

    def files(self, head, ours=()):
        """{path: blob} of the commit. A repository without pulsar's README is somebody's work: its history is never
        replaced. `ours`: blobs that this computer wrote there, which show that it is pulsar's when its README was changed.
        `odd` keeps the names of the files that pulsar does not know. They stay, and they stop nothing: who has the page's
        token could stop the page with one of them."""
        self.odd = []
        if not head:
            return {}
        found = {}
        for line in self.git("ls-tree", "-r", "-z", head).stdout.decode(errors="replace").split("\0"):
            if line:
                (mode, kind, blob), path = line.split("\t", 1)[0].split(), line.split("\t", 1)[1]
                found[path] = blob if mode in ("100644", "100755") and kind == "blob" else ""
        readme = self.read(found["README.md"]).decode(errors="replace") if found.get("README.md") else ""
        self.odd = [p for p in found if p != "README.md" and not re.fullmatch(r"[\w.-]+/[\w.-]+/(state\.json|(requests|media)/[^/]+)", p)]
        if found and not readme.startswith(MARK) and not set(ours) & set(found.values()) and not self.wrote_here():
            raise BoxError(f"{self.full} is not pulsar's own ({(self.odd or ['README.md'])[0][:80]}), so nothing is written: "
                           "give pulsar a repository of its own")
        return found

    def read(self, blob):
        return self.git("cat-file", "blob", blob).stdout

    def store(self, data):
        return self.out("hash-object", "-w", "--stdin", data=data)

    def size(self, blob):
        return int(self.out("cat-file", "-s", blob))

    def replace(self, head, blobs, changes):
        """Push `files` with `changes` ({path: bytes, or None to delete}) in place of `head`, only
        if the branch is still at `head`: else Moved, and nothing changed. While a request that was
        not handled is in it, the new commit keeps its history: the history says who pushed it."""
        number = self.private()
        blobs = {**blobs, "README.md": self.store(README.encode())}
        for path, data in changes.items():
            if data is None:
                blobs.pop(path, None)
            else:
                blobs[path] = self.store(data)
        waits = any("/requests/" in path for path in blobs)
        commit = self.commit(blobs, "pulsar state", *(["-p", head] if head and waits else []))
        self.push(head, commit)
        files.write_whole(self.folder.parent / "wrote", f"{number}\n")
        self.git("gc", "--auto", "-q", check=False)
        return commit

    def push(self, head, commit):
        """`commit` in place of `head`, or Moved when the branch is not at `head` any more."""
        pushed = self.git("push", "-q", f"--force-with-lease=refs/heads/{BRANCH}:{head}", f"https://github.com/{self.full}.git",
                          f"{commit}:refs/heads/{BRANCH}", check=False)
        if pushed.returncode != 0:
            said = pushed.stderr.decode(errors="replace")
            if re.search(r"stale info|fetch first|cannot lock ref|reference already exists", said):
                raise Moved("the branch moved")
            raise BoxError((said.strip().splitlines() or ["the push failed"])[-1][:200])

    def commit(self, blobs, message, *parents):
        """A new commit with exactly `files` ({path: blob})."""
        with tempfile.TemporaryDirectory() as folder:
            index = {"GIT_INDEX_FILE": str(Path(folder) / "index")}
            self.git("read-tree", "--empty", env=index)
            self.git("update-index", "-z", "--index-info", env=index,
                     data=b"".join(f"100644 {blob}\t{path}".encode() + b"\0" for path, blob in blobs.items() if blob))
            tree = self.out("write-tree", env=index)
        who = {f"GIT_{role}_{key}": value for role in ("AUTHOR", "COMMITTER") for key, value in (("NAME", "pulsar"), ("EMAIL", "pulsar@localhost"))}
        return self.out("commit-tree", tree, *parents, "-m", message, env=who)

    def added_by(self, head, path, blob):
        """The commit that added a file: exactly one new file, on top of one commit. "" when the
        history says anything else, or when somebody put another file in its place later."""
        if len(self.out("log", "--format=%H", head, "--", path).split()) != 1:
            return ""
        commit = self.out("log", "-1", "--format=%H", head, "--", path)
        if not commit or len(self.out("rev-list", "--parents", "-1", commit).split()) != 2:
            return ""
        changed = [part for part in self.git("diff-tree", "-r", "-z", "--no-commit-id", "--name-status", commit).stdout.decode(errors="replace").split("\0") if part]
        same = self.git("rev-parse", "--verify", "-q", f"{commit}:{path}", check=False).stdout.decode().strip() == blob
        return commit if changed == ["A", path] and same else ""

    def pushes(self, wanted, since):
        """{commit: (user, time)}: GitHub's own record of who pushed which commit as the branch's
        head. A commit names any author it likes; this record names the login that pushed. It is
        read, newest first, until each `wanted` commit is found or the pushes are older than `since`:
        another computer that serves another repository pushes here too, some hundred times a day."""
        found, path = {}, f"repos/{self.full}/activity?ref=refs/heads/{BRANCH}&per_page=100"
        for _ in range(PAGES_MOST):
            status, _, listed, path = ask_page(path)
            if status != 200 or not isinstance(listed, list):
                raise BoxError(f"GitHub did not say who pushed to {self.full} (it answered {status})")
            found.update({entry.get("after"): (entry.get("actor") or {}, entry.get("timestamp") or "") for entry in listed
                          if entry.get("ref") == f"refs/heads/{BRANCH}"})
            oldest = min((entry.get("timestamp") or "" for entry in listed), default="")
            if not path or not set(wanted) - found.keys() or oldest < since:
                break
        return found


def agents_reach(repo, url, full):
    """The agent sessions whose token can read the state repository, by role. It must be empty."""
    found = []
    owner, name = full.split("/")
    for role in github_app.ROLES:
        try:
            github_app.github_call(f"/repos/{owner}/{name}", github_app.app_token(repo, url, role))
            found.append(f"{role} sessions")
        except github_app.AppError as error:
            if not re.search(r"answered (403|404)\b", str(error)):
                raise BoxError(f"it is not known whether {role} sessions reach {full}: {error}") from None
    return found


def state_repo_reach(repo, url):
    """Why no session may start: its token reads the private state repository of the control page, where
    a request is taken as the owner's. Asked each time. Empty when none does."""
    if damaged():
        return [f"{setup_file()} cannot be read, so it is not known where the control page's requests are: set up the page again with `pulsar page`, or delete the file"]
    if not page_on(repo):
        return []
    full = page_setup()["state_repo"]
    try:
        reach = agents_reach(repo, url, full)
    except (BoxError, github_app.AppError, OSError, KeyError, TypeError) as error:
        return [f"it is not known whether an agent session reaches the control page's repository: {error}"]
    return [f"the token of {' and '.join(reach)} reads {full}, the control page's repository, so an agent could send a request as you. "
            "It must open this one repository alone: `pulsar app` checks the app"] if reach else []
