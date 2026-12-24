"""The notebook of an open question: the comments of its issue. The experiment stands there before its numbers do.

`pulsar notebook <n>` writes an entry: the plan of an experiment, a try, or the answer that closes the question.
`pulsar challenge <n>` writes the points of the one who tries to break a result (the desk does it, `desk.py`)."""
import datetime as dt
import json
import os
import re
from pathlib import Path

from . import asking, common, records, repositories, trust

PARTS = ("Question", "Known", "Experiment", "Compared with", "Yes when", "No when")  # of a plan
MAX_TRIES = 3  # failed ones, before a person is asked. `max_tries` of an agent sets another number
HOW = ("write the experiment into the notebook first: `pulsar notebook <n> --plan <file>`. The file has the headings "
       f"{', '.join(PARTS)}. A rule that changes after the numbers are known is a new experiment")


def entries(comments, policy):
    """[(kind, the rest of its title)], oldest first. Only an agent's own comment is an entry. ("person", "") is a word of
    somebody who may answer here: the tries before it do not count any more."""
    out = []
    for one in comments:
        found = records.ENTRY.search(one.get("body") or "")
        if trust.standing(one.get("user"), policy) == "agents":
            out += [(found[1], found[2].strip(" :"))] if found else []
        elif trust.may(one.get("user"), policy, "answer") and not trust.is_record(one, policy):
            out.append(("person", ""))
    return out


def failed(book):
    """How many tries failed since a person last said something."""
    since = max((i for i, (kind, _) in enumerate(book) if kind == "person"), default=-1)
    return sum(kind == "Try" and "failed" in title for kind, title in book[since + 1:])


def why_no_work(book, most):
    """Why no helper starts on this question now, or ""."""
    if failed(book) >= most:
        return f"{failed(book)} failed {'try' if failed(book) == 1 else 'tries'} on this question. Write what you learned, and ask the person what to do next: `pulsar ask <n>`"
    return "" if any(kind == "Experiment" for kind, _ in book) else HOW


def was_challenged(book):
    return any(kind == records.KINDS[2] for kind, _ in book)


def points_faults(text):
    """A point against a result has a number or a run in it, or it is an opinion."""
    points = re.findall(r"(?m)^\s*(?:[-*]|\d+[.)])\s+(.+)", text)
    return [p[:80] for p in points if not re.search(r"\d|`", p)]


def of(number):
    """(the entries of an issue, the note of this session)."""
    note_file = os.environ.get("PULSAR_SESSION")
    if not note_file:
        common.die("`pulsar notebook` writes an agent session's entry, and this is not one")
    here = Path.cwd()
    return entries(trust.comments_of(here, number), trust.policy_of(here)), json.loads(Path(note_file).read_text())


def post(number, note, title, text):
    text = f"### {title}\n\n{text.strip()}"
    records.refuse_mention(text)
    asking.comment(Path.cwd(), number, records.record_text(note, "", "", "", text, dt.datetime.now()))


def cmd_notebook(args):
    try:
        text = asking.text_of(args.plan or args.tried or args.text)
        book, note = of(args.number)
        most = note.get("max_tries") or MAX_TRIES
        if args.plan:
            missing = [part for part in PARTS if not re.search(rf"(?im)^\W*{part}\b", text)]
            if missing:
                common.die(f"the plan lacks {', '.join(missing)}: {HOW}")
            if failed(book) >= most:
                common.die(why_no_work(book, most))
            post(args.number, note, f"Experiment {1 + sum(kind == records.KINDS[0] for kind, _ in book)}", text)
            print("the experiment is in the notebook: now the first helper can start")
        elif args.tried:
            if not any(kind == records.KINDS[0] for kind, _ in book):
                common.die(HOW)
            if args.failed == args.worked:
                common.die("say how the try went: `--failed` or `--worked`. The failed ones count")
            if not re.search(r"\b[0-9a-f]{7,40}\b", text):
                common.die("a try names its commit, so that somebody can repeat it. It says what you did, the numbers, the commit, and what it means")
            post(args.number, note, "Try: failed" if args.failed else "Try", text)
            left = most - failed(book) - args.failed
            print("the try is in the notebook" + ("" if not args.failed else f". {left} more can fail before you ask the person" if left > 0 else
                  f". It was failed try number {most}: ask the person what to do next, with `pulsar ask {args.number}`"))
        else:
            if args.answer == "yes" and not was_challenged(book):
                common.die(f"nobody tried to break this result yet. Move #{args.number} to `in-review`: another agent does that")
            post(args.number, note, f"Answer: {'not known' if args.answer == 'unknown' else args.answer}", text)
            repositories.gh(Path.cwd(), f"repos/{{owner}}/{{repo}}/issues/{args.number}", "PATCH", {"state": "closed", "state_reason": "completed"})
            print(f"#{args.number} is answered and closed")
    except common.GH_FAULTS as error:
        common.die(f"the notebook of #{args.number} was not written: {common.first_line(error)}")
