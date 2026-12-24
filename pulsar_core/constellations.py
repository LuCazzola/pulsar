"""`pulsar constellation` and `pulsar agent`: a constellation of this machine alone, and what is wrong with an
agent's file."""
import os
import re
import sys
from pathlib import Path

from . import common, files, github_app, history, local_settings, repositories, routines, settings, sync
from .connectors import ConnectorError


def constellations_removed(repo):
    """The repository's constellations that this machine leaves out."""
    return sorted(name for name, table in local_settings.local_settings(repo)["constellations"].items() if table.get("removed"))


def without_table(text, table):
    """`text` without `[table]` and the tables under it."""
    out, inside = [], False
    for line in text.splitlines():
        head = re.match(r"\s*\[([^\[\]]+)\]", line)
        if head:
            inside = head[1] == table or head[1].startswith(table + ".")
        if not inside:
            out.append(line)
    return "\n".join(out).rstrip() + "\n"


def change_constellations(repo, action, name, agents=(), description="", schedule=""):
    """Add, change, remove or bring back a constellation on this machine only: no commit, and no other computer changes.
    It can only put the repository's agents in an order. What an agent may do stays in the repository."""
    if os.environ.get("PULSAR_CAN"):
        common.die("constellations are the owner's; an agent session changes none")
    if action == "add" and not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,39}", name):
        common.die("a name has small letters, digits and `-`, 40 at most")
    held = routines.pass_lock(f"{repo}.settings", wait=True)  # one change at a time
    try:
        routines_here = {r["id"]: r for r in routines.all_routines(repo)}
        if not routines_here:
            common.die(f"no routines for '{repo}'")
        table, path, rid = f"constellations.{name}", local_settings.local_file(repo), f"{repo}-{name}"
        there, own = routines_here.get(rid, {}), local_settings.local_settings(repo)["constellations"].get(name, {})
        before = path.read_text() if path.is_file() else ""
        changes = {}
        if action == "add":
            if there or own.get("removed") or routines.routine_path(rid).exists():
                common.die(f"'{name}' was removed here: bring it back, or choose another name" if own.get("removed") else f"the name '{name}' is taken")
        if action in ("add", "agents"):
            unknown = [a for a in agents if "agent" not in routines_here.get(f"{repo}-{common.slug(a)}", {})]
            if unknown:
                common.die(f"there is no agent '{unknown[0]}' in this repository")
            if action == "agents" and not there.get("constellation"):
                common.die(f"there is no constellation '{name}' here")
            if not agents and not there.get("changed"):
                common.die(f"'{name}' has the repository's own agents" if there and not there.get("own") else "name one agent or more")
            changes = {"order": list(agents), **({"description": description, "schedule": schedule} if action == "add" else {})}
            if not agents:
                changes = {"order": None}
            problem = next(filter(None, (local_settings.local_problem(local_settings.MADE_KEYS + local_settings.CONSTELLATION_KEYS, k, v) for k, v in changes.items() if v is not None)), "")
            if problem:
                common.die(problem)
        elif action == "remove":
            if not there.get("constellation") and "order" not in own:
                common.die(f"there is no constellation '{name}' here")
            if there and history.active_now(there):
                common.die(f"'{name}' runs now: stop it first")
            changes = {"removed": True} if there and not there.get("own") else {}
        elif not own.get("removed"):
            common.die(f"'{name}' was not removed here")
        else:
            changes = {"removed": None}
        if changes:
            for key, value in reversed(changes.items()):
                settings.change_local(repo, table, key, value)
        else:
            files.write_whole(path, without_table(before, table))
        try:
            sync.sync_repo(repo, next(iter(routines_here.values()))["url"])
            if routines.routine_path(rid).exists() == (action == "remove"):
                common.die("the repository changed meanwhile: look again")
        except (SystemExit, ConnectorError) as stop:
            files.write_whole(path, before) if before else path.unlink(missing_ok=True)
            common.die(f"nothing changed: {str(getattr(stop, 'code', stop)).removeprefix('pulsar: ')}")
    finally:
        held.close()


def agent_problems(path):
    """What is wrong with an agent's file, before it is merged: after that, it would stop every timer."""
    path = Path(path)
    meta, body = repositories.parse_agent(path.read_text())
    root, body = path.resolve().parent.parent, " ".join(body.split())
    first, whole = re.split(r"(?<=[.!?])\s", body, maxsplit=1)[0], ("name", "can", "model", "effort", "max_minutes", "max_tasks")
    methods = [p.stem for p in (root / "methods").glob("*.md")]
    out = [f"`{key}` is missing" for key in whole if not meta.get(key)]
    out += [f"`{key}` is no setting of an agent" for key in meta if key not in whole + ("harness", "method", "schedule")]
    if meta.get("name") and (not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,40}", meta["name"]) or meta["name"] != path.stem):
        out.append(f"`name` has small letters, digits and `-`, and is the name of the file: {path.stem}")
    if (root / "constellations" / f"{path.stem}.toml").exists():
        out.append(f"a constellation has the name '{path.stem}' already")
    if meta.get("can") and meta["can"] not in github_app.ROLES:
        out.append(f"`can` is one of {', '.join(github_app.ROLES)}, not '{meta['can']}'")
    for key in local_settings.AGENT_KEYS:
        value = meta.get(key)
        if value:
            out.append(local_settings.local_problem(local_settings.AGENT_KEYS, key, int(value) if key.startswith("max_") and value.isdigit() else value))
    if meta.get("method") and meta["method"] not in methods:
        out.append(f"there is no method '{meta['method']}', only {', '.join(sorted(methods)) or 'none'}")
    if not first.startswith("You ") or len(first.split()) > 20:
        out.append("its text starts with its job: \"You …\", one sentence of 20 words at most")
    if len(body.split()) < 40:
        out.append("its text also says what it takes first, what one task is, and when a task is done")
    return [line for line in out if line]


def cmd_agent(args):
    if not Path(args.file).is_file():
        common.die(f"there is no file {args.file}")
    problems = agent_problems(args.file)
    print("\n".join(f"- {p}" for p in problems) if problems else "the agent's file is complete")
    sys.exit(1 if problems else 0)


def cmd_constellation(args):
    change_constellations(args.repo or routines.repo_here(), args.action, args.name, getattr(args, "agents", ()), getattr(args, "description", ""), getattr(args, "schedule", ""))
    print({"add": f"{args.name} is there, on this machine only", "remove": f"{args.name} is removed on this machine",
           "agents": f"{args.name} runs {', '.join(getattr(args, 'agents', ())) or 'the agents of the repository'}, from its next pass", "back": f"{args.name} is back"}[args.action])
