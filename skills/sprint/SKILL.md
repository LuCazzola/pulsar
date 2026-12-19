---
name: sprint
description: Run this repository's pulsar agents back to back for a set number of hours, optionally toward a goal.
argument-hint: "<hours> [goal]"
disable-model-invocation: true
---

Start a sprint: planner, builder and reviewer run one after another, cycle after cycle, until the deadline or until every agent reports nothing to do.

Arguments: $ARGUMENTS. The first is the number of hours; the rest is the goal.

1. The repository name is the last part of `git remote get-url origin`, lower-case, without `.git`. `pulsar list` must show its agents; otherwise send the user to `/pulsar:sync`.
2. Tell the user the sprint draws on the same subscription usage as their own sessions, then start it detached so it outlives this session:

   ```bash
   systemd-run --user --unit "pulsar-sprint-<repo>" --setenv=PATH="$PATH" --setenv=CLAUDE_CONFIG_DIR="${CLAUDE_CONFIG_DIR:-$HOME/.claude}" \
     ~/.local/share/pulsar/bin/pulsar sprint <repo> --hours <hours> --goal "<goal>"
   ```

3. Report how to follow it (`journalctl --user -u pulsar-sprint-<repo> -f`, or the dashboard) and how to stop it (`/pulsar:pause`, which stops the next session from starting, or `systemctl --user stop pulsar-sprint-<repo>`).
