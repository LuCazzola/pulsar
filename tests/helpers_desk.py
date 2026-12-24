"""A session with a clone of its own and the runner's desk that serves it (`Desk`); a review of #9 (`Review`)."""
import json
import subprocess
import sys
import tomllib
import uuid

import away  # noqa: F401  (first: it moves the tests away from this computer)

from helpers import BOT, MAIL, PERSON, R, ROOT, RUNNER, Installed, git, issue, pull
from pulsar_core import desk, repositories, reviews

MAIN, MINE = "agents/pulsar/main", "agents/pulsar/builder/issue-5"
URL = "https://github.com/acme/demo.git"
BODY = f"Fixes #5: the list\n\n{PERSON}\n\nNo effect claimed: a rename."



class Desk(Installed):
    def setUp(self):
        super().setUp()
        for name in ("pulsar/hooks", "pulsar"):
            (self.checkout / ".skills" / name).mkdir(parents=True, exist_ok=True)
        (self.checkout / ".skills/pulsar/hooks/guard.py").write_text((ROOT / "templates/pulsar/hooks/guard.py").read_text())
        (self.checkout / ".skills/pulsar/RULES.md").write_text("rules\n")
        (self.checkout / "GOALS.md").write_text("goals\n")
        self.config(self.CONFIG + '[protect]\npaths = ["GOALS.md", "deploy/"]\n')
        git(self.checkout, "push", "-q", "origin", f"main:{MAIN}")
        self.desk = desk
        self.start()

    def start(self, **more):
        """A session with its own clone, and the runner that serves it."""
        self.stop()
        self.run_dir = self.run_dir.parent / f"run-{uuid.uuid4()}"
        self.run_dir.mkdir()
        self.work = self.run_dir / "work"
        git(self.run_dir, "clone", "-q", URL, str(self.work))
        git(self.work, "config", "user.name", "t")
        git(self.work, "config", "user.email", MAIL)
        routine = dict({"id": "demo-builder", "agent": "builder", "can": "code", "repo": "demo", "url": URL, "target": MAIN}, **more)
        self.session(**{k: routine[k] for k in ("agent", "can", "target")}, repository="acme/demo", max_tasks=routine.get("max_tasks"))
        config = tomllib.loads(repositories.read_at_default(repositories.base_clone("demo", URL), ".skills/pulsar/config.toml"))
        self.served = self.desk.Desk(self.work, routine, config)
        self.served.__enter__()

    def stop(self):
        if getattr(self, "served", None):
            self.served.__exit__()
            self.served = None

    def tearDown(self):
        self.stop()

    def tool(self, *args, cwd=None):
        return subprocess.run([sys.executable, str(RUNNER), *args], cwd=cwd or self.work, capture_output=True, text=True,
                              env=dict(self.env, PULSAR_SESSION=str(self.run_dir / "session.json"), PULSAR_CAN="code"))

    def typed(self, *args):
        """The model types the command: the session guard sees it first, as in a session."""
        if args[0] in ("verdict", "merge", "challenge"):
            self.assertEqual(self.ask(f"pulsar {' '.join(args)}"), "")

    def done(self, *args, **more):
        self.typed(*args)
        ran = self.tool(*args, **more)
        self.assertEqual(ran.returncode, 0, ran.stderr)
        return ran.stdout

    def no(self, word, *args, **more):
        self.typed(*args)
        ran = self.tool(*args, **more)
        self.assertNotEqual(ran.returncode, 0, ran.stdout)
        self.assertIn(word, ran.stderr)

    def raw(self, typed=True, **given):
        """A request as a session writes it by hand, past the command. `typed`: the model typed that decision too."""
        if typed and given.get("do") in ("verdict", "merge") and type(given.get("number")) is int:
            self.typed(given["do"], str(given["number"]), *(["--approve"] if given.get("approve") else []))
        return self.served.answer(self.leave(**given))

    def leave(self, **given):
        name = str(uuid.uuid4())
        self.served.seen.add(name)  # answered here, not by the thread
        folder = self.work / ".pulsar-run/asks"
        folder.mkdir(parents=True, exist_ok=True)
        (folder / f"{name}.json").write_text(json.dumps(given))
        return name

    def commit(self, name="src/a.py", text="x", branch=MINE, start=f"origin/{MAIN}"):
        if git(self.work, "branch", "--show-current").stdout.strip() != branch:
            git(self.work, "switch", "-q", "-c", branch, start)
        (self.work / name).parent.mkdir(parents=True, exist_ok=True)
        (self.work / name).write_text(text)
        git(self.work, "add", "-A", "--", name)
        git(self.work, "commit", "-q", "-m", "x")
        return git(self.work, "rev-parse", "HEAD").stdout.strip()

    def at(self, branch):
        """The branch on GitHub."""
        listed = subprocess.run(["git", "ls-remote", URL, f"refs/heads/{branch}"], capture_output=True, text=True, env=self.env).stdout
        return listed.split("\t")[0]

    def everywhere(self):
        return subprocess.run(["git", "ls-remote", URL], capture_output=True, text=True, env=self.env).stdout



class Review(Desk):
    """The reviewer looks at #9, the builder's work on #5."""

    TASK = issue(5, BOT, labels=[{"name": "in-review"}, {"name": "bug"}])

    def setUp(self):
        super().setUp()
        self.head = self.commit()
        self.done("push")
        self.start(can="review", agent="reviewer")
        git(self.work, "switch", "-q", "--detach", self.head)
        self.github()

    def github(self, runs=({"status": "completed", "conclusion": "success"},), one=None, state=None, creator=BOT, **more):
        one = one or pull(9, BOT, sha=self.head)
        sha = one["head"]["sha"]
        self.serve(dict({f"{R}/pulls/9": one, f"{R}/issues/5": self.TASK, f"PATCH {R}/issues/5": {}, f"POST {R}/statuses/{sha}": {},
                         f"{R}/commits/{sha}/statuses": [{"context": "pulsar/review", "state": state, "creator": creator, "description": reviews.approval(9, one["base"]["ref"])}] if state else [],
                         f"{R}/commits/{sha}/status": {"statuses": []}, f"{R}/commits/{sha}/pulls": [one], f"{R}/commits/{sha}/check-runs": {"check_runs": list(runs)}}, **more))
        self.checked_out(one["head"]["sha"])
        (self.fake / "log").write_text("")
        (self.work / "say.md").write_text("I ran the checks: 41 tests pass.")

    def checked_out(self, sha):
        """What the session guard keeps when the reviewer checks the pull request out."""
        note = self.run_dir / "guard.json"
        note.write_text(json.dumps(dict(json.loads(note.read_text()) if note.exists() else {}, read=[sha])))

    def changed(self):
        return self.calls("PUT") + self.calls(f"POST {R}") + self.calls("PATCH") + self.calls(f"DELETE {R}")
