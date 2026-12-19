<p align="center"><img src="assets/logo.svg" alt="Pulsar logo" width="120"></p>

# pulsar

Agents that keep time while you sleep.

A pulsar is a star that never stops turning and ticks with the regularity of a clock. Part of a set with [parallax](https://github.com/LuCazzola/parallax) (documentation) and [meridian](https://github.com/LuCazzola/meridian) (development rules and tickets); each works alone, and pulsar uses the other two when a repository has them.

pulsar is a Claude Code plugin that makes a repository advance on its own. You write milestones and rules; scheduled Claude Code sessions plan, build, review, merge and maintain, on your own machine and your own subscription.

- **Milestones by interview.** `/pulsar:milestone` asks until the outcome, the evidence, the scope and the open decisions are settled, so the agents do not stop at night to ask.
- **Local routines.** systemd timers start headless Claude Code sessions, each in a fresh clone.
- **Constellations.** A team of agents, a schedule and a merge target. The agents run one after the other; a loop lets the builder and the reviewer answer each other in the same run.
- **Roles.** A planner, a builder, a reviewer, a gardener and a reporter, each limited by a hook to what its role may do.
- **Models.** Every agent runs on Opus 5.5 at high effort. In the elephant-goldfish method, the elephant picks a smaller model for the easy jobs.
- **A sandbox first.** Auto mode, the Bash sandbox, a token scoped to one repository, and branch protection, verified before anything is scheduled.
- **A page for your phone.** `<repo>:Pulsar`, in the Claude app: the morning report, what waits for you, milestones, tasks, and how each constellation is set up. It works with public and private repositories.
- **A dashboard.** A local page to steer milestones and see what needs you.
- **Restless runs.** "Work on this for the next 72 hours": the agents cycle without pause and wait out a spent usage limit.

Status: written and unit-tested, not yet proven on a real repository. See [docs/design.md](docs/design.md).

## Install

```
/plugin marketplace add LuCazzola/pulsar
/plugin install pulsar@pulsar
```

Then run `/pulsar:init` in the repository the agents will work on.

Requires Linux with systemd, Python 3.11+, `git`, `gh`, `bubblewrap` and `socat`.
