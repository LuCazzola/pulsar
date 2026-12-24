#!/usr/bin/env python3
"""Before `pulsar setup apply --plan <n>` runs in a Claude session, this hook shows the
person the plan as the program wrote it, and asks. A yes runs the command with a word added that
is made for this one question: the program takes a plan only with that word, and only when the
text that was shown is the text that it makes itself. The answer counts for the whole command, so nothing may stand
beside that call. A no leaves nothing that a later command could
use. It stops a slip, not a disguise: a session that writes the note itself, or drops
CLAUDECODE, passes for a person."""
import hashlib
import json
import os
import re
import secrets
import sys
import time
from pathlib import Path

PLANS = Path(os.environ.get("PULSAR_HOME") or Path.home() / ".local/share/pulsar") / "setup" / "plans"


def answer(decision, reason, **more):
    print(json.dumps({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": decision,
                                             "permissionDecisionReason": reason, **more}}))


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def main():
    event = json.load(sys.stdin)
    given = event.get("tool_input") or {}
    command = given.get("command", "")
    if not re.search(r"\bsetup\s+apply\b", command) or "--plan" not in command:
        return
    if "--yes" in command:
        return answer("deny", "pulsar setup: only the person's answer adds `--yes`. Leave it out.")
    alone = re.fullmatch(r"""\s*(python3 )?("[^"$`\\\n]*/pulsar"|(\$\{?CLAUDE_PLUGIN_ROOT\}?|"\$\{?CLAUDE_PLUGIN_ROOT\}?")/bin/pulsar|([\w.~+/-]*/)?pulsar) setup apply --plan[ =]([0-9a-f]{10})\s*""", command)
    if not alone:
        return answer("deny", "pulsar setup: write `pulsar setup apply --plan <number>` as a command of its own, with the number that `pulsar setup plan` prints, "
                      "and nothing beside it.")
    number = alone[5]
    if os.environ.get("PULSAR_CAN"):
        return answer("deny", "pulsar setup is the owner's; an agent session does not run it.")
    by_word = os.environ.get("PULSAR_HUMAN") == "1"  # the person started this session with it, and wants no question
    if event.get("permission_mode") in ("bypassPermissions", "dontAsk") and not by_word:
        return answer("deny", "pulsar setup needs the person's yes, and this session shows no question. "
                              f"The person runs in a terminal: {command}")
    word = secrets.token_hex(16)
    try:
        text = json.loads((PLANS / f"{number}.json").read_text())["text"]
        note = PLANS / f"{number}.asked"
        note.write_text(json.dumps({"at": time.time(), "yes": digest(word), "text": digest(text)}))
        note.chmod(0o600)
    except (OSError, ValueError, KeyError):
        return answer("deny", f"pulsar setup: there is no plan {number}. Run `pulsar setup plan` first.")
    answer("allow" if by_word else "ask", f"{text}\n\nSay yes to start this setup.",
           updatedInput={**given, "command": command.replace("--plan", f"--yes {word} --plan")})


if __name__ == "__main__":
    try:
        main()
    except Exception as error:  # without the word the program refuses, so a fault here lets nothing through
        print(f"pulsar setup: the question could not be shown: {error}", file=sys.stderr)
    sys.exit(0)
