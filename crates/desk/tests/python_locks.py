"""The locks of Python 0.3.22, for `locks.rs`. Each line on standard input is one act as JSON, and each line on standard output
is its answer: "" when it worked, else what the agent is told. This goes away with the Python program."""
import json
import sys
import time
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[3]))
from pulsar_core import locks  # noqa: E402

clock, late = time.time, [0]
locks.time = mock.Mock(time=lambda: clock() + late[0])
mine = locks.Locks({"id": sys.argv[1], "agent": "x", "can": "code", "repo": "demo", "url": "https://github.com/acme/demo.git"})


def do(act):
    late[0] += act.get("later", 0)
    if act["do"] == "take":
        with mine.hands() as hands:
            if "meet" in act:  # both programs say that they are ready, and go on together
                Path(act["meet"][0]).touch()
                while not Path(act["meet"][1]).exists():
                    time.sleep(.0002)
                time.sleep(act["wait"])
            mine.take(act["name"], hands)
    elif act["do"] == "renew":
        mine.signed = 0
        mine.renew()
        return " ".join(sorted(mine.lost))
    elif act["do"] == "free":
        mine.free()
    return ""


for line in sys.stdin:
    try:
        said = do(json.loads(line))
    except locks.No as why:
        said = str(why)
    print(json.dumps(said), flush=True)
