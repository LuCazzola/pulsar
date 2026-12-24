"""Where an agent, a constellation, a method or a text of pulsar comes from: never from a repository.

Three folders of this computer have them, and the nearest one wins: the person's for one project
(`~/.config/pulsar/<repo>/`), the person's for all projects (`~/.config/pulsar/`), and the program's own. So
nobody who can merge into a repository changes who runs here, with which model, rights or text. A repository
only adds words for an agent, `.skills/pulsar/notes/<agent>.md`: text, and no setting."""
import tomllib
from pathlib import Path

from . import common, consent, lines, local_settings, names, repositories

ENDS = {"agents": ".md", "constellations": ".toml", "methods": ".md"}
DEFAULTS = {"can": "code", "max_minutes": "120", "max_tasks": "1"}  # of an agent whose file does not say it
NOTES = f"{consent.OWN}notes/"
NOTES_MOST = 20_000  # signs of a project's words for one agent


def program():
    return common.ROOT / "templates/pulsar"


def guard_file():
    """The guard of every session. It has one place, so no person and no repository gives another."""
    return program() / "hooks/guard.py"


def files_of(repo, kind):
    """Name -> file of each agent, constellation or method. A name counts as pulsar writes it."""
    found = {}
    for folder in (program(), common.SECRETS, local_settings.own_folder(repo)):
        here = {}
        for path in sorted((folder / kind).glob(f"*{ENDS[kind]}")):
            if (other := here.setdefault(common.slug(path.stem), path)) != path:
                common.die(f"{other} and {path} are one name to pulsar: rename one of them")
        if kind == "constellations":  # one that a person has under its old name is not there a second time
            found = {name: path for name, path in found.items() if not set(names.others(name)) & here.keys()}
        found.update(here)
    return dict(sorted(found.items()))


def text_file(repo, name):
    """PROTOCOL.md, RECORD.md or WRITING.md. A person who changed one keeps it for that project."""
    mine = local_settings.own_folder(repo) / name
    return mine if mine.is_file() else program() / name


def agents(repo):
    """Name -> (settings, text) of each agent."""
    return {name: repositories.parse_agent(path.read_text()) for name, path in files_of(repo, "agents").items()}


def constellations(repo):
    """Name -> its table."""
    out = {}
    for name, path in files_of(repo, "constellations").items():
        try:
            out[name] = tomllib.loads(path.read_text())
        except tomllib.TOMLDecodeError as error:
            common.die(f"{path} is not valid TOML: {error}")
    return out


def constellation_problem(spec, known, methods, taken=()):
    """What is wrong with the table of a constellation, or "". `known`: the names of the agents there are. `taken`: labels
    of the repository that are no mark."""
    if wrong := lines.problem(spec, taken):
        return wrong
    members, known = lines.everyone(*lines.of(spec)), {common.slug(name) for name in known}
    if not members or not all(isinstance(m, str) for m in members):
        return "`agents` is empty"
    if unknown := [m.split(":")[0] for m in members if common.slug(m.split(":")[0]) not in known]:
        return f"there is no agent '{unknown[0]}'"
    if unknown := [m for m in members if ":" in m and m.split(":")[1] not in methods]:
        return f"there is no method '{unknown[0].split(':')[1]}' for `{unknown[0]}`, only {', '.join(sorted(methods)) or 'none'}"
    # A loop: agents of this constellation that run again, round after round, while one of them
    # still finds work. It is what lets a builder answer its reviewer in the same pass.
    loop, plain = spec.get("loop", []), [m.split(":")[0] for m in members]
    if loop and not any(plain[i:i + len(loop)] == loop for i in range(len(plain))):
        return "`loop` must name agents of `agents`, next to each other and in the same order"
    if int(spec.get("runs", 1)) < 1:
        return "`runs` must be 1 or more"
    return ""


def notes_for(repo, agent, base, commit):
    """What this project adds for one agent: the repository's words at the accepted commit. Until the repository
    has them, those that this computer took over from its old agent file (`crossing.py`)."""
    text = consent.show(base, commit, f"{NOTES}{common.slug(agent)}.md")
    mine = local_settings.own_folder(repo) / "notes" / f"{common.slug(agent)}.md"
    if text is None and mine.is_file():
        text = mine.read_text()
    return (text or "").strip()[:NOTES_MOST]


def place_of(path):
    """A file as a message names it."""
    home = str(Path.home())
    return f"~{str(path)[len(home):]}" if str(path).startswith(home + "/") else str(path)
