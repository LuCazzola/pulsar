"""`pulsar set`: a setting changed for this machine alone."""
import contextlib
import json
import os
import re
import sys

from . import common, connectors, files, local_settings, offers, routines, sync
from .connectors import ConnectorError


def settings_list(repo):
    """Every setting that `pulsar set` can change: its value now, the repository's, and where the
    value is from ("repository", "agent" or "constellation", the last two on this machine)."""
    routines_here, out = routines.all_routines(repo), []
    given = local_settings.local_settings(repo)
    for routine in routines_here:
        if not routine.get("constellation"):
            continue
        name, before = common.slug(routine["constellation"]), routine.get("local", {})
        for key in local_settings.CONSTELLATION_KEYS:
            value = routine.get(key, True if key == "enabled" else None)
            out.append({"setting": f"{name}.{key}", "value": value, "repository": before.get(key, value),
                        "from": "constellation" if key in before else "repository"})
        for step in routines.members(routine):
            agent, now = common.slug(step["agent"]), routines.in_constellation(step, routine["constellation"])
            own = given["constellations"].get(name, {}).get("agents", {}).get(agent, {})
            for key in local_settings.AGENT_KEYS:
                source = "constellation" if key in own else "agent" if key in given["agents"].get(agent, {}) else "repository"
                theirs = step[key] if key == "method" and step.get("named_method") else step.get("local", {}).get(key, step.get(key))
                value = now.get(key)
                if key == "harness":  # an agent file without the key means the default one
                    value, theirs = value or connectors.DEFAULT_AGENT, theirs or connectors.DEFAULT_AGENT
                line = {"setting": f"{name}.{agent}.{key}", "value": value, "repository": theirs, "from": source}
                if line not in out:
                    out.append(line)
    return out


def edit_toml(text, table, key, value):
    """`text` with `key` of `[table]` set to `value`, or taken out for None. Other lines stay."""
    lines, start = text.splitlines(), None
    for i, line in enumerate(lines):
        if re.fullmatch(rf"\s*\[{re.escape(table)}\]\s*(#.*)?", line):
            start = i
    new = [] if value is None else [f"{key} = {json.dumps(value, ensure_ascii=False)}"]
    if start is None:
        return "\n".join(lines + ([""] if lines and lines[-1].strip() else []) + [f"[{table}]"] + new) + "\n" if new else text
    end = next((i for i in range(start + 1, len(lines)) if lines[i].lstrip().startswith("[")), len(lines))
    at = next((i for i in range(start + 1, end) if re.match(rf"\s*{re.escape(key)}\s*=", lines[i])), None)
    if at is None:
        lines[start + 1:start + 1] = new
    else:
        lines[at:at + 1] = new
    return "\n".join(lines) + "\n"


def change_local(repo, table, key, value):
    """Change one line of this machine's file. Returns the text it had."""
    path = local_settings.local_file(repo)
    before = path.read_text() if path.is_file() else ""
    files.write_whole(path, edit_toml(before or "# Settings of pulsar for this machine only. `pulsar set` writes them; by hand is fine too.\n", table, key, value))
    return before


def cmd_set(args):
    """A setting for this machine, with no commit: tried at once, and dropped as easily. With
    --json another program can call it: one JSON object on stdout, exit code 0 or 1."""
    if not args.json:
        return set_local(args)
    try:
        with contextlib.redirect_stdout(sys.stderr):
            answer = dict(ok=True, **set_local(args))
    except SystemExit as stop:
        answer = {"ok": False, "error": str(stop.code).removeprefix("pulsar: ")}
    print(json.dumps(answer, ensure_ascii=False))
    sys.exit(0 if answer["ok"] else 1)


def set_local(args):
    if os.environ.get("PULSAR_CAN"):
        common.die("settings are the owner's; an agent session changes none")
    if args.setting == "questions":
        return set_questions(args)
    repo = args.repo or routines.repo_here()
    routines_here = {r["id"]: r for r in routines.all_routines(repo)}
    if not routines_here:
        common.die(f"no routines for '{repo}'")
    if not args.setting:
        found = settings_list(repo)
        changed = [f"{s['setting']} = {json.dumps(s['value'], ensure_ascii=False)}  (the repository: "
                   f"{json.dumps(s['repository'], ensure_ascii=False)})" for s in found if s["from"] != "repository"]
        print("\n".join(changed) if changed else f"nothing is set on this machine; {repo} runs with the repository's settings")
        return {"repo": repo, "settings": found}
    name, *middle, key = args.setting.split(".")
    routine = routines_here.get(f"{repo}-{common.slug(name)}")
    names = lambda kind: ", ".join(sorted(common.slug(r[kind]) for r in routines_here.values() if r.get(kind)))  # noqa: E731
    if routine is None or len(middle) > 1:
        common.die(f"'{args.setting}' is no setting. Write <constellation>.<key>, <constellation>.<agent>.<key> or <agent>.<key>. "
            f"Constellations: {names('constellation')}. Agents: {names('agent')}")
    table, keys = (f"agents.{common.slug(name)}", local_settings.AGENT_KEYS) if "agent" in routine else (f"constellations.{common.slug(name)}", local_settings.CONSTELLATION_KEYS)
    if middle:
        if "agent" in routine or common.slug(middle[0]) not in [common.slug(m.split(":")[0]) for m in routine["agents"]]:
            common.die(f"'{name}' does not run an agent '{middle[0]}'" + ("" if "agent" in routine else
                f". It runs {', '.join(m.split(':')[0] for m in routine['agents'])}"))
        table, keys = f"{table}.agents.{common.slug(middle[0])}", local_settings.AGENT_KEYS
    if (args.value is None) != args.unset:
        common.die("give a value, or --unset for the repository's own")
    value = args.value
    if value is not None:
        if key == "prefer":
            value = [v.strip() for v in value.split(",") if v.strip()]
        elif key == "enabled":
            value = {"on": True, "true": True, "off": False, "false": False}.get(value.lower(), value)
        elif re.fullmatch(r"\d+", value):
            value = int(value)
    problem = local_settings.local_problem(keys, key, value) if value is not None or key not in keys else ""
    if problem:
        common.die(problem)
    held = routines.pass_lock(f"{repo}.settings", wait=True)  # one change at a time
    also = offers.harness_choice(repo, routines_here, common.slug(name), [common.slug(m) for m in middle], key, value) if keys is local_settings.AGENT_KEYS else {}
    before = change_local(repo, table, key, value)
    for other, new in also.items():
        change_local(repo, table, other, new)
    try:
        sync.sync_repo(repo, routine["url"])
    except (SystemExit, ConnectorError) as stop:
        files.write_whole(local_settings.local_file(repo), before) if before else local_settings.local_file(repo).unlink(missing_ok=True)
        common.die(f"nothing changed, {args.setting} stays as it was: {str(getattr(stop, 'code', stop)).removeprefix('pulsar: ')}")
    finally:
        held.close()
    setting = ".".join([common.slug(name), *map(common.slug, middle), key])
    if "agent" in routine:
        now = routines.load_routine(routine["id"])
        line = {"setting": setting, "value": now.get(key), "repository": now.get("local", {}).get(key, now.get(key)),
                "from": "agent" if key in now.get("local", {}) else "repository"}
        if key == "harness":
            line.update({k: line[k] or connectors.DEFAULT_AGENT for k in ("value", "repository")})
    else:
        line = next(s for s in settings_list(repo) if s["setting"] == setting)
    holds = "from the next session" if keys is local_settings.AGENT_KEYS else "from the next start" if key in ("schedule", "enabled", "runs") else "from the next pass"
    print(f"{setting} is {json.dumps(line['value'], ensure_ascii=False)}, "
          + ("the repository's value" if line["from"] == "repository" else "on this machine only") + f". It holds {holds}")
    for other, new in also.items():
        print(f"its {other} is now {json.dumps(new) if new else 'the repository' + chr(39) + 's'}: {line['value']} does not have the one it had")
    return {"repo": repo, **line, **({"also": also} if also else {})}


def set_questions(args):
    """Whether pulsar asks the person before two actions in the person's own sessions. It does not, by
    default. For this computer, all repositories. The guard reads the file; no agent session is bound by it."""
    wanted = "off" if args.unset else (args.value or "").lower()
    if wanted not in ("on", "off"):
        common.die("write `pulsar set questions on` or `pulsar set questions off`")
    if wanted == "on":
        (common.STATE / "no-questions").unlink(missing_ok=True)  # the mark that a guard from before 0.2.0 may look for
        files.write_whole(common.STATE / "questions", "Pulsar asks before two actions. `pulsar set questions off` ends it.\n")
    else:
        (common.STATE / "questions").unlink(missing_ok=True)
    print("in a session that you start, pulsar " + ("asks before an edit of its own files and before `pulsar approve`" if wanted == "on" else "asks nothing"))
    return {"setting": "questions", "value": wanted}
