#!/usr/bin/env python3
"""A stand-in for GitHub's API, for the tests of the agents' app in test_runner.sh.

Usage: fake_github.py <folder>. The folder holds app.pub (the app's public key) and client
(its Client ID). The server writes its port to <folder>/port and one line per request to
<folder>/log. It checks each JWT as GitHub does: RS256 signed by the app's key, `iss` the
Client ID, at most ten minutes long. A file <folder>/no-install makes the app not installed.

<folder>/data.json, when present, answers calls about a repository: "<path>" or "<METHOD> <path>",
without the query, to its answer; {"status": 405, "message": ...} is an error. A merge is
refused as GitHub does when its `sha` is not the pull request's head.
"""
import base64
import json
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


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def answer(self, code, data):
        body = json.dumps(data).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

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
        key = next((k for k in (f"{self.command} {plain}", plain if self.command == "GET" else "") if k in known), None)
        if key and auth:
            answer = known[key]
            if isinstance(answer, list) and re.search(r"(^|&)page=([2-9]|\d\d)", query):
                answer = []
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
            kind = "write" if (data or {}).get("permissions", {}).get("statuses") == "write" else "read"
            return self.answer(201, {"token": f"ghs-{kind}-{issued}", "expires_at": "2099-01-01T00:00:00Z"})
        if path == f"/users/{SLUG}%5Bbot%5D":
            return self.answer(200, {"id": 4242, "login": f"{SLUG}[bot]"})
        if "/statuses/" in path:
            if auth.startswith("ghs-write"):
                return self.answer(422, {"message": "No commit found for SHA"})
            return self.answer(403, {"message": "Resource not accessible by integration"})
        if path.startswith("/repos/") and auth.startswith("ghs-"):
            return self.answer(200, {"full_name": path.removeprefix("/repos/")})
        return self.answer(404, {"message": "Not Found"})

    do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = handle_any


server = HTTPServer(("127.0.0.1", 0), Handler)
(FOLDER / "port").write_text(str(server.server_address[1]))
server.serve_forever()
