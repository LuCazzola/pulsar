#!/usr/bin/python3 -I
"""Stands in for `pulsar open --pipe` while a picture of the window is taken: two repositories, the second one paused."""
import json
import sys

assert sys.argv[1:] == ["open", "--pipe"], sys.argv
ANSWERS = {
    "version": {"version": "1.2.3"},
    "repositories": {"repos": [{"repo": "tidepool", "paused": False, "reason": ""}, {"repo": "lighthouse", "paused": True, "reason": ""}]},
    "linking": {"running": False, "steps": []},
}
for line in sys.stdin:
    asked = json.loads(line)
    print(json.dumps({"id": asked["id"], "answer": ANSWERS[asked["ask"]]}), flush=True)
