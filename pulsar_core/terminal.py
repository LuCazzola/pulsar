"""The person at this program: whether somebody can answer it, the one form of a yes, and their browser."""
import os
import sys

from . import connectors, paint


def in_agent_session():
    """Whether this command runs inside a coding agent's session, whose chat would keep a secret."""
    return any(agent.in_session() for agent in connectors.AGENTS.values())


def at_terminal():
    """Whether a person sits at this program and can answer it."""
    return sys.stdin.isatty() and not in_agent_session()


def says_yes(question):
    """The one form of a yes or no in a terminal: Enter is yes."""
    return input(paint.text(f"{question} [Y/n] ")).strip().lower() in ("", "y", "yes")


def browser_here():
    """Whether this computer has a browser that the person sees. Not in a remote shell."""
    if any(os.environ.get(k) for k in ("SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT")) or os.environ.get("PULSAR_CAN"):
        return False
    if sys.platform != "darwin" and not (os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY")):
        return False
    import webbrowser
    try:
        return bool(webbrowser.get())
    except webbrowser.Error:
        return False


def open_here(url):
    """Open a page in the person's browser on this computer. False when there is none."""
    import webbrowser
    try:
        return browser_here() and webbrowser.open(url)
    except (webbrowser.Error, OSError):
        return False
