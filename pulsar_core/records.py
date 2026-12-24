"""What a session writes for a person: the writing rules that can be counted, its comments, and the blocked
issues that go back into the queue."""
import datetime as dt
import json
import os
import re
from pathlib import Path

from . import asking, common, repositories, states, trust

HOW_TO_ASK = ("a person is asked with `pulsar ask <issue> --text \"<one short question>\" --context <file>` and one of `--yes-no \"<effect of yes>\" \"<effect of no>\"`, "
              "or `--choice \"<option>\" \"<its effect>\"` two to four times, "
              "or neither for a free answer. `--best <n>` recommends one. It also moves the issue to `ready-for-human`")

WORDS_MOST, SENTENCES_MOST, CHAT_WORDS = 20, 3, 300


def writing_faults(text, chat=False):
    """What breaks the countable rules of WRITING.md, one line each: sentences over 20 words,
    paragraphs over 3 sentences, and in a chat message its length and more than one question.
    Code, tables, quotes, headings and links are left alone. Whether a text is clear, no
    count can say."""
    text = re.sub(r"^[ \t]*(```|~~~).*?(^[ \t]*\1[ \t]*$|\Z)", "\n", text, flags=re.S | re.M)
    text = re.sub(r"<!--.*?-->", "", text, flags=re.S)
    text = re.sub(r"`[^`\n]+`", "code", text)
    text = re.sub(r"!?\[([^\]\n]*)\]\([^)\n]*\)", r"\1", text)
    text = re.sub(r"<?https?://\S+", "link", text)
    blocks, now = [], []
    for line in text.splitlines() + [""]:
        bare = line.strip()
        item = re.match(r"(?:[-*+]|\d+[.)]) +(.*)", bare)
        if not bare or item or bare.startswith(("|", ">", "#")) or trust.HEADER.match(bare) or re.fullmatch(r"[-*_=]{3,}", bare):
            if now:
                blocks.append(now)
            now = [True, item.group(1)] if item else []
        else:
            now = now or [False]
            now.append(bare)
    faults, words, questions = [], 0, 0
    for item, *lines in blocks:
        whole = re.sub(r"[*_]{1,3}(?=\S)|(?<=\S)[*_]{1,3}", "", " ".join(lines))
        sentences = [s for s in re.split(r"(?<=[.!?:])\s+(?=[^a-z\s]|code\b|link\b)", whole) if s.strip()]
        for sentence in sentences:
            count = len([w for w in sentence.split() if re.search(r"\w", w)])
            words += count
            questions += sentence.rstrip("\"') ").endswith("?")
            if count > WORDS_MOST:
                faults.append(f"{count} words in one sentence, {WORDS_MOST} at most: \"{sentence[:90]}{'...' if len(sentence) > 90 else ''}\"")
        full = [s for s in sentences if not s.endswith(":")]
        if not item and len(full) > SENTENCES_MOST:
            faults.append(f"{len(full)} sentences in one paragraph, {SENTENCES_MOST} at most: \"{whole[:60]}...\"")
    if chat and words > CHAT_WORDS:
        faults.append(f"{words} words in the message, {CHAT_WORDS} at most: keep what the person must know or decide, and offer the rest")
    if chat and questions > 1:
        faults.append(f"{questions} questions in one message: ask the first one alone")
    return faults


def record_text(note, done, left, blocked, text, now):
    """A session's comment in the format of RECORD.md."""
    lines = [f"**{note['agent']}** · {note['tag']} · {now:%Y-%m-%d %H:%M}", ""]
    if text:
        lines += [text.strip(), ""]
    if done:
        lines += [f"- **Done:** {done}", f"- **Left:** {left or 'nothing'}", f"- **Blocked by:** {blocked or 'nothing'}"]
    return "\n".join(lines).strip() + "\n"


def mention(text):
    """Why a text would notify somebody on GitHub, or ""."""
    named = re.search(r"(?<![\w/.`])@[A-Za-z0-9][\w-]*", re.sub(r"```.*?```|`[^`]*`", "", text, flags=re.S))
    return f"`{named.group(0)}` would notify a person: write the name without the @, or in backquotes" if named else ""


def refuse_mention(text):
    if mention(text):
        common.die(mention(text))


KINDS = ("Experiment", "Try", "Points against the result", "Answer")  # of the entries in the notebook of a question (`notebook.py`)
ENTRY = re.compile(rf"^### ({'|'.join(KINDS)})\b(.*)$", re.M)


def cmd_record(args):
    """Post a session's comment. The agent, the session and the time are the runner's."""
    note_file = os.environ.get("PULSAR_SESSION")
    if not note_file:
        common.die("`pulsar record` writes an agent session's comment, and this is not one")
    if args.ask:
        common.die(HOW_TO_ASK)
    text = Path(args.text).read_text().strip() if args.text else ""
    if not args.done and not text.strip():
        common.die("say what changed with --done \"...\", or give a text with --text <file>")
    refuse_mention(f"{args.done} {args.left} {args.blocked_by} {text}")
    if ENTRY.search("\n".join((args.done, args.left, args.blocked_by, text))):
        common.die("this has the heading of an entry in the notebook: `pulsar notebook <n>` writes those. Give yours another heading")
    body = record_text(json.loads(Path(note_file).read_text()), args.done, args.left, args.blocked_by, text, dt.datetime.now())
    try:
        asking.comment(Path.cwd(), args.number, body)
    except (RuntimeError, ValueError, OSError) as error:
        common.die(f"could not comment on #{args.number}: {common.first_line(error)}")
    print(f"commented on #{args.number}")


BLOCKED_BY = re.compile(r"^Blocked by (job \w+|(?:#\d+(?:, )?)+)\.(?: Was: ([a-z-]+)\.)?", re.M)  # as azimuth's set_state.py writes it


def cmd_unblock(args):
    """Move each blocked issue whose blockers are all closed back into the queue. What blocks it says the
    newest comment `Blocked by #<m>.` of the agents or of a trusted person; a stranger's says nothing."""
    here, base = Path.cwd(), "repos/{owner}/{repo}/issues"
    try:
        policy, labels = trust.policy_of(here), states.state_labels(here, (*states.WORK_STATES, "needs-triage"))
        issues = [i for i in trust.gh_all(here, f"{base}?state=open") if "pull_request" not in i and trust.may(i.get("user"), policy, "queue")
                  and {label["name"] for label in i["labels"]} & {labels["blocked"], "blocked"}]
        hands = trust.writers_of(lambda *a: repositories.gh(here, *a), issues)
        for issue in issues:
            number, names = issue["number"], [label["name"] for label in issue["labels"]]
            notes = [m for c in trust.comments_of(here, number) if trust.standing(c.get("user"), policy) for m in BLOCKED_BY.finditer(c.get("body") or "")]
            if not notes or any(not trust.standing(h, policy) for h in hands.get(number, [])) or notes[-1][1].startswith("job "):
                continue  # blocked by hand, with no blocker named, or a stranger changed it: a person releases it. The watcher releases one of a job
            blockers = re.findall(r"\d+", notes[-1][1])
            if any(repositories.gh(here, f"{base}/{b}").get("state") != "closed" for b in blockers):
                continue
            back = "ready-for-agent" if notes[-1][2] in trust.QUEUE_STATES else "needs-triage"
            state_names = {*labels, *labels.values()}
            repositories.gh(here, f"{base}/{number}", "PATCH", {"labels": [n for n in names if n not in state_names] + [labels[back]]})
            repositories.gh(here, f"{base}/{number}/comments", "POST", {"body": f"Unblocked: {', '.join('#' + b for b in blockers)} closed."})
            print(f"#{number} {back}")
    except common.GH_FAULTS as error:
        common.die(f"could not read the blocked issues and who wrote their comments: {common.first_line(error)}")
