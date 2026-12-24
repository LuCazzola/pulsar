"""A person's question about something in the report, and an agent's reply to it.

Both are comments on the issue or the pull request. A block in each says to software what it is;
GitHub's author data says whether it counts."""
import datetime as dt
import json
import os
import re
import time
from pathlib import Path

from .. import common, records, repositories, trust
from . import folder, load, save
from .plain import plain_text, quiet

QUESTION, REPLY = (re.compile(rf"<!-- pulsar-{name} (\{{[^\n]*\}}) -->") for name in ("about", "reply"))
REPLY_WORDS, REPLY_CHARS, SAID_MOST, DAYS = 60, 600, 10, 7


def block(name, data):
    """The part of a comment that a program reads: no text in it can end the HTML comment, or name somebody."""
    text = json.dumps(data, ensure_ascii=False).replace("<", "\\u003c").replace(">", "\\u003e").replace("--", "\\u002d\\u002d").replace("@", "\\u0040")
    return f"<!-- pulsar-{name} {text} -->"


def read(pattern, body):
    found = pattern.search(body or "")
    try:
        given = json.loads(found.group(1)) if found else None
    except ValueError:
        return None
    return given["text"] if isinstance(given, dict) and isinstance(given.get("text"), str) else None


def is_question(comment, policy):
    """A question from the control page. It is never the answer to a question of the agents."""
    return trust.may(comment.get("user"), policy, "answer") and read(QUESTION, comment.get("body")) is not None


def said(comments, policy):
    """The questions and the replies of one item, oldest first: [{"who", "text", "when"}]. The text of
    anybody else is not in it."""
    out = []
    for comment in sorted(comments, key=lambda c: c.get("created_at") or ""):
        when = comment.get("created_at") or ""
        if is_question(comment, policy):
            out.append({"who": "person", "text": read(QUESTION, comment["body"]), "when": when})
        elif trust.is_record(comment, policy) and read(REPLY, comment.get("body")) is not None:
            out.append({"who": "agent", "text": read(REPLY, comment["body"]), "when": when})
    return out[-SAID_MOST:]


def last_word(comments, policy):
    """"person" when a question waits, "agent" when it has its reply, "" when nobody asked."""
    return next((entry["who"] for entry in reversed(said(comments, policy))), "")


def question_text(text, at, login):
    whole = ("" if at is None else f"At {at:.1f} s: ") + text
    return f"Question: {quiet(whole)}\n\n<sub>Asked by `{login}` on pulsar's control page.</sub>\n\n{block('about', {'text': whole})}"


# --- what this computer remembers: which items have a question ------------------
def notes_file(repo):
    return folder(repo) / "questions.json"


def notes(repo):
    """{number: {"at": time, "open": bool}} of the last days: GitHub is asked for those comments only."""
    return {int(n): note for n, note in load(notes_file(repo), {}).items() if time.time() - note["at"] < DAYS * 86400}


def note(repo, number, still_open, at=None):
    now = notes(repo)
    save(notes_file(repo), {**now, number: {"at": at or now.get(number, {}).get("at") or time.time(), "open": still_open}})


def waiting(repo):
    """The numbers whose question waits for a reply: the next planner session gets them."""
    return sorted(n for n, known in notes(repo).items() if known["open"])


def reply_faults(text):
    """What is wrong with an agent's reply, one line each."""
    good = text and len(text) <= REPLY_CHARS and len(text.split()) <= REPLY_WORDS
    return ([] if good else [f"it is one paragraph of {REPLY_WORDS} words at most"]) + records.writing_faults(text)


def cmd_reply(args):
    """An agent's reply to a person's question. The page shows it under the question."""
    if not os.environ.get("PULSAR_SESSION"):
        common.die("`pulsar reply` is for an agent session, and this is not one")
    here, text = Path.cwd(), plain_text(args.text)
    if faults := reply_faults(text):
        common.die("the reply was not sent: " + "; ".join(faults))
    records.refuse_mention(text)
    path = f"repos/{{owner}}/{{repo}}/issues/{args.number}/comments"
    try:
        if last_word(trust.gh_all(here, path), trust.policy_of(here)) != "person":
            common.die(f"no question of the person waits on #{args.number}: `pulsar record` writes a comment")
        session = json.loads(Path(os.environ["PULSAR_SESSION"]).read_text())
        repositories.gh(here, path, "POST", {"body": records.record_text(session, "", "", "", f"{text}\n\n{block('reply', {'text': text})}", dt.datetime.now())})
    except (RuntimeError, ValueError, OSError, KeyError, TypeError) as error:
        common.die(f"could not reply on #{args.number}: {common.first_line(error)}")
    print(f"replied on #{args.number}")
