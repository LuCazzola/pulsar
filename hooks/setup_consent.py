#!/usr/bin/env python3
"""Before `pulsar setup apply --plan <n> --allow ...` runs in a Claude session, this hook shows the
person the plan as the program wrote it, and asks. The program takes a plan only when this
question was shown for it, so words of a model are no yes. It stops a slip, not a disguise: a
session that writes the note itself, or drops CLAUDECODE, passes for a person."""
import json
import os
import re
import sys
import time
from pathlib import Path

PLANS = Path(os.environ.get("PULSAR_HOME") or Path.home() / ".local/share/pulsar") / "setup" / "plans"


def answer(decision, reason):
    print(json.dumps({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": decision,
                                             "permissionDecisionReason": reason}}))


def main():
    event = json.load(sys.stdin)
    command = (event.get("tool_input") or {}).get("command", "")
    if not re.search(r"\bsetup\s+apply\b", command) or "--plan" not in command:
        return
    numbers = set(re.findall(r"--plan[\s=]+[\"']?([0-9a-f]{10})\b", command))
    allows = re.findall(r"--allow[\s=]+[\"']?([a-z,]+)", command)
    if len(numbers) != 1 or len(allows) > 1 or command.count("--plan") != 1:
        return answer("deny", "pulsar setup: write one plan number and one --allow list in the command, as `pulsar setup plan` prints it.")
    number, allow = numbers.pop(), [a for a in (allows or [""])[0].split(",") if a]
    if os.environ.get("PULSAR_CAN"):
        return answer("deny", "pulsar setup is the owner's; an agent session does not run it.")
    if event.get("permission_mode") in ("bypassPermissions", "dontAsk") and os.environ.get("PULSAR_HUMAN") != "1":
        return answer("deny", "pulsar setup needs the person's yes, and this session shows no question. "
                              f"The person runs in a terminal: {command}")
    try:
        text = json.loads((PLANS / f"{number}.json").read_text())["text"]
        (PLANS / f"{number}.asked").write_text(json.dumps({"allow": allow, "at": time.time()}))
    except (OSError, ValueError, KeyError):
        return answer("deny", f"pulsar setup: there is no plan {number}. Run `pulsar setup plan` first.")
    if os.environ.get("PULSAR_HUMAN") != "1":
        answer("ask", f"{text}\n\nAllowed on GitHub: {', '.join(allow) or 'nothing'}. Say yes to start this setup.")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:  # without a note the program refuses, so a fault here lets nothing through
        print(f"pulsar setup: the question could not be shown: {error}", file=sys.stderr)
    sys.exit(0)
