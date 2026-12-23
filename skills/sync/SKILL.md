---
name: sync
description: Use in a repo with .skills/pulsar/ right after a pull request that changes .skills/pulsar/ merges (a constellation, an agent, a schedule, the config), or when the user says such a change is merged or asks why a timer still has its old time.
---

What you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`.

Run `~/.local/share/pulsar/bin/pulsar sync .` in the repository root. It makes the timers on this computer match `.skills/pulsar/` on the default branch, as pushed to GitHub.

Report only what changed (`create`, `update`, `remove`), each with its schedule. When nothing changed, say so in one line. When it stops, give its reason. For an unverified sandbox, an unfinished setup, or a missing `.skills/pulsar/`, the fix is `/pulsar:init`.
