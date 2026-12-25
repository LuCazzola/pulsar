---
name: sync
description: Use in a repo with .skills/pulsar/ right after a file in ~/.config/pulsar changed (an agent, a constellation, a method) or a pull request that changes .skills/pulsar/ merged, or when the user asks why a timer still has its old time.
---

What you say to the user is short and plain: the conclusion first, one fact in each sentence, a list for parallel things, and no fact lost.

Run `~/.local/share/pulsar/bin/pulsar sync .` in the repository root. It makes the timers on this computer match the person's team in `~/.config/pulsar`, and `.skills/pulsar/` on the default branch, as pushed to GitHub.

Report only what changed (`create`, `update`, `remove`), each with its schedule. When nothing changed, say so in one line. When it stops, give its reason. For an unverified sandbox, an unfinished setup, or a missing `.skills/pulsar/`, the fix is `/pulsar:init`.
