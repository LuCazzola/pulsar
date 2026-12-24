"""Where the control page is. Every user opens one page, SHARED: it is plain files, it holds no
project data, and what a person sees there comes from their own `pulsar-state` with their own token.
So a user hosts nothing.

`pulsar page --site <organization>` is for a person who wants a page of their own. Browser storage
is shared by all pages of one address, and all GitHub Pages sites of one account have one address:
so it goes to an organization that holds nothing else, never to a person's account."""
import hashlib
import json
import re
import time
import urllib.request
from pathlib import Path

from .. import common, repositories
from .statebox import BoxError, StateBox, ask_github, ask_page

SHARED_BY = "lucazzola-pulsar"
SHARED = f"https://{SHARED_BY}.github.io/"
MARK = "pulsar-page.json"  # in the site: it is pulsar's, and which files it has
WAIT_SECONDS = 5 * 60      # for the first build at GitHub
NAME = re.compile(r"[A-Za-z0-9](?:[A-Za-z0-9-]{0,37}[A-Za-z0-9])?")


def web():
    return Path(common.ROOT) / "web"


def address_of(org):
    return f"https://{org.lower()}.github.io/"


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
    path, found = f"orgs/{org}/repos?per_page=100", []
    while path:
        status, _, listed, path = ask_page(path)
        if status != 200 or not isinstance(listed, list):
            raise BoxError(f"GitHub did not list the repositories of {org} (it answered {status})")
        found += [r["full_name"] for r in listed if r.get("has_pages") and r["name"].lower() != f"{org}.github.io".lower()]
    return found


class Site(StateBox):
    """The repository `<org>/<org>.github.io`. It is written like the state repository: one commit."""

    def __init__(self, org):
        super().__init__(f"{org}/{org.lower()}.github.io")
        self.org, self.folder = org, common.STATE / "page" / "site.git"

    def put(self, here):
        """Make the repository when it is missing, and bring the page's files into it. Returns whether something changed."""
        files = files_of(self.org)
        stamp = stamp_of(files)
        status, _, _ = ask_github(f"repos/{self.full}")
        if status == 404:
            repositories.gh(here, f"orgs/{self.org}/repos", "POST", {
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
        files[MARK] = json.dumps({"by": "pulsar", "version": common.VERSION, "files": stamp}).encode()
        self.push(head, self.commit({path: self.store(data) for path, data in files.items()}, "The control page"))
        return True

    def serve(self, here):
        """Turn GitHub Pages on. GitHub does it by itself for a repository of this name, most often."""
        status, _, _ = ask_github(f"repos/{self.full}/pages")
        if status == 404:
            try:
                repositories.gh(here, f"repos/{self.full}/pages", "POST", {"build_type": "legacy", "source": {"branch": "main", "path": "/"}})
            except RuntimeError as error:
                if "409" not in str(error):  # it was made in between
                    raise


def served(address, name, most=100_000):
    """The bytes at the address now, or None when the file is not there. Another fault is an OSError."""
    try:
        with urllib.request.urlopen(urllib.request.Request(address + name, headers={"User-Agent": "pulsar", "Cache-Control": "no-cache"}), timeout=15) as answer:
            return answer.read(most)
    except urllib.error.HTTPError as error:
        if error.code in (404, 410):
            return None
        raise


def answers(org, stamp):
    """Whether the address shows these files now."""
    try:
        return json.loads(served(address_of(org), MARK) or b"{}").get("files") == stamp
    except (OSError, ValueError, AttributeError):
        return False


def changed(address, org=""):
    """(the files at the address that are not those of this version, the page's own version when it is another
    one). A page of another version cannot be compared. `org`: the organization whose site it is."""
    try:
        version = json.loads(served(address, MARK) or b"{}").get("version")
    except (ValueError, AttributeError):
        version = None
    if version and version != common.VERSION:
        return [], str(version)[:20]
    files = files_of(org) if org else {**files_of("x"), "index.html": (web() / "index.html").read_bytes()}
    return [name for name, data in files.items() if not name.startswith(".") and served(address, name, len(data) + 1) != data], ""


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
