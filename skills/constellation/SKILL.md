---
name: constellation
description: Add, change or remove a pulsar constellation, one of its agents, or a builder method in this repository.
argument-hint: "[add|edit|remove] [name]"
disable-model-invocation: true
---

What you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`.

Request: $ARGUMENTS

A **constellation** is a set of agents that run one after another, in a fixed order. It runs on a schedule, or pass after pass with `/pulsar:restless`. An agent runs only as a member of one.

Use the existing files as the model for tone and length. When an edit is refused, `pulsar set questions` is on: tell the user to turn it off with `pulsar set questions off`, and stop.

## Constellation: `.skills/pulsar/constellations/<name>.toml`

- `description`: one sentence, what it is for.
- `agents`: the order. `"builder:elephant-goldfish"` picks a method for this constellation only.
- `loop`, `max_rounds`: agents of `agents`, next to each other, that run again while one of them finds work, at most `max_rounds` times.
- `runs`: how many runs follow one another at each start, 1 by default.
- `schedule`: a systemd calendar expression in the repository's time zone. Check it with `systemd-analyze calendar "<expression>"`. Leave it out for one that runs only by hand.
- `prefer`: titles of milestones to move first. The agents take other work when those have nothing ready.
- `target`: the collection branch its pull requests merge into, `agents/pulsar/main` when left out. A release line gets its own, such as `agents/pulsar/release-1.1`: the runner makes it. A target outside `agents/pulsar/` must exist already. Where GitHub has branch protection, `pulsar doctor` fails until a new collection branch has it, and says how.

Ready-made ones are in `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/constellations/`.

## Agent: `.skills/pulsar/agents/<name>.md`

- `name`: lower-case, one word.
- `can`: `code` (branches and pull requests), `review` (decides pull requests) or `plan` (issues and labels). Pick the narrowest that covers the job.
- `max_minutes`, `max_tasks`: the session's budget. Optional: `model`, `effort`, and `method`, the name of a file in `.skills/pulsar/methods/`.
- Body: what it takes first, what one task is, and when a task is done. Leave the shared rules in `.skills/pulsar/PROTOCOL.md`.

## Method: `.skills/pulsar/methods/<name>.md`

How an agent does one task. The builder has two: `lion` (one session does everything; cheap) and `elephant-goldfish` (the session plans and reviews, subagents with no memory implement; it costs more and catches more).

## Finish

Commit on a branch and open a pull request. When it is merged, use the `sync` skill. If the user merges it later, the timers follow at the next run or the next session here.
