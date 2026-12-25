"""The Python program does its part of a talk on the same state folder, for `talks.rs`. Its arguments: the repository, the part, the
talk and the address."""
import json
import sys

sys.path.insert(0, sys.argv[1])
from pulsar_core.bridge import job_talks, talks  # noqa: E402

part, talk, url = sys.argv[2:]
if part == "answer":
    talks.answer("demo", talk, 1, "A script.")
elif part == "turn":
    talks.turn("demo", url, talk)
print(json.dumps({"talks": talks.shown("demo"), "jobs": job_talks.shown("demo")}))
