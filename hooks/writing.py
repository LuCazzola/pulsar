#!/usr/bin/env python3
"""At the end of an answer in a session that uses a pulsar skill: checks the answer against the
countable rules of WRITING.md, and asks for one rewrite when it breaks them badly. Never two:
Claude Code says when a stop hook already sent the answer back (`stop_hook_active`).
Any error is silent: a hook must never stop a session."""
import json
import os
import re
import sys
from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
from pathlib import Path

RUNNER = Path(__file__).resolve().parents[1] / "bin" / "pulsar"
SKILL = re.compile(rb'<command-name>/?([\w:-]+)</command-name>|"name":\s*"Skill",\s*"input":\s*\{\s*"skill":\s*"([\w:-]+)"')
TAIL = 4_000_000  # bytes of the transcript that are read
FEW = 3  # sentences a little too long are not worth a second answer


def in_pulsar_skill(transcript):
    """Whether the last skill or command of the session is one of pulsar's."""
    with open(transcript, "rb") as handle:
        handle.seek(0, 2)
        handle.seek(max(0, handle.tell() - TAIL))
        used = SKILL.findall(handle.read())
    return bool(used) and (used[-1][0] or used[-1][1]).startswith(b"pulsar:")


def main():
    event = json.load(sys.stdin)
    answer = event.get("last_assistant_message") or ""
    if os.environ.get("PULSAR_CAN") or event.get("stop_hook_active") or not answer.strip():
        return
    if not in_pulsar_skill(event["transcript_path"]):
        return
    sys.dont_write_bytecode = True
    loader = SourceFileLoader("pulsar_runner", str(RUNNER))
    runner = module_from_spec(spec_from_loader("pulsar_runner", loader))
    loader.exec_module(runner)
    faults = runner.writing_faults(answer, chat=True)
    if len(faults) < FEW and not any("in the message" in f or "in one message" in f for f in faults):
        return
    print(json.dumps({"decision": "block", "reason":
                      "pulsar: this answer breaks the writing rules of pulsar's skills. Send it once more, shorter, and lose no fact "
                      "the person needs. Do not mention this check.\n- " + "\n- ".join(faults[:8])}))


if __name__ == "__main__":
    try:
        main()
    except Exception:
        pass
    sys.exit(0)
