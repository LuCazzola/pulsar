#!/usr/bin/env python3
"""A stand-in for Claude Code. `says.json` has its last messages, one for each session, and `heard` gets one line for each. An
object is written as JSON, and {"sleep": <seconds>} takes that long. It tries `gh` as the session could."""
import json
import os
import subprocess
import sys
import time
from pathlib import Path

home = Path(__file__).resolve().parents[1]
said = json.loads((home / "says.json").read_text())
now = said.pop(0)
(home / "says.json").write_text(json.dumps(said))
gh = subprocess.run(["gh", "api", "-X", "GET", "user"], capture_output=True).returncode
args = sys.argv[1:]
files = sorted(str(path) for path in Path(".").rglob("*") if path.is_file())
with open(home / "heard", "a") as heard:
    heard.write(json.dumps({"args": args, "prompt": args[args.index("-p") + 1], "settings": json.loads(args[args.index("--settings") + 1]),
                            "cwd": os.getcwd(), "files": files, "env": dict(os.environ), "gh": gh}) + "\n")
if isinstance(now, dict) and "sleep" in now:
    time.sleep(now["sleep"])
print(json.dumps({"result": now if isinstance(now, str) else json.dumps(now), "session_id": "s-1", "is_error": False, "total_cost_usd": 0.5}))
