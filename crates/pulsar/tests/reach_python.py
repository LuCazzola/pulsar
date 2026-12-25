"""What Python lets a session reach, for `reach.rs`: the policy, `reads.json` and `session.json`. The input is JSON on standard input."""
import json
import sys
from dataclasses import asdict, replace
from pathlib import Path

given = json.load(sys.stdin)
sys.path.insert(0, given["repository"])
from pulsar_core import connectors, login_guard, trust, workcopy  # noqa: E402

trust.my_id = lambda: given["me"]  # it would ask GitHub
work = Path(given["work"])
policy = login_guard.session_policy(given["settings"], work, connectors.agent())
workcopy.write_session(work, given["routine"], given["settings"], given["tag"], "", given["questions"])
print(json.dumps({
    "policy": asdict(replace(policy, guards=[])),
    "reads": json.loads((work.parent / "reads.json").read_text()), "note": json.loads((work.parent / "session.json").read_text())}))
