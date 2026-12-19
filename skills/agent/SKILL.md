---
name: agent
description: Add, change or remove a pulsar agent in this repository.
argument-hint: "[add|edit|remove] [name]"
disable-model-invocation: true
---

Agents are the files in `.pulsar/agents/`. They are protected: the guard hook blocks edits unless Claude Code was started with `PULSAR_HUMAN=1`. If an edit is blocked, tell the user to restart with that variable or to edit the file by hand, and stop.

Request: $ARGUMENTS

An agent file has frontmatter and a body:

- `name`: lower-case, one word.
- `can`: `code` (pushes branches, opens pull requests), `review` (posts the review status, merges) or `plan` (issues and labels only). Pick the narrowest that covers the job.
- `schedule`: a systemd calendar expression in the repository's time zone; check it with `systemd-analyze calendar "<expression>"`. Omit it for an agent that runs only in sprints or by hand.
- `max_minutes`, `max_tasks`: the session's budget.
- `model`: optional.
- Body: the agent's loop. State what it takes first, what one task is, and when a task is done. The shared rules live in `.pulsar/PROTOCOL.md`; leave them there.

Use the existing agent files as the model for tone and length. Commit the change on a branch and open a pull request; after it merges, run `/pulsar:sync`.
