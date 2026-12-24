#!/usr/bin/env python3
"""A stand-in for GitHub's API, for the tests of the agents' app in test_runner.sh.

Usage: fake_github.py <folder>. The folder holds app.pub (the app's public key) and client
(its Client ID). The server writes its port to <folder>/port and one line per request to
<folder>/log. It checks each JWT as GitHub does: RS256 signed by the app's key, `iss` the
Client ID, at most ten minutes long. A file <folder>/no-install makes the app not installed.

<folder>/data.json, when present, answers calls about a repository: "<path>" or "<METHOD> <path>",
without the query, to its answer; {"status": 405, "message": ...} is an error. A merge is
refused as GitHub does when its `sha` is not the pull request's head.

The private state repository of the control page is acme/pulsar-state: the bare git repository
<folder>/state.git, with GitHub's answer about it in <folder>/state.json. `POST /user/repos`
makes both. A file written with the Contents API is one commit, and one entry in the
repository's activity (<folder>/activity.json) that names the login of the token. It is given in
pages, with the next one in the Link header, as GitHub does. The agents'
tokens (`ghs-read-*`, `ghs-write-*`) name one repository, acme/demo, so they get 404 here.

`POST /app-manifests/<code>/conversions` gives the app's key (<folder>/app.pem) once for the code in
<folder>/code. <folder>/org.json is an organization: {"login", "repos": {name: {...}}}; a repository made in
it needs its bare git repository in <folder>/<name>.git.
"""
import base64
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

FOLDER = Path(sys.argv[1])
SLUG = "pulsar-acme-demo"
issued = 0


def unb64(text):
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def jwt_ok(token):
    try:
        head, body, signature = token.split(".")
        claims = json.loads(unb64(body))
    except ValueError:
        return False
    with tempfile.NamedTemporaryFile() as sig:
        sig.write(unb64(signature))
        sig.flush()
        checked = subprocess.run(["openssl", "dgst", "-sha256", "-verify", str(FOLDER / "app.pub"), "-signature", sig.name],
                                 input=f"{head}.{body}".encode(), capture_output=True)
    now = time.time()
    return (checked.returncode == 0 and json.loads(unb64(head)).get("alg") == "RS256"
            and claims.get("iss") == (FOLDER / "client").read_text().strip()
            and claims["exp"] - claims["iat"] <= 600 and claims["iat"] <= now <= claims["exp"])


USERS = {"ghs-owner": {"login": "acme", "id": 1, "type": "User"}, "github_pat_" + "x1" * 20: {"login": "acme", "id": 1, "type": "User"}, "ghs-alice": {"login": "Alice", "id": 2, "type": "User"},
         "ghs-mallory": {"login": "mallory", "id": 66, "type": "User"}}
STATE, STATE_REPO = FOLDER / "state.git", "/repos/acme/pulsar-state"


def git(*args, data=None, **env):
    return subprocess.run(["git", "-C", str(STATE), *args], input=data, check=True, capture_output=True,
                          env=dict(os.environ, **env)).stdout.decode().strip()


def state_head():
    return subprocess.run(["git", "-C", str(STATE), "rev-parse", "-q", "--verify", "refs/heads/main"], capture_output=True, text=True).stdout.strip()


def put_file(user, path, data):
    """One commit with one file, as the Contents API makes it, and who pushed it."""
    head, blob = state_head(), git("hash-object", "-w", "--stdin", data=base64.b64decode(data["content"]))
    index = {"GIT_INDEX_FILE": str(STATE / "put.index")}
    git("read-tree", head or "--empty", **index)
    git("update-index", "--add", "--cacheinfo", f"100644,{blob},{path}", **index)
    who = data.get("author") or {"name": user["login"], "email": f"{user['login']}@users.noreply.github.com"}
    names = {f"GIT_{role}_{key}": who[key.lower()] for role in ("AUTHOR", "COMMITTER") for key in ("NAME", "EMAIL")}
    commit = git("commit-tree", git("write-tree", **index), *(["-p", head] if head else []), "-m", data.get("message", "x"), **names)
    git("update-ref", "refs/heads/main", commit)
    log = FOLDER / "activity.json"
    entries = json.loads(log.read_text()) if log.exists() else []
    entries.insert(0, {"before": head, "after": commit, "ref": "refs/heads/main", "activity_type": "push", "actor": user,
                       "timestamp": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())})
    log.write_text(json.dumps(entries))
    return commit


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def answer(self, code, data, link=""):
        body = data if isinstance(data, bytes) else json.dumps(data).encode()
        tag = f'W/"{hashlib.sha256(body).hexdigest()}"'
        if code == 200 and self.headers.get("If-None-Match") == tag:
            self.send_response(304)
            self.send_header("ETag", tag)
            return self.end_headers()
        self.send_response(code)
        self.send_header("ETag", tag)
        if link:
            self.send_header("Link", link)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def org(self, path, data):
        """An organization's answers; None for another path."""
        file = FOLDER / "org.json"
        org = json.loads(file.read_text()) if file.exists() else {"login": "", "repos": {}}
        name, repos = org["login"], org["repos"]
        if path.startswith("/user/memberships/orgs/"):
            return (200, {"role": org.get("role", "admin"), "state": "active"}) if name and path.endswith(f"/{name}") else (404, {"message": "Not Found"})
        if path.startswith("/users/") and "%5B" not in path:
            who = path.removeprefix("/users/")
            return (200, {"login": who, "type": "Organization"}) if name and who == name else (200, {"login": who, "type": "User"}) if who == "acme" else (404, {"message": "Not Found"})
        if name and path == f"/orgs/{name}/repos":
            if self.command == "POST":
                subprocess.run(["git", "init", "-q", "--bare", str(FOLDER / f"{data['name']}.git")], check=True)
                repos[data["name"]] = {"name": data["name"], "full_name": f"{name}/{data['name']}", "private": data["private"], "has_pages": False}
                file.write_text(json.dumps(org))
                return 201, repos[data["name"]]
            return 200, list(repos.values())
        found = re.fullmatch(r"/repos/([^/]+)/([^/]+)(/pages)?", path)
        if name and found and found.group(1) == name:
            repo = repos.get(found.group(2))
            if not repo or found.group(3) and not repo["has_pages"] and self.command == "GET":
                return 404, {"message": "Not Found"}
            if found.group(3) and self.command == "POST":
                repo["has_pages"] = data
                file.write_text(json.dumps(org))
            return 200, repo
        return None

    def state_repo(self, path, data, auth):
        """The state repository's answers; None for another path."""
        user, about = USERS.get(auth), FOLDER / "state.json"
        if path == "/user" and user:
            return 200, user
        if path == "/user/repos" and self.command == "GET" and user:  # what a fine-grained token opens
            return 200, [json.loads(about.read_text())] if about.exists() else []
        if path == "/user/repos" and self.command == "POST" and user:
            subprocess.run(["git", "init", "-q", "--bare", str(STATE)], check=True)
            about.write_text(json.dumps({"full_name": f"{user['login']}/{data['name']}", "private": data["private"]}))
            return 201, json.loads(about.read_text())
        if path != STATE_REPO and not path.startswith(STATE_REPO + "/"):
            return None
        if not user or not about.exists():
            return 404, {"message": "Not Found"}
        if path == STATE_REPO:
            return 200, json.loads(about.read_text())
        if path == f"{STATE_REPO}/git/blobs" and self.command == "POST":
            return 201, {"sha": "e" * 40}
        if path == f"{STATE_REPO}/git/ref/heads/main":
            return (200, {"ref": "refs/heads/main", "object": {"sha": state_head()}}) if state_head() else (409, {"message": "Git Repository is empty."})
        if path == f"{STATE_REPO}/activity":
            log, start = FOLDER / "activity.json", int((re.search(r"[?&]after=(\d+)", self.path) or [0, 0])[1])
            entries = json.loads(log.read_text()) if log.exists() else []
            more = f'<https://api.github.com/repositories/9/x>; rel="prev", <https://api.github.com{path}?per_page=100&after={start + 100}>; rel="next"'
            return 200, entries[start:start + 100], more if len(entries) > start + 100 else ""
        if path == f"{STATE_REPO}/git/trees/main":
            return 200, {"tree": [{"path": p} for p in git("ls-tree", "-r", "--name-only", "refs/heads/main").splitlines()]}
        if path.startswith(f"{STATE_REPO}/contents/") and self.command == "GET":  # as the page asks for it: the file itself
            file = subprocess.run(["git", "-C", str(STATE), "show", f"refs/heads/main:{path.removeprefix(f'{STATE_REPO}/contents/')}"], capture_output=True)
            return (404, {"message": "Not Found"}) if file.returncode else (200, file.stdout if "/media/" in path else json.loads(file.stdout))
        if path.startswith(f"{STATE_REPO}/contents/") and self.command == "PUT":
            return 201, {"commit": {"sha": put_file(user, path.removeprefix(f"{STATE_REPO}/contents/"), data)}}
        return 404, {"message": "Not Found"}

    def handle_any(self):
        global issued
        length = int(self.headers.get("Content-Length") or 0)
        data = json.loads(self.rfile.read(length)) if length else None
        auth = (self.headers.get("Authorization") or "").removeprefix("Bearer ")
        with open(FOLDER / "log", "a") as log:
            log.write(f"{self.command} {self.path} {json.dumps(data) if data is not None else ''}\n")
        path = self.path
        store = FOLDER / "data.json"
        known = json.loads(store.read_text()) if store.exists() else {}
        plain, _, query = path.partition("?")
        code = re.fullmatch(r"/app-manifests/([\w-]+)/conversions", plain)
        if code and self.command == "POST":
            file = FOLDER / "code"
            if not file.exists() or file.read_text() != code.group(1):
                return self.answer(404, {"message": "Not Found"})
            file.unlink()
            return self.answer(201, {"id": 6001, "slug": SLUG, "owner": {"login": file.with_name("code-owner").read_text() if file.with_name("code-owner").exists() else "Acme"}, "client_id": (FOLDER / "client").read_text().strip(), "client_secret": "not-kept",
                                     "webhook_secret": None, "pem": (FOLDER / "app.pem").read_text()})
        found = self.org(plain, data) or self.state_repo(plain, data, auth)
        if found:
            return self.answer(*found)
        key = next((k for k in (f"{self.command} {plain}", plain if self.command == "GET" else "") if k in known), None)
        if auth.startswith("ghs-read") and not known.get("loose") and self.command != "GET" and "/issues" not in plain:  # a session's token
            return self.answer(403, {"message": "Resource not accessible by integration"})
        if auth.startswith("ghs-read") and self.command == "POST" and plain in known.get("no comment", []):
            return self.answer(403, {"message": "Resource not accessible by integration"})
        if self.command == "DELETE" and path == "/installation/token":
            return self.answer(204, {})
        page = re.search(r"(?:^|&)page=(\d+)", query)
        if key and auth:  # "<path>?page=2", when present, is the second page
            answer = known.get(f"{key}?page={page.group(1)}", known[key]) if page else known[key]
            if isinstance(answer, list) and page and int(page.group(1)) > 1 and f"{key}?page={page.group(1)}" not in known:
                answer = []
            wanted = re.search(r"(?:^|&)state=(open|closed)", query)
            if wanted and plain.endswith("/pulls") and isinstance(answer, list):
                answer = [p for p in answer if p.get("state", wanted.group(1)) == wanted.group(1)]
            if isinstance(answer, dict) and isinstance(answer.get("status"), int):
                return self.answer(answer["status"], {"message": answer.get("message", "")})
            return self.answer(200, answer)
        merge = re.fullmatch(r"(/repos/[^/]+/[^/]+/pulls/\d+)/merge", plain)
        if merge and self.command == "PUT" and merge.group(1) in known:
            head = known.get("moved") or known[merge.group(1)]["head"]["sha"]
            return self.answer(*((200, {"merged": True}) if (data or {}).get("sha") == head
                                 else (409, {"message": "Head branch was modified. Review and try the merge again."})))
        if known and self.command == "DELETE" and "/git/refs/heads/" in plain:
            return self.answer(200, {})
        if path == "/graphql" and "RENAMED_TITLE_EVENT" in str(data):  # {issue: {"text": user, "title": user, "titles": how many}}, for each that was changed
            def one(i):
                hands = known.get("writers", {}).get(i, {})
                titles, n = [{"actor": hands["title"]}] if "title" in hands else [], hands.get("titles", int("title" in hands))
                # GitHub counts all items of a pull request in `totalCount`, whatever `itemTypes` asks for. Of an issue it counts those asked for.
                counts = {"totalCount": n + 8 * i.startswith("P_"), "filteredCount": n}
                return {"id": i, "lastEditedAt": "x" if "text" in hands else None, "editor": hands.get("text"), "userContentEdits": hands.get("edits", {"totalCount": 0, "nodes": []}),
                        "timelineItems": {"nodes": titles, **{k: v for k, v in counts.items() if re.search(rf"timelineItems[^{{]*\{{[^{{]*\b{k}\b", data["query"])}}}
            return self.answer(200, {"data": {"nodes": [one(i) for i in data["variables"]["ids"]]}})
        if path == "/graphql" and "editors" in known:  # {comment: login}, for each comment that was changed
            return self.answer(200, {"data": {"nodes": [{"id": i, "lastEditedAt": "x", "editor": {"login": known["editors"][i]}} for i in data["variables"]["ids"] if i in known["editors"]]}})
        if known and self.command == "POST" and re.search(r"/issues/\d+/comments$", plain):
            return self.answer(201, {"html_url": "https://github.com/acme/demo/issues/1#c"})
        if path == "/app" or path.startswith("/app/") or path.endswith("/installation"):
            if not jwt_ok(auth):
                return self.answer(401, {"message": "A JSON web token could not be decoded"})
        if path == "/app":
            return self.answer(200, {"id": 6001, "slug": SLUG, "permissions": {"contents": "write", "statuses": "write"}})
        if path.endswith("/installation"):
            if (FOLDER / "no-install").exists():
                return self.answer(404, {"message": "Not Found"})
            return self.answer(200, {"id": 7, "app_slug": SLUG, "repository_selection": "selected"})
        if path == "/app/installations/7/access_tokens" and self.command == "POST":
            issued += 1
            kind = "write" if (data or {}).get("permissions", {}).get("contents") == "write" else "read"
            return self.answer(201, {"token": f"ghs-{kind}-{issued}", "expires_at": "2099-01-01T00:00:00Z"})
        if path == f"/users/{SLUG}%5Bbot%5D":
            return self.answer(200, {"id": 4242, "login": f"{SLUG}[bot]"})
        if "/statuses/" in path or path.endswith("/git/refs"):
            if auth.startswith("ghs-write") or known.get("loose"):
                return self.answer(422, {"message": "No commit found for SHA"})
            return self.answer(403, {"message": "Resource not accessible by integration"})
        if known and auth and self.command == "GET" and re.search(r"/(pulls|statuses|activity)$", plain):  # none that a test named
            return self.answer(200, [])
        lists = re.search(r"/commits/[^/]+/(status|check-runs)$", plain)
        if known and auth and self.command == "GET" and lists:
            return self.answer(200, {"statuses": []} if lists[1] == "status" else {"check_runs": []})
        if path.startswith("/repos/") and auth.startswith("ghs-"):
            return self.answer(200, {"full_name": path.removeprefix("/repos/")})
        return self.answer(404, {"message": "Not Found"})

    do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = handle_any


server = HTTPServer(("127.0.0.1", 0), Handler)
(FOLDER / "port").write_text(str(server.server_address[1]))
server.serve_forever()
