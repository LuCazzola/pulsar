"""The owner's milestones: written from a file, ranked, closed, and the bucket for issues without one. And what
a run goes for."""
import datetime as dt
import os
import re
from pathlib import Path

from . import common, files, milestone_texts, repositories, states, trust
from .bridge.plain import with_words, words_faults


def read_milestone(text):
    """(title, description, due, faults) of a milestone file: `# title`, the lines `Short:` and
    `Plain:`, an optional line `Due: YYYY-MM-DD` (or `Due: none`), then the description. `due` is
    None without the line. The description starts with the short name and the plain sentence."""
    faults, due = [], None
    title = re.match(r"\s*# +(.+)\n?", text)
    rest = text[title.end():] if title else text
    if not title:
        faults.append("the first line is the title: `# <the outcome in a few words>`")
    line = re.search(r"^Due:[ \t]*(.*)\n?", rest, re.M)
    if line:
        rest, due = rest[:line.start()] + rest[line.end():], line.group(1).strip()
        try:
            if due.lower() == "none":
                due = ""
            elif dt.date.fromisoformat(due) < dt.date.today():
                faults.append(f"the due date {due} is in the past")
        except ValueError:
            faults.append(f"the due date is a day, `Due: YYYY-MM-DD`, not `{due}`")
    said = {}
    for key in ("Short", "Plain"):
        line = re.search(rf"^{key}:[ \t]*(.*)\n?", rest, re.M)
        if line:
            rest, said[key] = rest[:line.start()] + rest[line.end():], line.group(1).strip()
    if title:
        faults += words_faults(said.get("Short"), said.get("Plain"))
    outcome, *sections = re.split(r"^## +", rest, flags=re.M)
    if not outcome.strip() or outcome.strip().startswith("<"):
        faults.append("the outcome is missing: one sentence after the title says what is true when it is done")
    parts = {part.partition("\n")[0].strip().lower(): part.partition("\n")[2] for part in sections}
    for name, why in (("done when", "a command or a result that a person can see, for each proof"), ("in scope", "each behaviour it delivers")):
        items = [i for i in re.findall(r"^[-*] +(.*)", parts.get(name, ""), re.M) if i.strip() and not re.fullmatch(r"<.*>", i.strip())]
        if not items:
            faults.append(f"`## {name.capitalize()}` is missing or empty: list {why}")
    return (title.group(1).strip() if title else ""), with_words(said.get("Short"), said.get("Plain"), rest), due, faults


def cmd_milestone(args):
    """Create or edit a milestone from a file. A gap in it is a question at night, so it is refused here."""
    if os.environ.get("PULSAR_CAN"):
        common.die("milestones are the owner's; an agent session writes none")
    text = Path(args.file).read_text()
    if args.check:
        title, _, due, faults = milestone_of(text)
        print(f"complete: \"{title}\"" + (f", due {due}" if due else ", no due date"))
        return
    made = write_milestone(Path.cwd(), text, args.number if args.action == "edit" else None)
    print(f"{'edited' if args.action == 'edit' else 'created'} \"{made['title']}\": {made.get('html_url', '')}")


def milestone_of(text):
    title, description, due, faults = read_milestone(text)
    if title.lower() == states.BUCKET.lower():
        faults.append(f"`{states.BUCKET}` is pulsar's own milestone: it is never written here")
    if faults:
        common.die("nothing was written. The milestone needs:\n" + "\n".join(f"- {fault}" for fault in faults))
    return title, description, due, faults


def due_on(day):
    return f"{day}T12:00:00Z" if day else None  # noon: GitHub stores midnight as the day before


def write_milestone(here, text, number=None):
    """Create the milestone of a file's text, or put it in place of milestone `number`."""
    title, description, due, _ = milestone_of(text)
    data, path = {"title": title, "description": description}, "repos/{owner}/{repo}/milestones"
    if due is not None:
        data["due_on"] = due_on(due)
    try:
        if number:
            data["description"] = with_rank(description, rank_of(before_change(here, number)))
            made = repositories.gh(here, f"{path}/{number}", "PATCH", data)
        else:
            made = repositories.gh(here, path, "POST", {k: v for k, v in data.items() if v is not None})
    except (RuntimeError, ValueError, OSError) as error:
        common.die(f"GitHub did not take the milestone: {common.first_line(error)}")
    milestone_texts.person_wrote(made or {})
    return dict(made or {}, title=title)


def before_change(here, number, issues=False):
    """The milestone as it is, kept in a file before pulsar changes it: with the page's token somebody else can ask
    for that. `pulsar milestone edit <n> <file>` puts the text back. `issues`: its open ones go to another place."""
    found = repositories.gh(here, f"repos/{{owner}}/{{repo}}/milestones/{number}")
    if (found.get("title") or "").lower() == states.BUCKET.lower():
        common.die(f"milestone {number} is `{states.BUCKET}`, pulsar's own: it is never edited")
    title, text, due, _ = milestone_texts.words_in(found)
    kept = common.STATE / "milestones/before" / f"{number}-{common.slug(title)[:40]}-{dt.datetime.now():%Y%m%d-%H%M%S-%f}.md"
    files.write_whole(kept, f"# {title}\n\nDue: {due or 'none'}\n\n{text}\n")
    listed = [i["number"] for i in trust.gh_all(here, f"repos/{{owner}}/{{repo}}/issues?state=open&milestone={number}") if "pull_request" not in i] if issues else []
    if listed:
        files.write_whole(kept.with_suffix(".issues"), "".join(f"{n}\n" for n in listed))
    print(f"the milestone as it was: {kept}")
    return found


RANK = re.compile(r"\n*^Rank:[ \t]*(\d{1,3})[ \t]*$", re.M)  # the last line of a milestone's text: the owner's ranking, on all computers


def rank_of(milestone):
    """1 goes first, and equal ranks are equally important. 0: none, so it comes after them, by its due date."""
    found = RANK.search(((milestone or {}).get("description") or "").replace("\r\n", "\n"))
    return int(found.group(1)) if found else 0


def with_rank(description, rank):
    text = RANK.sub("", (description or "").replace("\r\n", "\n")).rstrip()
    return f"{text}\n\nRank: {rank}".lstrip() if rank else text


def set_ranks(here, order):
    """Write the ranking: `order` is groups of milestone numbers, the first group first."""
    now = {m["number"]: m for m in trust.gh_all(here, "repos/{owner}/{repo}/milestones?state=open")}
    for rank, number in ((i, n) for i, group in enumerate(order, 1) for n in group):
        m = now.get(number)
        if m and (m.get("title") or "").lower() != states.BUCKET.lower() and rank_of(m) != rank:
            milestone_texts.person_wrote(repositories.gh(here, f"repos/{{owner}}/{{repo}}/milestones/{number}", "PATCH", {"description": with_rank(m.get("description"), rank)}) or {})


def ranking(milestones):
    """The owner's ranking in words, for a session's prompt; "" when there is none."""
    ranked = {}
    for m in milestones or []:
        if rank_of(m) and m.get("state") != "closed" and (m.get("title") or "").lower() != states.BUCKET.lower():
            ranked.setdefault(rank_of(m), []).append(f"#{m['number']} \"{m['title']}\"")
    if not ranked:
        return ""
    return ("The owner ranks the milestones, and this takes the place of their due dates: "
            + "; ".join(f"{n}. {' and '.join(names)}" for n, (_, names) in enumerate(sorted(ranked.items()), 1))
            + ". Those that share a number are equally important, so bring them forward evenly. One that is not named comes after them, by its due date.")


def fill_the_bucket(here, milestones):
    """Each open issue with no open milestone goes to `Issueless`, also after its own was closed or deleted.
    `Issueless` is always there: it is opened or made again. Returns how many issues moved."""
    path = "repos/{owner}/{repo}"
    bucket = next((m for m in milestones if (m.get("title") or "").lower() == states.BUCKET.lower()), None)
    left = ["none"] + [m["number"] for m in milestones if m.get("state") == "closed" and m is not bucket and m.get("open_issues")]
    issues = [i for one in left for i in trust.gh_all(here, f"{path}/issues?state=open&milestone={one}") if "pull_request" not in i]
    if not bucket:
        bucket = repositories.gh(here, f"{path}/milestones", "POST", {"title": states.BUCKET, "description": states.ISSUELESS})
    elif bucket.get("state") == "closed":
        repositories.gh(here, f"{path}/milestones/{bucket['number']}", "PATCH", {"state": "open"})
    for issue in issues:
        repositories.gh(here, f"{path}/issues/{issue['number']}", "PATCH", {"milestone": bucket["number"]})
    return len(issues)


def close_milestone(here, number):
    """The owner closes a milestone. Returns how many open issues went to `Issueless`."""
    before_change(here, number, issues=True)
    milestone_texts.person_wrote(repositories.gh(here, f"repos/{{owner}}/{{repo}}/milestones/{number}", "PATCH", {"state": "closed"}) or {})
    return fill_the_bucket(here, trust.gh_all(here, "repos/{owner}/{repo}/milestones?state=all"))


def milestone_due(here, number, day):
    """Change the due date alone. `day` is YYYY-MM-DD, or "" for none."""
    if day and dt.date.fromisoformat(day) < dt.date.today():
        common.die(f"the due date {day} is in the past")
    before_change(here, number)
    milestone_texts.person_wrote(repositories.gh(here, f"repos/{{owner}}/{{repo}}/milestones/{number}", "PATCH", {"due_on": due_on(day)}) or {})


NO_ORDER = "the ranks and due dates of milestones and the numbers of issues set no order"
# What a run goes for, in place of the ranking: `--prefer "*fast"`. The page has the same three.
ORDERS = {"*any": "Choose what you think helps the project most now, from any open milestone, and say in your report why you chose it.",
          "*fast": "Go for the most merged work in the time there is: small tasks first that depend on nothing and touch different files, and cut a large one into such parts. "
                   "The checks and the review stay as strict as always.",
          "*even": "Bring all open milestones forward evenly: take the next task from the milestone with the smallest part of its issues done, and give the next task to another milestone."}


def preference(milestones):
    """The words that tell a session which milestones the owner would like to see move. A
    preference only: it changes which task is taken first, never whether one is taken."""
    names = [str(m).strip() for m in milestones or [] if str(m).strip()]
    if not names:
        return ""
    if names[0] in ORDERS:
        return (f"In this run {NO_ORDER}. {ORDERS[names[0]]} "
                "A red branch, review rounds, a cut session and `Prio:CRITICAL` keep their place.")
    return ("The owner prefers progress on these milestones in this run: " + "; ".join(names) + ". "
            "This is a preference, not a rule (see \"Preferences\" in the protocol): where the order of work leaves you "
            "a choice, take what serves one of them first. When they have nothing ready, or they are done, take other work as usual.")
