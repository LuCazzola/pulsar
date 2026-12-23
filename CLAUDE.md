# CLAUDE.md

@AGENTS.md

The principles above come first. This file has the rest: names, commands and architecture.

## Project

pulsar is a Claude Code plugin. Its skills set up a target repository so that scheduled sessions of a coding agent ("agents") advance it toward human-written milestones. Read `docs/design.md` before changing anything: it holds the principles, the files installed in target repositories, the session protocol and the build order.

## Names

The plugin is `pulsar` (formerly `restless`; the working directory and the GitHub repository may still carry the old name). It is one of three independent plugins: parallax (documentation), azimuth (development rules and tickets; its repository is `../azimuth`, with the shared ownership table in `../azimuth/docs/design.md`) and pulsar (autonomy). No plugin may depend on another; they meet through marker files in the target repository.

## Language

Everything in this repository is written in English: code, docs, skills, templates, commit messages. The maintainer may chat in Italian; the project output stays English.

## Current state

All planned pieces are written and unit-tested. A dry run on a copy of a real repository (2026-12-19) drove the constellation, method, protected-path and resume work; `docs/design.md` records it. The phone page (2026-12-19) was seen in the Claude app through the sheet route, with stand-in data. Version 0.1.0 (2026-12-20) carries the faults and requests of the first repository that ran pulsar for real; `CHANGELOG.md` lists them. Version 0.1.0 itself has not run a night: its new parts (preflight, budget, notices, `doctor`, the update path) passed their tests only. Version 0.1.1 (2026-12-21) carries what the move of that repository to azimuth found, and keeps pulsar out of the owner's own work: the collection branch, the workflow for the owner's pull requests, the guard that asks a person only about pulsar's own files, `pulsar approve`, preferred milestones. None of these has run a real night. Version 0.1.2 (2026-12-21) carries what the update of that repository to 0.1.1 found (`pulsar verify`, the tokens' links, the person's steps in one list), the agents' own GitHub App with a token per session and role, session tags on commits and records, and a sandbox and permission rules that keep every secret from the sessions. Version 0.1.3 (2026-12-21) makes the skills agree with 0.1.2: the collection branch is protected after the first sync. Versions 0.1.4 to 0.1.6 fix what the first real app showed wrong: the steps and messages of `pulsar app`, and `pulsar install` from a terminal. Version 0.1.7 lets long checks finish (`[ci]`), makes every way that time stops work visible, and makes the phone page's head follow the theme. Version 0.1.8 gives each repository one Claude account for its sessions (`pulsar account`). Version 0.1.9 repairs the login of the agents' app, which the first real run with it found hidden from `gh`. Version 0.1.10 (2026-12-22) moves rules that only text held into software: who is trusted, whose a pull request is. Version 0.1.12 (2026-12-22) keeps the runner from trusting what a session wrote. `docs/design.md` has the "Next" list.

## Commands

- `bash tests/test_guard.sh` tests the guard hook against a throwaway git repository.
- `bash tests/test_runner.sh` tests the runner with a stub `claude` and no systemctl calls.
- `python3 tests/test_trust.py` tests who is trusted, whose a pull request is, and the session guard, against `tests/fake_github.py`.
- `python3 tests/test_state.py` tests the project state for the phone page with a stub `gh`.
- `bash tests/test_runner.sh 2>/dev/null | grep -v "^ok"` shows only the runner tests that fail.
- `python3 tests/test_setup.py` tests `pulsar setup` from facts to the last gate, with stand-ins for GitHub, Claude and systemd (about two minutes).
- `python3 tests/test_connectors.py` tests the connectors, with an invented second coding agent (`tests/fake_agent.py`), and that the core knows no agent and no system.
- `python3 tests/test_bridge.py` tests the computer's side of the control page: state, requests, `pulsar ask`, milestone talks, `pulsar page` (about a minute).
- `python3 tests/test_report.py` tests `pulsar show`, the report, and a person's question about it.
- `python3 tests/test_page_to_computer.py` runs the real page in Chrome against the real loop, with `tests/fake_github.py` between them.
- `python3 tests/test_steady.py` tests that no stop is silent, two computers on one page, two repositories, and `pulsar page --site`.
- `python3 tests/test_locks.py` tests the locks of several computers: a race, a dead computer, a cut line, a wrong clock, and one with 0.2.
- `python3 tests/test_install.py` tests `install.sh`, `pulsar setup` in a terminal, the app from GitHub's manifest, and the wait for the merge.
- `python3 tests/test_guard_text.py` tests that the guard reads the commands that run and no other text.
- `python3 tests/test_package.py` tests that the runner is installed and updated whole, also from a version of one file.
- `python3 tests/test_page.py` tests the control page (`web/`) in a headless Chrome, against a GitHub inside the test (about two minutes). `--shots <folder>` also writes a picture of each screen.
- `python3 tests/test_signin.py` tests how `pulsar page` signs a phone in: the token's check, the QR code, and that nothing is kept.
- `python3 tests/test_compare.py` tests the update path (`scripts/compare.py`).
- `python3 scripts/compare.py --record` stores the template hashes of this version in `templates.lock.json`. Run it after any change to `templates/` and before a release; `test_compare.py` fails until you do.
- `claude plugin validate .` validates the plugin.
- `pulsar publish [repo]` sends the state to the phone page by hand.
- `claude --plugin-dir .` loads the plugin locally; skills appear as `/pulsar:<skill>`.

Set `PULSAR_HOME`, `PULSAR_UNIT_DIR` and `PULSAR_NO_SYSTEMCTL=1` to exercise `bin/pulsar` without touching the real state directory or systemd.

## Architecture in short

- Two layers. `bin/pulsar` is a generic local-routines runner (routine = prompt + repository + schedule; one fresh clone per run; the system's timer does the timing; no daemon). The skills and `templates/` add project autonomy on top: protocol, roles, rules, the page for the phone.
- The runner is `bin/pulsar` and the folder `pulsar_core/` beside it, using only the standard library. They are one program: `pulsar_core/package.py` installs, compares and replaces them together, by moving one link. Put new code in `bin/pulsar`, or in `pulsar_core/` when a connector needs it. Name the runner to a hook or a session as `ME`, never as `__file__`.
- `pulsar setup` is `scripts/setup.py`, also standard library only. A step of the setup is a gate in `GATES`: a check that measures the real state, never a note that it was done, and a test that passes and one that refuses. `/pulsar:init` holds only what needs a conversation. Prefer a good default that the plan shows over a question.
- The scheduled unit is the constellation (`templates/pulsar/constellations/`): agents in a fixed order, a schedule, a merge target. An agent runs only as a member of one. `pulsar restless <constellation>` runs it pass after pass. A method (`templates/pulsar/methods/`) is how an agent does one task.
- The agents of a constellation run one after the other, never in parallel. `loop` names agents that run again while one of them finds work, up to `max_rounds`; `cmd_sync` refuses a loop that is not a run of `agents` in order.
- Each agent file sets `model` and `effort` (templates: the full id `claude-opus-5-5`, `high`; update the id when a newer Opus ships). The one exception is the goldfish: the elephant picks its model, by the table in `methods/elephant-goldfish.md`.
- A task costs a builder session and a reviewer session. The planner's size rule (`templates/pulsar/agents/planner.md`) keeps a task at one behaviour with its tests; keep any change to planning inside that rule.
- The phone page is `templates/artifact/index.html`, one file with placeholders that `/pulsar:init` fills. Its colours are the website's, light and dark; it follows the theme of the app or the device, and the button in its header keeps the person's own choice on that device. The runner feeds it after each pass (`publish_state`) through a Claude Sheet: one route for public and private repositories. A headless session copies the cells, so the page checks a checksum. The page only shows state; agents read GitHub and the repository. Render the page and look at it before you hand over a change to it.
- Nobody runs `sync` by hand, and nothing polls. It runs on a change: at the start of every run (`fresh`, `sync_quietly`), from the `SessionStart` hook in `templates/claude/settings.json`, and from the model-invoked `sync` skill after a merge. Keep it so; never add a step the human must remember.
- `/pulsar:init` on an installed repository is an update: `scripts/compare.py` tells a file nobody touched from one the user changed, by the hashes in `templates.lock.json`, and init applies only what the user accepts. A template that moves or is renamed needs an entry there.
- `pulsar_core/bridge/` is the computer's side of the control page. `state.py` builds state.json, `statebox.py` is the private repository, `inbox.py` runs the requests, `ask.py` is the only way to ask a person, `talks.py` is the milestone interview, `page.py` is the loop and the setup, `signin.py` signs a phone in (`qr.py` draws the code), `show.py` takes what an agent shows (`pulsar show`), `report.py` is the last 24 hours, `about.py` a person's question about it. Its modules call the runner through `core`. A new request needs a shape in `SHAPES`, a method in `Actions` that calls the function of a command, and a test that refuses. No request may touch trust, the sandbox, protected files, accounts or tokens.
- What a session wrote for `pulsar show` is checked twice: in the session for a clear refusal, after it by the runner, which believes nothing in that folder. A new kind of medium needs both, and a test that forges it. No code or text here says what deserves a picture: that is `.skills/pulsar/SHOW.md`, the repository's own.
- The interview in `talks.py` and in `skills/milestone/SKILL.md` is the same text: a test keeps the two equal.
- A constellation start passes a preflight first (`preflight`), and `pulsar doctor` checks a whole install. A new thing an install needs gets a line in both.
- The public site is on the branch `gh-pages`, alone: `index.html` (one static file with inline styles, no build step, no dependency) and its `assets/`. GitHub Pages serves that branch from its root, and a push to it publishes. Keep `main` free of site files. `assets/site-hero.png` in the README is a screenshot of the site's top. The README is the manual, not a copy of the site: what init changes, the files, the settings, the commands, what to do when something is wrong. Render the site and look at it at phone, tablet and desktop width before you push a change to it.
- There is no local dashboard (removed 2026-12-20). The screen is the control page, `web/`: plain modules, no build. `js/logic.js` reads the state and shows each request's effect ahead of its result, `js/views.js` draws, `js/github.js` is the only way out. `js/fragment.js` runs first and takes a sign-in out of the address; `js/vault.js` is all that the device keeps, encrypted under the PIN. The page never merges: `request()` refuses it. Data becomes elements only through `h()` in `js/dom.js`, which makes text nodes; a link goes through `safe()`. The page names no coding agent: models, efforts and harnesses come from the state.
- No stop is silent. A run that does not start or breaks goes through `refuse_start`. A fault of the page's loop goes through `trouble.note`. Both reach the page as `troubles`.
- Several computers work on one project. `pulsar_core/locks.py` keeps one lock for each task, pull request under review and planning round. A new thing that two computers must not do twice takes a lock there. Never compare the clocks of two computers.
- Each computer has its own folder in `pulsar-state`, and `join()` in `js/logic.js` makes one view of them.
- The control page and the runner share one contract (state.json and requests). A change of a field is a change on both sides.
- In a target repository pulsar's files live in `.skills/pulsar/` (from `templates/pulsar/`), and azimuth's in `.skills/azimuth/`: one shared folder for the set. Parallax stays in `docs/parallax/`.
- A skill exists only for something a person invokes when they need it, or something the model invokes to force a behaviour. Anything a run needs lives in `templates/`, never in a skill.
- Text a person reads follows `templates/pulsar/WRITING.md` (ASD-STE100, relaxed: exact before simple): agents' output, every skill's words to the user, and the pages. No wall of text.
- `writing_faults()` in `bin/pulsar` counts WRITING.md's countable rules, for the session guard and for `hooks/writing.py`. A new rule that can be counted goes there; one that needs judgement stays text.
- Target repositories must be self-contained: runs happen in a fresh, never-trusted clone, so anything needed at run time lives in `templates/` and gets committed to the target repository. Skills are for setup and configuration only.
- Roles (`can: plan | code | review`) are enforced by `templates/pulsar/hooks/guard.py`, which reads `PULSAR_CAN` set by the runner. A new capability needs a guard rule and a test in `tests/test_guard.sh`, not only prose in an agent file. Without `PULSAR_CAN` the session is a person's, and pulsar must not get in its way: the guard lets everything pass and asks nothing. `pulsar set questions on` (this computer only) makes it ask before an edit of pulsar's own files and before `pulsar approve`. Keep it so: nothing new may slow a person's own session.
- A second hook, `session-guard` in `bin/pulsar`, holds the rules that need GitHub's answer or a memory of the session (who wrote an issue, whose a pull request is). A rule of that kind goes there, with a test in `tests/test_trust.py`. A refusal says how to do it right. What it cannot check, it refuses.
- Never run git, or read a file, in a folder that a session could write but with `session_git` and `plain_file`. `test_no_other_function_runs_git` lists the functions that may run git by their own hand.
- No session writes code on GitHub. What a session needs there goes through `pulsar_core/desk.py`: a request that the runner checks and does with its own token (`TOKENS["runner"]`). Give a session's token no more. A new act is a method of `Desk`, with an attack in `tests/test_desk.py` that is refused.
- Pulsar never merges into the default branch, by any way: not the desk, not `merge_approved`, not a request of the page.
- Who is trusted is decided in `standing()` and `MAY` alone, from GitHub's author data, never from a text. Only strangers wait: add no approval and no confirmation for a trusted person.
- Every branch of pulsar is under `agents/pulsar/`. A work branch is `agents/pulsar/<agent>/<name>`; `agents/pulsar/<name>` is a collection branch, the target of a constellation (`agents/pulsar/main` by default). The runner makes it, brings the default branch into it at each sync, and opens the pull request into the default branch, which only the owner approves. No agent merges into the default branch.
- The merge gate is the commit status `pulsar/review`. Without an app the agents share the user's GitHub identity and cannot approve their own pull requests; the status works either way.
- The agents' GitHub App (`pulsar app`, `[identity] github_app`) gives them their own identity, `<app>[bot]`. The runner signs a JWT with `openssl` (the runner keeps to the standard library), asks for a token of one hour per session with the role's permissions (`ROLE_PERMISSIONS`: issues are all that a session may write), puts it in a gh configuration in the run's folder, beside the working copy, and renews it while the session runs. Never keep `gh` from it with a `Read` deny rule: Claude Code adds those to the Bash sandbox. `login-guard`, a hook, does it. A run that cannot act as the app does not start: nothing falls back to the owner's login. The runner's own work (sync, collection branch, its pull request, the page) stays on the owner's login. `tests/fake_github.py` stands in for GitHub's API in the tests.
- Work states, check commands and development rules are azimuth's. Templates use them when the target repository has `.skills/azimuth/azimuth.toml` and fall back to labels of the same names and to `[checks]` in `.skills/pulsar/config.toml`. Do not define a development rule or a new work state here.
- Parallax (docs) is used when the target repository has `docs/parallax/parallax.toml`. Pulsar must keep working without either sibling.
- A hook lets a call pass when it ends with another code than 2. So each guard fails closed in an agent session: ` || exit 2` in the connector, the same in `templates/claude/settings.json`.
- The core knows no coding agent and no operating system. Each is a connector in `pulsar_core/connectors/`, and there is one of each kind today: Claude Code, and systemd on Linux. All that is particular to one goes into its connector (`docs/connectors.md`); `tests/test_connectors.py` fails when it appears in the core. A connector says which guarantees it holds, and an agent whose connector lacks one does not start: add no weaker mode. Personal plan only, no cloud-only feature.
