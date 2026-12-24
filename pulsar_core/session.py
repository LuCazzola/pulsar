"""One session of a coding agent, from the fresh clone to its record."""
import contextlib
import datetime as dt
import json
import os
import shutil
import sys
import uuid
from pathlib import Path

from . import (
    accounts, briefing, common, connectors, consent, crossing, desk, disk, files, github_app, history, lines, login_guard, milestone_texts,
    milestones, pause, places, preflight, repositories, routines, spend, watch, workcopy,
)
from .bridge import about, show, statebox, trouble
from .connectors import ConnectorError, TimedOut
from .locks import Locks, Taken
from .remote import FAULTS, No


def session_did(routine, work, by):
    """What the control page's report needs of a session that ended: the tasks it took, from the
    guard's memory beside the working copy, and what it showed, checked again. Never a fault of the run."""
    if not work.is_dir() or not statebox.page_on(routine["repo"]):
        return {}
    out = {}
    try:
        note = work.parent / "guard.json"
        tasks = json.loads(note.read_text()).get("tasks", []) if note.is_file() else []
        out["tasks"] = [int(n) for n in tasks if n.isdigit()]
        name = json.loads(routines.routine_path(by).read_text()).get("constellation", "") if by else ""
        shown, refused = show.collect(routine["repo"], work, common.slug(name) if name else "")
        out.update({"shown": shown} if shown else {}, **({"not_shown": refused[:5]} if refused else {}))
    except (OSError, ValueError, KeyError, TypeError) as error:
        out["not_shown"] = [str(error)[:200]]
    return out


def questions_for(routine):
    """The numbers where a person's question waits, for the planner's session alone."""
    return about.waiting(routine["repo"]) if routine.get("can") == "plan" and routines.planner_of(routine["repo"]).get("id") == routine["id"] else []


def usual_target(repo, agent, wanted=""):
    """Where an agent's pull requests go when no constellation started it: `wanted` when one of its
    constellations merges there, else the usual collection branch, else the first by name."""
    targets = sorted({c["target"] for c in routines.all_routines(repo) if c.get("constellation") and c.get("target")
                      and agent in [m.split(":")[0] for m in c["agents"]]})
    return next((t for t in (wanted, repositories.COLLECT) if t in targets), targets[0] if targets else "")


def do_run(routine, extra_prompt="", deadline=None, by="", even_paused=False, tag=""):
    """Run one session of a routine and return its record. `by` is the constellation whose
    run started it; a session started by hand has none. `tag` says which session it is
    (session_tag); a session started by hand is tagged so."""
    rid = routine["id"]
    if pause.on(routine["repo"]) and not even_paused:
        return {"id": rid, "outcome": "paused"}
    lock = common.lock_of(f"{rid}.lock", wait=False)
    if lock is None:
        return {"id": rid, "outcome": "busy"}

    started = dt.datetime.now()
    run_dir = history.new_record(rid, started)
    if routine.get("agent") and not routine.get("target"):  # started by hand, outside a constellation
        routine = dict(routine, target=usual_target(routine["repo"], routine["agent"]))
    tag = tag or f"by hand {started:%Y-%m-%d %H:%M}"
    meta = {"id": rid, "started": started.isoformat(timespec="seconds"), "outcome": "error", "session": tag}
    if by:
        meta["by"] = by

    # A session cut short (spent usage limit, timeout, fault) is taken up again by the next
    # run of this routine: same working copy, same conversation. This note is its memory.
    resume_file = common.STATE / "resume" / f"{rid}.json"
    try:
        resume = json.loads(resume_file.read_text())
        resume = resume if {"work", "session_id", "attempts"} <= set(resume) else None
    except (OSError, ValueError, TypeError):  # none, or a damaged one
        resume = None
    harness = routine.get("harness", "")
    if resume and resume.get("harness", "") != harness:  # another coding agent cannot go on with its conversation
        resume = None
    if resume and not (Path(resume["work"]).is_dir() and resume["attempts"] < common.MAX_RESUMES):
        resume = None
    base = repositories.base_clone(routine["repo"], routine["url"])
    held = Locks(routine)
    if resume:
        why = workcopy.as_left(Path(resume["work"]), base) or ("" if held.still(resume.get("locks", {})) else "another computer took over what it worked on")
        if why:
            meta["not_resumed"] = why
            print(f"{rid}: the cut session is not taken up again, a new one starts: {why}", file=sys.stderr)
            resume = None
    session_id = resume["session_id"] if resume else str(uuid.uuid4())
    # A run killed mid-session can leave its token behind. The lock says no session of this
    # routine runs now, so any token in its working copies is stale.
    for old in history.run_dirs(rid):
        shutil.rmtree(old / common.LOGIN, ignore_errors=True)
    work = Path(resume["work"]) if resume else run_dir / "work"

    def finish(outcome, **extra):
        shutil.rmtree(work.parent / "cache", ignore_errors=True)
        meta.update(session_did(routine, work, by))
        meta.update(outcome=outcome, ended=dt.datetime.now().isoformat(timespec="seconds"), **extra)
        if outcome in ("error", "timeout", "cut") and work.is_dir() and not extra.pop("lost", False):
            files.write_whole(resume_file, json.dumps({"work": str(work), "session_id": session_id,
                                             "attempts": (resume["attempts"] + 1 if resume else 0), "locks": held.mine,
                                             **({"harness": harness} if harness else {})}))
        elif not (outcome in ("preflight-failed", "paused") and resume):  # a cut session that could not start yet stays to be resumed
            resume_file.unlink(missing_ok=True)
            held.free()
            if work.is_dir():
                meta["dropped"] = disk.drop_big_folders(work)
        keep = {work.parent}
        files.write_whole(run_dir / "meta.json", json.dumps(meta, indent=2) + "\n")
        for old in history.run_dirs(rid)[:-common.KEEP_RUN_DIRS]:  # keep records, drop old working copies
            if old not in keep:
                shutil.rmtree(old / "work", ignore_errors=True)
        lock.close()
        return meta

    problem = preflight.harness_problem(routine)
    if problem:
        return finish("preflight-failed", summary=problem)
    agent_program = accounts.agent_of(routine)
    # This fetch can be hours after the sync of the pass, and the branch can move at any moment: the
    # setup command, the settings and the guard of this run are those of one accepted commit.
    try:
        crossing.once(routine["repo"], base)
    except SystemExit as stop:
        return finish("preflight-failed", summary=str(stop.code).removeprefix("pulsar: "))
    problem = repositories.newer_files(base) or consent.check(routine["repo"], base) or crossing.held(routine)
    if problem:
        return finish("preflight-failed", summary=problem)
    accepted = consent.kept(routine["repo"])["commit"]

    # A fresh working copy per run. It copies its objects from the cache clone and then stands
    # alone (--dissociate): the sandbox hides the cache clone from the session (`deny_read`), and
    # a working copy that still borrowed objects from it would have a git that cannot read them.
    if not resume:
        common.sh("git", "clone", "--quiet", "--reference-if-able", str(base), "--dissociate", routine["url"], str(work), seconds=common.CLONE_SECONDS)
        common.sh("git", "reset", "--quiet", "--hard", accepted, cwd=work)
    meta["resumed"] = bool(resume)
    try:
        workcopy.bring_guard(work)
        texts = briefing.bring(work, routine, base, accepted)
    except (OSError, RuntimeError, SystemExit) as error:  # no session starts without its guard or its rules
        return finish("preflight-failed", summary=f"pulsar's own files for a session cannot be read: {error}")
    # A folder for the session's own notes that git never sees, and the file its report goes in.
    # The last message alone is not the report: a hook that speaks last would replace it.
    scratch = work / common.SCRATCH
    if scratch.is_symlink() or not scratch.is_dir():
        scratch.unlink(missing_ok=True)
        scratch.mkdir()
    exclude = work / ".git/info/exclude"
    if not resume and exclude.parent.is_dir() and f"{common.SCRATCH}/" not in (exclude.read_text() if exclude.exists() else ""):
        with open(exclude, "a") as handle:
            handle.write(f"{common.SCRATCH}/\n")
    report_file = scratch / "report.md"
    if report_file.is_dir() and not report_file.is_symlink():
        shutil.rmtree(report_file)
    report_file.unlink(missing_ok=True)

    # The settings that bind a session come from the default branch, never from a working copy.
    config = consent.config(base, accepted)

    env, minutes = accounts.session_env(routine), workcopy.command_minutes(config)

    if disk.disk_problem(config):
        return finish("preflight-failed", summary=disk.disk_problem(config))
    # Before the setup command, which runs outside the sandbox: a run that cannot act as the app starts nothing.
    unfit = [] if resume else github_app.app_problems(routine["repo"], routine["url"])
    if unfit:
        return finish("preflight-failed", summary="; ".join(unfit))
    if not resume and not workcopy.run_setup(config, work, env, run_dir / "setup.log", routine["repo"]):
        return finish("setup-failed")
    env.update(places.caches_in(work.parent / "cache"))

    policy = login_guard.session_policy(config, work, agent_program)
    # The app's token for this role, renewed while the session runs. Nothing falls back to the owner's
    # login: a run that cannot act as the app does not start. Without the Bash sandbox a command
    # could read the app's key, so such a run does not start either.
    if not policy.sandbox:
        return finish("preflight-failed", summary="the agents' GitHub App needs the Bash sandbox "
                      "(`[sandbox] bash_sandbox = true`): without it a command can read the app's key")
    try:
        identity, end_app = github_app.app_session(routine["repo"], routine["url"], env["PULSAR_CAN"], work, env)
    except (github_app.AppError, KeyError, OSError) as error:
        return finish("preflight-failed", summary=f"the agents' GitHub App: {error}")
    asked = questions_for(routine)
    env["PULSAR_SESSION"] = str(workcopy.write_session(work, routine, config, tag, identity["login"], asked))
    if not resume:
        workcopy.note_start(work, config)
    env["PATH"] = os.pathsep.join([str(common.ME.parent), env.get("PATH", "")])
    # Every commit names the agent and the session: on GitHub, `git log` and a blame lead back
    # to the constellation, the day, the run and the round, and from there to this run's logs.
    agent = routine.get("agent") or rid
    env["GIT_AUTHOR_NAME"] = env["GIT_COMMITTER_NAME"] = f"pulsar-{agent} ({tag})"
    prompt = briefing.opening(texts, agent, routine.get("method"))
    if routine.get("target"):
        prompt += f" Your target branch is {routine['target']}."
    prompt += lines.told(routine)
    prompt += f"\n\n{extra_prompt}" if extra_prompt else ""
    if resume:
        prompt = ("This session was cut off before it finished, and it now continues in the same working copy. "
                  "Run `git status` and check what is already pushed, then go on from where you stopped. "
                  "Do not start the task again.")
    else:
        prompt += workcopy.project_words(base, accepted, agent_program) + "\n\n"
    if asked:
        prompt += (f" First of all: the human asked something about {', '.join(f'#{n}' for n in asked)}. Read it with `pulsar issue <n>`, "
                   "look at the work it is about, and answer with `pulsar reply <n> --text \"...\"`.")
    prompt += f" Your GitHub identity is `{identity['login']}`."
    prompt += f" This session is `{tag}`: write it in the header line of each record (`{texts}/RECORD.md`)."
    prompt += f" The command `pulsar` is {common.ME}, when the shell does not find it."
    if workcopy.check_minutes(config) > 2:
        prompt += (f" The full checks take about {workcopy.check_minutes(config):g} minutes, and a shell command may run "
                   f"{minutes} minutes: run them in the foreground, and only where "
                   "the protocol asks for them.")
    timeout = (routine.get("max_minutes", 120) + common.GRACE_MINUTES) * 60
    if deadline:
        remaining = (deadline - dt.datetime.now()).total_seconds()
        timeout = max(60, min(timeout, remaining + common.GRACE_MINUTES * 60))
    # The session is told when it ends, so it can stop cleanly instead of being cut off.
    ends = dt.datetime.now() + dt.timedelta(seconds=timeout - common.GRACE_MINUTES * 60)
    prompt += f"\n\nTake {routine.get('max_tasks', 1)} task(s) at most. This session is stopped at {ends:%H:%M}; finish and record before then."
    end_watch = disk.watch_size(work.parent, disk.limits_of(config)["run_gb"])
    try:
        if env["PULSAR_CAN"] == "plan":  # one planning round at a time, on all computers together
            lines.make_marks(base, {line["mark"] for line in lines.all_lines(routine["repo"], on=True)})
            with held.hands() as hands:
                held.take("plan-round", hands)
    except (github_app.AppError, *FAULTS, No) as error:
        end_app()
        end_watch()
        return finish("busy" if isinstance(error, Taken) else "preflight-failed", summary=str(error))
    goals = milestone_texts.milestones(routine)
    if goals is not None and env["PULSAR_CAN"] == "plan":
        with contextlib.suppress(github_app.AppError, *FAULTS):  # the next planner's run does it again
            milestones.fill_the_bucket(common.STATE / "repos" / routine["repo"] / "base", goals.values())
    if not resume and milestones.NO_ORDER not in extra_prompt and milestones.ranking((goals or {}).values()):
        prompt += "\n\n" + milestones.ranking(goals.values())
    if pause.on(routine["repo"]) and not even_paused:  # it came during the setup
        end_app()
        end_watch()
        return finish("paused", summary="a pause came before the session started")
    line, usd = spend.begin(routine["repo"], agent, timeout, by), None
    try:
        with desk.Desk(work, routine, config, held):  # what the session asks of GitHub and its own token cannot do
            result = agent_program.run(connectors.Session(
                prompt, work, env, accounts.account_dir(routine["repo"], agent_program), id=session_id, resume=bool(resume), name=f"pulsar/{rid}",
                model=routine.get("model", ""), effort=routine.get("effort", ""), policy=policy, limit=timeout,
                command_minutes=minutes, errors=run_dir / "stderr.log"))
        usd = result.cost_usd if result.started else 0
    except ConnectorError as error:
        usd = 0
        return finish("preflight-failed", summary=str(error))
    except TimedOut:
        checks = workcopy.check_minutes(config)
        why = (f"the full checks take about {checks:g} min: give the agent more `max_minutes`, or fewer `max_tasks`: "
               f"`pulsar set {agent}.max_minutes <n>`" if checks else
               "when the checks are slow, `pulsar verify` measures them for `[ci] check_minutes`")
        return finish("timeout", summary=f"stopped at its limit of {routine.get('max_minutes', 120)} min; {why}")
    finally:
        with contextlib.suppress(OSError):  # a full disk skips nothing that comes after it: the line then counts as a session with no cost told
            spend.end(routine["repo"], line, usd)
        end_app()
        end_watch()
        watched = milestone_texts.changed_milestones(routine, goals, run_dir)
        if watched:
            meta["watch"] = watched
    (run_dir / "result.json").write_text(result.raw)
    limit = {"limit": True} if result.limit else {}
    if not result.started:
        # A resumed session that does not even start cannot be taken up again: start fresh next time.
        return finish("error", exit_code=result.exit_code, summary=result.error[:500], lost=bool(resume), **limit)
    report = (repositories.plain_file(work, f"{common.SCRATCH}/report.md") or b"").decode(errors="replace").strip()  # never through a link
    report = report or result.text
    (run_dir / "report.md").write_text(report + "\n")
    told = {"exit_code": result.exit_code, "session_id": result.session_id or session_id, "cost_usd": result.cost_usd}
    # It reports no error, but the task is not done: the next run of this agent takes the same
    # conversation up again.
    if result.cut:
        return finish("cut", **told, summary=f"cut: {result.cut}; the next run goes on with it")
    # A session that could not work says so in its first line (`blocked: <why>`). It is not a
    # success: nothing was done, and the reason is something a person or another issue removes.
    blocked = not result.failed and report.lower().startswith("blocked:")
    return finish("error" if result.failed else "blocked" if blocked else "success", **told, summary=report[:500], **limit)


def run_alone(routine, **more):
    """One session that no constellation started, with what a pass has around it: the checks before it,
    and the look at the default branch after it. A start that is refused is recorded and told."""
    if pause.on(routine["repo"]) and not more.get("even_paused"):
        return {"id": routine["id"], "outcome": "paused"}
    over = spend.over(routine["repo"])
    if over:
        preflight.refuse_start(routine, [over], "budget")
        return {"id": routine["id"], "outcome": "budget", "summary": over}
    problems, key = preflight.preflight(routine), f"start-{routine['id']}"
    trouble.note(routine["repo"], key, f"The {routine.get('agent') or routine['id']} did not start: {'; '.join(problems)}" if problems else "", milestone_texts.NOTE_DAYS)
    if problems:
        preflight.refuse_start(routine, problems)
        return {"id": routine["id"], "outcome": "preflight-failed", "summary": "; ".join(problems)}
    meta = do_run(routine, **more)
    broken, _ = watch.look(routine)
    return dict(meta, outcome="error", summary=broken) if broken else meta
