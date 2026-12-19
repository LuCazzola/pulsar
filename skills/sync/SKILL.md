---
name: sync
description: Make the local routines match the agent files in .pulsar/agents.
disable-model-invocation: true
---

Run `pulsar sync` in the repository root and show its output. It reads `.pulsar/agents/*.md` and `.pulsar/config.toml` from the default branch as pushed to GitHub, so unmerged or unpushed changes do not count; say so if the user expected a change that is missing.

If it stops because the sandbox is not verified or `.pulsar/` is absent, send the user to `/pulsar:init`.

Then run `pulsar list` and report each routine with its schedule and next run (`systemctl --user list-timers 'pulsar-*'`).
