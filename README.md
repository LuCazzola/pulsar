<p align="center"><img src="assets/logo.svg" alt="Pulsar logo" width="110"></p>

<h1 align="center">Pulsar</h1>

<p align="center">
<i><b>pulsar</b>, noun: a star that turns without stopping and sends out a beam<br>
at intervals so regular that it can serve as a clock.</i>
</p>

<p align="center">
<a href="https://lucazzola.github.io/pulsar/"><img src="assets/site-hero.png" alt="One night of the nightly-dev constellation: the planner queues tasks, the builder opens a pull request, the reviewer sends it back once, then it merges. You decide what reaches main." width="860"></a>
</p>

Scheduled agents plan, build, review and merge on your repo. They run on your own machine, on your
own Claude plan. You write the milestones and answer their questions.

[The site](https://lucazzola.github.io/pulsar/) shows what pulsar does. This page is the
manual.

**The one hard rule: agents advance the repo on their own branch, `agents/pulsar/main`. You decide
what reaches yours.** One pull request carries their work to your branch, and waits until you merge
it.

## Install

One command, in the folder of the repo:

```bash
curl -fsSL https://raw.githubusercontent.com/LuCazzola/pulsar/main/install.sh | sh
```

Pulsar is one program in one file. It needs Linux with systemd, Claude Code on a personal plan, `git`,
`gh`, `bubblewrap` and `socat`. `pulsar available` shows what is missing. [docs/connectors.md](docs/connectors.md)
says how to connect another agent or system.

You need a GitHub account and a Claude plan: no server, no hosting. A private repo on GitHub's free
plan works too.

**With the app**, after that command:

1. Open **Pulsar** from your app menu.
2. Press "Repositories", then "Link a repository".
3. Press "Link it" beside your project. A project that is only on GitHub is under "From GitHub": pulsar
   clones it into your home folder first.

The app asks what the terminal asks. A command that needs a password or a login is shown, and you run it
in a terminal ([the local app](docs/app.md#repositories)).

**With the terminal**, run `pulsar setup` in your project. Your part:

1. Say yes to the plan. It shows each change before it is made. When a tool or a login is missing,
   the program shows the command, and runs it after your yes.
2. Press "Create", then "Install", on GitHub: the agents get an identity of their own. Through a
   remote shell, you copy one address to your browser and one back.
3. Say yes or no to the control page, when this computer has none yet.
4. Merge the pull request that the setup opens. You can merge at once. The setup waits for it, 12
   hours at most.

After your merge you can go. The setup protects the branches, runs your checks in real sessions and
makes the timers. Leave the terminal open. When it stops, `pulsar setup` goes on where it was. No agent
starts before every check has passed on this computer.

The setup makes a new control page only after your checks. When it says so, run `pulsar page` once in a
terminal: it signs your phone in.

**What it changes**

- **The repo:** three files in `.skills/pulsar/`, and a short block in
  `CLAUDE.md`. The workflow `.github/workflows/pulsar-owner.yml` passes your own pull requests, and those of
  the people in `[trust]`.
- **GitHub:** the branch `agents/pulsar/main`, and labels for the work states. The milestone `Issueless`
  takes every issue that has none. Branch protection, where your plan has it: your branch then takes
  changes only through a pull request.
- **Your machine:** the runner, one timer for each scheduled team, and the key of the agents' GitHub App.

**In Claude Code**, the plugin adds the skills below. `/pulsar:init` does the setup as a conversation.

```
/plugin marketplace add LuCazzola/skills
/plugin install pulsar@lucazzola
```

**More repos, more computers.** Run the setup in each repo, and on each computer. They share one page.

Several computers work on one repo together, and no two take the same task. Each needs its own key of
the agents' app: `pulsar app` says how.

## A day with it

1. **Say what you want.** `/pulsar:milestone` asks questions until nothing is left open. Then it
   writes the milestone on GitHub.
2. **Go away.** At 01:00 the planner cuts the milestone into tasks. The builder takes one and opens a
   pull request. The reviewer runs the checks again, then merges it into `agents/pulsar/main` or sends
   it back.
3. **Read one page.** <https://lucazzola-pulsar.github.io>, on your phone or computer. What waits for
   you is at the top. Below it: each result of the last 24 hours, and what stopped, with the reason.
   No model writes it, so it costs nothing.
4. **Answer.** When only you can decide, the agent asks one short question and takes other work.
   Answer on the page, or on the issue.
5. **Take the work.** Read the pull request from `agents/pulsar/main`, and merge it on GitHub.

In a hurry? `/pulsar:restless dev-squad 8 "prefer the login milestone"` runs the team `dev-squad`
for 8 hours without pause. One more squad beside it, with tasks and priorities of its own:
`pulsar restless dev-squad --another --hours 8`.
One squad for one task alone, which ends with it: `pulsar restless dev-squad --another --hours 4 --task 42`.
One squad for one goal alone, which takes no other work: `pulsar restless dev-squad --hours 4 --only-goal "Local app"`.
A squad that stays for the night, and goes on when you answer: `pulsar restless dev-squad --hours 8 --stay`.
A task that needs another mix of roles gets a team of single agents, which is gone afterwards: `pulsar restless --team scientist,builder --hours 4 --task 42`.

## Why the page is safe

- **The page is empty.** Everybody opens the same page. Your project is in your own private repository on
  GitHub, `pulsar-state`, so a stranger sees nothing.
- **No server.** Your browser and your computer speak with GitHub only. Nobody collects your data.
- **A small key.** You make the token yourself on GitHub. It opens `pulsar-state` and not your code, and it
  ends after 90 days.
- **A code to bring it to your phone.** The QR code holds the token encrypted. It opens only with the 12
  characters on your computer's screen.
- **A password to keep it there.** The phone stores the token encrypted (AES-256), and the password is stored
  nowhere. Ten wrong tries delete the token from the phone.
- **You can end it at once.** Lost the phone? Delete the token on GitHub.
- **A thief gets little.** Even with the token, nobody can change your code or merge into your branch.

What you must trust: pulsar's author can change that page. [Host your own](docs/control-page.md#a-page-of-your-own)
if you do not want that. [What a thief of the token can do](docs/safety.md#if-somebody-steals-the-pages-token).

## What you type

In Claude Code, in the repo:

| Skill | Does |
|---|---|
| `/pulsar:milestone` | Writes a milestone with nothing left open |
| `/pulsar:restless` | Runs one constellation without pause for some hours |
| `/pulsar:agent` | Defines a new kind of agent, by a short interview |
| `/pulsar:constellation` | Adds, edits or removes a constellation or a method |
| `/pulsar:status` | Says what changed and what is blocked |
| `/pulsar:pause` | Stops every agent of the repo, or starts them again |
| `/pulsar:init` | Sets everything up, or updates it |

In a terminal, in the repo's folder. `pulsar --help` lists the rest.

| Command | Does |
|---|---|
| `pulsar open` | Opens pulsar's window for this computer. Where it cannot, or with `--browser`, the [local app](docs/app.md) opens in your browser |
| `pulsar status`, `pulsar list` | The settings in use; every constellation with its next start |
| `pulsar status --all` | What needs you now, in all repositories of this computer: questions, stops and settings that wait |
| `pulsar board` | This repository at a look: who works on what, what waits for what, and which open changes touch the same files, with an order. Then who struggles, what repeats, and whether more hands help. For you, also the red checks on GitHub. `--json` too |
| `pulsar handover <task> --to <squad>` | Gives a stuck task to another squad, with its branch, its pull request and its review rounds. `--why` says why on the task |
| `pulsar milestone way <number>` | Changes the branch of a goal, where it goes next, and when you are asked to merge |
| `pulsar set messages on`, `set messages.quiet 22:00-07:00` | Sends one message to your phone when something waits for you, and none in these hours. "Phone messages" on the page does the same |
| `pulsar set <name>.<key> <value>` | Changes a setting on this computer only, such as `builder.model opus` or `dev-squad.enabled off` |
| `pulsar constellation add <name> <agent>…` | Makes a constellation on this computer only. `agents`, `remove` and `back` too. The page does the same |
| `pulsar team save <file>`, `take <file>` | Puts your own agents, teams and methods in one file for a colleague; takes theirs, after you read it |
| `pulsar account` | The account of the sessions; what they cost today and in 7 days, and until when a usage limit holds |
| `pulsar run <id>`, `pulsar logs <id>` | Starts a constellation now; shows its last sessions |
| `pulsar order <task> <first>`, `--undo` | Says which of two tasks goes first. The other one waits, with its open change |
| `pulsar tell <squad> <task> <text>` | Tells a squad that works one thing about a task. It hears it before its next step |
| `pulsar told`, `told --back <id>` | What you told the squads and still holds; takes one back |
| `pulsar pause`, `pulsar resume` | Stops and restarts every agent of the repo |
| `pulsar supervisor on --hours <4, 8, 12 or 24>`, `pulsar supervisor off` | Starts one session that watches the repository, keeps notes and reports to you. It can file the cause of a repeating trouble as a task. It can send a team to a stuck task and start a stopped squad again, within your limits. `pulsar status` and the page show its report and its teams |
| `pulsar review <pr>` | Reviews one pull request now, also in your own pause. It then merges nothing |
| `pulsar approve <pr>` | Your own approval, with no review |
| `pulsar accept` | Shows settings that somebody else changed in the repo, and lets this computer use them |
| `pulsar page` | Connects this computer with the [control page](docs/control-page.md) |
| `pulsar place add <nickname>` | Lets agents run [long jobs](docs/jobs.md) here, on another computer or on a Slurm cluster |
| `pulsar job list`, `pulsar job stop <id>` | The jobs of this computer; ends one |
| `pulsar doctor` | Checks the install, and says how to repair it. `--repair` does what needs no decision: missing labels and milestone, the page's state and timer |
| `pulsar update` | Brings this computer to the newest pulsar, and says what is new in it |

## The files you own

```text
.skills/pulsar/
  config.toml        checks, sandbox, protected paths, merge policy, budget
  RULES.md           this project's own rules for every agent
  STANDARDS.md       what good is here, in 10 lines at most (optional)
  notes/<agent>.md   what this project adds for one agent (optional)
```

These are the project's: change them like code, through a pull request. Agents cannot.

```text
~/.config/pulsar/
  <repo>.toml        your models, limits, times and order for one project
  agents/            your own agents, or your own text for one of pulsar's
  constellations/    your own teams
  methods/           your own ways to do a task
  <repo>/            the same three folders, for one project alone
```

These are yours: they hold on this computer, and nobody else's merge changes them. Pulsar brings its own
agents, teams and texts with each version. A file of yours with the same name wins.

`config.toml` explains each setting. Look at these first:

- `[checks] test`: the command that must pass before a merge.
- `[sandbox] allowed_domains`: the only hosts that a session can reach. It has no other way to the web.
- `[protect] paths`: files that only you change.
- `[trust] people`: other people whose issues and answers count. `[trust] control`: those who also drive pulsar from their own page.
- `[budget] daily_usd`, `run_usd`: past either, no new session starts, also no interview and no single agent. The short sessions of `pulsar verify` do not count.

**Cost.** By default, every agent runs on Opus 5.5 at high effort. That is not cheap. Set `[budget]`
before the first night, or a smaller model.

## What holds the agents

- **No session can write code on GitHub.** Its login reads code, and writes issues and comments. The
  runner pushes and merges for it, after its checks, and never into your branch.
- **A sandbox** hides your keys, and keeps writes in the working copy.
- **A guard** refuses what a role may not do, and an edit of a protected file.
- **Strangers wait.** Only the text of you, the agents and the people in `[trust]` counts as work or as an answer. The
  limits of that are in the page below.

[docs/safety.md](docs/safety.md) says what each one stops, and what it does not.
Did you find a hole? [SECURITY.md](SECURITY.md) says how to report it in private.

## How to stop it

- **Now:** `pulsar pause`, `/pulsar:pause`, or "Pause" on the page. A session that runs finishes, and what it wants to push waits.
  When pulsar paused itself, it says why. `pulsar resume` in a terminal ends that.
- **One team:** `pulsar set <constellation>.enabled off`. `pulsar stop <constellation>` ends its run after
  the present session, and `--round` lets the agents of this round finish first. `--undo` takes that back
  until the run has ended. The page has the same.
- **For good:** "Remove" on the page, or `pulsar constellation remove <name>`. It holds for this computer.
- **This computer's place on the page:** `pulsar page --off`.

## When something is wrong

- **Nothing ran.** The page says what stopped, and why. Without the page: `pulsar doctor`, then
  `pulsar list`.
- **A run stopped early.** `pulsar logs <id>` has the details: nothing to do, the budget, the limit of
  your plan, or a block outside the repo.
- **An agent did what you do not want.** Pause, then add a rule, or your own text for that agent. You can
  revert its work: everything came through a pull request.
- **A push of `.github/workflows/` is refused.** The `gh` login lacks a scope:
  `gh auth refresh -h github.com -s workflow`.

## Update

Run `pulsar update` in a terminal on each computer. That is all: your squads go on, and no repository needs a change for a new version. It takes the newest
plugin, then the program of its release, which must have the owner's seal. A run that works meanwhile is not stopped. The page names the computers that are behind.

After an install it says what is new since the version that was there: the first sentence of each entry of the
changelog, newest first. After 20 lines it says how many more there are, and names the file with the whole text.

- Where the workflow `pulsar-owner.yml` of a linked repository is an older one that nobody changed, it opens one pull request there. A changed one stays, and
  is named.
- A setting that `config.toml` leaves out opens nothing more than the template does.
- A line that is cut can leave the plugin newer than the program. The message says so, and a second `pulsar update` finishes.

`pulsar update` of 0.3 does not reach 0.4.0. A computer with 0.3.22 runs `install.sh` once, by the command of
[Install](#install). Your settings, keys, timers and run history stay.

`pulsar update --back` goes back to the version that was installed before, when its program is still there and
starts. It changes only which program runs: your settings, keys, timers and run history stay. It prints the command
that returns to the newer one. You need that command after 0.3.22, which has no `--back`.

From a version before 0.3.19, update to 0.3.22 first. Only that version moves your team out of the repo.

## How to uninstall

**One repository**, on each computer where it is linked:

```sh
pulsar setup remove          # in its checkout, or with its name: pulsar setup remove demo
```

It shows what goes and what stays, and asks for your yes. Its timers, its place on the control page and the settings that
you accepted go. The project keeps each branch, file and app on GitHub. Only this computer's entry in the control page's own
repository goes. `pulsar setup` links it again. A run, a talk or a job that goes on stops the command, which says how to end it.

**All of pulsar.** Do this on each computer. Nothing goes by itself: the timers and the app's key stay until you remove them.

1. `pulsar page --off`, then delete the page's token on [GitHub](https://github.com/settings/personal-access-tokens).
2. The timers: `cd ~/.config/systemd/user && systemctl --user disable --now pulsar-*.timer`, then delete the files `pulsar-*` there.
3. The agents' GitHub App: on GitHub, "Settings", "Developer settings", "GitHub Apps". Delete it there. Its key then opens nothing.
4. `~/.config/pulsar` holds the key and this computer's settings. `~/.local/share/pulsar` holds the program, the run records,
   the accepted settings, its own clones and the old texts of your milestones. Delete both, and `~/.local/bin/pulsar`.
   The app menu's icon is `~/.local/share/applications/pulsar.desktop` and `~/.local/share/icons/hicolor/scalable/apps/pulsar.svg`.
5. The plugin: `claude plugin uninstall pulsar@lucazzola`.
6. In the repository: `.skills/pulsar/`, `.github/workflows/pulsar-owner.yml`, and pulsar's lines in `CLAUDE.md`, also in
   `.claude/settings.json` when an older version wrote them. Take the status `pulsar/review` out of the branch protection, else no pull request merges.

## Status

Version 0.4.0, the first one in Rust. One repo has run pulsar with real timers and a real planner, builder
and reviewer. Much of what came since 0.2 has passed its tests only, against a stand-in for GitHub. Expect faults.
[CHANGELOG.md](CHANGELOG.md) lists the changes, [docs/design.md](docs/design.md) holds the reasons, and
[CLAUDE.md](CLAUDE.md) says how to develop pulsar.

Pulsar is one of three plugins. Each works alone, and they use each other when a repo has them.
Parallax keeps docs that follow the code, and Azimuth holds development rules and tickets. Both are in
[LuCazzola/skills](https://github.com/LuCazzola/skills).

## License

MIT
