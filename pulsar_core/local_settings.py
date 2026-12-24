"""What `~/.config/pulsar/<repo>.toml` may change for one project on this computer, how it is put over the
agents and constellations of the team, and how a line of it is written."""
import json
import re
import tomllib

from . import common, connectors, files, names


def check_schedule(schedule):
    problem = connectors.timer().schedule_problem(schedule)
    if problem:
        common.die(problem)


# What the file may change. Every rule that keeps the agents safe (review, protected paths, sandbox, trusted
# people) is the repository's: it changes through a pull request that people can see. What an agent is and may
# do stands in its own file (`team.py`).
# [agents.<name>] holds everywhere; [constellations.<name>.agents.<name>] in that constellation only, and wins.
AGENT_KEYS = ("harness", "model", "effort", "method", "max_minutes", "max_tasks", "max_tries")
CONSTELLATION_KEYS = ("schedule", "enabled", "max_rounds", "runs", "prefer")
# What `pulsar constellation` writes there, never `pulsar set`: `order`, the agents of a constellation that
# this machine alone has or runs with other agents than its file says, and `removed`, for one that this project leaves out.
MADE_KEYS = ("order", "description", "removed")


def local_file(repo):
    return common.SECRETS / f"{repo}.toml"


def own_folder(repo):
    """What the person has for this project alone. A repository with the name of a folder that is for all projects gets another one."""
    return common.SECRETS / (f"{repo}.project" if repo in ("agents", "constellations", "methods") else repo)


def local_settings(repo):
    """{"agents": {name: {key: value}}, "constellations": {name: {key: value, "agents": {...}}}} of
    this machine's file. A key it may not hold, or a wrong value, stops here: a setting that is
    silently ignored misleads."""
    path = local_file(repo)
    if not path.is_file():
        return {"agents": {}, "constellations": {}}
    try:
        given = tomllib.loads(path.read_text())
    except tomllib.TOMLDecodeError as error:
        common.die(f"{path} is not valid TOML: {error}")

    def tables(where, found):
        if not isinstance(found, dict) or not all(isinstance(t, dict) for t in found.values()):
            common.die(f"{path}: `{where}` holds one table for each name, such as [{where}.<name>]")
        return {common.slug(name): table for name, table in found.items()}

    def check(where, keys, table):
        for key, value in table.items():
            problem = local_problem(keys, key, value)
            if problem:
                common.die(f"{path}: [{where}] {problem}")
    for kind in given:
        if kind not in ("agents", "constellations"):
            common.die(f"{path}: `{kind}` cannot be set on one machine. It holds [agents.<name>] and [constellations.<name>] only; "
                "any other setting is the repository's, in .skills/pulsar/config.toml")
    out = {kind: tables(kind, given.get(kind, {})) for kind in ("agents", "constellations")}
    for name in [n for n in out["constellations"] if n in names.NEW]:  # the old name of one that has only the new one here
        old = out["constellations"][name]
        if "order" not in old and not any((folder / "constellations" / f"{name}.toml").is_file() for folder in (common.SECRETS, own_folder(repo))):
            out["constellations"][names.NEW[name]] = {**old, **out["constellations"].get(names.NEW[name], {})}
            del out["constellations"][name]
    for name, table in out["agents"].items():
        check(f"agents.{name}", AGENT_KEYS, table)
    for name, table in out["constellations"].items():
        check(f"constellations.{name}", CONSTELLATION_KEYS + MADE_KEYS, {k: v for k, v in table.items() if k != "agents"})
        table["agents"] = tables(f"constellations.{name}.agents", table.get("agents", {}))
        for agent, own in table["agents"].items():
            check(f"constellations.{name}.agents.{agent}", AGENT_KEYS, own)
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
    path = local_file(repo)
    before = path.read_text() if path.is_file() else ""
    files.write_whole(path, edit_toml(before or "# Settings of pulsar for this machine only. `pulsar set` writes them; by hand is fine too.\n", table, key, value))
    return before


def typed(key, text):
    """A setting out of an agent's file as this file has it: a limit is a number."""
    return int(text) if key.startswith("max_") and text.isdecimal() else text


def local_problem(keys, key, value):
    if key not in keys:
        return f"`{key}` cannot be set on one machine, only {', '.join(keys)}"
    if key in ("max_minutes", "max_tasks", "max_tries", "max_rounds", "runs"):
        good, what = type(value) is int and value >= 1, "a whole number, 1 or more"
    elif key in ("enabled", "removed"):
        good, what = type(value) is bool, "true or false"
    elif key == "order":
        good, what = isinstance(value, list) and value and all(isinstance(v, str) for v in value) and len(set(value)) == len(value), "a list of agents, each one once"
    elif key == "prefer":
        good, what = isinstance(value, list) and all(isinstance(v, str) for v in value), "a list of milestone titles"
    elif key == "effort":
        efforts = list(dict.fromkeys(e for a in connectors.AGENTS.values() for e in a.efforts()))
        good, what = value in efforts, "one of " + ", ".join(efforts)
    elif key == "harness":
        good, what = value in connectors.AGENTS, "one of " + ", ".join(connectors.AGENTS)
    elif key == "method":
        good, what = isinstance(value, str) and re.fullmatch(r"[A-Za-z0-9][\w-]*", value), "the name of a method, such as lion"
    elif key == "model":
        good, what = isinstance(value, str) and re.fullmatch(r"[A-Za-z0-9][\w.:/\[\]-]*", value), "a model's name, such as opus"
    else:
        good, what = isinstance(value, str), 'text, such as "Mon..Fri 01:00", or "" to start it by hand only'
    return "" if good else f"`{key}` is {what}, not {json.dumps(value, default=str)}"


def apply_local(repo, wanted, zoned, methods):
    """Put this machine's settings over those of the files, and keep the files' value of each
    in `local`. What an agent has in one constellation only is put on at each session (`in_constellation`)."""
    given, prefix = local_settings(repo), f"{repo}-"

    def known(name, kind):
        routine = wanted.get(prefix + name)
        if routine is not None and kind in routine:
            return routine
        print(f"note: {local_file(repo)} sets the {kind} '{name}', and there is none of that name")
        return None

    def check_method(table):
        if table.get("method", methods[0] if methods else "") not in methods and "method" in table:
            common.die(f"there is no method '{table['method']}', only {', '.join(methods) or 'none'}")
    for name, table in given["agents"].items():
        check_method(table)
        put_over(known(name, "agent"), table)
    for name, table in given["constellations"].items():
        made = {key: table.pop(key) for key in MADE_KEYS if key in table}
        if made.get("removed") or "order" in made and prefix + name not in wanted:
            continue
        routine = known(name, "constellation")
        for agent, own in table.pop("agents").items():
            check_method(own)
            if routine and agent not in [common.slug(m.split(":")[0]) for m in routine["agents"]]:
                print(f"note: {local_file(repo)} sets '{agent}' for '{name}', which does not run it")
        if table.get("schedule"):
            table["schedule"] = zoned(table["schedule"])
            check_schedule(table["schedule"])
        if routine and "max_rounds" in table and not routine["loop"] and not routine.get("lines"):
            print(f"note: {name}.max_rounds has no effect: the constellation has no `loop` and no `[branches]`")
            del table["max_rounds"]
        put_over(routine, table)


def put_over(routine, table):
    if routine is not None and table:
        routine["local"] = {key: routine.get(key, True if key == "enabled" else "") for key in table}
        routine.update(table)
