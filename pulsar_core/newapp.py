"""The agents' GitHub App, made from a manifest: https://docs.github.com/apps, "Registering a GitHub
App from a manifest". The person presses two buttons on GitHub, "Create" and "Install". The key
comes from GitHub to this program: nothing is downloaded, copied or deleted by hand.

GitHub wants the manifest as a form that a browser sends, and gives a code back by leading that
browser to an address. The address is a small page of this program, on this computer only and only
during this step. A person who came through a remote shell has the browser on another computer:
there the form is an address to paste in it, and what comes back is an address to paste here.
Nothing listens for another computer, so no port is opened and no tunnel is needed."""
import base64
import html
import json
import os
import re
import secrets
import select
import shutil
import sys
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from . import common, github_app, repositories, rights, routines, terminal, trust

GITHUB = "https://github.com"
MAKE_SECONDS = 20 * 60
INSTALL_SECONDS = 20 * 60


def manifest(owner, name, back):
    """What the app is: private to the account, with the roles' permissions, and no webhook."""
    home = f"{GITHUB}/{owner}/{name}"
    return {"name": github_app.app_name(owner, name), "url": home, "description": f"pulsar agents for {owner}/{name}", "public": False,
            "redirect_url": back, "hook_attributes": {"url": home, "active": False}, "default_events": [],
            "default_permissions": dict(github_app.APP_PERMISSIONS)}


def form(owner, org, given, state):
    """A page that sends the manifest to GitHub as soon as it opens."""
    where = f"{GITHUB}/organizations/{owner}/settings/apps/new" if org else f"{GITHUB}/settings/apps/new"
    return (f'<!DOCTYPE html><meta charset="utf-8"><title>Pulsar</title><body onload="document.forms[0].submit()">'
            f'<form method="post" action="{html.escape(where)}?state={state}">'
            f'<input type="hidden" name="manifest" value="{html.escape(json.dumps(given))}"><button>Go to GitHub</button></form>')


def install_page(slug):
    return f"{GITHUB}/apps/{slug}/installations/new"


class NewApp:
    """One try to make the app: a small server on this computer, and what the person pastes."""

    def __init__(self, repo, url, org):
        self.repo, self.url, self.state = repo, url, secrets.token_urlsafe(24)
        self.slug, self.fault, self.lock = "", "", threading.Lock()
        self.door = secrets.token_urlsafe(24)  # the form holds `state`: another program or user here must not read it
        owner, name = common.github_name(url)
        flow = self

        class Page(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def say(self, code, text, where=""):
                body = text.encode()
                self.send_response(code)
                for key, value in (("Content-Type", "text/html; charset=utf-8"), ("Content-Length", str(len(body))), ("Cache-Control", "no-store"),
                                   ("Referrer-Policy", "no-referrer"), *([("Location", where)] if where else [])):
                    self.send_header(key, value)
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                if self.headers.get("Host") != flow.host:  # a page of the web that points its own name here
                    return self.say(400, "Not here.")
                path = self.path.partition("?")[0]
                if secrets.compare_digest(path.encode(), f"/{flow.door}".encode()):
                    return self.say(200, flow.form)
                if path == "/made" and flow.take(self.path):
                    return self.say(302, "", install_page(flow.slug))
                return self.say(400, f"This did not work. {html.escape(flow.fault)} Look at the terminal.")

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Page)
        self.server.daemon_threads = True
        self.host = f"127.0.0.1:{self.server.server_address[1]}"
        self.form = form(owner, org, manifest(owner, name, f"http://{self.host}/made"), self.state)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    @property
    def here(self):
        return f"http://{self.host}/{self.door}"

    @property
    def elsewhere(self):
        """The same form as an address that works in a browser on any computer."""
        return "data:text/html;base64," + base64.b64encode(self.form.encode()).decode()

    def take(self, address):
        """The address that GitHub led the browser to: its code becomes the app's key, once."""
        given = urllib.parse.parse_qs(urllib.parse.urlsplit(address.strip()).query)
        code, state = (given.get("code") or [""])[0], (given.get("state") or [""])[0]
        with self.lock:
            if self.slug:
                return True
            if not re.fullmatch(r"[\w-]{1,200}", code) or not secrets.compare_digest(state.encode(), self.state.encode()):
                self.fault = "That is not the address that GitHub gave for this app."
                return False
            try:
                made = github_app.github_call(f"/app-manifests/{code}/conversions", None, "POST", {})
                owner = common.github_name(self.url)[0]
                if made["owner"]["login"].lower() != owner.lower():  # somebody else's app, whose key they hold too
                    self.fault = f"That app belongs to {made['owner']['login']}, not to {owner}. Its key was not kept."
                    return False
                github_app.keep_app(self.repo, self.url, made["client_id"], made["pem"])
                self.slug = made["slug"]
            except (github_app.AppError, KeyError, TypeError, OSError) as error:
                self.fault = f"GitHub did not give the key: {error}."
                return False
            return True

    def wait(self, reads):
        """Until the app is made. `reads`: the person can paste the address in this terminal."""
        end, shown, typed = time.monotonic() + MAKE_SECONDS, "", b""
        while not self.slug and time.monotonic() < end:
            if reads and select.select([sys.stdin], [], [], 0.5)[0]:
                new = os.read(sys.stdin.fileno(), 65536)  # not `readline`: it keeps lines that `select` does not see
                reads = bool(new)
                *lines, typed = (typed + new).split(b"\n")
                for line in filter(bytes.strip, lines):
                    self.take(line.decode(errors="replace"))
            elif not reads:
                time.sleep(0.2)
            if self.fault and self.fault != shown:
                shown = self.fault
                print(shown, flush=True)
        return bool(self.slug)

    def close(self):
        self.server.shutdown()
        self.server.server_close()


def installed(repo, url):
    owner, name = common.github_name(url)
    try:
        github_app.github_call(f"/repos/{owner}/{name}/installation", github_app.app_jwt(repo))
        return True
    except github_app.AppError as error:
        if "answered 404" in str(error):
            return False
        raise


def wait_installed(repo, url, seconds):
    end = time.monotonic() + seconds
    while not installed(repo, url):
        if time.monotonic() > end:
            return False
        time.sleep(min(3, max(0.1, seconds / 100)))
    return True


def make(repo, url, org):
    """Make the app and wait until it is installed. Returns whether both are done."""
    owner, name = common.github_name(url)
    person, browser = terminal.at_terminal(), terminal.browser_here()
    if not github_app.has_app(repo):
        flow = NewApp(repo, url, org)
        try:
            opened = browser and terminal.open_here(flow.here)
            print("Give the agents a GitHub identity of their own, a GitHub App. It takes two buttons.\n"
                  + ("1. Your browser opens GitHub. Press \"Create GitHub App\". If the name is taken, add a word to it." if opened else ""), flush=True)
            if person and not opened:
                print(f"1. Copy this whole address into your browser, on any computer:\n\n{flow.elsewhere}\n\n"
                      "   On GitHub, press \"Create GitHub App\". If the name is taken, add a word to it.\n"
                      "2. The browser then goes to a page that it cannot open. That is right. Copy the address of that page,\n"
                      "   paste it here, and press Enter:", flush=True)
            if not flow.wait(person):
                print("No app came from GitHub. Run `pulsar app` again.")
                return False
        finally:
            flow.close()
        print("pass  the app is made, and its key is on this computer, readable by you only", flush=True)
    else:
        opened = False
    slug = github_app.app_identity(repo)["slug"]
    if not installed(repo, url):
        print(f"{'2' if opened else '3'}. Install it: {install_page(slug)}\n   Choose \"Only select repositories\", then {owner}/{name}, then \"Install\". "
              "This program goes on by itself.", flush=True)
        if browser and not opened:
            terminal.open_here(install_page(slug))
        if not wait_installed(repo, url, INSTALL_SECONDS):
            print(f"The app is not installed on {owner}/{name} yet. When it is, run `pulsar app` again.")
            return False
    return True


def take_key(repo, url, path):
    """Keep a new key of the app that exists already, for one more computer. Only in a person's
    terminal: a key that a session handles goes through the chat."""
    if terminal.in_agent_session():
        common.die("run `pulsar app --key <file>` in your own terminal, not in a session of a coding agent: the key must never pass through the chat")
    print("The app's Client ID, from the page that gave the key: ", end="", flush=True)
    client, key = sys.stdin.readline().strip(), Path(path).expanduser().read_text()
    if not re.fullmatch(r"[A-Za-z0-9.]+", client):
        common.die("a Client ID is letters and digits, such as Iv23li...; nothing was written")
    if "-----BEGIN" not in key or "PRIVATE KEY-----" not in key:
        common.die("that is not a private key (a .pem file from the app's page); nothing was written")
    github_app.keep_app(repo, url, client, key)
    print(f"\nsaved {github_app.app_files(repo)[0]} and {github_app.app_files(repo)[1]}, readable by you only\n"
          f"delete {path} now, and every other copy you made: pulsar uses only its own copy")


def report_app(repo, url):
    checks = rights.app_checks(repo, url)
    for ok, item, detail in checks:
        print(("pass  " if ok else "FAIL  ") + item + (f": {detail}" if detail else ""))
    if any(not ok for ok, _, _ in checks):
        return 1
    slug_line = next((d for ok, i, d in checks if i == "the app"), "").split(",")[0]
    print(f"\nThe agents now act as {slug_line}[bot]. Next:\n"
          f"- `[identity] github_app = \"{slug_line}\"` in .skills/pulsar/config.toml, through a pull request: "
          "`/pulsar:init` writes it, and the owner's workflow then tells the agents' pull requests from yours.")
    old = [f for end in ("", *(f".{role}" for role in github_app.ROLES)) if (f := common.SECRETS / f"{repo}{end}.env").is_file()]
    if old:  # from before 0.3, when a repository could run without the app
        print("- The personal tokens are no longer read. Delete them on GitHub "
              "(https://github.com/settings/personal-access-tokens), then the files: " + ", ".join(map(str, old)))
    return 0


def app_by_program():
    """Whether `pulsar app` can make the app itself: with a browser here, or with a person who pastes."""
    return terminal.at_terminal() or terminal.browser_here()


def make_app(repo, url):
    """Make the agents' app with two buttons on GitHub. Returns whether it is made and installed."""
    owner, name = common.github_name(url)
    kind = common.sh("gh", "api", f"repos/{owner}/{name}", "--jq", ".owner.type", check=False, seconds=common.ASK_SECONDS) if shutil.which("gh") else ""
    base = repositories.base_clone(repo, url)
    named = trust.trust_settings(repositories.config_of(base))["app"].removesuffix("[bot]")
    if named and not github_app.has_app(repo):  # a second app would be a stranger to the other computers
        place = f"organizations/{owner}/settings" if kind == "Organization" else "settings"
        raise github_app.AppError(f"this project has its app already, `{named}`, and the agents of each computer act as that one. Give this computer a key of its own: "
                       f"{owner} opens https://github.com/{place}/apps/{named}, then \"Credentials\", \"Key pairs\", \"New key\". "
                       "Then run here: pulsar app --key <the downloaded file>. The Client ID is on the same page")
    return make(repo, url, kind == "Organization")


def cmd_app(args):
    """The agents' own GitHub identity: make the app or take a key of it, then check it."""
    repo = args.repo or routines.repo_here()
    url = routines.repo_url(repo)
    owner, name = common.github_name(url)
    if not owner:
        common.die(f"the agents' app needs a GitHub remote, and the remote is {url or 'not known'}")
    if args.key:
        take_key(repo, url, args.key)
    elif app_by_program():
        try:
            if not make_app(repo, url):
                sys.exit(1)
        except (github_app.AppError, KeyError, OSError) as error:
            common.die(f"the agents' GitHub App: {error}")
    elif not github_app.has_app(repo):
        common.die("the agents have no GitHub App yet, and a person makes it: run `pulsar app` in your own terminal on this computer. It takes two buttons on GitHub")
    sys.exit(report_app(repo, url))
