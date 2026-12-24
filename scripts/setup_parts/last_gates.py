"""The last gates: the checks in a real session, the settings that bind this computer, the timers, `pulsar doctor`."""
import datetime as dt
import re
import sys
import tempfile
from contextlib import suppress
from pathlib import Path

from pulsar_core import common, connectors, consent, doctor, rights, routines, sync

from . import repo_files
from .project import BRANCH, CONFIG
from .steps import Stop, last_line, run


def proof_of(s, config):
    return doctor.proof_of(config, s.read(".skills/azimuth/azimuth.toml") is not None)


def gate_verify(s):
    proof, config = s.record.get("proof", {}), s.config()
    if proof.get("of") != proof_of(s, config) or not config.get("sandbox", {}).get("verified"):
        raise Stop("the checks and the login did not run in a session yet, or the settings changed since")
    return f"checks and login passed in a session on {proof['on']}, {proof['minutes']} min"


def do_verify(s):
    """Reached only when every gate before it passes: the one place that writes the date. It runs the setup
    command, so of a repository that has pulsar already it takes the accepted commit only."""
    if s.installed():
        do_settings(s)
        gate_settings(s)
        accepted = consent.kept(s.repo)["commit"]
    before = proof_of(s, s.config())
    with tempfile.TemporaryDirectory(prefix="pulsar-setup-") as folder:
        place = s.root
        if s.installed():  # what will run, not what the person has open
            place = Path(folder) / "copy"
            made = s.git("worktree", "add", "-q", "--detach", str(place), accepted, cwd=s.base)
            if made.returncode != 0:
                raise Stop(f"git could not make a copy to verify: {last_line(made)}")
        else:
            repo_files.do_branch(s)
        print("      the checks and the login run in real sessions now; this takes as long as the checks take", file=sys.stderr, flush=True)
        # The person's yes to the plan covers what this setup wrote and nobody merged yet.
        done = run(common.INSTALLED, "verify", place, *([] if s.installed() else ["--plan", s.record["accepted"]]))
    s.git("worktree", "prune", cwd=s.fetch())
    if done.returncode != 0:
        said = [line for line in (done.stdout + done.stderr).splitlines() if line.strip()]
        fails = [line for line in said if line.startswith("FAIL")] or said[-6:]
        raise Stop("`pulsar verify` failed:\n" + "\n".join(fails[:12]))
    took = re.search(r"^the checks take .*check_minutes = (\d+)", done.stdout, re.M)
    minutes, today = int(took.group(1)) if took else 0, dt.date.today().isoformat()
    if not s.installed():
        for agent, limits in limits_for(minutes, s.record["answers"]["ci"]["runs_checks"]).items():
            file = s.root / f".skills/pulsar/agents/{agent}.md"
            for key, value in limits.items():
                repo_files.write_in(s.root, file, repo_files.set_front(file.read_text(), key, value))
        text = repo_files.set_toml((s.root / CONFIG).read_text(), "ci", "check_minutes", minutes)
        repo_files.write_in(s.root, s.root / CONFIG, repo_files.set_toml(text, "sandbox", "verified", today))
    s.save(proof={"of": before, "on": today, "minutes": minutes})


def limits_for(minutes, ci_runs):
    """Longer sessions for checks over 10 minutes: each task pays for the checks at least twice."""
    if minutes <= 10:
        return {}
    return {"builder": {"max_minutes": 60 + 3 * minutes, "max_tasks": 1 if minutes > 30 else 2},
            "reviewer": {"max_minutes": 60 if ci_runs else 30 + 2 * minutes}}


def gate_settings(s):
    """What the default branch has now is what the person said yes to: the merge can hold more than the plan."""
    base = s.fetch()
    try:
        first = consent.kept(s.repo) is None
    except consent.Unknown as error:
        raise Stop(str(error), "you", [str(common.INSTALLED), "accept", s.repo]) from None
    if first:
        try:
            same = consent.binding(base, consent.head_of(base)) == consent.binding(s.root, f"refs/heads/{BRANCH}")
        except consent.Unknown:
            same = False
        if same:
            raise Stop("the merged settings are not marked as accepted here")  # `do_settings` does it
        why = "the merged settings are not those that this setup wrote, and they decide what runs here"
    else:
        why = consent.check(s.repo, base)
    if why:
        raise Stop(why.removesuffix(" Look at them and say yes in a terminal: pulsar accept"), "you", [str(common.INSTALLED), "accept", s.repo])
    return "what runs here is what you accepted"


def gate_workflows(s):
    why = rights.open_to_workflows(s.repo, s.fetch())
    if why:
        raise Stop(why.partition(" Run: ")[0], "you", rights.narrow_workflows(s.owner, s.name))
    return "no workflow changes the default branch by itself"


def do_settings(s):
    base = s.fetch()
    with suppress(consent.Unknown):  # the gate then says why, and offers the command
        commit = consent.head_of(base)
        settings = consent.binding(base, commit)
        if consent.kept(s.repo) is None and settings == consent.binding(s.root, f"refs/heads/{BRANCH}"):
            consent.keep(s.repo, commit, settings)


def gate_timers(s):
    if not s.record.get("ready"):
        raise Stop("the setup is not marked as finished")
    have = {r["constellation"] for r in routines.all_routines(s.repo) if r.get("constellation")}
    missing = [name for name in s.constellations() if name not in have]
    missing += [r["id"] for r in routines.all_routines(s.repo) if r.get("constellation") and r.get("schedule")
                and not connectors.timer().has(r["id"])]
    if missing:
        raise Stop("no timer for " + ", ".join(missing))
    timed = [r for r in routines.all_routines(s.repo) if r.get("constellation") and r.get("schedule")]
    return f"{len(timed)}. By hand only: {len(have) - len(timed)}"


def do_timers(s):
    s.save(ready=dt.datetime.now().isoformat(timespec="seconds"))  # `pulsar sync` makes the first timers only after this
    problem = sync.sync_quietly(s.repo, s.url)
    if problem:
        raise Stop(problem.removeprefix("pulsar: "))


def gate_health(s):
    done = run(common.INSTALLED, "doctor", s.root, "--plugin", common.RUNNER)
    if done.returncode != 0:
        fails = [line for line in done.stdout.splitlines() if line.startswith("FAIL")]
        raise Stop("`pulsar doctor`:\n" + "\n".join(fails or [last_line(done)]))
    return "`pulsar doctor` finds no fault"
