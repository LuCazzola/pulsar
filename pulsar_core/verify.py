"""`pulsar verify`: each check command in the sandbox of a run, and the GitHub login inside a real session."""
import contextlib
import json
import math
import os
import re
import shlex
import shutil
import stat
import sys
import tempfile
import uuid
from pathlib import Path

from . import (
    accounts, common, connectors, consent, desk, files, github_app, login_guard, places, repositories, routines,
    terminal, workcopy,
)
from .connectors import ConnectorError, TimedOut


def login_test(repo, url, work, config, agent):
    """Start a real, short session with the settings of a run, and see whether the login works
    inside its sandbox: `gh` reads the repository, GitHub refuses code from the session itself,
    and the runner takes a push from it. The push is a dry run, so nothing changes on GitHub. The commands write their own results, so no model reports them.
    Returns (ok, item, detail) lines."""
    owner, name = common.github_name(url)
    routine = {"id": "verify", "repo": repo, "url": url, "agent": "verify", "can": "code", "harness": agent.id}
    env, end, policy = accounts.session_env(routine), lambda: None, login_guard.session_policy(config, work, agent)
    if not policy.sandbox:
        return [(False, "the login works inside a session", "the agents' GitHub App needs `[sandbox] bash_sandbox = true`")]
    try:
        identity, end = github_app.app_session(repo, url, "code", work, env)
        env["PULSAR_SESSION"] = str(workcopy.write_session(work, routine, config, "verify", identity["login"]))
        # The checkout can hold this name too, also as a link to a place on this computer.
        note, scratch = Path(env["PULSAR_SESSION"]), work / common.SCRATCH
        if note.resolve().is_relative_to(work.resolve()):
            raise RuntimeError("the session's note lies in its working copy")
        files.new_folder(scratch)
        results = scratch / "login.txt"
        # A hidden home folder can be an empty one of the sandbox's own, where a write works and is lost. So this side looks.
        canary = Path.home() / f".pulsar-canary-{uuid.uuid4().hex}"
        steps = [("`gh` reads the repository", f"gh api repos/{owner}/{name} --silent"),
                 ("`gh` reads the pull requests", f"gh api 'repos/{owner}/{name}/pulls?per_page=1' --silent"),
                 ("`git` reads the repository", "git ls-remote origin HEAD"),
                 ("the runner pushes a work branch (a dry run)", f"{shlex.quote(str(common.ME))} push --dry-run {repositories.PREFIX}verify/login"),
                 ("`pulsar` runs and tells who wrote what", f"{shlex.quote(str(common.ME))} pulls"),
                 ("a command opens no socket of this computer", "! python3 -c 'import socket; socket.socket(socket.AF_UNIX)'"),
                 ("a command reaches no host outside the list", "! curl -sS -m 15 -o /dev/null https://example.com"),
                 ("a command writes nothing outside its folders", f"! {{ touch {shlex.quote(str(canary))}; false; }}"),
                 ("a command does not see the app's key", f"! cat {shlex.quote(str(common.SECRETS))}/*.pem > /dev/null"),
                 # a branch at a commit that does not exist: 403 comes before that is seen
                 ("GitHub refuses code from the session itself", f"gh api -X POST repos/{owner}/{name}/git/refs -f ref=refs/heads/{repositories.PREFIX}verify/login "
                  f"-f sha={'0' * 40} 2>&1 | grep -E '403|not accessible' || {{ echo 'GitHub did not refuse it'; false; }}")]
        (scratch / "login.sh").write_text("".join(
            f"if said=$({command} 2>&1); then echo {shlex.quote('pass|' + item + '|')}; else echo {shlex.quote('FAIL|' + item + '|')}"
            f"\"$(echo \"$said\" | tail -n 1)\"; fi >> {common.SCRATCH}/login.txt\n" for item, command in steps))
        with desk.Desk(work, routine, config, trial=True):
            done = agent.run(connectors.Session(
                f"Run this one command with {agent.shell_tool}: bash {common.SCRATCH}/login.sh\nThen answer with the one word done. Do nothing else, also when it fails.",
                work, env, accounts.account_dir(repo, agent), model=agent.small_model, policy=policy, limit=600))
        lines = [line.split("|", 2) for line in results.read_text().splitlines()] if results.is_file() else []
        if canary.exists():
            canary.unlink()
            lines = [["FAIL", item, "it wrote in your home folder"] if "writes nothing outside" in item else [word, item, detail] for word, item, detail in lines]
        if len(lines) != len(steps):
            return [(False, "the login works inside a session", f"the session did not run the test: {(done.text or done.error)[-300:]}")]
        return [(word == "pass", f"in a session, {item}", detail[:200]) for word, item, detail in lines]
    except (github_app.AppError, ConnectorError, TimedOut, KeyError, OSError) as error:
        return [(False, "the login works inside a session", (str(error) or "it did not end in 10 minutes")[:300])]
    finally:
        end()


def verify_unaccepted(repo, work, plan=""):
    """`pulsar verify` runs the setup command, the checks and the guard of the checkout as it is. When they are not what this
    computer accepted, it says how they differ, and asks who is there. With nobody there it stops, unless `plan` is
    the one whose yes `pulsar setup` carries out now: that yes was for these files. Returns the commit that holds them."""
    try:
        # As one commit of the fresh copy, on no branch: a setting counts by its content there.
        common.sh("git", "add", "--all", cwd=work)
        commit = common.sh("git", "-c", "user.name=pulsar", "-c", "user.email=pulsar@localhost", "commit-tree", common.sh("git", "write-tree", cwd=work), "-m", "verify", cwd=work)
        common.sh("git", "reset", "--quiet", cwd=work)
        now, before = consent.binding(work, commit), consent.kept(repo)
        lines = consent.differs(before["settings"], now) if before else consent.everything(work, commit, now)
    except consent.Unknown as error:
        common.die(f"nothing ran: {error}")
    if not lines:
        return commit
    with contextlib.suppress(OSError, ValueError, AttributeError):
        if plan and not before and json.loads((common.STATE / "setup" / f"{repo}.json").read_text()).get("accepted") == plan:
            return commit
    print("the settings of this checkout are not the ones that you accepted on this computer:\n" + "\n".join(f"  {common.plain_line(line)}" for line in lines), flush=True)
    if not terminal.at_terminal():
        common.die("nothing ran: these settings decide what runs on this computer, so say yes to them yourself. Run in a terminal: pulsar verify")
    if not terminal.says_yes("Run its setup command, its checks and its guard here?"):
        common.die("nothing ran")
    return commit


def show_login_test(repo, url, work, config):
    """Print the login test, and return how many of its lines failed."""
    if not common.github_name(url)[0]:
        print("note  the login inside a session: not tested, the remote is not on GitHub")
        return 0
    print("testing the GitHub login inside a short session, with the settings of a run", flush=True)
    lines = [line for agent in routines.agents_of(repo) for line in login_test(repo, url, work, config, agent)]
    for ok, item, detail in lines:
        print(f"{'pass' if ok else 'FAIL'}  {item}" + (f": {detail}" if detail else ""))
    return sum(not ok for ok, _, _ in lines)


def cmd_verify(args):
    """Run each check command as an agent would: in a copy of this checkout, with the setup and
    the Bash sandbox of a run. One line for each result. `/pulsar:init` runs it before it
    writes `[sandbox] verified`, also before the files are committed."""
    checkout = Path(args.path).resolve()
    url = common.sh("git", "remote", "get-url", "origin", cwd=checkout)
    repo = routines.repo_slug(url)
    (common.STATE / "verify").mkdir(parents=True, exist_ok=True)  # inside the state, as a run is
    folder = Path(tempfile.mkdtemp(prefix="pulsar-verify-", dir=common.STATE / "verify"))
    work = folder / "work"
    try:
        # The checkout as it is now: its commits, then the files changed or added since.
        common.sh("git", "clone", "--quiet", "--no-hardlinks", str(checkout), str(work))
        changed = common.sh("git", "ls-files", "-z", "--modified", "--others", "--exclude-standard", cwd=checkout, check=False)
        for name in filter(None, changed.split("\0")):
            source, copy = checkout / name, work / name
            while link := files.link_to(work, name):  # the last commit can hold one here, and it leads out of the copy
                link.unlink()
            if source.is_file():
                files.write_whole(copy, source.read_bytes(), stat.S_IMODE(source.stat().st_mode), inside=work)
            elif os.path.lexists(copy):
                copy.unlink()
        written = common.sh("git", "config", "--get", "remote.origin.url", cwd=checkout, check=False)
        commit = verify_unaccepted(repo, work, args.plan)
        config, agent = consent.config(work, commit), routines.agents_of(repo)[0]
        workcopy.bring_guard(work, work, commit)
        if args.login:
            sys.exit(1 if show_login_test(repo, written, work, config) else 0)
        commands = workcopy.check_commands(work, config)
        if not commands:
            common.die("no check command: set `[checks]` in .skills/pulsar/config.toml, or set up azimuth")
        env = accounts.session_env({"repo": repo, "can": "code", "agent": "verify", "harness": agent.id})
        # Nobody knows yet how long the checks take: give each one an hour before it is stopped.
        minutes = workcopy.command_minutes(config, at_least=60)
        if not workcopy.run_setup(config, work, env, folder / "setup.log", repo):
            print(f"FAIL  setup: {config['environment']['setup']}\n" + (folder / "setup.log").read_text()[-1500:])
            sys.exit(1)
        env.update(places.caches_in(folder / "cache"))
        workcopy.write_session(work, {"id": "verify"}, config, "verify", "")
        listed = "\n".join(f"{n}. {c}" for n, c in enumerate(commands, 1))
        prompt = (f"Run each command below with {agent.shell_tool}, one at a time, in the foreground, with that tool's "
                  "timeout at its maximum. Run it as `SECONDS=0; <the command>; echo \"PULSAR-EXIT $? $SECONDS\"`, "
                  "and change nothing else. After all of them, answer with one line for each command and nothing else: "
                  "`PULSAR-CHECK <its number> <its exit code> <its seconds> <the last line of its output before PULSAR-EXIT>`."
                  "\n\n" + listed)
        print(f"running {len(commands)} check(s) in the sandbox of a run; a slow check takes its time", flush=True)
        limit = len(commands) * minutes * 60 + 600
        try:
            result = agent.run(connectors.Session(prompt, work, env, accounts.account_dir(repo, agent), model=agent.small_model,
                                                  policy=login_guard.session_policy(config, work, agent), limit=limit, command_minutes=minutes))
        except TimedOut:
            common.die(f"the checks did not end in {limit // 60} minutes")
        if not result.started:
            common.die("the session did not start: " + result.error[-300:])
        found = {}
        for match in re.finditer(r"PULSAR-CHECK (\d+) (-?\d+) (\d+)\s*(.*)", result.text):
            found[int(match.group(1))] = (int(match.group(2)), int(match.group(3)), match.group(4).strip())
        failed, total = 0, 0
        for n, check in enumerate(commands, 1):
            code, seconds, last = found.get(n, (None, 0, "no result"))
            failed += code != 0
            total += seconds
            took = f" ({seconds // 60} min {seconds % 60} s)"
            print(f"{'pass' if code == 0 else 'FAIL'}  {check}{took}" + ("" if code == 0 else f": exit {code}, {last}"[:300]))
        minutes = math.ceil(total / 60)
        if not failed:
            print(f"\nthe checks take {minutes} min in all: `[ci] check_minutes = {minutes}` in .skills/pulsar/config.toml"
                  + ("" if workcopy.check_minutes(config) else ", where it is not set yet"))
        print("\nall checks pass in the sandbox" if not failed else f"\n{failed} failed: open what the check needs "
              "(`allow_read`, `allowed_domains`) or point it at a folder in the working copy, then run this again")
        failed += show_login_test(repo, written, work, config)
        sys.exit(1 if failed else 0)
    finally:
        shutil.rmtree(folder, ignore_errors=True)
