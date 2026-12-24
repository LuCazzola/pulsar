"""What the parts of the setup share: a gate that cannot pass now, a program that it runs, and a command that it offers the person."""
import json
import os
import shlex
import subprocess
from pathlib import Path

from pulsar_core import common, connectors, terminal


class Stop(Exception):
    """A gate that cannot pass now. `who` is "you" when only the person can go on: with `command`, by
    running it, and in a terminal the setup offers that."""
    def __init__(self, why, who="FAIL", command=()):
        text = shown(command) if command else ""
        super().__init__(f"{why}. Run in a terminal:" + ("\n" if "\n" in text else " ") + text if text else why)
        self.why, self.who, self.command = why, who, command


class NoPlan(Stop):
    """GitHub has no branch protection for this repository."""


def run(*args, cwd=None):
    """A program whose output nobody sees, so it finds nobody to ask either."""
    return subprocess.run([str(a) for a in args], cwd=cwd, stdin=subprocess.DEVNULL, capture_output=True, text=True)


def shown(command):
    return command[-1] if command[:2] == ["bash", "-c"] else shlex.join(map(str, command))


def offer(stop):
    """Run the person's command: shown first, after a yes, in their own terminal, where it can ask for a
    password or a code. False when there is none, nobody is there, or the answer is no."""
    if not stop.command or not terminal.at_terminal():
        return False
    print(f"\n{stop.why[0].upper()}{stop.why[1:]}:\n\n{shown(stop.command)}\n", flush=True)
    if not terminal.says_yes("Run it now?"):
        return False
    subprocess.run([str(c) for c in stop.command])
    there = str(Path.home() / ".local/bin")  # where an installer puts a program, and this process may not look yet
    if there not in os.environ.get("PATH", "").split(os.pathsep):
        os.environ["PATH"] = f"{os.environ.get('PATH', '')}{os.pathsep}{there}"
    return True


def last_line(done):
    """What a program that failed said last."""
    return common.last_line(done.stderr.strip() or done.stdout)


def my_login():
    """The person's login on GitHub, None when `gh` does not say."""
    return json.loads(run("gh", "api", "user").stdout or "{}").get("login")


def the_agent():
    """The coding agent that a new setup uses. `pulsar set <constellation>.<agent>.harness` changes it later."""
    return connectors.agent()
