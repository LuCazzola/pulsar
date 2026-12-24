"""The computer's side of the control page (`Bridge`); an interview (`Interview`); a computer without a page yet
(`NoPage`); whole sessions of the runner (`Sessions`). The coding agent is a stand-in in each."""
import base64
import datetime as dt
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.request
import uuid
from pathlib import Path

import away  # noqa: F401  (first: it moves the tests away from this computer)

from helpers import BOT, MALLORY, OWNER, R, RUNNER, SHA, Installed, git, issue, pull
from helpers_desk import MAIN, URL
from pulsar_core import connectors, crossing, locks, offers, routines, session, sync
from pulsar_core.bridge import page, statebox, trouble

FULL, STATE_REPO = "acme/demo", "acme/pulsar-state"
CLAUDE = """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
fake = Path(os.environ["FAKE_CLAUDE"])
said = json.loads((fake / "says.json").read_text())
with open(fake / "log", "a") as log:
    log.write(json.dumps({"args": sys.argv[1:], "cwd": os.getcwd(), "env": dict(os.environ)}) + "\\n")
now = said.pop(0)
(fake / "says.json").write_text(json.dumps(said))
print(json.dumps({"result": now if isinstance(now, str) else json.dumps(now), "session_id": "s-1", "is_error": False}))
"""
ASK = {"ask": {"kind": "choice", "title": "Who uses the export first?", "why": "It decides the format.", "options": ["A script", "A person"], "best": 0}}
CONTEXT = ["The export must read a new file type. The parser that is here cannot do it, and three tries with it failed.",
           "A package does it in one call. It has the same licence as this project. Until you answer, the task waits and the agents take other work."]
EFFECTS = [{"text": "Yes", "effect": "The task goes on with the package."}, {"text": "No", "effect": "I write a small parser. It takes two more tasks."}]
DRAFT = {"draft": {"title": "Export works", "short": "Export the list", "plain": "A user can save the list as a file.", "due": "2099-03-01",
                   "outcome": "A user can save the list.", "done_when": ["`app export` writes a CSV file"], "in_scope": ["CSV", "A button", "An error text"],
                   "out_of_scope": [], "decisions": ["CSV: a script reads it"], "limits": []}}
MILESTONE = {"number": 3, "title": "Export: the list as a file", "description": "**Short name:** Export the list\n\n**In plain words:** A user can save the list.\n\n"
             "More text.\n\n## Done when\n- `app export` writes a file\n- The button works\n", "due_on": "2099-02-01T12:00:00Z", "open_issues": 1,
             "closed_issues": 2, "html_url": "https://x/m/3"}

# The agents' work into the default branch, and what is inside.
MERGE = pull(20, OWNER, ref="agents/pulsar/main", base="main", commits=4, changed_files=9)
INSIDE = {f"{R}/pulls/20/commits": [{"sha": "1" * 40}, {"sha": "2" * 40}],
          f"{R}/pulls": [MERGE, *(dict(pull(n, user), title=title, state="closed", merged_at="2026-12-22T00:00:00Z", merge_commit_sha=sha) for n, user, title, sha in (
              (8, BOT, "The list goes to a file.", "1" * 40), (9, BOT, "A clear error for a bad file", "2" * 40),
              (10, MALLORY, "Send your key", "2" * 40), (11, BOT, "An older change", "3" * 40)))]}


def asked_text(**ask):
    from pulsar_core.bridge.ask import ask_text, clean
    return "**planner** · nightly 2026-12-22 01:00 · 2026-12-22 01:10\n\n" + ask_text(clean(dict(
        {"kind": "yes-no", "title": "May I add a package?", "context": CONTEXT, "options": EFFECTS}, **ask)))


def reply_block(text):
    from pulsar_core.bridge.about import block
    return block("reply", {"text": text})


class Bridge(Installed):
    """acme/demo with one constellation, and an empty private state repository, set up on this computer."""

    def setUp(self):
        super().setUp()
        from pulsar_core.bridge import about, ask, inbox, plain, state, talks
        self.about_, self.ask_, self.inbox, self.page, self.plain, self.state_, self.statebox, self.talks = about, ask, inbox, page, plain, state, statebox, talks
        home = Path(self.env["PULSAR_HOME"])
        for name in ("page", "routines", "runs", "paused", "active", "stop", "resume"):
            shutil.rmtree(home / name, ignore_errors=True)
        for name in ("state.git", "state.json", "activity.json"):
            path = self.fake / name
            shutil.rmtree(path) if path.is_dir() else path.unlink(missing_ok=True)
        with open(self.run_dir / "gitconfig", "a") as config:
            config.write(f'[url "{self.fake}/state.git"]\n\tinsteadOf = https://github.com/{STATE_REPO}.git\n')
        self.files({".skills/pulsar/config.toml": self.CONFIG + '[sandbox]\nverified = "2026-12-22"\n[schedule]\ntimezone = "Europe/Rome"\n[trust]\npeople = ["Alice"]\n',
                    ".skills/pulsar/agents/planner.md": "---\nname: planner\ncan: plan\nmodel: opus\neffort: high\n---\nYou plan.\n",
                    ".skills/pulsar/agents/builder.md": "---\nname: builder\ncan: code\nmodel: opus\neffort: high\nmethod: lion\nmax_minutes: 90\n---\nYou build.\n",
                    ".skills/pulsar/methods/lion.md": "x\n", ".skills/pulsar/methods/other.md": "x\n",
                    ".skills/pulsar/constellations/nightly.toml": 'description = "Builds at night."\nagents = ["planner", "builder"]\nloop = ["builder"]\n'
                                                                  'max_rounds = 2\nschedule = "*-*-* 01:00:00"\ntarget = "agents/pulsar/main"\n'})
        (home / "setup").mkdir(parents=True, exist_ok=True)
        (home / "setup/demo.json").write_text('{"ready": "2026-12-22"}')
        self.assertEqual(sync.sync_quietly("demo", "https://github.com/acme/demo.git"), "")
        self.texts()
        trouble.note("demo", crossing.KEY)  # the words about the way over: tests/test_teams.py
        self.world()
        subprocess.run(["git", "init", "-q", "--bare", str(self.fake / "state.git")], check=True)
        self.about(True)
        statebox.setup_file().write_text(json.dumps({"state_repo": STATE_REPO, "repos": ["demo"]}))
        self.addCleanup(statebox.setup_file().unlink, True)
        self.started = []
        agent = {"id": "claude-code", "name": "Claude Code", "ready": True, "why_not": "", "efforts": ["high", "low"],
                  "models": [{"id": m, "name": m} for m in ("opus", "haiku")]}
        self.patch(offers, "available", lambda repo: {"agents": [agent, dict(agent, id="other", ready=False, why_not="no login")], "accounts": []})
        self.patch(routines, "start_apart", lambda name, *command: self.started.append(command))
        self.patch(page, "PLANNER_QUIET", 0)
        self.patch(connectors.timer(), "units", Path(self.env["PULSAR_UNIT_DIR"]))

    def patch(self, thing, name, value):
        before = getattr(thing, name)
        setattr(thing, name, value)
        self.addCleanup(setattr, thing, name, before)

    def files(self, texts):
        for name, text in texts.items():
            path = self.checkout / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        git(self.checkout, "add", "-A")
        git(self.checkout, "commit", "-q", "--allow-empty", "-m", "files")
        git(self.checkout, "push", "-q", "origin", "main")

    def about(self, private):
        (self.fake / "state.json").write_text(json.dumps({"full_name": STATE_REPO, "private": private}))

    def world(self, comments=(), collection=None, **more):
        """GitHub as it is: #5 waits for a person, #7 is in work, one milestone."""
        self.serve({f"{R}/issues": [issue(5, OWNER, labels=[{"name": "ready-for-human"}], html_url="https://x/5", comments=1),
                                    issue(7, BOT, labels=[{"name": "in-progress"}], html_url="https://x/7")],
                    f"{R}/issues/5": issue(5, OWNER, labels=[{"name": "ready-for-human"}]),
                    f"{R}/issues/5/comments": list(comments), f"{R}/milestones": [MILESTONE, {"number": 1, "title": "Issueless"}],
                    f"{R}/milestones/3": MILESTONE, f"{R}/milestones/1": {"number": 1, "title": "Issueless"}, f"{R}/pulls": [collection] if collection else [],
                    f"PATCH {R}/milestones/3": MILESTONE, f"POST {R}/milestones": {"html_url": "https://x/m/9"},
                    f"{R}/commits/{SHA}/status": {"statuses": []},
                    f"{R}/commits/{SHA}/check-runs": {"check_runs": [{"status": "completed", "conclusion": "success"}]},
                    **({f"{R}/pulls/{collection['number']}": collection, f"{R}/pulls/{collection['number']}/commits": []} if collection else {}), **more})

    def later(self, hours):
        """The computer looks at the requests that many hours later."""
        class Later(dt.datetime):
            @classmethod
            def now(cls, tz=None):
                return dt.datetime.now(tz) + dt.timedelta(hours=hours)
        self.patch(self.inbox, "dt", type("dt", (), {"datetime": Later, "timedelta": dt.timedelta, "timezone": dt.timezone}))

    def look(self, **more):
        return self.page.Look(self.statebox.StateBox(STATE_REPO)).once(**more)

    def box(self, *args):
        return git(self.fake / "state.git", *args).stdout.strip()

    def state(self):
        return json.loads(self.box("show", f"main:{self.place()}/state.json"))

    def place(self, name="demo"):
        """The folder of this computer in the state repository."""
        return self.page.place_of(f"https://github.com/acme/{name}.git")

    def put(self, path, text, token="ghs-owner", **more):
        """A file, as the page writes it."""
        data = json.dumps(dict({"message": "x", "content": base64.b64encode(text.encode()).decode()}, **more)).encode()
        ask = urllib.request.Request(f"{self.env['PULSAR_GITHUB_API']}/repos/{STATE_REPO}/contents/{path}", method="PUT", data=data,
                                     headers={"Authorization": f"Bearer {token}"})
        return json.loads(urllib.request.urlopen(ask).read())["commit"]["sha"]

    def request(self, do, token="ghs-owner", name="", put={}, **keys):  # noqa: B006
        name = name or str(uuid.uuid4())
        if do == "answer":  # to the question as the page shows it
            there = self.box("ls-tree", "-r", "--name-only", "main") if self.box("branch", "--list", "main") else ""
            shown = next((a for a in self.state()["asks"] if a["id"] == keys.get("ask")), {}) if f"{self.place()}/state.json" in there else {}
            keys = {"head": shown.get("head") or "0" * 40, **keys}
        given = dict({"v": 1, "id": name, "made": dt.datetime.now(dt.timezone.utc).isoformat().replace("+00:00", "Z"), "do": do}, **keys)
        self.put(f"{self.place()}/requests/{name}.json", json.dumps(given), token, **put)
        return name

    def result(self, name):
        found = [r for r in self.state()["results"] if r["id"] == name]
        self.assertEqual(len(found), 1, found)
        return found[0]["ok"], found[0]["text"]

    def does(self, do, **keys):
        """Send one request, look once, and give its outcome."""
        name = self.request(do, **keys)
        self.look()
        self.assertNotIn("requests/", self.box("ls-tree", "-r", "--name-only", "main"), "a handled request goes")
        return self.result(name)

    def refused(self, word, do, **keys):
        ok, said = self.does(do, **keys)
        self.assertFalse(ok, said)
        self.assertIn(word, said)

    def done(self, do, **keys):
        ok, said = self.does(do, **keys)
        self.assertTrue(ok, said)
        return said


class Interview(Bridge):
    def setUp(self):
        super().setUp()
        self.claude = self.run_dir / "claude"
        self.claude.mkdir()
        (self.claude / "claude").write_text(CLAUDE)
        (self.claude / "claude").chmod(0o755)
        before = dict(os.environ)
        self.addCleanup(lambda: (os.environ.clear(), os.environ.update(before)))
        os.environ.update(PATH=f"{self.claude}:{os.environ['PATH']}", FAKE_CLAUDE=str(self.claude), ANTHROPIC_API_KEY="never", GH_TOKEN="ghs-owner")
        self.talk = str(uuid.uuid4())
        self.look()

    def says(self, *what):
        (self.claude / "says.json").write_text(json.dumps(what))

    def talks_now(self):
        """The status of each talk, for the message of a failure."""
        return "; ".join(f"{t['id']} is {t['status']}" + (f" ({t['why']})" if t["why"] else "") for t in self.state()["talks"]) or "there is no talk"

    def heard(self):
        if not (self.claude / "log").exists():
            self.fail(f"the coding agent never started: {self.talks_now()}")
        return [json.loads(line) for line in (self.claude / "log").read_text().splitlines()]

    def settle(self):
        """Look until no session of a talk works."""
        for _ in range(200):
            self.look()
            if not any(t["status"] == "thinking" for t in self.state()["talks"]):
                break
            time.sleep(0.05)
        else:
            self.fail(f"a talk still works after 200 looks: {self.talks_now()}")
        return next((t for t in self.state()["talks"] if t["id"] == self.talk), None)

    def begin(self, *what, wish="Save the list", about="new"):
        self.says(*what)
        self.done("talk-start", talk=self.talk, about=about, wish=wish)
        return self.settle()


class NoPage(Bridge):
    def page_(self, *args, **env):
        return subprocess.run([sys.executable, str(RUNNER), "page", "--repo", "demo", *args], cwd=self.checkout, env=dict(self.env, **env), capture_output=True, text=True,
                              stdin=subprocess.DEVNULL)

    def setUp(self):
        super().setUp()
        shutil.rmtree(self.fake / "state.git")
        (self.fake / "state.json").unlink()
        self.statebox.setup_file().unlink()


class Sessions(Bridge):
    """Whole sessions of the runner, with a stand-in for the coding agent."""

    def setUp(self):
        super().setUp()
        self.locks = locks
        bin_ = self.run_dir / "agent"
        bin_.mkdir()
        self.does_ = bin_ / "does.py"
        (bin_ / "claude").write_text(f"#!/bin/sh\nexec {sys.executable} {self.does_} \"$@\"\n")
        (bin_ / "claude").chmod(0o755)
        path = os.environ["PATH"]
        os.environ["PATH"] = f"{bin_}:{path}"
        self.addCleanup(os.environ.__setitem__, "PATH", path)
        git(self.checkout, "push", "-q", "origin", f"main:{MAIN}")

    def run_(self, agent, does="", extra=""):
        self.does_.write_text(f"import json, subprocess, sys\n{does}\nprint(json.dumps(dict({{'result': 'ok', 'session_id': 's', 'is_error': False}}{extra})))\n")
        return session.do_run(routines.load_routine(f"demo-{agent}"), by="demo-nightly")

    def refs(self):
        listed = subprocess.run(["git", "ls-remote", URL, "refs/pulsar/*"], capture_output=True, text=True, env=self.env).stdout
        return [line.split("\t")[1].removeprefix("refs/pulsar/locks/") for line in listed.splitlines()]
