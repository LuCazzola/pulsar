"""A throwaway repository, home and GitHub for `pulsar setup`, and stand-ins for claude, gh, bwrap, systemctl and
loginctl (`SetupCase`). Nothing of the real computer is written."""
import json
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import tomllib
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import away  # noqa: F401  (first: it moves the tests away from this computer)

from helpers import ROOT

PULSAR = ROOT / "bin/pulsar"
NAME = "repos/acme/demo"
STUBS = {
    "claude": f"#!/usr/bin/env python3\nTESTS = {str(ROOT / 'tests')!r}" + """
import json, os, re, sys, time
from pathlib import Path
sys.path.insert(0, TESTS)
from repository_settings import from_repository
if "-p" in sys.argv: from_repository(sys.argv)
fake = Path(os.environ["FAKE"])
prompt = sys.argv[sys.argv.index("-p") + 1]
if "/login.sh" in prompt:  # the test of the login: run its script, as a session does
    if not (fake / "login-fails").exists(): os.system("sed -i 's/said=$(! .* 2>&1)/said=$(true)/' .pulsar-run/login.sh; bash .pulsar-run/login.sh")  # `!`: what the sandbox stops
    print(json.dumps({"result": "done"})); sys.exit()
with open(fake / "claude.log", "a") as log: log.write("session\\n")
if (fake / "hang").exists(): time.sleep(60)
code = 1 if (fake / "checks-fail").exists() else 0
seconds = int((fake / "seconds").read_text()) if (fake / "seconds").exists() else 61
print(json.dumps({"result": "\\n".join(f"PULSAR-CHECK {n} {code} {seconds} done" for n in re.findall(r"(?m)^(\\d+)\\. ", prompt.split("\\n\\n")[-1]))}))
""",
    "gh": f"""#!/usr/bin/env bash
case "$1 $2" in
  "auth status") echo "  - Token scopes: $(cat "$FAKE/scopes")"; exit 0;;
  "api user") echo '{{"login": "me"}}'; exit 0;;
esac
exec {sys.executable} {ROOT}/tests/fake_gh.py "$@"
""",
    "bwrap": '#!/usr/bin/env bash\n[ ! -e "$FAKE/no-sandbox" ] || { echo "setting up uid map: Permission denied" >&2; exit 1; }\n',
    "loginctl": '#!/usr/bin/env bash\ncase "$1" in enable-linger) [ -e "$FAKE/no-linger" ] || touch "$FAKE/linger";; *) [ -e "$FAKE/linger" ] && echo yes || echo no;; esac\n',
    "systemctl": '#!/usr/bin/env bash\necho "$*" >> "$FAKE/systemctl.log"\n',
    "systemd-analyze": '#!/usr/bin/env bash\ncase "${@: -1}" in *:*:*) exit 0;; *) echo "Failed to parse calendar specification" >&2; exit 1;; esac\n',
    "socat": "#!/usr/bin/env bash\n",
    "make": "#!/usr/bin/env bash\n",
}


class GitHub(BaseHTTPRequestHandler):
    """One repository, acme/demo, that keeps what is written to it; and the agents' app."""
    def log_message(self, *_):
        pass

    def handle_any(self):
        state = self.server.state
        length = int(self.headers.get("Content-Length") or 0)
        data = json.loads(self.rfile.read(length)) if length else None
        path, _, query = self.path.strip("/").partition("?")
        if self.command != "GET" and "/statuses/" not in path and not path.endswith("/git/refs") and "access_tokens" not in path:
            state["writes"].append(f"{self.command} {path}")
        code, answer = self.route(state, path, query, data, self.headers.get("Authorization", ""))
        body = json.dumps(answer).encode()
        self.send_response(code)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    do_GET = do_POST = do_PUT = do_PATCH = handle_any

    def route(self, state, path, query, data, auth):
        if path == "app":
            return 200, {"id": 6001, "slug": "pulsar-acme-demo", "permissions": {"contents": "write"}}
        if path == f"{NAME}/installation":
            return 200, {"id": 7, "repository_selection": "selected"}
        if path.endswith("/access_tokens"):
            return 201, {"token": "ghs-" + data["permissions"]["contents"]}
        if path == "user":
            return 200, {"login": "acme", "id": 1}
        if path in (f"{NAME}/activity", f"{NAME}/collaborators"):
            return 200, state[path.rpartition("/")[2]]
        if path.startswith("users/"):
            return 200, {"id": 4242}
        if "/statuses/" in path or path.endswith("/git/refs"):
            return (422, {"message": "No commit found"}) if "ghs-write" in auth or state.get("loose") else (403, {"message": "Not accessible"})
        if path == NAME:
            return 200, state["repo"]
        kind = path.removeprefix(NAME + "/")
        if kind.startswith("branches/"):
            branch = kind.removeprefix("branches/").removesuffix("/protection")
            if state["free_plan"]:
                return 403, {"message": "Upgrade to GitHub Pro or make this repository public to enable this feature."}
            if self.command == "PUT":
                state["protection"][branch] = self.stored(data)
            found = state["protection"].get(branch)
            return (200, found) if found else (404, {"message": "Branch not protected"})
        if kind.startswith("actions/policies"):
            if self.command == "POST":
                state["policies"].append({**data, "id": len(state["policies"]) + 1})
                return 201, state["policies"][-1]
            number = kind.rpartition("/")[2]  # GitHub's list has no rules: one policy has them
            return 200, state["policies"][int(number) - 1] if number.isdigit() else {"policies": [{k: p[k] for k in ("id", "name", "enforcement")} for p in state["policies"]]}
        one = re.fullmatch(r"pulls/(\d+)", kind)
        if one and self.command == "GET":
            return next(((200, p) for p in state["pulls"] if p["number"] == int(one.group(1))), (404, {"message": "Not Found"}))
        if kind in ("labels", "milestones", "pulls", "issues"):
            if self.command == "POST":
                number = len(state[kind]) + 1
                if kind == "pulls":
                    data.update(head={"ref": data["head"], "sha": "0" * 40, "repo": {"full_name": "acme/demo"}}, base={"ref": data["base"]},
                                user={"login": "acme", "type": "User", "id": 1})
                state[kind].append({**data, "number": number, "state": "open", "html_url": f"https://github.com/acme/demo/pull/{number}"})
                return 201, state[kind][-1]
            if re.search(r"(^|&)page=[2-9]", query):
                return 200, []
            wanted = re.search(r"state=(open|closed)", query)
            return 200, [i for i in state[kind] if not wanted or i["state"] == wanted.group(1)]
        return 404, {"message": "Not Found"}

    @staticmethod
    def stored(body):
        """What GitHub answers later for a protection that was sent."""
        status = body["required_status_checks"]
        checks = [{"context": c["context"], "app_id": None if c["app_id"] == -1 else c["app_id"]} for c in status["checks"]]
        out = {"required_status_checks": {"strict": status["strict"], "checks": checks, "contexts": [c["context"] for c in checks]},
               "enforce_admins": {"enabled": body["enforce_admins"]}}
        if body["required_pull_request_reviews"] is not None:
            out["required_pull_request_reviews"] = body["required_pull_request_reviews"]
        out.update({k: {"enabled": v} for k, v in body.items() if isinstance(v, bool) and k != "enforce_admins"})
        return out


class SetupCase(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="pulsar-test-"))
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.home, self.fake, self.repo, self.bare = (self.tmp / n for n in ("home", "fake", "checkout", "demo.git"))
        (self.home / ".claude").mkdir(parents=True)
        (self.home / ".claude/.credentials.json").write_text("{}")
        self.fake.mkdir()
        (self.fake / "scopes").write_text("'repo', 'workflow'")
        for name, text in STUBS.items():
            (self.fake / name).write_text(text)
            (self.fake / name).chmod(0o755)
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), GitHub)
        self.server.state = self.github = {
            "repo": {"default_branch": "main", "private": False, "owner": {"login": "acme", "type": "User", "id": 1},
                     "full_name": "acme/demo", "permissions": {"admin": True}, "open_issues_count": 0},
            "labels": [], "milestones": [], "pulls": [], "issues": [], "protection": {}, "policies": [], "writes": [], "free_plan": False,
            "activity": [], "collaborators": [{"login": "acme", "permissions": {"push": True}}]}
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        (self.tmp / "gitconfig").write_text(
            f'[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n'
            f'[url "{self.bare}"]\n\tinsteadOf = https://github.com/acme/demo.git\n')
        self.env = {
            "HOME": str(self.home), "PATH": f"{self.fake}:/usr/bin:/bin", "FAKE": str(self.fake), "USER": "test",
            "PULSAR_HOME": str(self.home / "state"), "PULSAR_UNIT_DIR": str(self.home / "units"),
            "PULSAR_CONFIG": str(self.home / "secrets"), "PULSAR_LINK_DIR": str(self.home / "bin"),
            "PULSAR_GITHUB_API": f"http://127.0.0.1:{self.server.server_address[1]}", "PULSAR_FETCH_RETRIES": "0", "PULSAR_SETUP_WAIT": "0",
            "GIT_CONFIG_GLOBAL": str(self.tmp / "gitconfig"), "GIT_CONFIG_NOSYSTEM": "1", "CLAUDECODE": "1"}
        self.git("init", "-q", "--bare", "-b", "main", self.bare, cwd=self.tmp)
        self.git("init", "-q", self.repo, cwd=self.tmp)
        self.git("remote", "add", "origin", "https://github.com/acme/demo.git")
        self.put("Makefile", "test:\n\ttrue\n")
        self.commit("first")

    def put(self, name, text):
        (self.repo / name).parent.mkdir(parents=True, exist_ok=True)
        (self.repo / name).write_text(text)

    def git(self, *args, cwd=None):
        done = subprocess.run(["git", *map(str, args)], cwd=cwd or self.repo, env=self.env, capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stderr)
        return done.stdout.strip()

    def commit(self, message):
        self.git("add", "-A")
        self.git("commit", "-q", "-m", message)
        self.to_main("HEAD")

    OWNER, MALLORY = {"login": "acme", "id": 1}, {"login": "mallory", "id": 66}

    def to_main(self, ref, who=OWNER, kind="push"):
        """Push to the default branch, with GitHub's record of who did it."""
        before = self.git("for-each-ref", "--format=%(objectname)", "refs/heads/main", cwd=self.bare) or "0" * 40
        self.git("push", "-q", "origin", f"{ref}:refs/heads/main")
        after = self.git("rev-parse", "main", cwd=self.bare)
        self.github["activity"].insert(0, {"before": before, "after": after, "activity_type": kind, "actor": who})

    def setup_(self, *args, **env):
        done = subprocess.run([sys.executable, PULSAR, "setup", *args], cwd=self.repo, env={**self.env, **env},
                              stdin=subprocess.DEVNULL, capture_output=True, text=True)
        self.assertNotIn("Traceback", done.stderr)
        return done

    def plan(self, answers=None):
        extra = []
        if answers is not None:
            (self.tmp / "answers.json").write_text(json.dumps(answers))
            extra = ["--answers", str(self.tmp / "answers.json")]
        return self.setup_("plan", *extra)

    def number(self, answers=None):
        shown = self.plan(answers)
        self.assertEqual(shown.returncode, 0, shown.stderr)
        return re.search(r"--plan (\w+)", shown.stdout).group(1)

    def hook(self, command, mode="default", **env):
        """The plugin's hook as Claude Code runs it: the shell line of hooks.json."""
        line = json.loads((ROOT / "hooks/hooks.json").read_text())["hooks"]["PreToolUse"][0]["hooks"][0]["command"]
        event = json.dumps({"tool_name": "Bash", "tool_input": {"command": command}, "permission_mode": mode})
        done = subprocess.run(["sh", "-c", line], input=event, env={**self.env, "CLAUDE_PLUGIN_ROOT": str(ROOT), **env},
                              capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stderr)
        return json.loads(done.stdout)["hookSpecificOutput"] if done.stdout else None

    def yes(self, answers=None):
        """The plan, the question of the hook, a yes, and the first apply."""
        return self.setup_(*self.asked(self.number(answers)))

    def asked(self, number):
        """The question of the hook, and the arguments of the command that runs after a yes."""
        shown = self.hook(f"pulsar setup apply --plan {number}")
        self.assertEqual(shown["permissionDecision"], "ask")
        return shown["updatedInput"]["command"].split()[2:]

    def make_app(self):
        secrets = self.home / "secrets"
        secrets.mkdir(exist_ok=True)
        (secrets / "demo.app.env").write_text("CLIENT_ID=Iv1\n")
        subprocess.run(["openssl", "genrsa", "-out", secrets / "demo.app.pem", "2048"], check=True, capture_output=True)

    def merge(self):
        self.to_main("refs/heads/pulsar-init", kind="pr_merge")
        for pull in self.github["pulls"]:
            pull.update(state="closed", merged_at="now")

    def gates(self):
        parts = re.split(r"(?m)^(pass|you|todo|FAIL|wait) +([a-z ]+?)(?:: |$)", self.setup_("status").stdout)[1:]
        return {gate: {"state": state, "detail": detail} for state, gate, detail in zip(parts[::3], parts[1::3], parts[2::3])}

    def gate_says(self, gate, state, words):
        result = self.gates()[gate]
        self.assertEqual(result["state"], state, result)
        self.assertIn(words, result["detail"])

    def to_pull(self, answers=None):
        self.make_app()
        done = self.yes(answers)
        self.assertEqual(done.returncode, 3, done.stdout + done.stderr)
        self.assertIn("you   merge", done.stdout)
        return done

    def config(self):
        return tomllib.loads((self.repo / ".skills/pulsar/config.toml").read_text())

    def sessions(self):
        log = self.fake / "claude.log"
        return log.read_text().count("session") if log.exists() else 0

    def tree(self):
        """Everything setup could touch: the repository, its branches, the timers, GitHub."""
        files = {str(p.relative_to(self.tmp)): p.read_bytes()
                 for base in (self.repo, self.home / "state/routines", self.home / "units") if base.exists()
                 for p in base.rglob("*") if p.is_file() and ".git/" not in str(p) and "__pycache__" not in str(p)}
        return files, self.git("for-each-ref", cwd=self.bare), list(self.github["writes"]), json.dumps(self.github["protection"])

    def refused(self, answers, *said):
        before = self.tree()
        done = self.plan(answers)
        self.assertNotEqual(done.returncode, 0)
        for words in said:
            self.assertIn(words, done.stderr)
        self.assertEqual(self.tree(), before)

    def finished(self):
        """A repository whose setup ended on this computer."""
        self.to_pull()
        self.merge()
        done = self.setup_("apply")
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.git("switch", "-q", "main")
        self.git("pull", "-q", "origin", "main")

    def change(self, who, old, new, name=".skills/pulsar/config.toml"):
        """A change of one file on the default branch, pushed or merged by `who`."""
        text = (self.repo / name).read_text()
        self.assertIn(old, text)
        self.put(name, text.replace(old, new, 1))
        self.git("commit", "-qam", "a change")
        self.to_main("HEAD", who)

    def pulsar(self, *args, **env):
        return subprocess.run([sys.executable, PULSAR, *args], cwd=self.repo, env={**self.env, **env}, stdin=subprocess.DEVNULL, capture_output=True, text=True)

    def kept(self):
        return json.loads((self.home / "state/setup/demo.accepted.json").read_text())
