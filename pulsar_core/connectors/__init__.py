"""The connectors of this runner: every module of this folder that has a CONNECTOR."""
import importlib
import sys
from pathlib import Path

from .base import GUARANTEES, Agent, ConnectorError, Guard, Policy, Session, State, TimedOut, Timer

DEFAULT_AGENT = "claude-code"  # an agent file with no `harness`

__all__ = ["GUARANTEES", "Agent", "ConnectorError", "Guard", "Policy", "Session", "State", "TimedOut", "Timer",
           "DEFAULT_AGENT", "AGENTS", "TIMERS", "agent", "timer", "missing"]

# Loaded at once, not when needed: a run of many hours then holds one version whole.
_found = [importlib.import_module(f"{__name__}.{path.stem}").CONNECTOR
          for path in sorted(Path(__file__).parent.glob("*.py")) if path.stem not in ("__init__", "base")]
AGENTS = {c.id: c for c in sorted((c for c in _found if isinstance(c, Agent)), key=lambda c: (c.id != DEFAULT_AGENT, c.id))}
TIMERS = {c.id: c for c in _found if isinstance(c, Timer)}


def agent(id_=""):
    found = AGENTS.get(id_ or DEFAULT_AGENT)
    if found is None:
        raise ConnectorError(f"there is no connector for the coding agent '{id_}', only {', '.join(AGENTS)}")
    return found


def timer():
    """The timer of this system. One system has one; a new connector says here which it serves."""
    if not sys.platform.startswith("linux"):
        raise ConnectorError(f"pulsar has no timer for this system ({sys.platform}), only for Linux with systemd")
    return TIMERS["systemd"]


def missing(connector):
    """The guarantees that this coding agent does not hold, in words; [] when it may run."""
    return [f"{name} ({what})" for name, what in GUARANTEES.items() if name not in connector.holds]
