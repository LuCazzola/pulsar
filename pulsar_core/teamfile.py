"""`pulsar team save|take`: a person's own agents, constellations and methods in one file, for a colleague.

The file is data. It names no path, no command and no address, and an agent in it has one of pulsar's own roles.
Taking one shows all of it first, and only a person at a terminal can say yes."""
import json
import os
import re
import tomllib
from pathlib import Path

from . import common, constellations, files, lines, local_settings, names, repositories, routines, sync, team, terminal

FORM = 1
MOST = 500_000  # bytes of one file
AGENT_KEYS = ("can", *local_settings.AGENT_KEYS, "text")
CONSTELLATION_KEYS = {"description": str, "agents": list, "loop": list, "first": list, "branches": dict, "max_rounds": int, "runs": int, "usual_schedule": str}
NAME = re.compile(r"[a-z0-9][a-z0-9-]{0,39}")
RIGHTS = {"code": "writes code on branches of its own, and merges nothing", "plan": "writes issues and labels, and no code",
          "review": "decides whether a pull request merges, and writes no code",
          "research": "writes code on branches of its own, starts jobs, answers open questions, and opens no pull request",
          "challenge": "writes its points on a result, once for each question, and nothing else"}


def team_of(repo):
    """What this person runs with in `repo` and the program does not bring, with the settings of `<repo>.toml` in it."""
    mine, here = local_settings.local_settings(repo), team.program()
    usual = {name: repositories.parse_agent(path.read_text()) for path in (here / "agents").glob("*.md") for name in [path.stem]}
    out = {"pulsar_team": FORM, "agents": {}, "constellations": {}, "methods": {}}
    for name, (meta, text) in team.agents(repo).items():
        meta = {k: str(v) for k, v in {**meta, **mine["agents"].get(name, {})}.items()}
        if (meta, text) != usual.get(name):
            out["agents"][name] = {**team.DEFAULTS, **{k: v for k, v in meta.items() if k in AGENT_KEYS}, "text": text.strip()}
    kept = lambda spec: {k: v for k, v in spec.items() if k in CONSTELLATION_KEYS and v not in ("", [])}  # noqa: E731
    for name, spec in team.constellations(repo).items():
        own = mine["constellations"].get(name, {})
        if own.get("removed"):
            continue
        spec = {**spec, **{k: v for k, v in own.items() if k != "agents"}, "usual_schedule": own.get("schedule", spec.get("schedule", spec.get("usual_schedule", "")))}
        if own.get("order") and spec.get("branches"):
            spec["first"], kept_lines = lines.reorder(*lines.of(spec), own["order"])
            spec["branches"] = {line["name"]: {k: line[k] for k in ("mark", "agents") if line[k]} for line in kept_lines}
        elif own.get("order"):
            spec["agents"] = own["order"]
            spec["loop"] = [a for a in spec.get("loop", []) if a in own["order"]]
        theirs = here / "constellations" / f"{name}.toml"
        if not theirs.is_file() or kept(spec) != kept(tomllib.loads(theirs.read_text())):
            out["constellations"][name] = kept(spec)
    out["methods"] = {name: path.read_text() for name, path in team.files_of(repo, "methods").items() if not path.is_relative_to(here)}
    return out


def read(path):
    """The file as data, or the end of the command: nothing unknown is passed over."""
    if "://" in str(path) or not Path(path).is_file():
        common.die(f"{path} is no file here. Pulsar takes a team from a file only, never from an address")
    if Path(path).stat().st_size > MOST:
        common.die(f"{path} is larger than a team file can be")
    try:
        given = json.loads(Path(path).read_text())
    except ValueError as error:
        common.die(f"{path} is no team file: {error}")
    if problem := problem_of(given):
        common.die(f"{path} is not taken, and nothing changed: {common.plain_line(problem)}")
    return given


def problem_of(given):
    parts = ("agents", "constellations", "methods")
    if not isinstance(given, dict) or given.get("pulsar_team") != FORM or set(given) - {"pulsar_team", *parts}:
        return f"it is no team file of form {FORM}, or it holds something else too"
    if not all(isinstance(given.get(part, {}), dict) for part in parts):
        return "each part holds one entry for each name"
    agents, wanted, methods = (given.get(part, {}) for part in parts)
    for name in [*agents, *wanted, *methods]:
        if not NAME.fullmatch(name):
            return f"'{name}' is no name: small letters, digits and `-`, 40 at most"
    for name, text in methods.items():
        if not isinstance(text, str):
            return f"the method '{name}' is no text"
    known = {*methods, *(p.stem for p in (team.program() / "methods").glob("*.md"))}
    for name, agent in agents.items():
        if not isinstance(agent, dict) or set(agent) - set(AGENT_KEYS) or not all(isinstance(v, str) for v in agent.values()) or not agent.get("text", "").strip():
            return f"the agent '{name}' holds a text, and settings out of {', '.join(AGENT_KEYS[:-1])}"
        meta = dict({k: v for k, v in agent.items() if k != "text"}, name=name)
        if problems := constellations.setting_problems(name, meta, known) or ([] if repositories.parse_agent(agent_file(name, agent))[0] == meta else ["a setting has more than one line"]):
            return f"the agent '{name}': {problems[0]}"
    names = {*agents, *(p.stem for p in (team.program() / "agents").glob("*.md"))}
    for name, spec in wanted.items():
        if not isinstance(spec, dict) or not all(type(v) is CONSTELLATION_KEYS.get(k) for k, v in spec.items()):
            return f"the constellation '{name}' holds only {', '.join(CONSTELLATION_KEYS)}"
        if name in names:
            return f"'{name}' is an agent and a constellation"
        if problem := team.constellation_problem(spec, names, known):
            return f"the constellation '{name}': {problem}"
    return ""


def agent_file(name, agent):
    return "\n".join(["---", f"name: {name}", *(f"{k}: {v}" for k, v in agent.items() if k != "text"), "---", agent["text"].strip(), ""])


def constellation_file(spec):
    toml = lambda table: "".join(f"{key} = {json.dumps(value, ensure_ascii=False)}\n" for key, value in table.items())  # noqa: E731
    return toml({k: v for k, v in spec.items() if k != "branches"}) + "".join(f"\n[branches.{name}]\n{toml(line)}" for name, line in spec.get("branches", {}).items())


def in_plain_words(given):
    """All of it, for the person: what each agent may do, each setting that the file can hold, and every text that a session would read."""
    def said(value):
        if isinstance(value, dict):
            return "; ".join(f"[{key}] {said(inner)}" for key, inner in value.items())
        return ", ".join(map(str, value)) if isinstance(value, list) else value
    out = []
    for name, agent in given.get("agents", {}).items():
        out += [f"\nAgent {name}: it {RIGHTS[agent['can']]}.", *(f"  {key}: {agent[key]}" for key in AGENT_KEYS[:-1] if key in agent),
                "  Its text:", *(f"  | {line}" for line in agent["text"].splitlines())]
    for name, text in given.get("methods", {}).items():
        out += [f"\nMethod {name}:", *(f"  | {line}" for line in text.splitlines())]
    for name, spec in given.get("constellations", {}).items():
        out += [f"\nConstellation {name}: it starts by hand until you give it a time."]
        out += [f"  {key}: {said(spec[key])}" for key in CONSTELLATION_KEYS if key in spec]
    return "\n".join(common.plain_line(line) for line in out)


def timed(repo, name):
    """Whether a constellation of this name would start by itself in a project once it is taken: it has a time here."""
    same, own = {name, *names.others(name)}, local_settings.own_folder(repo) / "constellations" / f"{name}.toml"
    return not own.is_file() and (any(table.get("schedule") for n, table in local_settings.local_settings(repo)["constellations"].items() if n in same)
                                  or any(r.get("schedule") for r in routines.all_routines(repo) if r.get("constellation") in same))


def write(given):
    """Into the person's folder for all projects. A file that was there is kept beside the new one, as `.before`."""
    for kind, text_of in (("methods", lambda _, text: text), ("agents", agent_file), ("constellations", lambda _, spec: constellation_file(spec))):
        for name, value in given.get(kind, {}).items():
            path = common.SECRETS / kind / f"{name}{team.ENDS[kind]}"
            if path.is_file():
                path.replace(path.with_name(path.name + ".before"))
            files.write_whole(path, text_of(name, value))


def cmd_team(args):
    if os.environ.get("PULSAR_CAN"):
        common.die("the team is the owner's; an agent session neither saves nor takes one")
    if args.action == "save":
        found = team_of(args.repo or routines.repo_here())
        Path(args.file).write_text(json.dumps(found, indent=1, ensure_ascii=False) + "\n")
        print(f"{args.file} holds {', '.join(f'{len(found[kind])} {kind}' for kind in team.ENDS)}. Give it to a colleague: pulsar team take {Path(args.file).name}\n"
              "It holds your own texts: read it before you share it. The words of a project for an agent stay in the project")
        return
    given = read(args.file)
    if not terminal.at_terminal():
        common.die("`pulsar team take` asks you, so run it yourself in a terminal. No agent session and no script can say yes")
    print(f"This team is in {args.file}. All of it, for you to read:\n{in_plain_words(given)}\n")
    theirs = [f"{kind[:-1]} {name}" for kind in team.ENDS for name in given.get(kind, {}) if (common.SECRETS / kind / f"{name}{team.ENDS[kind]}").is_file() or (team.program() / kind / f"{name}{team.ENDS[kind]}").is_file()]
    if theirs:
        print(f"These take the place of the ones you have: {', '.join(theirs)}\n")
    projects = {r["repo"]: r["url"] for r in routines.all_routines()}
    off = [(repo, name) for repo in projects for name in given.get("constellations", {}) if timed(repo, name)]
    if off:
        print(f"You have a time for {', '.join(f'{name} in {repo}' for repo, name in off)}. The taken one is switched off there, so nothing starts before you switch it on\n")
    if not terminal.says_yes("Use this team, in all your projects?"):
        common.die("nothing changed")
    for repo, name in off:  # before the new files are there, so that no timer starts one meanwhile
        local_settings.change_local(repo, f"constellations.{name}", "enabled", False)
    write(given)
    for repo, url in projects.items():
        covered = [name for kind in team.ENDS for name in given.get(kind, {}) if (local_settings.own_folder(repo) / kind / f"{name}{team.ENDS[kind]}").is_file()]
        problem = sync.sync_quietly(repo, url)
        print(f"{repo}: {problem or 'taken'}" + (f". It keeps its own {', '.join(covered)}, from {team.place_of(local_settings.own_folder(repo))}" if covered else ""))
