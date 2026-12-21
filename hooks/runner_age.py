#!/usr/bin/env python3
"""At session start, in a repository with pulsar, says in one line when the installed runner
(the one the timers run) is older than this plugin. A plugin update does not replace it.
Any error is silent: a hook must never stop a session."""
import json
import os
import re
import sys
from pathlib import Path

PLUGIN_RUNNER = Path(__file__).resolve().parents[1] / "bin" / "pulsar"
INSTALLED = Path(os.environ.get("PULSAR_HOME") or Path.home() / ".local/share/pulsar") / "bin" / "pulsar"


def version_of(path):
    found = re.search(r'^VERSION = "([^"]+)"', path.read_text(), re.M)
    return found.group(1) if found else "0"


def key(version):
    return [int(n) for n in re.findall(r"\d+", version)]


def main():
    if os.environ.get("PULSAR_CAN"):  # an agent session: its runner is the one that started it
        return
    project = Path(os.environ.get("CLAUDE_PROJECT_DIR") or ".")
    if not (project / ".skills/pulsar/config.toml").is_file() or not INSTALLED.is_file():
        return
    mine, theirs = version_of(PLUGIN_RUNNER), version_of(INSTALLED)
    if key(theirs) < key(mine):
        print(json.dumps({"systemMessage": f"pulsar: the timers run the runner {theirs}, and the plugin is {mine}. "
                                           "Run /pulsar:init to update this repository and the runner."}))


if __name__ == "__main__":
    try:
        main()
    except Exception:
        pass
    sys.exit(0)
