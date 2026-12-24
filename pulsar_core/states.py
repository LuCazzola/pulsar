"""The work states of a task, their labels, and the names that pulsar gives on GitHub."""
import tomllib
from pathlib import Path

HUMAN_STATE = "ready-for-human"

WORK_STATES = ["ready-for-agent", "in-progress", "in-review", "changes-requested", "blocked", "ready-for-human"]

# The label azimuth gives a state when its `[labels]` table does not name one.
AZIMUTH_DEFAULTS = {"ready-for-human": "needs-human"}


def labels_of(text, states=WORK_STATES):
    """Work state -> label, from the text of azimuth.toml. The state's own name where a repository has no such file (None)."""
    if text is None:
        return {state: state for state in states}
    try:
        named = tomllib.loads(text).get("labels", {})
    except ValueError:
        named = {}
    return {state: named.get(state) or AZIMUTH_DEFAULTS.get(state, state) for state in states}


def state_labels(checkout, states=WORK_STATES):
    file = Path(checkout) / ".skills/azimuth/azimuth.toml"
    return labels_of(file.read_text() if file.exists() else None, states)


def move_issue(hands, labels, number, state):
    """Give an issue one work state, as azimuth's own script does it."""
    ours = {labels.get(s, s) for s in WORK_STATES}
    now = [label["name"] for label in hands.api(f"/issues/{number}").get("labels", [])]
    hands.api(f"/issues/{number}", "PATCH", {"labels": [n for n in now if n not in ours] + [labels.get(state, state)]})


BUCKET = "Issueless"  # the milestone that holds every open issue no other milestone claims
ISSUELESS = ("Every open issue that no other milestone claims. Its goal is its name: no open issue left. Always open; "
             "the runner fills it, the planner questions its oldest issues against the code, and moves an issue out when "
             "another milestone needs it.")
REVIEW = "pulsar/review"  # the commit status that lets a pull request merge
