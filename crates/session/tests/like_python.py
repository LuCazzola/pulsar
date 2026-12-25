"""Start one session with Python's connector for Claude Code, for `start.rs`: it comes as JSON on standard input."""
import json
import sys
from pathlib import Path

given = json.load(sys.stdin)
sys.path.insert(0, given["repository"])
from pulsar_core import connectors  # noqa: E402

policy = given["policy"]
guards = [connectors.Guard(one["command"], tuple(one["kinds"])) for one in policy.pop("guards")]
connectors.agent().run(connectors.Session(
    given["prompt"], Path(given["work"]), given["env"], Path(given["account"]), id=given["id"], resume=given["resume"], name=given["name"],
    model=given["model"], effort=given["effort"], policy=connectors.Policy(guards=guards, **policy), limit=30,
    command_minutes=given["command_minutes"], errors=Path(given["errors"]), read_only=given["read_only"]))
