"""The agents' GitHub App.

The agents act on GitHub as `<app>[bot]`, never as the owner. The runner asks GitHub for a token for each
session: this repository only, the role's permissions, one hour, renewed while the session runs. GitHub itself
then refuses a `code` token that posts `pulsar/review`, and the owner's workflow tells the agents' pull requests
from the owner's. The runner's own work (sync, the collection branch, its pull request, the page) stays on the
owner's login. Without the app on this computer, no agent runs."""
import base64
import contextlib
import json
import re
import shutil
import subprocess
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

from . import common, files, routines

ROLES = ("code", "review", "plan", "research", "challenge")
WRITERS = ("code", "research")  # their branches go to GitHub. Only a `code` session opens a pull request, so no experiment merges
APP_NAME_MAX = 34  # GitHub's limit for the name of an app
# The app's permissions. No role gets workflow files or administration.
APP_PERMISSIONS = {"contents": "write", "issues": "write", "pull_requests": "write",
                   "statuses": "write", "checks": "read", "actions": "read"}
# A session's token writes issues and nothing else, and one that challenges a result not even these: no code, and no commit status, so no review
# passes but at the desk (`pulsar_core/desk.py`). A pull request is read-only too: GitHub lets
# `pull_requests: write` merge a base into a head branch (`update-branch`), which writes code.
# The runner's own token does what a session asks at the desk, lives for one request, and never
# reaches a session.
ROLE_PERMISSIONS = {role: dict(APP_PERMISSIONS, contents="read", pull_requests="read", statuses="read", issues="read" if role == "challenge" else "write") for role in ROLES}
TOKENS = {**ROLE_PERMISSIONS, "runner": APP_PERMISSIONS}
LOOK_SECONDS = 15  # how often the renewal looks at the clock: a wait does not count the time that the computer slept


class AppError(Exception):
    pass


def app_files(repo):
    return common.SECRETS / f"{repo}.app.env", common.SECRETS / f"{repo}.app.pem"


def has_app(repo):
    return all(f.is_file() for f in app_files(repo))


def b64url(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def app_client_id(repo):
    if not has_app(repo):
        raise AppError("it is not on this computer, and no agent runs without it: run `pulsar app`")
    for line in app_files(repo)[0].read_text().splitlines():
        key, _, value = line.partition("=")
        if key.strip() == "CLIENT_ID" and value.strip():
            return value.strip().strip("\"'")
    raise AppError(f"{app_files(repo)[0]} has no line CLIENT_ID=<the app's client ID>")


def app_jwt(repo):
    """The app's signed JWT (RS256, ten minutes at most), made with openssl so the runner keeps
    to the standard library."""
    now = int(time.time())
    unsigned = b64url(json.dumps({"alg": "RS256", "typ": "JWT"}).encode()) + "." + b64url(
        json.dumps({"iat": now - 60, "exp": now + 540, "iss": app_client_id(repo)}).encode())
    signed = subprocess.run(["openssl", "dgst", "-sha256", "-sign", str(app_files(repo)[1])],
                            input=unsigned.encode(), capture_output=True)
    if signed.returncode != 0 or not signed.stdout:
        raise AppError(f"openssl cannot sign with {app_files(repo)[1]}: "
                       + common.last_line(signed.stderr.decode(errors="replace")))
    return unsigned + "." + b64url(signed.stdout)


def github_call(path, token, method="GET", data=None):
    """One call to GitHub's API with a token or a JWT; the answer's JSON, or AppError."""
    request = urllib.request.Request(
        common.GITHUB_API + path, method=method, data=None if data is None else json.dumps(data).encode(),
        headers={"Accept": "application/vnd.github+json", "X-GitHub-Api-Version": "2022-11-28", "User-Agent": "pulsar",
                 **({"Authorization": f"Bearer {token}"} if token else {})})
    try:
        with urllib.request.urlopen(request, timeout=30) as answer:
            body = answer.read()
            return json.loads(body) if body.strip() else None
    except urllib.error.HTTPError as error:
        try:
            said = json.loads(error.read() or b"{}").get("message", "")
        except ValueError:
            said = ""
        raise AppError(f"GitHub answered {error.code} to {method} {path}" + (f": {said[:160]}" if said else "")) from None
    except (urllib.error.URLError, OSError) as error:
        raise AppError(f"GitHub could not be reached: {getattr(error, 'reason', error)}") from None


def github_file(path, token, most):
    """The end of a text that GitHub keeps on another host. The token stays with GitHub."""
    class Stay(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *_):
            return None
    request = urllib.request.Request(common.GITHUB_API + path, headers={"Authorization": f"Bearer {token}", "User-Agent": "pulsar"})
    try:
        try:
            answer = urllib.request.build_opener(Stay).open(request, timeout=30)
        except urllib.error.HTTPError as error:
            to = error.headers.get("Location", "")
            if error.code not in (301, 302, 303, 307, 308) or not to.startswith("https://") and not common.GITHUB_API.startswith("http://127.0.0.1"):
                raise AppError(f"GitHub answered {error.code} to GET {path}") from None
            answer = urllib.request.urlopen(urllib.request.Request(to, headers={"User-Agent": "pulsar"}), timeout=60)
        with answer:
            return answer.read(most).decode(errors="replace")
    except (urllib.error.URLError, OSError) as error:
        raise AppError(f"GitHub could not be reached: {getattr(error, 'reason', error)}") from None


def app_token(repo, url, role):
    """A token for one session of `role`, or for one act of the runner: this repository only."""
    owner, name = common.github_name(url)
    if not owner:
        raise AppError(f"the app needs a GitHub remote, and the remote is {url}")
    jwt = app_jwt(repo)
    installation = github_call(f"/repos/{owner}/{name}/installation", jwt)
    got = github_call(f"/app/installations/{installation['id']}/access_tokens", jwt, "POST",
                      {"repositories": [name], "permissions": TOKENS[role]})
    return got["token"]


def app_identity(repo):
    """The app's slug, its bot's login and the commit email GitHub shows as the bot. Kept in
    the state folder; asked again when the client ID changes."""
    cache = common.STATE / "app" / f"{repo}.json"
    client = app_client_id(repo)
    try:
        known = json.loads(cache.read_text())
        if known.get("client") == client and known.get("id"):
            return known
    except (OSError, ValueError):
        pass
    app = github_call("/app", app_jwt(repo))
    slug = app["slug"]
    login = f"{slug}[bot]"
    bot = github_call(f"/users/{urllib.parse.quote(login)}", None)
    known = {"client": client, "id": app["id"], "slug": slug, "login": login,
             "email": f"{bot['id']}+{login}@users.noreply.github.com"}
    cache.parent.mkdir(parents=True, exist_ok=True)
    cache.write_text(json.dumps(known))
    return known


def write_gh_config(folder, token, login):
    """A gh configuration that holds one token, for GH_CONFIG_DIR: an environment variable cannot
    change in a running session, a file can. Mode 600; rewritten whole."""
    folder.mkdir(parents=True, exist_ok=True)
    folder.chmod(0o700)
    for name, text in (("config.yml", 'version: "1"\ngit_protocol: https\nprompt: disabled\n'),
                       ("hosts.yml", f"github.com:\n    users:\n        {login}:\n            oauth_token: {token}\n"
                                     f"    oauth_token: {token}\n    git_protocol: https\n    user: {login}\n")):
        files.write_whole(folder / name, text, 0o600)


def straight(folder, owner, name):  # `origin` of `folder` is the repository's https address
    """Stop when the person's git config sends a push somewhere else (`url.<x>.insteadOf`,
    `pushInsteadOf`), such as over SSH with the owner's key: it would not act as the app at all."""
    pushed_to = common.sh("git", "-C", str(folder), "remote", "get-url", "--push", "origin", check=False)
    # A local folder carries no credentials: the tests stand one in for GitHub.
    if not (pushed_to.startswith("https://github.com/") or pushed_to and Path(pushed_to).is_dir()):
        raise AppError(f"your git config sends pushes to {owner}/{name} to {pushed_to}, so they would leave with "
                       "your own credentials: remove that `insteadOf` rewrite for https://github.com/")


def renew_when_due(stop, renew, clock=time.time):
    """Call `renew` each RENEW_SECONDS of the clock on the wall, until `stop`. A computer that wakes
    up late gets a new token at once. One that GitHub did not give is asked for again soon."""
    due = clock() + common.RENEW_SECONDS
    while not stop.wait(min(LOOK_SECONDS, common.RENEW_SECONDS)):
        if clock() >= due and renew():
            due = clock() + common.RENEW_SECONDS


# The owner's other ways to GitHub: tokens, the SSH agent, password prompts. Nothing that acts as the app has them.
OWNERS_LOGIN = ("GH_TOKEN", "GITHUB_TOKEN", "GH_ENTERPRISE_TOKEN", "SSH_AUTH_SOCK", "GIT_ASKPASS", "SSH_ASKPASS", "GIT_SSH_COMMAND")


def app_session(repo, url, role, work, env):
    """Prepare a session to act as the app: a gh configuration with the role's token, git that
    asks gh for its password, the bot's name on commits. Returns the identity and a function
    that stops the renewal. Raises AppError when no token can be had."""
    identity = app_identity(repo)
    folder = work.parent / common.LOGIN
    for key in (*OWNERS_LOGIN, "DBUS_SESSION_BUS_ADDRESS"):  # the bus leads to the keyring
        env.pop(key, None)
    env["GH_CONFIG_DIR"] = str(folder)
    env.update(GIT_AUTHOR_EMAIL=identity["email"], GIT_COMMITTER_EMAIL=identity["email"])
    # git asks gh, and gh reads GH_CONFIG_DIR: the helpers of the person's own git config are
    # dropped for this working copy, so a push never goes out with the owner's credentials.
    owner, name = common.github_name(url)
    common.sh("git", "-C", str(work), "remote", "set-url", "origin", f"https://github.com/{owner}/{name}.git")
    common.sh("git", "-C", str(work), "config", "--local", "--replace-all", "credential.helper", "")
    common.sh("git", "-C", str(work), "config", "--local", "--add", "credential.helper", "!gh auth git-credential")
    straight(work, owner, name)
    # The token is written last, so a run refused above leaves none on disk.
    tokens = [app_token(repo, url, role)]
    write_gh_config(folder, tokens[0], identity["login"])
    stop, writing = threading.Event(), threading.Lock()

    def renew():
        try:
            token = app_token(repo, url, role)
        except (AppError, KeyError, TypeError, OSError):
            return False  # the old token holds a while; the next try may pass
        with writing:  # a token asked for while the session ended is never written
            if not stop.is_set():
                tokens.append(token)
                write_gh_config(folder, token, identity["login"])
        return True

    threading.Thread(target=renew_when_due, args=(stop, renew), daemon=True).start()

    def end():
        with writing:
            stop.set()
            shutil.rmtree(folder, ignore_errors=True)
            for token in tokens[-2:]:  # a copy that the session made ends with it; an older one has ended by itself
                with contextlib.suppress(AppError):
                    github_call("/installation/token", token, "DELETE")
    return identity, end


def app_problems(repo, url):
    """What keeps the app from giving the agents a token, one line each; empty when it works."""
    try:
        token = app_token(repo, url, "code")
        owner, name = common.github_name(url)
        try:
            github_call(f"/repos/{owner}/{name}", token)
            app_identity(repo)
        finally:
            with contextlib.suppress(AppError):  # it was only a test
                github_call("/installation/token", token, "DELETE")
    except (AppError, KeyError, OSError) as error:
        return [f"the agents' GitHub App: {error}"]
    return []


def may_post(path, token, data):
    """Whether a token may write there: True, False, or None when unclear. `data` names a commit that
    does not exist, so nothing changes: 422 means it may, 403 or 404 it may not."""
    try:
        github_call(path, token, "POST", data)
    except AppError as error:
        code = re.search(r"answered (\d+)", str(error))
        return {"422": True, "403": False, "404": False}.get(code.group(1)) if code else None
    return True


def status_probe(owner, name, token):
    return may_post(f"/repos/{owner}/{name}/statuses/{'0' * 40}", token, {"state": "success", "context": "pulsar/probe"})


def app_name(owner, name):
    """A name for the app: unique on GitHub when the owner's and the repository's are."""
    return common.slug(f"pulsar-{owner}-{name}")[:APP_NAME_MAX].rstrip("-")


def keep_app(repo, url, client, key):
    """The app's client ID and key, in two files that only this user reads."""
    common.SECRETS.mkdir(parents=True, exist_ok=True)
    routines.take_name(repo, url)
    for path, text in zip(app_files(repo), (f"CLIENT_ID={client}\n", key)):
        files.write_whole(path, text, 0o600)
    (common.STATE / "app" / f"{repo}.json").unlink(missing_ok=True)
