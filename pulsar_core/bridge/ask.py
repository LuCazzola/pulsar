"""A question to a person has a shape that software checks: one short question, its context, and
answers that say what follows from them. An agent asks with `pulsar ask`."""
import datetime as dt
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

from .. import common, records, repositories, states, trust
from . import about, show
from .plain import cut, one_line, plain_text, quiet

KINDS = ("yes-no", "choice", "text")
YES_NO = ("Yes", "No")
TITLE_CHARS, WHY_CHARS, OPTION_CHARS, EFFECT_CHARS, OPTIONS_MOST = 160, 220, 80, 260, 4
CONTEXT_WORDS, PARAGRAPHS_MOST, PARAGRAPH_CHARS = (40, 120), 4, 900
# "Does this look right?" asks for no decision.
VAGUE = re.compile(r"(does|do|is|are) (this|that|it|these|those|everything|all)( \w+)? (look |seem |sound )?(right|good|ok|okay|fine|correct|acceptable)( to you| now)?\?", re.I)
BLOCK = re.compile(r"<!-- pulsar-ask (\{[^\n]*\}) -->")
MARKUP = re.compile(r"\s*([-*+] |#|>|\||```|\d+[.)] )")


def sentences(text):
    return len(re.findall(r"[.!?](?=\s|$)", text.strip())) or 1


def title_faults(title):
    if not one_line(title, TITLE_CHARS):
        return [f"the question is one line of {TITLE_CHARS} characters at most"]
    faults, words = [], len(title.split())
    if not title.rstrip().endswith("?") or title.count("?") != 1:
        faults.append("ask one question, and end it with one question mark")
    if VAGUE.fullmatch(title.strip()):
        faults.append("the question names no decision: say what the person chooses")
    if words > records.WORDS_MOST:
        faults.append(f"the question has {words} words, {records.WORDS_MOST} at most: the rest goes in the context")
    return faults


def answer_faults(kind, texts, best):
    """What is wrong with the answers to choose from, by their texts."""
    if not all(one_line(o, OPTION_CHARS) for o in texts):
        return [f"each option is one line of {OPTION_CHARS} characters at most"]
    faults = []
    if len({o.strip().casefold() for o in texts}) != len(texts):
        faults.append("two options are the same")
    if kind == "choice" and not 2 <= len(texts) <= OPTIONS_MOST:
        faults.append(f"a choice has 2 to {OPTIONS_MOST} options, not {len(texts)}")
    if best is not None and (type(best) is not int or not 0 <= best < len(texts)):
        faults.append("the recommended answer is not one of the answers")
    return faults


def ask_faults(ask):
    """What is wrong with an agent's question, one line each. A person must be able to answer it
    from the page alone: it carries its context, and each answer says what follows from it."""
    if not isinstance(ask, dict) or set(ask) - {"kind", "title", "context", "options", "best"}:
        return ["the question is an object with `kind`, `title`, `context`, `options` and `best`"]
    kind, context, options, best = ask.get("kind"), ask.get("context") or [], ask.get("options") or [], ask.get("best")
    if kind not in KINDS:
        return [f"`kind` is one of {', '.join(KINDS)}"]
    faults = title_faults(ask.get("title"))
    if not isinstance(context, list) or not all(one_line(part, PARAGRAPH_CHARS) for part in context):
        return faults + ["the context is a list of paragraphs"]
    words, (least, most) = sum(len(part.split()) for part in context), CONTEXT_WORDS
    if not context:
        faults.append("the context is missing: say what you try to do, what you found or tried, and what happens until the answer")
    elif not least <= words <= most or len(context) > PARAGRAPHS_MOST:
        faults.append(f"the context has {words} words in {len(context)} paragraphs: write {least} to {most} words, in 1 to {PARAGRAPHS_MOST} paragraphs")
    if not isinstance(options, list) or not all(isinstance(o, dict) and set(o) == {"text", "effect"} for o in options):
        return faults + ["each option has a `text` and an `effect`"]
    if kind == "text" and options:
        faults.append("a text question has no options")
    if kind == "yes-no" and [o["text"] for o in options] != list(YES_NO):
        faults.append("a yes-no question has the two answers Yes and No")
    for option in options:
        effect = option["effect"]
        if not effect:
            faults.append(f"the option \"{option['text']}\" has no effect: say what follows from it")
        elif not one_line(effect, EFFECT_CHARS) or sentences(effect) > 2:
            faults.append(f"the effect of \"{option['text']}\" is one or two sentences, {EFFECT_CHARS} characters at most")
    return faults + answer_faults(kind, [o["text"] for o in options], best)


def talk_faults(ask):
    """The same for a question of a milestone talk. The person is in the conversation, so it stays
    short: a reason of one sentence or none. It always recommends an answer."""
    if not isinstance(ask, dict) or set(ask) - {"kind", "title", "why", "options", "best"}:
        return ["the question is an object with `kind`, `title`, `why`, `options` and `best`"]
    kind, why, options, best = ask.get("kind"), ask.get("why") or "", ask.get("options") or [], ask.get("best")
    if kind not in KINDS:
        return [f"`kind` is one of {', '.join(KINDS)}"]
    faults = title_faults(ask.get("title"))
    if why and (not one_line(why, WHY_CHARS) or len(why.split()) > records.WORDS_MOST or sentences(why) > 1 or "?" in why):
        faults.append(f"`why` is one sentence of {records.WORDS_MOST} words at most, and no second question")
    if not isinstance(options, list):
        return faults + ["`options` is a list of texts"]
    if kind == "yes-no" and options:
        faults.append("a yes-no question has no options")
    if kind == "text" and len(options) > 1:
        faults.append("a text question has one suggested answer at most")
    faults += answer_faults(kind, YES_NO if kind == "yes-no" else options, best)
    if best is None:
        faults.append("recommend an answer: `best` is its number, counted from 0" + (", and `options` holds the suggested text" if kind == "text" else ""))
    return faults


def clean(ask):
    return {"kind": ask["kind"], "title": ask["title"].strip(), "context": [part.strip() for part in ask["context"]],
            "options": [{k: o[k].strip() for k in ("text", "effect")} for o in ask.get("options") or []], "best": ask.get("best")}


def clean_talk(ask):
    """A talk's question as state.json carries it: with options in the same form as an agent's."""
    texts = YES_NO if ask["kind"] == "yes-no" else ask.get("options") or []
    return {"kind": ask["kind"], "title": ask["title"].strip(), "why": (ask.get("why") or "").strip(),
            "options": [{"text": o.strip(), "effect": ""} for o in texts], "best": ask.get("best")}


def paragraphs(text):
    """(paragraphs of plain text, what is wrong with it) of the context that an agent wrote."""
    parts = [part for part in re.split(r"\n\s*\n", text.strip()) if part.strip()]
    faults = ["the context is paragraphs of plain text: no list, no heading, no table, no code block"] if any(
        MARKUP.match(line) for part in parts for line in part.splitlines()) else []
    return [plain_text(part) for part in parts], faults + records.writing_faults(text)


def ask_block(ask):
    return about.block("ask", ask)


def ask_text(ask, owner=""):
    """The question as a person reads it on GitHub, and the block. It names the owner, so GitHub's
    app sends a notice. An assignment would make the issue the owner's work, which no agent takes."""
    lines = [f"**{ask['title']}**", ""]
    for part in ask["context"]:
        lines += [part, ""]
    lines += [f"{n}. **{o['text']}**{' (recommended)' if ask['best'] == n - 1 else ''}: {o['effect']}" for n, o in enumerate(ask["options"], 1)]
    return "\n".join(lines + [""] * bool(ask["options"]) + [f"{owner and f'@{owner}: '}Answer on the control page, or in a comment here.", "", ask_block(ask)])


def read_ask(body):
    found = BLOCK.search(body or "")
    try:
        ask = json.loads(found.group(1)) if found else None
    except ValueError:
        return None
    media = ask.pop("media", "") if isinstance(ask, dict) else ""
    if not ask or ask_faults(ask):
        return None
    return dict(clean(ask), **({"media": media} if isinstance(media, str) and media else {}))


def prose(text):
    """The paragraphs of a text that a person can read without Markdown, as a context's length allows."""
    text = re.sub(r"```.*?(```|\Z)|<!--.*?-->", "", text or "", flags=re.S)
    found, left = [], CONTEXT_WORDS[1]
    for part in re.split(r"\n\s*\n", text):
        lines = [re.sub(r"^\s*([-*+]|\d+[.)]) +(\[[ xX]\] )?", "", line) for line in part.splitlines()
                 if line.strip() and not re.match(r"\s*[#|>]", line) and not trust.HEADER.match(line.strip())]
        words = plain_text(" ".join(lines)).split()
        if words and left > 0 and len(found) < PARAGRAPHS_MOST:
            found.append(" ".join(words[:left]) + ("..." if len(words) > left else ""))
            left -= len(words)
    return found


def free_question(issue, body):
    """A question from before `pulsar ask`, or a label a person set: a text question. Its title is
    the last sentence of the agents' comment that asks something, else the issue's title. Its
    context is that comment, else the issue's text."""
    text = re.sub(r"```.*?```|<!--.*?-->", " ", body or "", flags=re.S)
    lines = [line for line in text.splitlines() if not trust.HEADER.match(line.strip())]
    asked = [s.strip(" *_#>-") for s in re.findall(r"[^.!?\n]*\?", "\n".join(lines))]
    title = next((s for s in reversed(asked) if len(s) > 5), "") or issue.get("title") or f"#{issue.get('number')}"
    context = prose(body) or prose(issue.get("body")) or [f"It is about #{issue.get('number')}: {issue.get('title')}"]
    return {"kind": "text", "title": cut(plain_text(title), TITLE_CHARS), "context": context, "options": [], "best": None}


def sum_of(ask):
    """The hash of what a question says. The page sends it with the answer, so an answer never goes to other words."""
    return hashlib.sha1(json.dumps([ask["title"], ask["context"], ask["options"]]).encode(), usedforsecurity=False).hexdigest()


def waiting_ask(issue, comments, policy):
    """The question of an issue that waits for a person, or None when a trusted person answered it
    already. Only the agents' own comments ask: a block that a stranger wrote is no question."""
    ask, answered = None, False
    for comment in sorted(comments, key=lambda c: c.get("created_at") or ""):
        if trust.is_record(comment, policy):
            if about.read(about.REPLY, comment.get("body")) is not None:
                continue  # it replies to a question of the person, and asks nothing
            found, link = read_ask(comment.get("body")), {"asked": comment.get("created_at") or "", "url": comment.get("html_url") or ""}
            if found:
                ask, answered = dict(found, **link, typed=True), False
            elif not answered and not (ask and ask["typed"]):  # a later record neither takes a typed question away nor asks an answered one again
                ask, answered = dict(free_question(issue, comment.get("body")), **link, typed=False), False
        elif trust.may(comment.get("user"), policy, "answer") and not about.is_question(comment, policy):
            ask, answered = None, True
    if answered:
        return None
    ask = ask or dict(free_question(issue, ""), asked=issue.get("updated_at") or issue.get("created_at") or "", url="", typed=False)
    ask.pop("typed")
    ask["url"] = ask["url"] or issue.get("html_url") or ""
    return ask


def to_human(checkout, number):
    """Move an issue to the state for humans: azimuth's script, or the labels by hand."""
    script = Path(checkout) / ".skills/azimuth/tools/set_state.py"
    if script.is_file():
        done = subprocess.run([sys.executable, str(script), str(number), "ready-for-human"], cwd=checkout, capture_output=True, text=True)
        if done.returncode != 0:
            raise RuntimeError((done.stderr.strip() or done.stdout.strip() or "set_state.py failed").splitlines()[-1])
        return
    labels, path = states.state_labels(checkout), f"repos/{{owner}}/{{repo}}/issues/{number}/labels"
    human = labels["ready-for-human"]
    now = [label["name"] for label in repositories.gh(checkout, path) or []]
    repositories.gh(checkout, path, "PUT", {"labels": [n for n in now if n not in labels.values()] + [human]})


def cmd_ask(args):
    """An agent's only way to ask a person: it checks the shape, comments, and moves the issue."""
    note = os.environ.get("PULSAR_SESSION")
    if not note:
        common.die("`pulsar ask` asks for an agent session, and this is not one")
    if args.yes_no and args.choice:
        common.die("give --yes-no or --choice, not both")
    kind, given = ("yes-no", [[name, *args.yes_no[n:n + 1]] for n, name in enumerate(YES_NO)]) if args.yes_no is not None else (
        "choice" if args.choice else "text", args.choice or [])
    faults = ["`--yes-no` takes two texts: what follows from a yes, and what follows from a no"] if args.yes_no is not None and len(args.yes_no) > 2 else []
    faults += [f"`--choice` takes two texts, the option and what follows from it, not {len(o)}: \"{o[0]}\"" for o in given if len(o) > 2]
    text = "" if not args.context else sys.stdin.read() if args.context == "-" else Path(args.context).read_text()
    context, wrong = paragraphs(text)
    ask = {"kind": kind, "title": args.text, "context": context, "options": [{"text": o[0], "effect": plain_text(" ".join(o[1:2]))} for o in given],
           "best": None if args.best is None else args.best - 1}
    faults += ask_faults(ask) + wrong
    if faults:
        common.die("nothing was asked. A person must be able to answer from the page alone, with one tap:\n" + "\n".join(f"- {fault}" for fault in faults))
    ask = clean(ask)
    records.refuse_mention(" ".join([ask["title"], *ask["context"], *[o[k] for o in ask["options"] for k in o]]))
    here, session = Path.cwd(), json.loads(Path(note).read_text())
    path = f"repos/{{owner}}/{{repo}}/issues/{args.number}"
    try:
        issue, comments, policy = repositories.gh(here, path), trust.comments_of(here, args.number), trust.policy_of(here)
        if not trust.may(issue.get("user"), policy, "queue"):
            common.die(f"#{args.number} was opened by somebody who is not trusted: leave it to the human as it is")
        now, media = waiting_ask(issue, comments, policy), show.attach(Path(note).parent / "work", args.number)
        ask.update({"media": media} if media else {})
        if not now or any(now.get(key) != ask[key] for key in ask):  # the same question again only moves the issue
            repositories.gh(here, f"{path}/comments", "POST", {"body": records.record_text(session, "", "", "", ask_text(ask, policy["owner"]["login"]), dt.datetime.now())})
    except (RuntimeError, ValueError, OSError, KeyError, TypeError) as error:
        common.die(f"could not ask on #{args.number}: {common.first_line(error)}")
    try:
        to_human(here, args.number)
    except (RuntimeError, ValueError, OSError, KeyError, TypeError) as error:
        common.die(f"the question is on #{args.number}, but its state did not change: {common.first_line(error)}. Run the same command again")
    print(f"asked on #{args.number}. It waits for the human: take other work")


def post_as_person(checkout, number, body, policy):
    """The person's words as a comment, with the person's own `gh` login on this computer and never
    as the agents' app. GitHub's author data then says who wrote it, and `standing()` decides as for
    any comment. The text also names who wrote on the page. It never starts as a record does."""
    me = repositories.gh(checkout, "user")
    if not trust.may(me, policy, "answer"):  # checked before the comment: afterwards it would stay as noise
        raise RuntimeError(f"the `gh` login of this computer, {me.get('login')}, is not trusted in this repository, so the agents "
                           "do not take its comment as the person's. Name it in `[trust] people` of config.toml")
    repositories.gh(checkout, f"repos/{{owner}}/{{repo}}/issues/{number}/comments", "POST", {"body": body})


def post_answer(checkout, number, value, login, policy):
    post_as_person(checkout, number, f"Answer: {quiet(value)}\n\n<sub>Answered by `{login}` on pulsar's control page.</sub>", policy)
