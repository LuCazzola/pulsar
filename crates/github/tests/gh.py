#!/usr/bin/env python3
"""A stand-in for `gh api`. `answers.json` beside its folder has "<METHOD> <path>" to its answer, without the query; {"status": 502}
is an error, and a text is printed as it is. A list comes in pages of 100. As GitHub does, it gives those of an activity by a cursor
alone, and takes no notice of `page` there. `log` gets one line for each call. After a call that starts with the text in `pause-at`,
the person pauses the repository. At one that starts with the text in `kill-at`, the program that asks is killed."""
import json
import os
import re
import signal
import sys
from pathlib import Path

HOME = Path(__file__).resolve().parents[1]
args = sys.argv[1:]
method, target = args[args.index("-X") + 1], next(a for a in args[1:] if "/" in a or a in ("user", "graphql")).replace("{owner}/{repo}", "acme/demo")
body = json.loads(sys.stdin.read()) if "--input" in args else None
path, _, query = target.partition("?")
asked = dict(part.partition("=")[::2] for part in query.split("&"))
with open(HOME / "log", "a") as log:
    log.write(json.dumps([method, target, body], sort_keys=True) + "\n")
wanted = HOME / "pause-at"
if wanted.exists() and f"{method} {target}".startswith(wanted.read_text()):
    (HOME / "state/paused").mkdir(exist_ok=True)
    (HOME / "state/paused/demo").touch()
wanted = HOME / "kill-at"
if wanted.exists() and f"{method} {target}".startswith(wanted.read_text()):
    os.kill(os.getppid(), signal.SIGKILL)

answer = json.loads((HOME / "answers.json").read_text()).get(f"{method} {path}" if path == "user" else f"{method} /{path}", {"status": 404})
if isinstance(answer, dict) and "status" in answer:
    sys.exit(f"gh: a fault of GitHub (HTTP {answer['status']})")
link = ""
if isinstance(answer, list):
    by_cursor = path.endswith("/activity")
    if not by_cursor:
        answer = [one for one in answer if asked.get("state", "all") in ("all", one.get("state", asked.get("state")))]
        if "milestone" in asked:
            answer = [one for one in answer if str((one.get("milestone") or {}).get("number", "none")) == asked["milestone"]]
    start = int((re.fullmatch(r"Y(\d+)%3D", asked.get("after", "")) or [0, 0])[1]) if by_cursor else 100 * (int(asked.get("page", 1)) - 1)
    if by_cursor and answer[start + 100:]:
        link = f'Link: <https://github.example/activity?per_page=100&after=Y{start + 100}%3D>; rel="next"\r\n'
    answer = answer[start:start + 100]
if "--include" in args:
    sys.stdout.write(f"HTTP/2.0 200 OK\nContent-Type: application/json\r\n{link}\r\n")
print(answer if isinstance(answer, str) else json.dumps(answer))
