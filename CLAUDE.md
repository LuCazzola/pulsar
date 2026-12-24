# CLAUDE.md

@AGENTS.md

The principles above come first. This file has the commands and the rules for a change. Read [docs/design.md](docs/design.md) before you change anything: it has the reasons.

Pulsar is a Claude Code plugin that makes a repository advance on its own. It works alone. Its two neighbours, parallax (docs) and azimuth (rules and tickets), are in `LuCazzola/skills`. No plugin may depend on another. Everything here is written in English.

## Layout

```
bin/pulsar                  the start of the runner: safe start-up, the parser, the dispatch
pulsar_core/                the rest of the runner, one subject for each module, standard library only
  common.py                 places on this computer, what the environment sets, small helpers
  repositories.py           the cache clone, the default branch, `session_git`, `plain_file`
  github_app.py, newapp.py  the agents' app: its tokens; how it is made
  rights.py, trust.py       what a session may write; who is trusted
  routines.py, sync.py      the routines and timers here; how they follow the team and the settings
  team.py, teamfile.py, briefing.py   whose agents, constellations and texts count; a team in a file; what a session reads
  crossing.py               once: the team out of a repository from before 0.3.19
  settings.py, local_settings.py, constellations.py   what this machine alone changes
  consent.py, accept.py, places.py   what a computer accepted; what the sandbox may open
  accounts.py, workcopy.py, setupbox.py   an agent's environment, its working copy, its setup
  session.py, passes.py     one session; the agents of a constellation in their order
  preflight.py, pause.py, spend.py, disk.py   what holds work back
  session_guard.py, shell.py, login_guard.py  the runner's hooks in a session; reading a command
  asking.py, desk.py, remote.py   a session asks; the runner answers, with a token for one request
  reviews.py, merging.py    what an approval is worth; the way of approved work
  locks.py, watch.py        several computers; who changed the default branch
  reading.py, records.py, states.py   what a session reads and writes; labels and names
  milestones.py, milestone_texts.py   the owner's milestones; whether a session changed one
  history.py, status.py, offers.py    what ran; what the person sees
  stopping.py               the planned end of a run, its undo, and the moment when the run takes it
  doctor.py, verify.py      an install against what is expected; the checks in a real session
  installing.py, package.py, files.py   copies of the runner; writes that follow no link
  terminal.py, paint.py     the person at the terminal; how lines look
  jobs/                     long jobs at places: here, over SSH, on Slurm (docs/jobs.md)
  connectors/               one file for each coding agent and each system
  bridge/                   the computer's side of the control page
crates/                     the same program in Rust, not used yet: `base` and `pulsar` (docs/design.md, "The crates of the Rust program")
tests/contract/             the outside test suite, for both programs
web/                        the control page: plain modules, no build
skills/                     what a person or the model invokes
templates/pulsar/           the program's own guard, texts, agents, constellations and methods. `config.toml` starts a repository's
templates/ (the rest)       the files that go into a target repository
scripts/setup.py            `pulsar setup`: its commands, and the walk through the gates
scripts/setup_parts/        its subjects: facts, answers, plan, protection, the files, and the gates of each place
scripts/compare.py          installed files against the templates, for an update
install.sh                  the one command that installs all
hooks/                      the plugin's own hooks
```

## Commands

`python3 tests/run.py` runs all suites in parallel, and `--boxed` only what an agent's sandbox can run. GitHub runs all on each pull request (`.github/workflows/tests.yml`). Each suite is also one file: `python3 tests/<name>.py`, or `bash tests/<name>.sh`.

| Suite | Proves |
|---|---|
| `test_teams.py` | who works here and with which text; the way over; notes; a team in a file |
| `test_guard.sh`, `test_guard_text.py` | the guard, and that it reads only commands that run |
| `test_runner.sh` | the runner, with a stub `claude`. `2>/dev/null \| grep -v "^ok"` shows the failures |
| `test_trust.py` | who is trusted, whose a pull request is, the session guard |
| `test_desk.py` | what the runner does on GitHub for a session, with attacks |
| `test_jobs.py`, `test_jobs_asked.py` | a hostile job in real boxes, a cut line, a fake `ssh` and Slurm; what a session may ask for. Docker's part needs the image that the skip names |
| `test_jobs_page.py` | a job on the page: Stop, a question to an agent, and a log that asks for a stop |
| `test_stops.py` | the pause and the budget |
| `test_files.py` | writes that follow no link |
| `test_locks.py` | several computers: a race, a dead one, a cut line, a wrong clock |
| `test_state.py` | what an open pull request waits for |
| `test_connectors.py` | the connectors, with an invented second agent, and a core that knows no agent |
| `test_setup.py`, `test_install.py` | `pulsar setup` to the last gate; `install.sh`, the app, the wait for the merge |
| `test_package.py`, `test_compare.py` | an install and an update of the runner; an update of the templates |
| `test_bridge.py`, `test_report.py`, `test_steady.py` | state, requests, questions, talks; `pulsar show` and the report; no silent stop |
| `test_page.py`, `test_signin.py`, `test_page_to_computer.py` | the page in Chrome (`--shots <folder>` writes pictures); the sign-in; page and computer together |

- `tests/away.py` (`away.sh` for a shell suite) is the first import of each suite. It moves home, state, keys, units and `systemctl` to a temporary folder. `test_package.py` checks that no suite forgets it.
- `tests/fake_github.py` stands in for GitHub's API.
- What more than one suite uses is in `tests/helpers.py` (a working copy, a terminal), `helpers_desk.py`, `helpers_bridge.py` and `helpers_setup.py`. These have no tests, and no suite imports another suite.
- `python3 scripts/compare.py --record` after a change of the owner's workflow or of `CLAUDE.section.md`, or `test_compare.py` fails.
- `cargo test -p contract` runs the outside suite on the program that `PULSAR_BIN` names, `bin/pulsar` by default. `cargo test --workspace` also runs the cases that the Rust program passes on that program.
- `claude plugin validate .` validates the plugin. `claude --plugin-dir .` loads it.
- `PULSAR_HOME`, `PULSAR_CONFIG`, `PULSAR_UNIT_DIR` and `PULSAR_NO_SYSTEMCTL=1` keep `bin/pulsar` away from the real state and timers. `PULSAR_NO_PAGE_CHECK=1` keeps it away from the live page.

## Rules for a change

**Where a thing goes**

- What a session reads of pulsar is in `templates/pulsar/`, and names another text as `{pulsar}/<file>`. Nothing that runs, and no right, model, time or limit, is read from a repository. A skill exists only for what a person invokes, or to force a behaviour of the model.
- All that is particular to one coding agent or system goes into its connector. A connector that lacks a guarantee does not start: add no weaker mode.
- Work states, check commands and development rules are azimuth's. Define none here.
- A rule about a role or a file goes into `templates/pulsar/hooks/guard.py`, with a test in `test_guard.sh`. A rule that needs GitHub's answer or a memory of the session goes into `session-guard`, with a test in `test_trust.py`.
- A rule of WRITING.md that can be counted goes into `writing_faults()`.
- A step of the setup is a gate in `GATES`. It measures the real state, and never notes that it was done. What an install needs also gets a line in `preflight` and in `pulsar doctor`.

**The runner's modules**

- A module has one subject, and its first line names it. Imports go in one direction: `test_package.py` finds a cycle. No module takes something from `bin/pulsar`.
- Take a function through its module (`repositories.base_clone`), not by its bare name. Then a test replaces it at one place, for all.
- What the environment sets is in `common.py`. Read it as `common.STATE`, never by its bare name.
- A new command gets its parser and one line of the dispatch in `bin/pulsar`, and its work in a module.

- Before you write a helper, look in `common.py`, `files.py` and `repositories.py`. One thing has one place. `templates/pulsar/hooks/guard.py` alone repeats a few lines of the runner, because it starts alone, as a file.

**Safety**

- A guard fails closed in an agent session. A hook that ends with another code than 2 lets the call pass, so each ends in `|| exit 2`.
- Pulsar never merges into the default branch, by any way. No session writes code on GitHub. A new act there is a method of `Desk`, with a refused attack in `test_desk.py`. Give a session's token no more.
- Run git, or read a file, in a folder that a session could write only with `session_git` and `plain_file`.
- `standing()` and `MAY` alone decide who is trusted, from GitHub's author data.
- Never keep `gh` from its login with a `Read` deny rule: Claude Code adds those to the Bash sandbox. `login-guard` does it.
- A new request of the page needs a shape in `SHAPES`, a method in `Actions`, and a test that refuses. It may not touch trust, the sandbox, protected files, accounts or tokens.
- A new kind of medium in `pulsar show` is checked in the session and after it. A test forges it.
- On the page, data becomes elements only through `h()` in `js/dom.js`, and a link goes through `safe()`.

**Behaviour**

- Nothing may slow a person's own session: no question, no approval, no confirmation.
- Nobody runs `sync` by hand, and nothing polls for it. Never add a step that a person must remember.
- No stop is silent: `refuse_start` for a run, `trouble.note` for the page's loop.
- A place of a job and its limits come from the person's own files only. An option of `ssh`, `sbatch` or a box is never a value of an agent. A new kind of box goes through `hostile()` in `test_jobs.py`.
- What two computers must not do twice takes a lock in `locks.py`. Never compare the clocks of two computers.
- The planner's size rule keeps a task at one behaviour with its tests, because each task costs two sessions.

**Kept equal**

- `state.json` and the requests are one contract: change the page and the runner together.
- The interview in `talks.py` and in `skills/milestone/SKILL.md` is the same text. A test compares them.
- Name the runner to a hook or a session as `ME`, never as `__file__`.
- Update the model's full id in the agent files when a newer Opus ships.
- Text a person reads follows `templates/pulsar/WRITING.md`.

**A release**

- The version is in four files: `.claude-plugin/plugin.json`, `bin/pulsar`, `pulsar_core/__init__.py` and `templates/pulsar/config.toml`. `CHANGELOG.md` gets its entry.
- After the merge: the tag `v<version>`, and a GitHub release with `pulsar.tgz` (`git archive`, one top folder) and `pulsar.tgz.sha256`.
- Then name the tag and its commit in `.claude-plugin/marketplace.json` of `LuCazzola/skills`. Before that, no computer gets the version.

**The public site** is alone on the branch `gh-pages`: one static file and its `assets/`. A push publishes it. Look at it at phone, tablet and desktop width first. `assets/site-hero.png` is a picture of its top.

## pulsar

This repository is advanced by scheduled agents. `@.skills/pulsar/RULES.md` has the project's own rules for them. An agent's session gets the rest of its rules from the program that starts it.
