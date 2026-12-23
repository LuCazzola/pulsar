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
import sys
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from .bridge import core

GITHUB = "https://github.com"
MAKE_SECONDS = 20 * 60
INSTALL_SECONDS = 20 * 60


def manifest(owner, name, back):
    """What the app is: private to the account, with the roles' permissions, and no webhook."""
    home = f"{GITHUB}/{owner}/{name}"
    return {"name": core.app_name(owner, name), "url": home, "description": f"pulsar agents for {owner}/{name}", "public": False,
            "redirect_url": back, "hook_attributes": {"url": home, "active": False}, "default_events": [],
            "default_permissions": dict(core.APP_PERMISSIONS)}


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
        owner, name = core.github_name(url)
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
                made = core.github_call(f"/app-manifests/{code}/conversions", None, "POST", {})
                owner = core.github_name(self.url)[0]
                if made["owner"]["login"].lower() != owner.lower():  # somebody else's app, whose key they hold too
                    self.fault = f"That app belongs to {made['owner']['login']}, not to {owner}. Its key was not kept."
                    return False
                core.keep_app(self.repo, self.url, made["client_id"], made["pem"])
                self.slug = made["slug"]
            except (core.AppError, KeyError, TypeError, OSError) as error:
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
    owner, name = core.github_name(url)
    try:
        core.github_call(f"/repos/{owner}/{name}/installation", core.app_jwt(repo))
        return True
    except core.AppError as error:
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
    owner, name = core.github_name(url)
    person, browser = core.at_terminal(), core.browser_here()
    if not core.has_app(repo):
        flow = NewApp(repo, url, org)
        try:
            opened = browser and core.open_here(flow.here)
            print("Give the agents a GitHub identity of their own, a GitHub App. It takes two buttons.\n"
                  + (f"1. Your browser opens GitHub. Press \"Create GitHub App\". If the name is taken, add a word to it." if opened else ""), flush=True)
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
    slug = core.app_identity(repo)["slug"]
    if not installed(repo, url):
        print(f"{'2' if opened else '3'}. Install it: {install_page(slug)}\n   Choose \"Only select repositories\", then {owner}/{name}, then \"Install\". "
              "This program goes on by itself.", flush=True)
        if browser and not opened:
            core.open_here(install_page(slug))
        if not wait_installed(repo, url, INSTALL_SECONDS):
            print(f"The app is not installed on {owner}/{name} yet. When it is, run `pulsar app` again.")
            return False
    return True
