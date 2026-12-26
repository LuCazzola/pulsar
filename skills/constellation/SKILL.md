---
name: constellation
description: Add, change or remove a pulsar constellation or a builder method of this person.
argument-hint: "[add|edit|remove] [name]"
disable-model-invocation: true
---

What you say to the user is short and plain: the conclusion first, one fact in each sentence, a list for parallel things, and no fact lost.

Request: $ARGUMENTS

A **constellation** is a set of agents that run one after another, in a fixed order. It runs on a schedule, or pass after pass with `/pulsar:restless`. An agent runs only as a member of one.

A constellation is the person's own. No file in a repository makes one.

**The short way:** `~/.local/share/pulsar/bin/pulsar constellation add <name> <agent> <agent> --schedule "<expression>"`, `agents <name> <agent> <agent>`, `remove <name>`, or `back <name>`. The control page does the same. A file is for more: a loop, a target, one for all projects. A new kind of agent is `/pulsar:agent`.

## Constellation: `~/.config/pulsar/constellations/<name>.toml`

That is for all projects. `~/.config/pulsar/<repo>/constellations/` is for this one. One of pulsar's own names takes the place of pulsar's.

- `description`: one sentence, what it is for.
- `agents`: the order. `"builder:elephant-goldfish"` picks a method for this constellation only.
- `loop`, `max_rounds`: agents of `agents`, next to each other, that run again while one of them finds work, at most `max_rounds` times.
- Lines, in place of `agents` and `loop`: `first = ["planner"]`, then a table for each line, `[branches.<name>]` with its `agents`. After the first agents, only a line with a ready task runs. `mark = "<label>"` gives a line the issues with that label; one line has no mark and takes the others. The planner sets the marks. The agents of a line run again up to `max_rounds` times.
- `runs`: how many runs follow one another at each start, 1 by default.
- `schedule`: a systemd calendar expression in the repository's time zone. Check it with `systemd-analyze calendar "<expression>"`. Leave it out for one that runs only by hand.
- `finish_line` (`closed` or `open`), `task_size` (`large` or `small`), `security` (`listed` or `open`): how strict the work is. The first one of each is the usual one. A milestone may set others under `## How to work`.
- `prefer`: titles of milestones to move first. The agents take other work when those have nothing ready.
- `target`: the collection branch its pull requests merge into, `agents/pulsar/main` when left out. A release line gets its own, such as `agents/pulsar/release-1.1`: the runner makes it. A target outside `agents/pulsar/` must exist already.

Ready-made ones are built into the program: `dream-team`, `dev-squad`, `research-lab`, `code-gardeners`, `task-radar` and `bug-squad`. `pulsar list` shows those that this computer runs. A file looks like this:

```toml
description = "Builds what the planner queued, and reviews it."
agents = ["planner", "builder", "reviewer"]
loop = ["builder", "reviewer"]
max_rounds = 3
schedule = "*-*-* 01:00:00"
```

## Method: `~/.config/pulsar/methods/<name>.md`

How an agent does one task. The builder has two: `lion` (one session does everything; cheap) and `elephant-goldfish` (the session plans and reviews, subagents with no memory implement; it costs more and catches more).

## Finish

Use the `sync` skill: the timers follow. A colleague gets it with `pulsar team save <file>`.
