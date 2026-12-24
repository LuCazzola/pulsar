"""What the suites share: the people and things of a made-up project acme/demo, the working copy of a session
(`Fake`), and the same with pulsar installed (`Installed`). A base class here has no tests, so no suite runs those of another."""
import codecs
import fcntl
import importlib
import json
import os
import pty
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
import unittest
from pathlib import Path

import away  # noqa: F401  (first: it moves the tests away from this computer)

ROOT = Path(__file__).resolve().parents[1]
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT))
from pulsar_core import common, connectors, consent, crossing, repositories, sync  # noqa: E402
from pulsar_core.bridge import trouble  # noqa: E402

RUNNER = ROOT / "bin/pulsar"
APP = "pulsar-acme-demo[bot]"
OWNER = {"login": "acme", "id": 1, "type": "User"}
BOT = {"login": APP, "id": 4242, "type": "Bot"}
ALICE = {"login": "Alice", "id": 2, "type": "User"}
MALLORY = {"login": "mallory", "id": 66, "type": "User"}
R = "/repos/acme/demo"
SHA, OTHER = "a" * 40, "b" * 40
PERSON = "For the person: The list opens faster."
MAIL = "4242+pulsar-acme-demo[bot]@users.noreply.github.com"  # what a session commits with



def comment(user, body, at, id_=1):
    return {"id": id_, "user": user, "body": body, "created_at": f"2026-12-22T{at}:00Z", "author_association": "NONE"}



def issue(number, user, **more):
    return dict({"number": number, "node_id": f"I_{number}", "title": f"Issue {number}", "user": user, "state": "open", "labels": [], "milestone": None,
                 "body": "the body"}, **more)



def pull(number, user, ref="agents/pulsar/builder/issue-5", repo=10, sha=SHA, base="agents/pulsar/main", **more):
    return dict({"number": number, "node_id": f"P_{number}", "title": f"Pull {number}", "user": user, "state": "open", "draft": False, "labels": [],
                 "html_url": f"https://x/{number}", "mergeable": True, "changed_files": 1, "body": "Fixes #5: x",
                 "head": {"ref": ref, "sha": sha, "repo": {"id": repo} if repo else None},
                 "base": {"ref": base, "repo": {"id": 10}}}, **more)



def git(folder, *args, mail=MAIL):
    return subprocess.run(["git", "-C", str(folder), "-c", "user.name=t", "-c", f"user.email={mail}", *args], check=True, capture_output=True, text=True)



def in_terminal(command, steps, cwd, env, seconds=100, lines=50):
    """Runs a command in a terminal of its own and answers as a person does. `steps`: [(part of a question, answer)], in
    their order. Returns (code, all that the terminal showed)."""
    child, end = pty.fork()
    if not child:
        fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", lines, 100, 0, 0))
        os.chdir(cwd)
        os.execvpe(command[0], command, env)
    said, read, left, until, text = "", 0, list(steps), time.monotonic() + seconds, codecs.getincrementaldecoder("utf-8")(errors="replace")
    while time.monotonic() < until:
        at = said.find(left[0][0], read) if left else -1
        if at >= 0:
            read = at + len(left[0][0])
            os.write(end, (left.pop(0)[1] + "\n").encode())
        if select.select([end], [], [], 0.2)[0]:
            try:
                said += text.decode(os.read(end, 65536))
            except OSError:
                break
    else:
        os.kill(child, signal.SIGKILL)
    code = os.waitstatus_to_exitcode(os.waitpid(child, 0)[1])
    os.close(end)
    if left:
        raise AssertionError(f"it did not ask {left[0]}: {said[-1500:]}")
    return code, said.replace("\r\n", "\n")


class Fake(unittest.TestCase):
    """A fake GitHub, a stub gh, and the working copy of a session."""

    @classmethod
    def setUpClass(cls):
        holder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(holder.cleanup)
        cls.tmp = Path(holder.name)
        cls.fake = cls.tmp / "fake"
        cls.fake.mkdir()
        (cls.fake / "client").write_text("Iv23test")
        subprocess.run(["openssl", "genrsa", "-out", str(cls.tmp / "app.pem"), "2048"], check=True, capture_output=True)
        subprocess.run(["openssl", "rsa", "-in", str(cls.tmp / "app.pem"), "-pubout", "-out", str(cls.fake / "app.pub")],
                       check=True, capture_output=True)
        server = subprocess.Popen([sys.executable, str(ROOT / "tests/fake_github.py"), str(cls.fake)])
        cls.addClassCleanup(server.wait)
        cls.addClassCleanup(server.kill)
        for _ in range(100):
            if (cls.fake / "port").exists() and (cls.fake / "port").read_text():
                break
            time.sleep(0.05)
        (cls.tmp / "bin").mkdir()
        gh = cls.tmp / "bin/gh"
        gh.write_text((ROOT / "tests/fake_gh.py").read_text())
        gh.chmod(0o755)
        cls.env = dict(os.environ, PATH=f"{cls.tmp / 'bin'}:{os.environ['PATH']}", PULSAR_HOME=str(cls.tmp / "state"),
                       PULSAR_CONFIG=str(cls.tmp / "config"), PULSAR_UNIT_DIR=str(cls.tmp / "units"), PULSAR_NO_SYSTEMCTL="1", PULSAR_NO_PAGE_CHECK="1",
                       PULSAR_GITHUB_API=f"http://127.0.0.1:{(cls.fake / 'port').read_text()}")
        for key in ("PULSAR_CAN", "PULSAR_SESSION", "PULSAR_HUMAN"):
            cls.env.pop(key, None)
        os.environ.update({k: v for k, v in cls.env.items() if k.startswith("PULSAR") or k == "PATH"})
        importlib.reload(common)  # its places come from the environment
        connectors.timer().__init__()  # and those of the timer

    def setUp(self):
        self.run_dir = Path(tempfile.mkdtemp(dir=self.tmp))
        self.work = self.run_dir / "work"
        subprocess.run(["git", "init", "-q", "-b", "agents/pulsar/builder/issue-5", str(self.work)], check=True)
        subprocess.run(["git", "-C", str(self.work), "-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q",
                        "--allow-empty", "-m", "x"], check=True)
        self.session()
        (self.fake / "log").write_text("")
        self.serve({f"{R}/issues/5": issue(5, OWNER), f"{R}/issues/6": issue(6, MALLORY), f"{R}/issues/7": issue(7, BOT),
                    f"{R}/issues/8": issue(8, ALICE)})

    def serve(self, data):
        self.data = dict({R: {"id": 10, "owner": OWNER, "default_branch": "main"}}, **data)
        (self.fake / "data.json").write_text(json.dumps(self.data))

    def session(self, **more):
        (self.run_dir / "guard.json").unlink(missing_ok=True)
        (self.run_dir / "session.json").write_text(json.dumps(dict(
            {"agent": "builder", "can": "code", "tag": "nightly-dev 2026-12-22 01:00, run 1 of 1, round 1", "people": ["alice"],
             "app": APP, "target": "agents/pulsar/main", "scope": "agents", "labels": {"ready-for-agent": "afk"}}, **more)))

    def ask(self, command, **event):
        """The guard's answer to a Bash command: "" when it passes, else its reason."""
        event = dict({"tool_name": "Bash", "cwd": str(self.work), "tool_input": {"command": command}}, **event)
        done = subprocess.run([sys.executable, str(RUNNER), "session-guard", str(self.work)], input=json.dumps(event),
                              env=self.env, capture_output=True, text=True)
        self.assertIn(done.returncode, (0, 2), done.stderr)
        self.assertEqual(done.returncode == 2, bool(done.stderr), done.stderr)
        return done.stderr

    def passes(self, *commands):
        for command in commands:
            with self.subTest(command):
                self.assertEqual(self.ask(command), "")

    def refuses(self, word, *commands):
        for command in commands:
            with self.subTest(command):
                self.assertIn(word, self.ask(command))

    def calls(self, start):
        return [line for line in (self.fake / "log").read_text().splitlines() if line.startswith(start)]

    def show(self, *args):
        return subprocess.run([sys.executable, str(RUNNER), *args], cwd=self.work, capture_output=True, text=True,
                              env=dict(self.env, PULSAR_SESSION=str(self.run_dir / "session.json"), PULSAR_CAN="plan"))



class Installed(Fake):
    """A repository acme/demo that uses the app, its cache clone and the runner's own calls."""

    CONFIG = '[identity]\ngithub_app = "pulsar-acme-demo"\n[review]\nscope = "agents"\n'

    def setUp(self):
        super().setUp()
        config = Path(self.env["PULSAR_CONFIG"])
        config.mkdir(exist_ok=True)
        (config / "demo.app.env").write_text("CLIENT_ID=Iv23test\n")
        (config / "demo.app.pem").write_text((self.tmp / "app.pem").read_text())
        self.checkout = self.run_dir / "checkout"
        remote = self.run_dir / "demo.git"
        subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(remote)], check=True)
        subprocess.run(["git", "init", "-q", "-b", "main", str(self.checkout)], check=True)
        (self.run_dir / "gitconfig").write_text(f'[url "{remote}"]\n\tinsteadOf = https://github.com/acme/demo.git\n')
        before = os.environ.get("GIT_CONFIG_GLOBAL")
        os.environ["GIT_CONFIG_GLOBAL"] = self.env["GIT_CONFIG_GLOBAL"] = str(self.run_dir / "gitconfig")
        self.addCleanup(lambda: os.environ.pop("GIT_CONFIG_GLOBAL") if before is None else os.environ.update(GIT_CONFIG_GLOBAL=before))
        git(self.checkout, "remote", "add", "origin", "https://github.com/acme/demo.git")
        self.base = Path(self.env["PULSAR_HOME"]) / "repos/demo/base"
        # Each test starts as a computer of before 0.3.19: its first look takes the team over from the repository.
        subprocess.run(["rm", "-rf", str(self.base), str(config / "demo"), str(config / "demo.toml"), str(self.base.parents[2] / "setup/demo.team.json")], check=True)
        self.setup_done("demo")
        (self.checkout / ".skills/pulsar/hooks").mkdir(parents=True)
        shutil.copyfile(ROOT / "templates/pulsar/hooks/guard.py", self.checkout / ".skills/pulsar/hooks/guard.py")
        self.config(self.CONFIG)

    def setup_done(self, repo, **record):
        """What `pulsar setup` leaves when all its gates pass (tests/test_setup.py)."""
        folder = Path(self.env["PULSAR_HOME"]) / "setup"
        folder.mkdir(parents=True, exist_ok=True)
        (folder / f"{repo}.json").write_text(json.dumps({"ready": "2026-12-22", **record}))

    def accept(self):
        """The person's yes to the settings as they are on the default branch now."""
        base = repositories.base_clone("demo", "https://github.com/acme/demo.git")
        head = consent.head_of(base)
        consent.keep("demo", head, consent.binding(base, head))

    def texts(self):
        """The person's yes to each text of an older repository (tests/test_teams.py asks it for real)."""
        for name in crossing.left("demo")["waits"]:
            crossing.take("demo", name)
        trouble.note("demo", crossing.WAITS)
        self.assertEqual(sync.sync_quietly("demo", "https://github.com/acme/demo.git"), "")

    def config(self, text, branch=""):
        if branch:
            git(self.checkout, "switch", "-q", branch)
        (self.checkout / ".skills/pulsar").mkdir(parents=True, exist_ok=True)
        (self.checkout / ".skills/pulsar/config.toml").write_text(text)
        git(self.checkout, "add", "-A")
        git(self.checkout, "commit", "-q", "--allow-empty", "-m", "config")
        git(self.checkout, "push", "-q", "origin", "main")
        repositories.base_clone("demo", "https://github.com/acme/demo.git")
        # The person's own change: this GitHub has no record of it (tests/test_setup.py tests that record).
        (Path(self.env["PULSAR_HOME"]) / "setup/demo.accepted.json").unlink(missing_ok=True)

    def tool(self, *args, **env):
        return subprocess.run([sys.executable, str(RUNNER), *args], cwd=self.checkout, env=dict(self.env, **env), capture_output=True, text=True)
