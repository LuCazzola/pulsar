---
name: dashboard
description: Open the local pulsar dashboard for this repository.
disable-model-invocation: true
---

Everything you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`: the conclusion first, short sentences, lists, and no fact lost to brevity.

Start the dashboard in the background from the repository root with `pulsar dashboard`, then give the user the address it prints (default http://127.0.0.1:8377/). Pass `--port <n>` when the port is taken.

The page shows milestones with their tasks, what needs the human, open pull requests, agents and recent runs, and lets the user create and edit milestones, add tasks, return a stuck task to the agents, run or switch off an agent, and pause everything. It listens on this machine only and uses the user's own `gh` login.
