# pulsar

Agents that keep time while you sleep.

A pulsar is a star that never stops turning and ticks with the regularity of a clock. Part of a set with [parallax](https://github.com/LuCazzola/parallax) (documentation) and [meridian](https://github.com/LuCazzola/meridian) (development rules and tickets); each works alone, and pulsar uses the other two when a repository has them.

pulsar is a Claude Code plugin that makes a repository advance on its own. You write milestones and rules; scheduled Claude Code sessions plan, build, review, merge and maintain, on your own machine and your own subscription.

- **Local routines.** systemd timers start headless Claude Code sessions, each in a fresh clone.
- **Roles.** A planner, a builder, a reviewer and a gardener, each limited by a hook to what its role may do.
- **A sandbox first.** Auto mode, the Bash sandbox, a token scoped to one repository, and branch protection, verified before anything is scheduled.
- **A dashboard.** A local page to steer milestones and see what needs you.
- **Restless runs.** "Work on this for the next 72 hours": the agents cycle without pause and wait out a spent usage limit.

Status: written and unit-tested, not yet proven on a real repository. See [docs/design.md](docs/design.md).

Requires Linux with systemd, Python 3.11+, `git`, `gh`, `bubblewrap` and `socat`.
