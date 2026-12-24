"""The way over from a repository that holds the agents, their constellations and their texts, as before 0.3.19.

Once for each repository on this computer, before anything starts with the new version. The settings that this
computer accepted go to the person's files for that project, so the same agents run, at the same times, with the
same models. Nobody was ever asked about the TEXTS. One that pulsar did not write waits for the person's yes
(`pulsar accept`). Until then the program's own text runs, and an agent that has none does not start.
It reads the accepted commit, never a later one. The repository's files stay as they are."""
import hashlib
import json

from . import common, consent, files, local_settings, repositories, team
from .bridge import load, trouble

SINCE = "0.3.19"  # the first version whose team is the person's
KEY, WAITS = "team-taken", "texts-wait"
TEXTS = ("PROTOCOL.md", "RECORD.md", "WRITING.md")
OLD_FILES, OLD_FOLDERS = (*TEXTS, "SHOW.md"), ("hooks", "agents", "constellations", "methods")  # what a repository does not have any more
BUILDER = "notes/builder.md"
SHOW = "SHOW.md"  # which results deserve a picture: a project's words for its builder now


def done_file(repo):
    return common.STATE / "setup" / f"{repo}.team.json"


def left(repo):
    """What the way over noted: `waits`, file -> text without a yes, and `notes`, file -> hash of each note that came from the repository."""
    return {"waits": {}, "notes": {}, **load(done_file(repo), {})}


def shipped():
    """What earlier versions wrote in a repository, by hash (templates.lock.json)."""
    return json.loads((common.ROOT / "templates.lock.json").read_text())


def mark(text):
    return hashlib.sha256(text.encode(errors="surrogateescape")).hexdigest()[:16]


def untouched(name, text):
    """Whether a text is as some version of pulsar wrote it, this one too."""
    now = team.program() / name
    return mark(text) in shipped()["files"].get(name, []) or now.is_file() and now.read_text() == text


def once(repo, base, give_up=False):
    """Take the team over when that was not done yet. It dies when the accepted files cannot be read: a team of
    the program would then run in place of the person's. `give_up`: the person said that this may be (`pulsar accept`)."""
    if done_file(repo).exists():
        return
    lock = common.lock_of(f"{repo}.crossing.lock", True)
    try:
        if not done_file(repo).exists():
            waits = {}
            try:
                told, waits = take_over(repo, base)
            except consent.Unknown as error:
                if not give_up:
                    common.die(f"the agents that this computer accepted for {repo} cannot be read: {error}. Nothing starts and nothing changed. "
                               "To go on with pulsar's own agents, run in a terminal: pulsar accept")
                told = f"The agents that you had for {repo} could not be read ({error}). Pulsar's own run now"
            files.write_whole(done_file(repo), json.dumps({"taken": told, "waits": waits}) + "\n")
            if told:
                trouble.note(repo, KEY, told, consent.NOTE_DAYS)
                print(told)
            if waits:
                said = (f"{repo} has texts that pulsar did not write, and nobody here said yes to them: {', '.join(waits)}. "
                        "Pulsar's own run until then, and an agent that has only such a text does not start. Read them in a terminal: pulsar accept")
                trouble.note(repo, WAITS, said)
                print(said)
    finally:
        lock.close()


def accepted_commit(repo, base):
    """The commit whose agents this computer ran with, or None: a setup of today accepts no agent of a repository, and
    so writes no such line."""
    before = consent.kept(repo)
    if before is None:
        return consent.head_of(base) if consent.lived_here(repo) else None
    return before.get("agents_at") or (before["commit"] if any(name.startswith(("agent ", "constellation ")) for name in before["settings"]) else None)


def take_over(repo, base):
    """(what was taken, in one line, or "" when there was nothing; the texts that wait for a yes)."""
    commit = accepted_commit(repo, base)
    if not commit:
        return "", {}
    if consent.git(base, "cat-file", "-e", f"{commit}^{{commit}}").returncode != 0:
        raise consent.Unknown(f"commit {commit[:10]} is not on this computer")
    listed = consent.paths_in(base, commit)
    consent.refuse_links(listed)
    old = {path.removeprefix(consent.OWN): consent.show(base, commit, path) or "" for _, path in listed if path.startswith(consent.OWN)}
    if not any(name.startswith("agents/") for name in old):
        return "", {}
    own, took, waits = local_settings.own_folder(repo), [], {}
    for name, text in old.items():
        kind, _, file = name.partition("/")
        if kind == "agents" and file.endswith(".md"):
            took += agent(repo, common.slug(file[:-3]), text, waits)
        elif kind == "constellations" and file.endswith(".toml"):  # each one: its file also says when it runs here
            put(own / name, text)
        elif (kind == "methods" and file.endswith(".md") or name in TEXTS) and not untouched(name, text):
            waits[name] = text
    if SHOW in old and not untouched(SHOW, old[SHOW]):
        waits[BUILDER] = "\n\n".join(filter(None, [waits.get(BUILDER, "").strip(), "Which results deserve a picture:\n\n" + old[SHOW].strip()])) + "\n"
    ran = {common.slug(name.partition("/")[2][:-5]) for name in old if name.startswith("constellations/")}
    given = local_settings.local_settings(repo)["constellations"]
    for name in team.files_of(repo, "constellations"):
        if name not in ran and name not in given:  # new in the program: there to bring back, and not running by itself
            local_settings.change_local(repo, f"constellations.{name}", "removed", True)
    return (f"Your team for {repo} is in {team.place_of(own)} now, with the same times, models and limits"
            + (f". Kept as you had them: {', '.join(sorted(set(took)))}" if took else "")), {name: text for name, text in waits.items() if not (own / name).exists()}


def agent(repo, name, text, waits):
    """One agent of the repository. Pulsar's own text stays the program's, which goes on getting better: then only
    the settings go to this computer's file. What the project added, and another text, go to `waits`."""
    own, (meta, body) = local_settings.own_folder(repo), repositories.parse_agent(text)
    if (own / "agents" / f"{name}.md").exists():
        return []
    meta = {**team.DEFAULTS, **meta}
    program = team.program() / "agents" / f"{name}.md"
    theirs, now = repositories.parse_agent(program.read_text()) if program.is_file() else ({}, "")
    keys, words = {*meta, *theirs} - {"name"}, added([*shipped()["agents"].get(name, []), mark(now.strip())], body)
    changed = {key: meta.get(key) for key in keys if meta.get(key) != theirs.get(key)}
    same = common.slug(meta.get("name") or name) == common.slug(name) and all(value and key in local_settings.AGENT_KEYS for key, value in changed.items())
    if words == "" and not (theirs and same):
        files.write_whole(own / "agents" / f"{name}.md", text.encode(errors="surrogateescape"))
        return [name]
    if words:
        waits.update({f"notes/{name}.md": words + "\n"} if theirs and same else {f"agents/{name}.md": text})
    elif words is None:
        waits[f"agents/{name}.md"] = text
    mine = local_settings.local_settings(repo)["agents"].get(common.slug(name), {})
    good = {key: value for key, value in usable(changed).items() if theirs and key not in mine}
    for key, value in good.items():
        local_settings.change_local(repo, f"agents.{common.slug(name)}", key, value)
    return [name] if good else []


def usable(settings):
    """Those that this computer's file may hold. A wrong one, such as `max_minutes: soon`, is left out."""
    typed = {key: local_settings.typed(key, value) for key, value in settings.items() if value}
    return {key: value for key, value in typed.items() if not local_settings.local_problem(local_settings.AGENT_KEYS, key, value)}


def waiting(repo, kind):
    """{name: text} of the agents or methods that wait for a yes, and that nothing else here has."""
    there = team.files_of(repo, kind)
    return {name: text for path, text in left(repo)["waits"].items() for name in [common.slug(path.partition("/")[2].removesuffix(".md"))]
            if path.startswith(f"{kind}/") and name not in there}


def agents_waiting(repo):
    """The same agents as `team.agents` gives them, so that a constellation keeps them. They do not start (`held`)."""
    return {name: ({"name": name, "can": meta.get("can", "code"), **usable(meta)}, "Its text waits for your yes: `pulsar accept`.")
            for name, text in waiting(repo, "agents").items() for meta in [repositories.parse_agent(text)[0]]}


def held(routine):
    """Why an agent does not start: its text or its method is one that nobody here said yes to. Else ""."""
    for kind, name in (("agents", routine.get("agent") or routine["id"]), ("methods", routine.get("method") or "")):
        if common.slug(name) in waiting(routine["repo"], kind):
            return f"the text of the {kind[:-1]} '{name}' comes from the repository, and nobody here said yes to it. Read it in a terminal: pulsar accept"
    return ""


def take(repo, name):
    """The person said yes to one text that waited."""
    note = left(repo)
    text = note["waits"].pop(name)
    put(local_settings.own_folder(repo) / name, text)
    if name.startswith("notes/"):
        note["notes"][name] = mark(text)
    if name.startswith("agents/"):  # its file says these itself now
        agent = name[len("agents/"):-len(".md")]
        mine = local_settings.local_settings(repo)["agents"].get(agent, {})
        for key, value in usable(repositories.parse_agent(text)[0]).items():
            if mine.get(key) == value:
                local_settings.change_local(repo, f"agents.{agent}", key, None)
    files.write_whole(done_file(repo), json.dumps(note) + "\n")


def notes_taken(repo):
    """{file name: text} of the notes that came from the repository and that the person did not change since."""
    folder = local_settings.own_folder(repo)
    return {name.partition("/")[2]: (folder / name).read_text() for name, known in left(repo)["notes"].items()
            if (folder / name).is_file() and mark((folder / name).read_text()) == known}


def added(known, body):
    """What a project wrote under pulsar's own text of an agent, `known` by its hashes: "" for nothing, None when that text is not there whole."""
    lines = body.strip().splitlines()
    for end in range(len(lines), 0, -1):
        if mark("\n".join(lines[:end]).strip()) in known:
            return "\n".join(lines[end:]).strip()
    return None


def put(path, text):
    """The person's own file, when there is one already, stays."""
    if not path.exists():
        files.write_whole(path, text.encode(errors="surrogateescape"))


def left_at(base):
    """Whether the default branch still has what the program has itself now (`pulsar setup clean` takes it out)."""
    old = tuple(f"{consent.OWN}{name}" for name in (*OLD_FILES, *(f"{folder}/" for folder in OLD_FOLDERS)))
    return any(path.startswith(old) for _, path in consent.paths_in(base, consent.head_of(base)))
