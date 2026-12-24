"""`pulsar list`, `status`, `pause` and `resume`."""
import json
import tomllib

from . import common, history, lines, local_settings, pause, repositories, reviews, routines, settings, stopping, terminal, trust
from .bridge import inbox, load, page
from .jobs import commands as jobs


def cmd_list(_args):
    for routine in routines.all_routines():
        rid = routine["id"]
        last = history.last_meta(rid)
        last_text = f"{last['outcome']} at {last['started']}" if last else "never ran"
        state = "on " if routine.get("enabled", True) and routine.get("schedule") else "off"
        if pause.on(routine["repo"]):
            state = "pau"
        print(f"{state} {rid:30} {routine.get('schedule') or '(manual)':32} last: {last_text}")


SHARED = [f".skills/pulsar/{name}" for name in ("config.toml", "RULES.md", "STANDARDS.md", "notes")]  # what of a repository binds agents


def settings_in(path, text):
    """The settings of one file under .skills/pulsar/ as {name: value}; a file of words is the one entry "text"."""
    if text is None:
        return {}
    flat = {}

    def walk(table, prefix):
        for key, value in table.items():
            walk(value, f"{prefix}{key}.") if isinstance(value, dict) else flat.update({prefix + key: value})
    try:
        walk(tomllib.loads(text) if path.endswith(".toml") else {"text": text}, "")
    except tomllib.TOMLDecodeError:
        return {"text": text}
    return flat


def waiting_settings(base, pulls, policy):
    """[(pull, [line])] for the open pull requests of trusted people that change a setting that
    everybody's agents share: what each changes against its own start, where the default branch differs still."""
    main, out = f"refs/remotes/origin/{repositories.default_branch(base)}", []

    def at(ref, path):
        shown = repositories.git_try(base, "show", f"{ref}:{path}")
        return settings_in(path, shown.stdout if shown.returncode == 0 else None)
    for pull in pulls:
        if trust.pull_kind(pull, policy) in trust.STRANGERS:
            continue
        head = pull["head"]["sha"]
        start = repositories.git_try(base, "merge-base", main, head).stdout.strip()
        if not start:
            continue
        lines = []
        for path in repositories.git_try(base, "diff", "--name-only", start, head, "--", *SHARED).stdout.splitlines():
            before, after, live = at(start, path), at(head, path), at(main, path)
            short = path.removeprefix(".skills/pulsar/")
            for key in sorted(before.keys() | after.keys()):
                old, new = live.get(key), after.get(key)
                if before.get(key) == new or old == new:
                    continue
                lines.append(f"{short}: its text" if key == "text" else
                             f"{short}: {key} {'(not set)' if old is None else json.dumps(old, default=str)} -> {'(not set)' if new is None else json.dumps(new, default=str)}")
        if lines:
            out.append((pull, lines))
    return out


def print_waiting(repo, url, base):
    """How many tasks wait for each line, and those with a mark that no constellation here takes."""
    there = {line["mark"]: line["name"] for line in lines.all_lines(repo)}
    if not there:
        return
    try:
        found = lines.waiting(repo, url, base)
    except (*common.GH_FAULTS, SystemExit) as error:
        print(f"\nthe tasks of each line: not read, {common.first_line(error)}")
        return
    print("\nready tasks: " + ", ".join(f"{found.get(mark, 0)} for {name}" for mark, name in there.items()))
    for mark in sorted(found.keys() - {line["mark"] for line in lines.all_lines(repo, on=True)} - {""}):
        print(f"{found[mark]} with the label {mark} wait: no constellation that is on takes them")


def cmd_status(args):
    """What the agents run with now. A setting on a branch does nothing until it is merged, and
    nothing else says so."""
    repo = args.repo or routines.repo_here()
    routines_here = routines.all_routines(repo)
    if not routines_here:
        common.die(f"no routines for '{repo}'")
    base = repositories.base_clone(repo, routines_here[0]["url"])
    print(f"{repo}: {'paused' if pause.on(repo) else 'not paused'}. Your team, with the settings of `{repositories.default_branch(base)}`:")
    for routine in routines_here:
        if not routine.get("constellation"):
            continue
        last = history.last_meta(routine["id"])
        print(f"\n{routine['constellation']}: {'on' if routine.get('enabled', True) else 'off'}, {routine.get('schedule') or 'started by hand'}"
              + f", {routine.get('runs', 1)} run(s), {routine.get('max_rounds', 1)} round(s)"
              + (f", last {last['outcome']} at {last['started']}" if last else ", never ran"))
        if routine.get("lines"):
            print("  " + "; ".join(f"{line['name']}: {', '.join(line['agents'])}" + (f", for tasks with the label {line['mark']}" if line["mark"] else "") for line in routine["lines"])
                  + ". Only a line with a ready task runs")
        for step in routines.members(routine):
            agent = routines.in_constellation(step, routine["constellation"])
            print(f"  {agent['agent'] + (':' + agent['method'] if agent.get('method') else ''):24} {agent.get('model') or 'default model'}, effort {agent.get('effort') or 'default'}, "
                  f"{agent.get('max_minutes')} min, {agent.get('max_tasks')} task(s)")
        if active := history.active_now(routine):
            plan = stopping.words(routine["id"], active)
            print(f"  at work: {active.get('agent') or 'it starts'}" + (f". {routine['constellation']} {plan}" if plan else ""))
    print_waiting(repo, routines_here[0]["url"], base)
    changed = [f"  {s['setting']}: {json.dumps(s['value'], ensure_ascii=False)} (else: "
               f"{json.dumps(s['repository'], ensure_ascii=False)})" for s in settings.settings_list(repo) if s["from"] != "repository"]
    if changed:
        print(f"\nset on this machine only, in {local_settings.local_file(repo)}:\n" + "\n".join(changed))
    changed = load(page.live_file(), {}).get("said")
    if changed:  # a page that somebody changed does not say it itself
        print(f"\n{changed}")
    asked = inbox.last_requests(repo)
    if asked:
        print(f"\nthe last requests from the control page (all: {inbox.log_file(repo)}):\n" + "\n".join(f"  {line}" for line in asked))
    try:
        waiting = waiting_settings(base, trust.gh_all(base, "repos/{owner}/{repo}/pulls?state=open"), reviews.pull_policy(base))
    except (RuntimeError, ValueError, KeyError, OSError) as error:
        print(f"\nopen pull requests: not read, {common.first_line(error)}")
        return
    if not waiting:
        print("\nno setting waits in an open pull request")
    for pull, changes in waiting:
        print(f"\nnot in use yet, #{pull['number']} is not merged: {common.plain_line(pull['title'])[:60]}  {pull.get('html_url', '')}")
        for line in changes:
            print(f"  {line}")


def cmd_pause(args):
    repo = pause.known(args.repo)
    if args.command == "pause":
        pause.put(repo)
    elif why := pause.lift(repo, person=terminal.at_terminal()):
        common.die(f"pulsar itself stopped {repo}: {why}")
    print("\n".join(filter(None, [f"{repo}: {args.command}d", jobs.going_on(repo) if args.command == "pause" else ""])))
