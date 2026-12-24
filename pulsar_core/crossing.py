"""The way over from a repository that holds the agents, their constellations and their texts, as before 0.3.19.

Once for each repository on this computer, before anything starts with the new version: what this computer
ACCEPTED of them goes to the person's folder for that project, so the same agents run, at the same times, with
the same models. It reads the accepted commit, never a later one. The repository's files stay as they are."""
import hashlib
import json

from . import common, consent, files, local_settings, repositories, team
from .bridge import trouble

KEY = "team-taken"
TEXTS = ("PROTOCOL.md", "RECORD.md", "WRITING.md")
OLD_FILES, OLD_FOLDERS = (*TEXTS, "SHOW.md"), ("hooks", "agents", "constellations", "methods")  # what a repository does not have any more
SHOW = "SHOW.md"  # which results deserve a picture: a project's words for its builder now


def done_file(repo):
    return common.STATE / "setup" / f"{repo}.team.json"


def shipped():
    """What earlier versions wrote in a repository, by hash (templates.lock.json)."""
    return json.loads((common.ROOT / "templates.lock.json").read_text())


def mark(text):
    return hashlib.sha256(text.encode(errors="surrogateescape")).hexdigest()[:16]


def untouched(name, text):
    """Whether a text is as some version of pulsar wrote it."""
    return mark(text) in shipped()["files"].get(name, [])


def once(repo, base, give_up=False):
    """Take the team over when that was not done yet. It dies when the accepted files cannot be read: a team of
    the program would then run in place of the person's. `give_up`: the person said that this may be (`pulsar accept`)."""
    if done_file(repo).exists():
        return
    lock = common.lock_of(f"{repo}.crossing.lock", True)
    try:
        if not done_file(repo).exists():
            try:
                told = take_over(repo, base)
            except consent.Unknown as error:
                if not give_up:
                    common.die(f"the agents that this computer accepted for {repo} cannot be read: {error}. Nothing starts and nothing changed. "
                               "To go on with pulsar's own agents, run in a terminal: pulsar accept")
                told = f"The agents that you had for {repo} could not be read ({error}). Pulsar's own run now"
            files.write_whole(done_file(repo), json.dumps({"taken": told}) + "\n")
            if told:
                trouble.note(repo, KEY, told, consent.NOTE_DAYS)
                print(told)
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
    """What was taken, in one line; "" when there was nothing to take."""
    commit = accepted_commit(repo, base)
    if not commit:
        return ""
    if consent.git(base, "cat-file", "-e", f"{commit}^{{commit}}").returncode != 0:
        raise consent.Unknown(f"commit {commit[:10]} is not on this computer")
    listed = consent.paths_in(base, commit)
    consent.refuse_links(listed)
    old = {path.removeprefix(consent.OWN): consent.show(base, commit, path) or "" for _, path in listed if path.startswith(consent.OWN)}
    if not any(name.startswith("agents/") for name in old):
        return ""
    own, took = team.own_folder(repo), []
    for name, text in old.items():
        kind, _, file = name.partition("/")
        if kind == "agents" and file.endswith(".md"):
            took += agent(repo, file[:-3], text)
        elif kind == "constellations" and file.endswith(".toml"):  # each one: its file also says when it runs here
            put(own / name, text)
        elif (kind == "methods" and file.endswith(".md") or name in TEXTS) and not untouched(name, text):
            put(own / name, text)
            took.append(file[:-3] or name)
    if SHOW in old and not untouched(SHOW, old[SHOW]):
        note = own / "notes/builder.md"
        put(note, "\n\n".join(filter(None, [note.read_text().strip() if note.is_file() else "", "Which results deserve a picture:\n\n" + old[SHOW].strip()])))
    ran = {common.slug(name.partition("/")[2][:-5]) for name in old if name.startswith("constellations/")}
    given = local_settings.local_settings(repo)["constellations"]
    for name in team.files_of(repo, "constellations"):
        if name not in ran and name not in given:  # new in the program: there to bring back, and not running by itself
            local_settings.change_local(repo, f"constellations.{name}", "removed", True)
    return (f"Your team for {repo} is in {team.place_of(own)} now, with the same times, models and limits"
            + (f". Kept as you had them: {', '.join(sorted(set(took)))}" if took else ""))


def agent(repo, name, text):
    """One agent of the repository. Pulsar's own text stays the program's, which goes on getting better: then only
    the settings go to this computer's file, and what the project added goes to its notes. Another text is copied."""
    own, (meta, body) = team.own_folder(repo), repositories.parse_agent(text)
    program = team.program() / "agents" / f"{name}.md"
    theirs, now = repositories.parse_agent(program.read_text()) if program.is_file() else ({}, "")
    keys, words = {*meta, *theirs} - {"name"}, added([*shipped()["agents"].get(name, []), mark(now.strip())], body)
    changed = {key: meta.get(key) for key in keys if meta.get(key) != theirs.get(key)}
    same = common.slug(meta.get("name") or name) == common.slug(name) and all(value and key in local_settings.AGENT_KEYS for key, value in changed.items())
    if not theirs or words is None or not same:
        put(own / "agents" / f"{name}.md", text)
        return [name]
    mine = local_settings.local_settings(repo)["agents"].get(common.slug(name), {})
    for key, value in changed.items():
        if key not in mine:
            local_settings.change_local(repo, f"agents.{common.slug(name)}", key, int(value) if key.startswith("max_") else value)
    if words:
        put(own / "notes" / f"{name}.md", words + "\n")
    return [name] if changed or words else []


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
