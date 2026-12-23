#!/usr/bin/env python3
"""The program of the coding agent in fake_agent.py, and a stand-in for `claude`: the name it is
started by says which. Both play the same scene, the JSON file $SCENE, each in its own format:
`text`, `state` (ok, bad, early), `sleep`, `silent`, and `calls`, the tool calls it tries.
A call goes through the guards first, as the real program does it. What happened is written to
$SEEN: the arguments, the variables, and the calls that ran."""
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

from repository_settings import from_repository

scene = json.loads(Path(os.environ["SCENE"]).read_text())
me = Path(sys.argv[0]).name
ACT = {"read": "look", "edit": "change", "write": "save", "search": "seek", "command": "run", "subagent": "helper"}
TOOL = {"read": "Read", "edit": "Edit", "write": "Write", "search": "Grep", "command": "Bash", "subagent": "Agent"}


def tell(**what):
    with open(os.environ["SEEN"], "a") as seen:
        seen.write(json.dumps(what) + "\n")


def fake_allows(order, call):
    event = {"act": ACT[call["kind"]], "in": os.getcwd(), "line": call.get("command", ""), "files": call.get("paths", []),
             "body": call.get("content", ""), "model": call.get("model")}
    if order["only"] and event["act"] not in order["only"]:
        return False
    for guard in order["ask"]:
        if event["act"] in guard["acts"]:
            done = subprocess.run(guard["with"], input=json.dumps(event), capture_output=True, text=True)
            if done.returncode != 0 or done.stdout.strip():
                return False
    return True


def claude_allows(settings, call):
    given = {"command": call.get("command", ""), "content": call.get("content", ""), "model": call.get("model")}
    if call.get("paths"):
        given["file_path"] = call["paths"][0]
    event = {"tool_name": TOOL[call["kind"]], "cwd": os.getcwd(), "tool_input": {k: v for k, v in given.items() if v}}
    if "tools" in given_args and event["tool_name"] not in given_args["tools"].split(","):
        return False
    for entry in settings.get("hooks", {}).get("PreToolUse", []):
        if re.fullmatch(entry["matcher"], event["tool_name"]):
            for hook in entry["hooks"]:
                if subprocess.run(hook["command"], shell=True, input=json.dumps(event), capture_output=True, text=True,
                                  env={**os.environ, "CLAUDE_PROJECT_DIR": os.getcwd()}).returncode == 2:
                    return False
    return True


def play(allows, order):
    time.sleep(scene.get("sleep", 0))
    if scene.get("silent"):
        print(scene["silent"], file=sys.stderr)
        sys.exit(1)
    for call in scene.get("calls", []):
        if allows(order, call):
            tell(ran=call)
    if scene.get("report"):
        Path(".pulsar-run/report.md").write_text(scene["report"])


if me == "claude":
    args = sys.argv[1:]
    if args == ["--version"]:
        print(scene.get("version", "2.1.356") + " (Claude Code)")
        sys.exit()
    if args == ["auth", "status"]:
        print(json.dumps(scene.get("login", {"loggedIn": True, "authMethod": "claude.ai"})))
        sys.exit()
    if "stream-json" in args:  # the question of its models, as the SDK asks it
        asked = json.loads(sys.stdin.readline())
        if "models" in scene:
            print(json.dumps({"type": "system"}))
            print(json.dumps({"type": "control_response", "response": {"subtype": "success", "request_id": asked["request_id"], "response": {"models": scene["models"]}}}))
        sys.exit()
    given = {k.lstrip("-"): v for k, v in zip(args, args[1:]) if k.startswith("-")}
    theirs = from_repository(args)
    given_args = given
    tell(program=me, env=dict(os.environ), order=given, thread=given.get("resume") or given.get("session-id"), again="resume" in given)
    settings = json.loads(given.get("settings", "{}"))
    settings.setdefault("hooks", {}).setdefault("PreToolUse", []).extend(theirs)
    play(claude_allows, settings)
    if scene.get("state") == "early":
        print("Background tasks still running after 600s; terminating", file=sys.stderr)
    print(json.dumps({"result": scene.get("text", "done"), "session_id": given.get("resume") or given.get("session-id") or "s-1",
                      "total_cost_usd": 0.5, "is_error": scene.get("state") == "bad"}))
else:
    order = json.load(sys.stdin)
    tell(program=me, env=dict(os.environ), order=order, thread=order["thread"], again=order["again"])
    play(fake_allows, order)
    print(f"thread\t{order['thread'] or 's-1'}\nprice\t0.5\nstate\t{scene.get('state', 'ok')}\nend\t{json.dumps(scene.get('text', 'done'))}")
