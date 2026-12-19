# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

pulsar is a Claude Code plugin. Its skills set up a target repository so that scheduled Claude Code sessions ("agents") advance it toward human-written milestones. Read `docs/design.md` before changing anything: it holds the principles, the files installed in target repositories, the session protocol and the build order.

## Names

The plugin is `pulsar` (formerly `restless`; the working directory and the GitHub repository may still carry the old name). It is one of three independent plugins: parallax (documentation), meridian (development rules and tickets; its repository is `../meridian`, with the shared ownership table in `../meridian/docs/design.md`) and pulsar (autonomy). No plugin may depend on another; they meet through marker files in the target repository.

## Language

Everything in this repository is written in English: code, docs, skills, templates, commit messages. The maintainer may chat in Italian; the project output stays English.

## Current state

All planned pieces are written and unit-tested. A dry run on a copy of PoseYdon (2026-12-19) drove the constellation, method, protected-path and resume work; `docs/design.md` records it. Still unproven on real infrastructure: a run with the Bash sandbox on, real systemd timers, and `/pulsar:init` on a real repository. `docs/design.md` has the "Next" list.

## Commands

- `bash tests/test_guard.sh` tests the guard hook against a throwaway git repository.
- `bash tests/test_runner.sh` tests the runner with a stub `claude` and no systemctl calls.
- `python3 tests/test_dashboard.py` tests the dashboard server with a stub `gh`.
- `claude plugin validate .` validates the plugin.
- `claude --plugin-dir .` loads the plugin locally; skills appear as `/pulsar:<skill>`.

Set `PULSAR_HOME`, `PULSAR_UNIT_DIR` and `PULSAR_NO_SYSTEMCTL=1` to exercise `bin/pulsar` without touching the real state directory or systemd.

## Architecture in short

- Two layers. `bin/pulsar` is a generic local-routines runner (routine = prompt + repository + schedule; one fresh clone per run; systemd user timers do the timing; no daemon). The skills and `templates/` add project autonomy on top: protocol, roles, rules, dashboard.
- The runner is one Python file using only the standard library. Keep it that way.
- The scheduled unit is the constellation (`templates/pulsar/constellations/`): agents in a fixed order, a schedule, a merge target. An agent runs only as a member of one. `pulsar restless <constellation>` runs it pass after pass. A method (`templates/pulsar/methods/`) is how an agent does one task.
- A skill exists only for something a person invokes when they need it, or something the model invokes to force a behaviour. Anything a run needs lives in `templates/`, never in a skill.
- Text a person reads follows `templates/pulsar/WRITING.md`: no wall of text.
- Target repositories must be self-contained: runs happen in a fresh, never-trusted clone, so anything needed at run time lives in `templates/` and gets committed to the target repository. Skills are for setup and configuration only.
- Roles (`can: plan | code | review`) are enforced by `templates/pulsar/hooks/guard.py`, which reads `PULSAR_CAN` set by the runner. A new capability needs a guard rule and a test in `tests/test_guard.sh`, not only prose in an agent file.
- The merge gate is the commit status `pulsar/review`, because agents share the user's GitHub identity and cannot approve their own pull requests.
- Work states, check commands and development rules are meridian's. Templates use them when the target repository has `.meridian/meridian.toml` and fall back to labels of the same names and to `[checks]` in `.pulsar/config.toml`. Do not define a development rule or a new work state here.
- Parallax (docs) is used when the target repository has `docs/parallax/parallax.toml`. Pulsar must keep working without either sibling.
- Claude Code only, Linux with systemd, personal plan. Do not design for other coding agents or for cloud-only features.
