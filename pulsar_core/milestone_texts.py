"""Whether a milestone changed while a session ran. GitHub does not say who changed one, so the runner compares
the texts before and after, keeps the old one, and tells the person."""
import contextlib
import json

from . import common, files, github_app, repositories, trust
from .bridge import load, trouble
from .bridge.plain import cut
from .remote import FAULTS

NOTE_DAYS = 3  # how long the page shows that a milestone changed


def milestones(routine):
    """{number: milestone} as they are on GitHub now, or None when that is not known."""
    if not common.github_name(routine["url"])[0]:
        return None
    try:
        return {m["number"]: m for m in trust.gh_all(common.STATE / "repos" / routine["repo"] / "base", "repos/{owner}/{repo}/milestones?state=all")}
    except FAULTS:
        return None


def words_in(milestone):
    return [milestone.get("title") or "", (milestone.get("description") or "").replace("\r\n", "\n"), (milestone.get("due_on") or "")[:10], milestone.get("state") or "open"]


def person_wrote(milestone):
    """Keep what a person wrote with pulsar, here or on the page, so that it is not taken for a session's."""
    with contextlib.suppress(OSError):
        files.write_whole(common.STATE / "milestones" / f"{milestone.get('id')}.json", json.dumps(words_in(milestone)))


def changed_milestones(routine, before, folder):
    """One line for each milestone whose text changed since `before`. A session's login can change it, and
    GitHub does not say who did. A person can too, so nothing is put back: the old text is kept in
    `folder`, and the person is told. One that the agents' app made is certain, so it is closed."""
    after = milestones(routine) if before is not None else None
    lines, agent = [], routine.get("agent") or routine["id"]
    for number, old in before.items() if after is not None else ():
        new = after.get(number)
        if old.get("state") == "closed" and (not new or new.get("state") == "closed") or new and words_in(new) in (words_in(old), load(common.STATE / "milestones" / f"{old.get('id')}.json", None)):
            continue
        title, text, due, _ = words_in(old)
        if new and words_in(new)[:3] == [title, text, due]:
            lines.append((number, f"The milestone \"{cut(title, 60)}\" was closed while the {agent} worked. GitHub does not say who did it. If it was not you, open it again"))
            continue
        kept = folder / f"milestone-{number}.md"
        with contextlib.suppress(OSError):  # a full disk does not end the run, nor the telling
            kept.write_text(f"# {title}\n\nDue: {due or 'none'}\n\n{text}\n")
        lines.append((number, f"The milestone \"{cut(title, 60)}\" {'changed' if new else 'was deleted'} while the {agent} worked. GitHub does not say who did it. "
                              f"If it was not you, put the old text back. It is in {kept}"))
    for number in set(after or {}) - set(before or {}):
        with contextlib.suppress(github_app.AppError, *FAULTS):
            if after[number].get("state") != "closed" and trust.standing(after[number].get("creator"), {"app": github_app.app_identity(routine["repo"])["login"]}) == "agents":
                repositories.gh(common.STATE / "repos" / routine["repo"] / "base", f"repos/{{owner}}/{{repo}}/milestones/{number}", "PATCH", {"state": "closed"})
                lines.append((number, f"The {agent} made the milestone \"{cut(words_in(after[number])[0], 60)}\". Only you make milestones, so pulsar closed it"))
    for number, line in lines:
        with contextlib.suppress(OSError):
            trouble.note(routine["repo"], f"milestone-{number}", line, NOTE_DAYS)
    return [line for _, line in lines]
