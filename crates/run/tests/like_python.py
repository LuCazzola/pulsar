"""The Python program does its part on the same state folder, for `with_python.rs`. The part and its data come as JSON on
standard input, and `PULSAR_HOME` names the folder."""
import datetime as dt
import json
import sys

given = json.load(sys.stdin)
sys.path.insert(0, given["repository"])
from pulsar_core import history, repositories, spend  # noqa: E402


def budgets():
    """What each ledger says to each budget."""
    out = []
    for case in given["cases"]:
        repositories.config_of = lambda base, config=case["config"]: config
        started = dt.datetime.fromisoformat(case["started"])
        try:
            spent = spend.spent(case["repo"], started, case["run"] or None)
        except (ValueError, KeyError, TypeError, AttributeError):
            spent = None
        out.append({"over": spend.over(case["repo"], case["run"], started), "spent": spent})
    return out


def sessions():
    """Start and end so many sessions."""
    for _ in range(given["count"]):
        spend.end("demo", spend.begin("demo", "python", 60, "demo-squad"), 0.01)


def record():
    """The record of one run."""
    way = {"mode": "start", "run": 1, "of": 2}
    session = {"agent": "zoe", "outcome": "success", "line": "Did it.", "started": given["started"], "ended": given["started"], "cost_usd": 0.126}
    history.record_pass({"id": "demo-squad"}, dt.datetime.fromisoformat(given["started"]), "success", ["zoe: success (Did it.)"], [session], run=way)


print(json.dumps({"budgets": budgets, "sessions": sessions, "record": record}[given["part"]]()))
