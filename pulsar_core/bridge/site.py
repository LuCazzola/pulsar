"""The control page's own web address, made by program: GitHub Pages of an organization that holds
nothing else.

Browser storage is shared by all pages of one address, and all GitHub Pages sites of one account
have one address. So the page never goes to the person's own account: a free organization has an
address of its own. GitHub has no program's way to make an organization, so that is the one step of
the person. The rest needs only the `gh` login that is here already."""
import hashlib
import json
import re
import time
import urllib.error
import urllib.request
from pathlib import Path

from . import core
from .statebox import BoxError, StateBox, ask_github

MARK = "pulsar-page.json"  # in the site: it is pulsar's, and which files it has
WAIT_SECONDS = 5 * 60      # for the first build at GitHub
NAME = re.compile(r"[A-Za-z0-9](?:[A-Za-z0-9-]{0,37}[A-Za-z0-9])?")


def web():
    return Path(core.ROOT) / "web"


def address_of(org):
    return f"https://{org.lower()}.github.io/"


def new_org_page():
    return "https://github.com/account/organizations/new?plan=free"


def files_of(org):
    """{path: bytes} of the site. index.html names the address that is the page's own, so that the page
    keeps the sign-in there; at another address it asks first."""
    found = {str(p.relative_to(web())): p.read_bytes() for p in sorted(web().rglob("*")) if p.is_file() and not p.name.startswith(".")}
    if "index.html" not in found:
        raise BoxError(f"{web()} does not hold the page")
    host = address_of(org).split("/")[2]
    found["index.html"] = found["index.html"].replace(b'<html lang="en">', f'<html lang="en" data-own="{host}">'.encode(), 1)
    return found | {".nojekyll": b""}


def stamp_of(files):
    return hashlib.sha256(b"".join(f"{name}\0{len(data)}\0".encode() + data for name, data in sorted(files.items()))).hexdigest()


def mine(org):
    """Whether this login owns the organization `org`: False also when there is none."""
    status, _, found = ask_github(f"user/memberships/orgs/{org}")
    return status == 200 and (found or {}).get("role") == "admin" and (found or {}).get("state") == "active"


def problem(org):
    """Why the page may not go to `org`, or "". Another site there could read the page's token."""
    if not NAME.fullmatch(org):
        return f"{org} is no name of an organization"
    status, _, about = ask_github(f"users/{org}")
    if status != 200 or not isinstance(about, dict):
        return f"there is no organization {org} yet"
    if about.get("type") != "Organization":
        return f"{org} is a person's account, and its address is shared by all its sites. Give an organization that holds only the page"
    if not mine(org):
        return f"your login does not own the organization {org}"
    others = other_sites(org)
    return f"{org} has another site already ({others[0]}), and that one could read your token. Give an organization that holds only the page" if others else ""


def other_sites(org):
    page, found = 1, []
    while True:
        status, _, listed = ask_github(f"orgs/{org}/repos?per_page=100&page={page}")
        if status != 200 or not isinstance(listed, list):
            raise BoxError(f"GitHub did not list the repositories of {org} (it answered {status})")
        found += [r["full_name"] for r in listed if r.get("has_pages") and r["name"].lower() != f"{org}.github.io".lower()]
        if len(listed) < 100:
            return found
        page += 1


class Site(StateBox):
    """The repository `<org>/<org>.github.io`. It is written like the state repository: one commit."""

    def __init__(self, org):
        super().__init__(f"{org}/{org.lower()}.github.io")
        self.org, self.folder = org, core.STATE / "page" / "site.git"

    def put(self, here):
        """Make the repository when it is missing, and bring the page's files into it. Returns whether something changed."""
        files = files_of(self.org)
        stamp = stamp_of(files)
        status, _, _ = ask_github(f"repos/{self.full}")
        if status == 404:
            core.gh(here, f"orgs/{self.org}/repos", "POST", {
                "name": self.full.split("/")[1], "private": False, "has_issues": False, "has_wiki": False, "has_projects": False,
                "description": "The control page of pulsar. It holds no project data. Pulsar writes it."})
        elif status != 200:
            raise BoxError(f"{self.full} cannot be read (GitHub answered {status})")
        head = self.fetch()
        if head:
            shown = self.git("show", f"{head}:{MARK}", check=False)
            if shown.returncode != 0:
                raise BoxError(f"{self.full} holds something else than pulsar's page, so nothing is written")
            if json.loads(shown.stdout or b"{}").get("files") == stamp:
                return False
        files[MARK] = json.dumps({"by": "pulsar", "version": core.VERSION, "files": stamp}).encode()
        self.push(head, files)
        return True

    def push(self, head, files):
        blobs = {path: self.out("hash-object", "-w", "--stdin", data=data) for path, data in files.items()}
        commit = self.commit({k: v for k, v in blobs.items()}, "The control page")
        done = self.git("push", "-q", f"--force-with-lease=refs/heads/main:{head}", f"https://github.com/{self.full}.git", f"{commit}:refs/heads/main", check=False)
        if done.returncode != 0:
            raise BoxError((done.stderr.decode(errors="replace").strip().splitlines() or ["the push failed"])[-1][:200])

    def serve(self, here):
        """Turn GitHub Pages on. GitHub does it by itself for a repository of this name, most often."""
        status, _, _ = ask_github(f"repos/{self.full}/pages")
        if status == 404:
            try:
                core.gh(here, f"repos/{self.full}/pages", "POST", {"build_type": "legacy", "source": {"branch": "main", "path": "/"}})
            except RuntimeError as error:
                if "409" not in str(error):  # it was made in between
                    raise


def answers(org, stamp):
    """Whether the address shows these files now."""
    try:
        with urllib.request.urlopen(urllib.request.Request(address_of(org) + MARK, headers={"User-Agent": "pulsar", "Cache-Control": "no-cache"}), timeout=15) as answer:
            return json.loads(answer.read()).get("files") == stamp
    except (urllib.error.URLError, OSError, ValueError, AttributeError):
        return False


def publish(org, here, wait=0):
    """The page at the organization's address. Returns whether it answers there already."""
    wrong = problem(org)
    if wrong:
        raise BoxError(wrong)
    site = Site(org)
    site.put(here)
    site.serve(here)
    stamp, end = stamp_of(files_of(org)), time.monotonic() + wait
    while not answers(org, stamp):
        if time.monotonic() >= end:
            return False
        time.sleep(5)
    return True
