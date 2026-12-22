---
name: constellation
description: Add, change or remove a pulsar constellation, one of its agents, or a builder method in this repository.
argument-hint: "[add|edit|remove] [name]"
disable-model-invocation: true
---

Everything you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`: the conclusion first, short sentences, lists, and no fact lost to brevity.

Request: $ARGUMENTS

A **constellation** is a set of agents that run one after another, in a fixed order, under the repository's rules. It runs on a schedule, and `/pulsar:restless` runs it pass after pass. The files are protected: in a session the user started, the guard hook asks the user for a yes on each edit. Say before the first edit that these questions will come. If an edit is refused outright (an older guard, or a session that skips permission questions), tell the user to run `/pulsar:init` for the update, to restart with `PULSAR_HUMAN=1`, or to edit the file by hand, and stop.

## Constellation: `.skills/pulsar/constellations/<name>.toml`

- `description`: one sentence, what it is for.
- `agents`: the order of execution. `"builder:elephant-goldfish"` picks a method for this constellation only.
- `prefer`: a list of milestone titles this constellation moves first. A preference, not a rule: the agents take other work when those are done or have nothing ready. `pulsar restless <constellation> --prefer "<title>"` sets it for one run.
- `target`: the collection branch its pull requests merge into. Omit it for `agents/pulsar/main`. A constellation for a release line names its own, such as `agents/pulsar/release-1.1`; the runner makes it from the default branch. A target outside `agents/pulsar/` must exist already. With the agents' GitHub App (`[identity] github_app` in `config.toml`), offer to protect a new collection branch once the runner made it, as "Branch protection" in `/pulsar:init` says, with the app's id as the source of `pulsar/review`: `pulsar doctor` fails until it is. Agents push and delete only their work branches, `agents/pulsar/<agent>/<name>`; every other branch, the target included, changes only through a pull request. The runner opens the pull request from a collection branch into the default branch, and the user approves it.
- `loop`, `max_rounds`: agents of `agents`, next to each other, that run again while one of them finds work, at most `max_rounds` times.
- `runs`: how many runs follow one another at each start, 1 by default. It differs from `/pulsar:restless`, which repeats until a deadline.
- `schedule`: a systemd calendar expression in the repository's time zone; check it with `systemd-analyze calendar "<expression>"`. Omit it for a constellation that runs only by hand or in a restless run.

Ready-made ones are in `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/constellations/`: `nightly-dev`, `morning-report`, `weekly-upkeep`, `midday-triage`, `hotfix`. Copy one, or write a new one from the same agents.

## Agent: `.skills/pulsar/agents/<name>.md`

- `name`: lower-case, one word.
- `can`: `code` (pushes branches, opens pull requests), `review` (posts the review status, merges) or `plan` (issues and labels only). Pick the narrowest that covers the job.
- `max_minutes`, `max_tasks`: the session's budget. `model`: optional.
- `method`: optional, a file in `.skills/pulsar/methods/`.
- Body: the agent's loop. State what it takes first, what one task is, and when a task is done. The shared rules live in `.skills/pulsar/PROTOCOL.md`; leave them there.

An agent runs only as a member of a constellation.

## Method: `.skills/pulsar/methods/<name>.md`

How an agent does one task. Two are shipped for the builder: `lion` (one session does everything; cheap) and `elephant-goldfish` (the session plans and reviews, memoryless subagents implement; costs more, catches more).

Use the existing files as the model for tone and length. Commit the change on a branch and open a pull request; once it merges, use the `sync` skill so the timers match. If the user merges it later, the timers follow at the next run or the next session opened here.
