"""A constellation's agents in their order: one pass, the scheduled run, the restless one, and a single review."""
import atexit
import datetime as dt
import os
import sys
import time

from . import (
    common, desk, history, lines as branches, merging, milestones, package, pause, preflight, repositories, routines, session, spend,
    stopping, sync, trust, watch,
)
from .bridge import page


def session_tag(constellation, started, info, round_):
    """Which session this is, in words: the constellation, the start of its run, which run of
    how many, which round. It goes on every commit and every record of the session, so a change
    on GitHub leads back to the run that made it (and to its logs, in meta.json)."""
    run = (f"restless run {info.get('run')}" if info.get("mode") == "restless"
           else f"run {info.get('run', 1)} of {info.get('of', 1)}")
    return f"{constellation} {started:%Y-%m-%d %H:%M}, {run}, round {round_}"


def wait_turn(step, routine, info, deadline, label, border):
    """An agent runs in one place at a time: wait while another constellation runs it. A stop, a pause
    and the deadline end the wait, and what follows sees them."""
    told = False
    while (free := routines.pass_lock(step["id"])) is None:
        if stopping.ends(routine["id"], border) or pause.on(routine["repo"]) or deadline and dt.datetime.now() >= deadline:
            return
        if not told:
            history.set_active(routine["id"], **info, agent=step["agent"], agent_since=dt.datetime.now().isoformat(timespec="seconds"), waits=True)
            print(f"{label}{step['agent']:10} waits    another constellation runs it now", flush=True)
            told = True
        time.sleep(common.TURN_SECONDS)
    free.close()


def run_pass(routine, extra_prompt="", deadline=None, label="", info=None):
    """One pass of a constellation (on the page: one run): each agent once, in order, one after
    the other. An agent that another constellation runs at this moment is waited for (`wait_turn`).
    Then the agents of its `loop` run again while one of them still finds work, up to
    `max_rounds`. With lines, the `first` agents run once, and after them each line with a ready task
    in its own rounds. `info` says which run this is. Returns (worked, failed, paused)."""
    started = dt.datetime.now()
    worked = failed = False
    OVER_BUDGET.clear()
    blocked = []
    lines, sessions = [], []
    info = dict(info or {}, started=started.isoformat(timespec="seconds"))
    history.set_active(routine["id"], **info)
    ended, parts = False, branches.parts_of(routine)
    for part, (line, steps, loop) in enumerate(parts):
        if line and not branches.has_work(routine, line, repositories.base_clone(routine["repo"], routine["url"])):
            lines.append(f"{line['name']}: nothing waits")
            print(f"{label}{line['name']:10} nothing waits, so none of its agents starts", flush=True)
            continue
        # A round is all agents once: a stop after the round lets the line run that follows the `first` agents.
        rounds, bad, first_border = 1, False, "session" if part == 1 and not parts[0][0] else "round"
        while steps:
            found_work = False
            for border, step in zip([first_border] + ["session"] * len(steps), steps):
                wait_turn(step, routine, info, deadline, label, border)
                if deadline and dt.datetime.now() >= deadline:
                    ended = True
                    break
                if stopping.ends(routine["id"], border):
                    lines.append("stopped by the person")
                    ended = True
                    break
                stop = spend.over(routine["repo"], routine["id"], started)
                if stop:
                    lines.append(f"budget: {stop}")
                    print(f"{label}budget     {stop}", flush=True)
                    OVER_BUDGET[:] = [stop]
                    ended = True
                    break
                if unknown := watch.blind(routine["repo"]):  # as before the first start: a restless run is one start for days
                    lines.append(f"watch: {unknown}")
                    print(f"{label}watch      {unknown}", flush=True)
                    bad = ended = True
                    break
                step = routines.in_constellation(step, routine.get("constellation"))
                history.set_active(routine["id"], **info, agent=step["agent"], agent_since=dt.datetime.now().isoformat(timespec="seconds"))
                meta = session.do_run(step, extra_prompt=extra_prompt, deadline=deadline, by=routine["id"],
                              tag=session_tag(routine.get("constellation") or routine["id"], started, info, rounds))
                first_line = common.plain_line("".join((meta.get("summary") or "").strip().splitlines()[:1])[:80])
                lines.append(f"{step['agent']}: {meta['outcome']}" + (f" ({first_line})" if first_line else ""))
                for told in meta.get("watch", []):
                    lines.append(f"watch: {told}")
                    print(f"{label}watch      {told}", flush=True)
                if meta["outcome"] not in ("paused", "busy"):
                    sessions.append({"agent": step["agent"], "outcome": meta["outcome"], "line": first_line,
                                     "started": meta.get("started"), "ended": meta.get("ended"), "cost_usd": meta.get("cost_usd")})
                print(f"{label}{step['agent']:10} {meta['outcome']:8} {first_line}", flush=True)
                if meta["outcome"] == "paused":
                    history.active_file(routine["id"]).unlink(missing_ok=True)
                    return worked, failed or bad, True
                if meta["outcome"] == "busy":  # another computer plans now, or another start was faster: not a fault
                    continue
                if meta["outcome"] == "blocked":  # could not work: no fault to retry, no work found
                    blocked.append(f"{step['agent']}: {first_line}")
                elif meta["outcome"] != "success":
                    bad = True
                elif not first_line.lower().startswith("nothing to do"):
                    worked = found_work = True
            rounds, first_border, failed = rounds + 1, "round", failed or bad
            steps = loop if found_work and not bad and not ended and rounds <= routine.get("max_rounds", 1) else []
        if ended:
            break
    broken, unknown = watch.look(routine)
    if unknown:
        lines.append(f"watch: {unknown}")
    if broken:
        lines.insert(0, broken)
        failed = True
    for line in merging.merge_approved(routine) + desk.sweep(routine):  # both do nothing in a pause
        lines.append(f"merge: {line}")
        print(f"{label}merge      {line}", flush=True)
    history.record_pass(routine, started, "error" if failed else "budget" if OVER_BUDGET else "blocked" if blocked else "success", lines, sessions,
                run={k: v for k, v in info.items() if k != "started"})
    if info.get("mode") != "restless":  # a restless run stays active between its passes
        history.active_file(routine["id"]).unlink(missing_ok=True)
    merging.open_collection_pulls(routine["repo"])
    page.publish_state(routine["repo"])
    LAST_BLOCKED[:] = blocked
    return worked, failed, False


OVER_BUDGET = []   # why the pass that just ended stopped for the budget, when it did
LAST_BLOCKED = []  # the blocked sessions of the pass that just ended, as "agent: reason"


def fresh(routine):
    """Bring the repository's routines in step with its default branch, then return this one
    as it is now: None when the sync removed it. A sync that fails stops the run: the files
    on the default branch are wrong or out of reach, and an agent must not start from old ones."""
    reason = sync.sync_quietly(routine["repo"], routine["url"])
    if reason:
        common.die(f"sync failed, nothing ran: {reason.removeprefix('pulsar: ')}")
    return routines.load_routine(routine["id"]) if routines.routine_path(routine["id"]).exists() else None


def cmd_run(args):
    routine = routines.load_routine(args.id)
    args.id = routine["id"]  # an old name of a constellation finds the new one
    try:
        routine = fresh(routine)
    except SystemExit as stop:
        preflight.refuse_start(routine, [str(stop.code).removeprefix("pulsar: ")])
        sys.exit(1)
    if routine is None:
        print(f"{args.id}: removed, its file is gone from the default branch")
        return
    if routine.get("constellation"):
        held = routines.pass_lock(args.id)
        if held is None:  # a restless run, or an earlier pass that still runs, has it
            print(f"{args.id}: skipped, this constellation is already running")
            return
        stopping.fresh_start(args.id)
        stopping.over_with(args.id)
        problems = preflight.preflight(routine)
        if problems:
            preflight.refuse_start(routine, problems)
            sys.exit(1)
        # `runs` in the constellation's file: that many runs follow one another at each start,
        # each with a fresh planner. A run that fails, or finds nothing to do, ends the row.
        total, failed = routine.get("runs", 1), False
        for number in range(1, total + 1):
            if number > 1:
                with preflight.told(routine):
                    routine = fresh(routine)
                if routine is None:
                    break
            with preflight.told(routine):
                worked, failed, paused = run_pass(routine, extra_prompt=milestones.preference(routine.get("prefer")),
                                                  label=f"run {number} of {total} " if total > 1 else "",
                                                  info={"mode": "start", "run": number, "of": total})
            if failed or paused or not worked or OVER_BUDGET or stopping.ends(args.id, "round"):
                break
        print(f"{args.id}: {'error' if failed else 'success'}")
        sys.exit(1 if failed else 0)
    meta = session.run_alone(routine)
    print(f"{args.id}: {meta['outcome']}")
    sys.exit(0 if meta["outcome"] in ("success", "paused", "blocked") else 1)


def cmd_restless(args):
    """Run one constellation pass after pass, with no idle time, until the deadline.

    A failed session (a spent usage limit, a network fault) does not end the run: it waits,
    longer each time, and goes on. Only the deadline, a pause, or a pass in which every
    agent reports nothing to do ends it."""
    if not (args.hours or args.until):
        common.die("restless needs --hours")
    repo = args.repo or routines.repo_here()
    routine = routines.load_routine(f"{repo}-{common.slug(args.constellation)}")
    if not routine.get("constellation"):
        common.die(f"'{args.constellation}' is not a constellation of '{repo}'")
    code = package.digest(common.ROOT)  # before any wait: the update can come during it
    problems = preflight.preflight(routine) if not args.until else []
    if problems:
        preflight.refuse_start(routine, problems)
        sys.exit(1)
    # The run holds the constellation to its end, so the timer's own pass is skipped meanwhile.
    held = routines.pass_lock(routine["id"])
    if held is None:
        print("a pass of this constellation is running: the restless run starts when it ends", flush=True)
        held = routines.pass_lock(routine["id"], wait=True)
    if not args.until:  # the updated runner goes on with the same run, and with what the person wished for it
        stopping.fresh_start(routine["id"])
    stopping.over_with(routine["id"])
    deadline = dt.datetime.fromisoformat(args.until) if args.until else dt.datetime.now() + dt.timedelta(hours=args.hours)
    extra = f"Goal of this run: {args.goal}. Prefer tasks that serve it." if args.goal else ""
    # `--prefer` names milestones for this run alone; without it the constellation's own list holds.

    def preferred(routine):
        return " ".join(filter(None, [extra, milestones.preference(args.prefer or routine.get("prefer"))]))
    cycle, failures = args.cycle, 0
    atexit.register(lambda: history.active_file(routine["id"]).unlink(missing_ok=True))
    while dt.datetime.now() < deadline:
        # A run of many hours must not keep the runner it started with: when any file of the installed
        # one changed (`pulsar install` after an update), go on as the new one, between passes.
        if package.digest(package.root_of(common.ME)) != code:
            print("the runner was updated: the restless run goes on with the new one", flush=True)
            sys.stdout.flush()
            os.execv(sys.executable, [sys.executable, str(common.ME), "restless", args.constellation, "--repo", repo,
                                      "--until", deadline.isoformat(), "--goal", args.goal, "--cycle", str(cycle)]
                     + [part for m in args.prefer for part in ("--prefer", m)])
        cycle += 1
        try:
            current = fresh(routine)
        except SystemExit as stop:  # out of reach or wrong for now: wait and try again, as for a failed pass
            print(stop.code, flush=True)
            if failures == 0:  # told once in a row of failures
                preflight.refuse_start(routine, [str(stop.code).removeprefix("pulsar: ")])
            current, worked, failed, paused = routine, False, True, False
        else:
            if current is None:
                print("restless stopped: the constellation is gone from the default branch")
                return
            routine = current
            with preflight.told(routine):
                worked, failed, paused = run_pass(routine, extra_prompt=preferred(routine), deadline=deadline, label=f"pass {cycle} ",
                                                  info={"mode": "restless", "run": cycle, "until": deadline.isoformat(timespec="seconds"),
                                                        "goal": args.goal})
        if paused:
            print("restless stopped: repository is paused")
            return
        if stopping.ends(routine["id"], "round"):
            print("restless stopped: by the person")
            return
        if OVER_BUDGET:
            print(f"restless stopped: {OVER_BUDGET[0]}")
            return
        if worked:
            failures = 0
        elif failed:
            wait = common.BACKOFF[min(failures, len(common.BACKOFF) - 1)]
            failures += 1
            if (deadline - dt.datetime.now()).total_seconds() <= wait:
                break
            print(f"pass {cycle} had only failures: waiting {wait // 60} min before the next", flush=True)
            again = time.monotonic() + wait
            while time.monotonic() < again and not stopping.ends(routine["id"], "round"):
                time.sleep(max(0, min(5, again - time.monotonic())))
        elif LAST_BLOCKED:
            print("restless stopped: " + "; ".join(LAST_BLOCKED))
            return
        else:
            print("restless stopped: every agent reports nothing to do")
            return
    print("restless stopped: deadline reached")


def cmd_review(args):
    repo = args.repo or routines.repo_here()
    reviewers = [r for r in routines.all_routines(repo) if r.get("agent") and r.get("can") == "review"]
    if not reviewers:
        common.die(f"'{repo}' has no agent that can review")
    routine = fresh(reviewers[0])
    if routine is None:
        common.die("the reviewer is gone from the default branch")
    base = repositories.base_clone(repo, routine["url"])
    try:  # the reviewer runs the change's code, so a stranger's never reaches it
        pull = repositories.gh(base, f"repos/{{owner}}/{{repo}}/pulls/{args.pr}")
        kind = trust.pull_kind(pull, trust.policy_of(base))
    except common.GH_FAULTS as error:
        common.die(f"could not read whose pull request #{args.pr} is, so nothing ran: {common.first_line(error)}")
    if kind in trust.STRANGERS:
        common.die(f"pull request #{args.pr} {trust.STRANGERS[kind]}: the reviewer would run a stranger's code on this machine. "
            "Read it on GitHub. To take it, push its commits to a branch of this repository yourself")
    if pause.why(repo):
        common.die(f"pulsar itself stopped {repo}, so nothing starts: {pause.why(repo)}")
    routine = dict(routine, target=session.usual_target(repo, routine["agent"], (pull.get("base") or {}).get("ref")), asked_for=args.pr)
    meta = session.run_alone(routine, even_paused=True,
                     extra_prompt=f"Review pull request #{args.pr} and no other. Take no other work in this session.")
    print(f"{routine['id']}: {meta['outcome']}" + (f"\n{meta['summary']}" if meta.get("summary") else ""))
    page.publish_state(repo)
    sys.exit(0 if meta["outcome"] == "success" else 1)
