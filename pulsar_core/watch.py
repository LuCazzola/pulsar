"""The default branch, after the fact: GitHub's own record says who pushed or merged there, and only people may.
The runner looks before each start and after each pass. A commit's author line proves nothing."""
import json
import sys

from . import pause
from .bridge import core, trouble
from .bridge.plain import cut

BLIND_MOST = 3  # looks in a row without an answer, after which nothing starts


def note_of(repo):
    return core.STATE / "watch" / f"{repo}.json"


def kept(repo):
    """{"id": the last entry that was seen, "blind": looks without an answer since}. Raises ValueError when the
    file cannot be read: what happened since the last look is then not known, and that is an alarm."""
    path = note_of(repo)
    if not path.exists():
        return {}
    found = json.loads(path.read_text())
    if not isinstance(found, dict) or not all(type(found.get(key, 0)) is int for key in ("id", "blind")) \
            or "id" not in found and found.keys() != {"blind"}:
        raise ValueError("not what pulsar wrote")
    return found


def new_entries(repo, owner, name, branch, last):
    """What GitHub recorded on the branch after the entry `last`, newest first; only its newest page without one."""
    base, found = core.STATE / "repos" / repo / "base", []
    for page in range(1, 11):
        got = core.gh(base, f"repos/{owner}/{name}/activity?ref=refs/heads/{branch}&per_page=100&page={page}") or []
        found += got
        if len(got) < 100 or last is None or any(entry["id"] <= last for entry in got):
            break
    return found


def look(routine):
    """(what is broken, why it is not known), each "" when there is none. A broken guarantee pauses the repository
    first, and only then is the entry noted: a stop in between tells it again."""
    from .desk import FAULTS
    repo = routine["repo"]
    owner, name = core.github_name(routine["url"])
    if not owner:
        return "", ""
    broken, known = "", {}
    try:
        known = kept(repo)
    except (OSError, ValueError):
        broken = f"{note_of(repo)}, where pulsar keeps what it saw last on the default branch, cannot be read. Look at who changed the branch since"
    last = known.get("id")  # None: the first look only learns where it stands
    try:
        branch, app = core.default_branch(core.base_clone(repo, routine["url"])), core.app_identity(repo)["login"].lower()
        new = new_entries(repo, owner, name, branch, last)
        from . import consent
        bots = core.trust_settings(consent.config_or_nobody(core.STATE / "repos" / repo / "base"))["bots"]
        found = next((entry for entry in new if last is not None and entry["id"] > last and by_program(entry, app, bots)), None)
        broken = broken or (found and said(found, branch, app)) or ""
        unknown, known = "", {"id": max([entry["id"] for entry in new], default=last or 0)}
    except (core.AppError, *FAULTS) as error:
        unknown = f"it is not known who changed the default branch: {core.first_line(error)[:160]}"
        known = {**known, "blind": known.get("blind", 0) + 1}
        print(f"watch: {unknown}", file=sys.stderr, flush=True)
    if broken:
        broken += ". Pulsar is paused. Then run `pulsar resume` in a terminal"
        pause.put(repo, broken)
        print(f"{repo}: {broken}", file=sys.stderr, flush=True)
        core.publish_state(repo)
    core.write_whole(note_of(repo), json.dumps(known))
    trouble.note(repo, "watch", unknown[:1].upper() + unknown[1:])
    return broken, unknown


def blind(repo):
    """Why nothing may start after too many looks without an answer, or ""."""
    try:
        times = kept(repo).get("blind", 0)
    except (OSError, ValueError):
        return ""  # the next look is the alarm
    return f"GitHub did not say {times} times in a row who changed the default branch: `gh auth status` and `pulsar doctor` tell more" if times >= BLIND_MOST else ""


def by_program(entry, app, bots=()):
    """Whether a bot did it that the person did not let (`[trust] bots`): never the agents' app. The login of a
    workflow is one, and an agent's branch can start a workflow."""
    who = entry.get("actor") or {}
    login = str(who.get("login") or "").lower()
    if login and login != app and core.is_named({**who, "login": login}, bots):
        return False
    return who.get("type") == "Bot" or login.endswith("[bot]") or login == app


def said(entry, branch, app):
    login = str((entry.get("actor") or {}).get("login") or "")
    who = "the agents' app" if login.lower() == app else f"the program {cut(login, 60)}"
    return (f"{who} changed `{branch}` itself ({entry.get('activity_type', 'push')}, commit {str(entry.get('after'))[:10]}, {entry.get('timestamp', '')}). "
            "Only people may do that, and the programs in `[trust] bots`. Look at the commit")
