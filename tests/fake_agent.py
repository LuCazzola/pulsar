"""A second coding agent that does not exist. The tests put this file in pulsar_core/connectors/ of a
copy of the runner: it proves that the core needs no change for another agent. Its command line,
its settings, its guard format and its exit codes are all unlike Claude Code's. Its program is
tests/fake_agent_program.py. It is not installed with the runner."""
import json
import os
import shutil
import subprocess
from pathlib import Path

from .base import GUARANTEES, Agent, Result, State, TimedOut

ACTS = {"look": "read", "change": "edit", "save": "write", "seek": "search", "run": "command", "helper": "subagent"}


class Fake(Agent):
    id = "fake"
    name = "Fake Agent"
    program = "fakeagent"
    holds = frozenset(GUARANTEES)
    tells_cost = True
    small_model = "tiny"
    shell_tool = "the terminal"
    account_word = "Fake account"

    def state(self, account, env=None, sandbox=True):
        if not shutil.which(self.program):
            return State(False, why_not="Fake Agent is not installed", fix="Install fakeagent")
        if not self.logged_in(account):
            return State(True, "3.1", why_not=f"no login in {account}", fix=self.login_step(account))
        return State(True, "3.1", configured=True)

    def models(self, account):
        return [("tiny", "Tiny", True), ("huge", "Huge", True)]

    def efforts(self):
        return ["calm", "hard"]

    def knows_model(self, model):
        return model in ("tiny", "huge")

    def model_for(self, model):
        return "huge"

    def default_account(self):
        return Path.home() / ".fakeagent"

    def accounts(self):
        return [p for p in sorted(Path.home().glob(".fakeagent*")) if self.logged_in(p)]

    def account_name(self, account):
        return Path(account).name.removeprefix(".fakeagent").strip("-") or "default"

    def logged_in(self, account):
        return (Path(account) / "login").is_file()

    def login_step(self, account):
        return f"Run: fakeagent login {account}"

    def account_env(self, account):
        return {"FAKEAGENT_HOME": str(account)}

    def account_from_env(self, env):
        return Path(env["FAKEAGENT_HOME"]) if env.get("FAKEAGENT_HOME") else None

    def environment(self, env, account):
        return {k: v for k, v in env.items() if not k.endswith("_API_KEY")} | self.account_env(account)

    def run(self, session):
        policy = session.policy
        order = {"say": session.prompt, "thread": session.id, "again": session.resume, "only": ["look", "seek"] if session.read_only else [], "model": session.model, "effort": session.effort,
                 "box": policy and {"on": policy.sandbox, "hosts": policy.domains, "hide": policy.deny_read, "show": policy.allow_read,
                                    "keep": policy.deny_write, "open": policy.allow_write, "secret": policy.private},
                 "ask": [{"acts": [a for a, kind in ACTS.items() if kind in g.kinds], "with": list(map(str, g.command))}
                         for g in policy.guards] if policy else []}
        try:
            done = subprocess.run([self.program, "work"], input=json.dumps(order), cwd=session.work, env=self.environment(session.env, session.account),
                                  capture_output=True, text=True, timeout=session.limit)
        except subprocess.TimeoutExpired:
            raise TimedOut from None
        if session.errors:
            Path(session.errors).write_text(done.stderr)
        said = dict(line.split("\t", 1) for line in done.stdout.splitlines() if "\t" in line)
        if "end" not in said:
            return Result(False, True, error=done.stderr.strip(), limit="too much today" in done.stderr, exit_code=done.returncode, raw=done.stdout)
        text = json.loads(said["end"])
        failed = said["state"] == "bad"
        return Result(True, failed, text, done.stderr, said["thread"], float(said["price"]),
                      "Fake Agent stopped early" if said["state"] == "early" else "", failed and "too much today" in text, done.returncode, done.stdout)

    def read_call(self, text):
        call = json.loads(text)
        return {"kind": ACTS.get(call["act"], "other"), "cwd": call.get("in", ""), "command": call.get("line", ""), "paths": call.get("files", []),
                "pattern": "", "content": call.get("body", ""), "model": call.get("model"), "effort": call.get("effort"), "fork": False}

    def refuse(self, reason):
        print(json.dumps({"no": reason}), flush=True)
        os._exit(0)


CONNECTOR = Fake()
