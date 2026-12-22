---
name: sync
description: Use in a repo with .skills/pulsar/ right after a pull request that changes .skills/pulsar/ merges (a constellation, an agent, a schedule, the config), or when the user says such a change is merged or asks why a timer still has its old time.
---

Everything you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`: the conclusion first, short sentences, lists, and no fact lost to brevity.

Run `~/.local/share/pulsar/bin/pulsar sync .` in the repository root. It reads `.skills/pulsar/` from the default branch as pushed to GitHub and makes the timers on this machine match: unmerged and unpushed changes do not count.

Report only what changed (`create`, `update`, `remove` lines), each with its schedule. When nothing changed, say so in one line. When it stops, give its reason and the fix: an unverified sandbox, a setup that is not finished on this computer, or a missing `.skills/pulsar/` means `/pulsar:init`.
