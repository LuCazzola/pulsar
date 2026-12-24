"""What the runner acts with on GitHub for one request: a token made for it and ended after it, and git in
folders that are the runner's own."""
import contextlib
import os
import re
import shlex
import subprocess
import tempfile
from pathlib import Path

from . import accounts, common, github_app, trust

WAIT_SECONDS = 240
FAULTS = (RuntimeError, ValueError, OSError, KeyError, TypeError, SystemExit, subprocess.SubprocessError)


class No(Exception):
    """Why the desk does not do it, and how to do it right."""


class Moved(No):
    """The reference on GitHub is not where the push expected it."""


class Declined(No):
    """GitHub itself does not take the push."""


class Hands:
    """What the runner acts with on GitHub for one request: a token made for it and ended after it."""

    def __init__(self, routine):
        self.routine = routine
        self.owner, self.name = common.github_name(routine["url"])

    def __enter__(self):
        self.token = github_app.app_token(self.routine["repo"], self.routine["url"], "runner")
        return self

    def __exit__(self, *_):
        with contextlib.suppress(github_app.AppError):
            github_app.github_call("/installation/token", self.token, "DELETE")

    def api(self, path, method="GET", data=None):
        return github_app.github_call(f"/repos/{self.owner}/{self.name}{path}", self.token, method, data)

    def every(self, path):
        return trust.each_page(self.api, path)

    def remote(self, folder, *args, spec, check=True):
        """`git fetch` or `git push` between GitHub and the runner's own `folder`."""
        url, env = f"https://github.com/{self.owner}/{self.name}.git", accounts.session_env(self.routine)
        git(folder, "config", "remote.origin.url", url)
        github_app.straight(folder, self.owner, self.name)
        for key in github_app.OWNERS_LOGIN:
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
            raise No(f"git {args[0]} failed: {common.last_line(done.stderr, 'no reason given')}")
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
    folder = common.STATE / "desk"
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    return folder


def git(folder, *args, check=True, data=None):
    """Git in a folder that is the runner's own: its clone, or a `tray`. `data` is bytes for its input."""
    given = {} if data is None else {"input": data.decode(errors="surrogateescape")}
    done = subprocess.run(["git", "-C", str(folder), *args], capture_output=True, text=True, encoding="utf-8", errors="surrogateescape", timeout=WAIT_SECONDS / 2, **given)
    if not check:
        return done
    if done.returncode != 0:
        raise No(f"git {args[0]} failed: {common.last_line(done.stderr, 'no reason given')}")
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


def delete_branch(hands, base, branch, sha):
    with tray(base) as folder:
        hands.push(folder, f":refs/heads/{branch}", sha)
