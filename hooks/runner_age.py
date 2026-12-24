#!/usr/bin/env python3
"""At session start, in a repository with pulsar, says in one line when the installed runner
(the one the timers run) is older than this plugin. A plugin update does not replace it.
Any error is silent: a hook must never stop a session."""
import json
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def main():
    if os.environ.get("PULSAR_CAN"):  # an agent session: its runner is the one that started it
        return
    project = Path(os.environ.get("CLAUDE_PROJECT_DIR") or ".")
    if not (project / ".skills/pulsar/config.toml").is_file():
        return
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(ROOT))
    from pulsar_core import common, installing
    if not common.INSTALLED.is_file():
        return
    mine, theirs = common.VERSION, installing.file_version(common.INSTALLED) or "0"
    if common.version_key(theirs) < common.version_key(mine):
        print(json.dumps({"systemMessage": f"pulsar: the timers run the runner {theirs}, and the plugin is {mine}. "
                                           "Run /pulsar:init to update this repository and the runner."}))


if __name__ == "__main__":
    try:
        main()
    except Exception:
        pass
    sys.exit(0)
