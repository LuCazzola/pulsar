<p align="center"><img src="assets/logo.svg" alt="Pulsar logo" width="120"></p>

# Pulsar

> **pulsar**, *noun*: a small, dense star that turns without stopping and sends out a beam at
> intervals so regular that it can serve as a clock.

Agents that keep working on your repo while you sleep.

## A star that keeps time

A pulsar does one thing, and it never stops: it turns, and at each turn its beam passes over you.
You can set a clock by it.

Your repo can work the same way. You say where it must go, as milestones. Each night a team of
Claude Code agents takes one more turn: one plans the next tasks, one builds them, one reviews and
merges. In the morning the beam passes over you: one page says what merged, what is in progress,
and what waits for your answer.

Pulsar is a Claude Code plugin that sets this up. It runs on your own machine, on your own
subscription, with no server and no extra cost.

## The hard rules

**You decide where the repo goes. The agents decide nothing else for you.**

- **A sandbox first.** No agent is scheduled before the sandbox, a token for one repo and branch
  protection are verified.
- **A role is a limit, not a description.** A planner cannot push code and a builder cannot merge.
  A hook blocks the action; the agent's good intentions are not the control.
- **No merge without a second session.** A reviewer that did not write the code runs the checks
  and reads the diff before anything reaches your branch.
- **A gap becomes a question, not a guess.** When a milestone does not settle something, the agent
  asks you and takes other work.

## Install

```text
/plugin marketplace add LuCazzola/pulsar
/plugin install pulsar@pulsar
```

Then, in the repo the agents will work on:

```text
/pulsar:init
```

## What you get

| Piece | What it is |
|---|---|
| **Agents** | A planner, a builder, a reviewer, a gardener and a reporter. Each runs as a headless Claude Code session in a fresh clone |
| **Constellations** | A team of agents with an order, a schedule and a branch to merge into. The builder and the reviewer can loop in one run, so a review finding is fixed the same night |
| **A page for your phone** | `<repo>:Pulsar`, in the Claude app: the morning report, what waits for you, milestones, tasks, and how each constellation is set up. The runner keeps it current by itself |
| **Restless runs** | "Work on this for the next 72 hours": one constellation runs turn after turn, and waits out a spent usage limit |

Five constellations come ready:

| Constellation | Agents | Runs |
|---|---|---|
| `nightly-dev` | planner, then builder and reviewer in a loop | 01:00, every day |
| `morning-report` | reporter | 07:00, every day |
| `weekly-upkeep` | gardener, reviewer | Sunday, 05:00 |
| `midday-triage` | planner | 13:00, Monday to Friday |
| `hotfix` | builder and reviewer in a loop | When you start it |

Every agent runs on Opus 5.5 at high effort. That is not cheap: a task costs a builder session and
a reviewer session, so the planner keeps tasks large, one behaviour with its tests.

## The skills

| Skill | Runs | Does |
|---|---|---|
| `pulsar:init` | Once, by you | Interviews you, installs the files, verifies the sandbox, builds the phone page. Also updates a repo that already has pulsar |
| `pulsar:milestone` | When you want something built | Interviews you until the outcome, the evidence, the scope and the open decisions are settled, then creates the milestone |
| `pulsar:constellation` | When you change the team | Adds, edits or removes a constellation, an agent or a method |
| `pulsar:restless` | When you want it done now | Runs one constellation without pause for a number of hours |
| `pulsar:status` | When you ask | Says what changed and what is blocked, in the terminal |
| `pulsar:pause` | When you want silence | Stops every agent of the repo, or starts them again |

Every skill but one is started by you. `pulsar:sync` is started by Claude: when a change to `.skills/pulsar/` merges, it makes the timers on your machine match. Each run also does it before it starts, so no agent works from old settings.

## What init changes in your repo

Everything Pulsar installs lives in `.skills/pulsar/`: the agents, the constellations, the rules, the
protocol, the guard hook. It sits under `.skills/`, the one folder that the plugins of this set share (meridian uses `.skills/meridian/`). Three things sit outside that folder:

- Two hook entries in `.claude/settings.json`: the guard, which runs in every session, and a sync when you open Claude Code in the repo
- A short block in `CLAUDE.md`
- On GitHub: branch protection on the default branch, a label for each work state, and your
  milestones

From then on the default branch takes changes only through a pull request, yours included.

Outside the repo, on your machine: the runner in `~/.local/share/pulsar/`, one systemd user timer
for each scheduled constellation, and a token file for the repo.

## The set

Pulsar is one of three plugins. Each works alone, and they use each other when a repo has them.

- [parallax](https://github.com/LuCazzola/parallax): docs that follow the code. With it, agents
  start from the docs and keep them current.
- meridian: development rules, check commands and tickets. With it, agents obey its rules and use
  its work states.

## Status

Written and unit-tested. Not yet proven on a real repo: no real nightly run, no run with the Bash
sandbox on, no real timers. Expect faults. [docs/design.md](docs/design.md) holds the design and
the list of what is unproven.

## Requirements

- Claude Code, on a personal plan
- Linux with systemd
- Python 3.11+, `git`, `gh`, `bubblewrap` and `socat`

## Development

```bash
bash tests/test_guard.sh
bash tests/test_runner.sh
python3 tests/test_state.py
claude plugin validate .
```

## License

MIT
