<p align="center"><img src="assets/logo.svg" alt="Pulsar logo" width="110"></p>

<h1 align="center">Pulsar</h1>

<p align="center">
<i><b>pulsar</b>, noun: a star that turns without stopping and sends out a beam<br>
at intervals so regular that it can serve as a clock.</i>
</p>

<p align="center">
<a href="https://lucazzola.github.io/skills/pulsar/"><img src="assets/site-hero.png" alt="One night of the nightly-dev constellation: the planner queues tasks, the builder opens a pull request, the reviewer sends it back once, then merges it." width="860"></a>
</p>

Pulsar is a Claude Code plugin. Scheduled agents plan, build, review and merge on your repo, on
your own machine and your own plan. You write the milestones and answer their questions.

**New here?** [The site](https://lucazzola.github.io/skills/pulsar/) shows what it does. This page is
the manual.

## Install

```text
/plugin marketplace add LuCazzola/skills
/plugin install pulsar@lucazzola
```

Then, in the repo the agents will work on:

```text
/pulsar:init
```

`init` interviews you, then changes three places. Read this list before you say yes.

| Where | What changes |
|---|---|
| The repo | Everything lives in `.skills/pulsar/`. Outside it: two hooks in `.claude/settings.json` and a short block in `CLAUDE.md` |
| GitHub | Branch protection, a label for each work state, your milestones, and the branch `agents/pulsar/main`, where the agents' work lands. The default branch then takes changes only through a pull request. Yours pass by themselves; the agents' work reaches it only when you approve |
| Your machine | The runner, one systemd timer for each scheduled constellation, and the agents' GitHub App key (or a token file for each role). Only the reviewer's token can post the status that unlocks a merge |

No agent is scheduled before the sandbox is verified.

## A day with it

1. **Say what you want.** `/pulsar:milestone` asks until nothing is left open, then writes the
   milestone on GitHub.
2. **Go away.** At 01:00 the planner cuts the milestone into tasks. The builder takes one, opens
   a pull request. The reviewer runs the checks again and merges, or sends it back. All of it
   lands on the branch `agents/pulsar/main`, never on your default branch.
3. **Read one page.** At 07:00 the reporter writes what merged. The page `<repo>:Pulsar` in the
   Claude app shows it, with what waits for you at the top.
4. **Take the work.** One pull request brings `agents/pulsar/main` into your default branch. It
   is always open when there is something new. Read it, `pulsar approve <pr>`, merge.
5. **Answer.** When only you can decide, the agent asks on the issue and takes other work. Answer
   there, on GitHub.

In a hurry: `/pulsar:restless nightly-dev 8 "prefer the login milestone"` runs the team for 8 hours without pause. The text in quotes is optional: a goal, or the milestones you want to move first.

## The files you own

```text
.skills/pulsar/
  config.toml        checks, sandbox, protected paths, merge policy, budget
  constellations/    one file for each team: its agents, order, schedule, target branch
  agents/            one file for each agent: model, effort, limits, instructions
  methods/           how an agent works a task: lion, elephant-goldfish
  RULES.md           what every agent obeys
  PROTOCOL.md        how agents hand work to each other through issues and labels
  hooks/             the guard that blocks what a role may not do
```

Change them like code: on a branch, through a pull request. An agent cannot edit them.

The settings you are most likely to touch, all in `config.toml`:

| Key | Does |
|---|---|
| `[checks] test` | The command that must pass before a pull request opens and before it merges |
| `[environment] setup` | A shell command run in the fresh clone before each session |
| `[sandbox] allowed_domains` | The only hosts a session can reach |
| `[protect] paths` | Files only you change |
| `prefer` in a constellation file | Milestones that constellation moves first. A preference: the agents take other work when those are done. `pulsar restless <constellation> --prefer "<title>"` sets it for one run |
| `[review] scope` | `"agents"` (default): the reviewer decides only the agents' pull requests, and yours merge as in any repo. `"all"`: yours wait for the reviewer too |
| `[merge] owner_merges`, `owner_branches` | Paths and branches you merge yourself. By default the reviewer merges what it approves |
| `[budget] daily_usd`, `run_usd` | Past either limit no new session starts |
| `[notify] push` | A notification on your phone when something waits for you. Off by default |

## Commands

In Claude Code, in the repo:

| Skill | When | Does |
|---|---|---|
| `pulsar:init` | Once, and again after a plugin update | Sets everything up, or updates it |
| `pulsar:milestone` | You want something built | Writes a milestone with nothing left open |
| `pulsar:restless` | You want it done now | Runs one constellation without pause for some hours |
| `pulsar:constellation` | You change the team | Adds, edits or removes a constellation or an agent |
| `pulsar:status` | You ask | Says what changed and what is blocked |
| `pulsar:pause` | You want silence | Stops every agent of the repo, or starts them again |

Claude runs `pulsar:sync` by itself after a change to the team merges, so the timers match the
repo.

In a terminal, on the machine. `pulsar install` links the command into `~/.local/bin`; when that
folder is not on your PATH, it prints the full path to use instead.

| Command | Does |
|---|---|
| `pulsar list` | Every constellation on this machine, with its next start |
| `pulsar run <id>` | Starts one now |
| `pulsar logs <id>` | The last sessions of one |
| `pulsar waiting` | The pull requests that only you or the reviewer can move |
| `pulsar review <pr>` | Reviews one pull request now, even with the repo paused |
| `pulsar approve <pr>` | Posts your own approval, so the pull request can merge with no reviewer. Nobody reviewed it for you |
| `pulsar pause`, `pulsar resume` | Stops and restarts every timer of a repo |
| `pulsar doctor` | Checks the install item by item |
| `pulsar verify` | Runs each check command in the sandbox of a run, one line per result |
| `pulsar app` | Gives the agents a GitHub identity of their own: a link to GitHub's page for a new app, filled in, and the steps. With an app, checks it |
| `pulsar app --save --key <file>` | Saves the app's Client ID and key, readable by you only, and tests them. Run it in your own terminal |
| `pulsar tokens` | Prints the token file each role reads, a link to GitHub's page for each token, and when each one ends |
| `pulsar tokens --save agents` | Saves a token from hidden input, readable by you only, and checks it. Run it in your own terminal; `--save review` for the reviewer's |

## After a plugin update

Run `/pulsar:init` again in the repo. It compares your files with the new templates, shows what
changed, and replaces only what you accept. A file you changed is never overwritten unseen. Then
it installs the new runner and runs `pulsar doctor`. A session opened in the repo says so when
the timers still run an older runner.

## When something is wrong

- **Nothing ran last night.** `pulsar doctor`, then `pulsar list`: a paused repo or an empty
  token file is the usual cause.
- **A push of `.github/workflows/` is refused.** The `gh` login lacks the scope `workflow`:
  `gh auth refresh -h github.com -s workflow`.
- **A run stopped early.** The page says why: nothing to do, the budget, the usage limit of your
  plan, or a block outside the repo. `pulsar logs <id>` has the detail.
- **An agent did something you do not want.** `/pulsar:pause`, then change the agent's file or
  add a rule. Nothing reaches the default branch without a pull request, so it can be reverted.

## What holds the agents

With their own GitHub App (`pulsar app`), the agents act as `<app>[bot]`, not as you. Each session
gets a token of one hour, for this repository alone, with only its role's permissions. GitHub
itself then refuses a builder that posts `pulsar/review` or pushes to `agents/pulsar/main`, and
your workflow gives no status to a pull request of the bot.

Each session says who it is: its commits and comments name the agent, the constellation, the
day, the run and the round, such as `pulsar-builder (nightly-dev 2026-12-21 01:00, run 1 of 1,
round 2)`. With or without an app.

Without an app, every agent acts as your GitHub user, so GitHub cannot tell an agent from you.
Three things hold them:

- **The guard** refuses what a role may not do. It reads the text of a command, so it stops
  drift, not an agent that sets out to get around it. It keeps agents from pulsar's files, the
  tools of azimuth and parallax, your `[protect] paths`, and every file outside the working copy.
- **The Bash sandbox** cannot write the files the guard protects, so a command cannot change
  them either.
- **The tokens.** Only the reviewer's token can post `pulsar/review`. A builder cannot pass its
  own review with the token it holds.
- **Branch protection** on your default branch. Nothing reaches it without a pull request.

Two ways stay open to an agent that gets around the guard:

- With `[review] scope = "agents"`, the workflow passes every pull request whose branch is not
  under `agents/pulsar/`. An agent that pushes a branch with another name gets the status. Only
  the guard holds this way shut.
- `agents/pulsar/main` has no branch protection, because the runner pushes to it at each sync.
  An agent can push to it. Your approval of its pull request still stands before your default
  branch.

The agents' own GitHub App closes both. `/pulsar:init` offers it first.

## Cost

Every agent runs on Opus 5.5 at high effort by default. That is not cheap, so the planner keeps
tasks large. Set `[budget]` before the first night, or lower the model in an agent's file.

## The set

Pulsar is one of three plugins. Each works alone, and they use each other when a repo has them.

- [parallax](../parallax/README.md): docs that follow the code. Agents start from
  them and keep them current.
- [azimuth](../azimuth/README.md): development rules and tickets. Agents obey
  its rules and use its work states.

## Status

Version 0.1.2. One repo has run pulsar with real timers and a real planner, builder and reviewer
loop. This version carries what its update to 0.1.1 found, the agents' own GitHub App, and a
sandbox that keeps every secret from the sessions. Its new parts have passed their tests and no
real night yet: the app ran against a stand-in for GitHub only. Expect faults.
[CHANGELOG.md](CHANGELOG.md) lists the changes. [docs/design.md](docs/design.md) holds the design.

## Requirements

- Claude Code, on a personal plan
- Linux with systemd
- Python 3.11+, `git`, `gh`, `bubblewrap` and `socat`
- `openssl`, for the agents' GitHub App

## Development

```bash
bash tests/test_guard.sh
bash tests/test_runner.sh
python3 tests/test_state.py
python3 tests/test_compare.py
claude plugin validate .
```

The site is on the branch `gh-pages`, which holds nothing else. `main` holds no site file.
`assets/site-hero.png` is a screenshot of the site's top; take it again when the site changes.

## License

MIT
