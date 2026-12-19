<p align="center"><img src="assets/logo.svg" alt="Pulsar logo" width="120"></p>

# Pulsar

> **pulsar**, *noun*: a star that turns without stopping and sends out a beam at intervals so
> regular that it can serve as a clock.

Agents that keep working on your repo while you sleep.

## A star that keeps time

You say where the repo must go, as milestones. Each night a team of Claude Code agents takes one
more turn: one plans, one builds, one reviews and merges. In the morning one page tells you what
merged and what waits for your answer.

Pulsar is a Claude Code plugin that sets this up, on your own machine and your own subscription.

## The hard rules

**You decide where the repo goes. The agents decide nothing else for you.**

- **A sandbox first.** No agent is scheduled before it is verified.
- **A role is a limit.** A planner cannot push code, a builder cannot merge. A hook blocks it.
- **No merge without a second session.** A reviewer that did not write the code checks it.
- **A gap becomes a question, not a guess.** The agent asks you and takes other work.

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

| Constellation | Agents | Runs |
|---|---|---|
| `nightly-dev` | planner, then builder and reviewer in a loop | 01:00, every day |
| `morning-report` | reporter | 07:00, every day |
| `weekly-upkeep` | gardener, reviewer | Sunday, 05:00 |
| `midday-triage` | planner | 13:00, Monday to Friday |
| `hotfix` | builder and reviewer in a loop | When you start it |

A **constellation** is a team of agents with an order, a schedule and a branch to merge into.

You follow the work on **a page for your phone**, `<repo>:Pulsar`, in the Claude app. It stays
current by itself.

Every agent runs on Opus 5.5 at high effort. That is not cheap, so the planner keeps tasks large.

## The skills

| Skill | Runs | Does |
|---|---|---|
| `pulsar:init` | Once, by you | Interviews you, installs the files, verifies the sandbox, builds the phone page |
| `pulsar:milestone` | When you want something built | Interviews you until nothing is left open, then creates the milestone |
| `pulsar:restless` | When you want it done now | Runs one constellation without pause for a number of hours |
| `pulsar:constellation` | When you change the team | Adds, edits or removes a constellation or an agent |
| `pulsar:status` | When you ask | Says what changed and what is blocked |
| `pulsar:pause` | When you want silence | Stops every agent of the repo, or starts them again |
| `pulsar:sync` | By Claude, after a change merges | Makes the timers on your machine match the repo |

## What init changes

- **In the repo:** everything lives in `.skills/pulsar/`. Outside it: two hooks in
  `.claude/settings.json` and a short block in `CLAUDE.md`.
- **On GitHub:** branch protection, a label for each work state, your milestones. From then on
  the default branch takes changes only through a pull request, yours included.
- **On your machine:** the runner, one systemd timer for each scheduled constellation, and a
  token file for the repo.

## The set

Pulsar is one of three plugins. Each works alone, and they use each other when a repo has them.

- [parallax](https://github.com/LuCazzola/parallax): docs that follow the code. Agents start from
  them and keep them current.
- [meridian](https://github.com/LuCazzola/meridian): development rules and tickets. Agents obey
  its rules and use its work states.

## Status

Written and unit-tested. Not yet proven on a real repo: no real nightly run, no run with the
sandbox on, no real timers. Expect faults. [docs/design.md](docs/design.md) holds the design.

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
