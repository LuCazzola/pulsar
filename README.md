<p align="center"><img src="assets/logo.svg" alt="Pulsar logo" width="110"></p>

<h1 align="center">Pulsar</h1>

<p align="center">
<i><b>pulsar</b>, noun: a star that turns without stopping and sends out a beam<br>
at intervals so regular that it can serve as a clock.</i>
</p>

<p align="center">
<a href="https://lucazzola.github.io/skills/pulsar/"><img src="assets/site-hero.png" alt="One night of the nightly-dev constellation: the planner queues tasks, the builder opens a pull request, the reviewer sends it back once, then merges it." width="860"></a>
</p>

Pulsar is a Claude Code plugin. Scheduled agents plan, build, review and merge on your repo. They
run on your own machine, on your own Claude plan. You write the milestones and answer their
questions.

**New here?** [The site](https://lucazzola.github.io/skills/pulsar/) shows what pulsar does. This
page is the manual.

## The one hard rule

**Agents advance the repo on their own branch. You decide what reaches yours.**

- The agents merge into `agents/pulsar/main`, never into your default branch.
- One pull request carries their work to your branch. It waits until you approve it.
- What must hold is held by a hook, a role or branch protection, not asked for in a prompt.

## Install

One command, in the folder of the repo that the agents will work on:

```bash
curl -fsSL https://raw.githubusercontent.com/LuCazzola/skills/main/skills/engineering/pulsar/install.sh | sh
```

You need a GitHub account and a Claude plan, and nothing else: no server, no hosting. The program
finds the values itself, shows you one plan, and asks for one yes. Your part:

1. Say yes to the plan. When a tool or a login is missing, the program shows the command and runs it
   after your yes.
2. Press "Create", then "Install", on GitHub: the agents get an identity of their own. Through a
   remote shell, you copy one address to your browser and one back.
3. Merge the pull request that the setup opens. The setup waits for it, for 12 hours at most, and
   goes on by itself.
4. Say yes to the control page, and sign in there.

Stop it when you want. `pulsar setup` goes on where it was.

Inside Claude Code, `/pulsar:init` does the same as a conversation. Install the plugin first with
`/plugin marketplace add LuCazzola/skills`, then `/plugin install pulsar@lucazzola`. The skills only
teach and call the program.

**Several repos, several computers.** Run the setup in each repo. All of them are on one page, with
one private repository, `pulsar-state`. Run the setup on each computer too: they work on one repo
together, and no two take the same task. Each has its own name and switches on the page. The second
computer needs its own key of the agents' app, and `pulsar app` says how.

The setup changes three places. The plan shows each change before your yes.

<table>
<tr>
<th width="120" align="left">Where</th>
<th width="740" align="left">What changes</th>
</tr>
<tr>
<td>The repo</td>
<td>Pulsar's files, all in <code>.skills/pulsar/</code>. Outside that folder: two hooks in <code>.claude/settings.json</code>, a short block in <code>CLAUDE.md</code>, and the workflow <code>.github/workflows/pulsar-owner.yml</code>, which passes your own pull requests</td>
</tr>
<tr>
<td>GitHub</td>
<td>Branch protection, the labels <code>ci</code> and one for each work state (azimuth makes the state labels when it is installed), your milestones, and the milestone <code>Issueless</code>. After the first sync, the branch <code>agents/pulsar/main</code>: the agents' work lands there. From then on, the default branch takes changes only through a pull request. Your pull requests pass by themselves. The agents' work reaches the default branch only when you approve it</td>
</tr>
<tr>
<td>Your machine</td>
<td>The runner, and one systemd timer for each scheduled constellation. The key of the agents' GitHub App, or one token file for each role. Only the reviewer's sessions can post the status that unlocks a merge</td>
</tr>
</table>

No timer is made before every gate passes on this computer: the checks and the GitHub login ran in a
real session, the pull request is merged, and the branches are protected. A date written into
`config.toml` by hand starts nothing. A setup that stops goes on with `pulsar setup apply`, and
`pulsar setup status` shows every gate.

## A day with it

The times are the defaults of the shipped constellations. Change them with `pulsar set`, or in the plan of the setup.

1. **Say what you want.** `/pulsar:milestone` asks questions until nothing is left open. Then it
   writes the milestone on GitHub.
2. **Go away.** At 01:00 the planner cuts the milestone into tasks. The builder takes one task and
   opens a pull request. The reviewer runs the checks again, then merges the pull request or
   sends it back. All of this lands on the branch `agents/pulsar/main`, never on your default
   branch.
3. **Read one page.** <https://lucazzola-pulsar.github.io> shows what the agents did in the last 24
   hours. What waits for you is at the top. What stopped is there too, with its reason. The report
   uses no model, so it costs nothing. The constellation `morning-report` writes one with a paid
   session. A new setup leaves it off its timer.
4. **Take the work.** One pull request brings `agents/pulsar/main` into your default branch. The
   runner keeps it open while there is something new. Read it, run `pulsar approve <pr>`, then
   merge it.
5. **Answer.** When only you can decide, the agent asks its question on the issue and takes other
   work. Answer there, on GitHub.

In a hurry? `/pulsar:restless nightly-dev 8 "prefer the login milestone"` runs the constellation
`nightly-dev` for 8 hours without pause. The text in quotes is optional: a goal, or the milestones
that you want to move first.

## The files you own

```text
.skills/pulsar/
  config.toml        checks, sandbox, protected paths, merge policy, budget
  constellations/    one file for each team: its agents, order, schedule, target branch
  agents/            one file for each agent: model, effort, limits, instructions
  methods/           how an agent works a task: lion, elephant-goldfish
  SHOW.md            what deserves a picture here, and the command that makes it (yours, optional)
  RULES.md           what every agent obeys
  PROTOCOL.md        how agents hand work to each other through issues and labels
  hooks/             the guard that blocks what a role may not do
```

Change them like code: on a branch, through a pull request. But for `SHOW.md`, the guard does not let an agent edit
them.

The settings that you are most likely to change. All are in `config.toml`, except `prefer`:

<table>
<tr>
<th width="230" align="left">Key</th>
<th width="630" align="left">Does</th>
</tr>
<tr>
<td><code>[checks] test</code></td>
<td>The command that must pass before a pull request opens and before it merges</td>
</tr>
<tr>
<td><code>[environment] setup</code></td>
<td>A shell command run in the fresh clone before each session</td>
</tr>
<tr>
<td><code>[sandbox] allowed_domains</code></td>
<td>The only hosts that a session can reach</td>
</tr>
<tr>
<td><code>[protect] paths</code></td>
<td>Files only you change</td>
</tr>
<tr>
<td><code>prefer</code> in a constellation file</td>
<td>Milestones that constellation moves first. A preference: the agents take other work when those are done. <code>pulsar restless &lt;constellation&gt; --prefer "&lt;title&gt;"</code> sets it for one run</td>
</tr>
<tr>
<td><code>[review] scope</code></td>
<td><code>"agents"</code> (default): the reviewer decides only the agents' pull requests, and yours merge as in any repo. <code>"all"</code>: yours wait for the reviewer too</td>
</tr>
<tr>
<td><code>[identity] github_app</code></td>
<td>The name of the agents' GitHub App. Empty: the agents act as you on GitHub</td>
</tr>
<tr>
<td><code>[trust] people</code></td>
<td>GitHub logins of other people whose issues the agents may work on and whose answers they take. You and the agents always count. Everybody else's text is kept from the agents</td>
</tr>
<tr>
<td><code>[merge] owner_merges</code>, <code>owner_branches</code></td>
<td>Paths and branches that you merge yourself. By default, the reviewer merges what it approves</td>
</tr>
<tr>
<td><code>[ci] check_minutes</code>, <code>runs_checks</code></td>
<td>How long the full checks take, so that a session lets them finish. <code>pulsar verify</code> measures it. <code>runs_checks = true</code>: the CI on GitHub runs the same checks, and the reviewer takes its result</td>
</tr>
<tr>
<td><code>[limits] free_gb</code>, <code>run_gb</code></td>
<td>Room on the disk, in GB, below which no session starts (5), and the most that one run may hold (no limit)</td>
</tr>
<tr>
<td><code>[budget] daily_usd</code>, <code>run_usd</code></td>
<td>When the cost passes either limit, no new session starts</td>
</tr>
<tr>
<td><code>[notify] push</code></td>
<td>A notification on your phone when something waits for you. Off by default</td>
</tr>
</table>

## Commands

In Claude Code, in the repo:

<table>
<tr>
<th width="180" align="left">Skill</th>
<th width="220" align="left">When</th>
<th width="460" align="left">Does</th>
</tr>
<tr>
<td><code>pulsar:init</code></td>
<td>Once, and again after a plugin update</td>
<td>Sets everything up, or updates it</td>
</tr>
<tr>
<td><code>pulsar:milestone</code></td>
<td>You want something built</td>
<td>Writes a milestone with nothing left open</td>
</tr>
<tr>
<td><code>pulsar:restless</code></td>
<td>You want it done now</td>
<td>Runs one constellation without pause for some hours</td>
</tr>
<tr>
<td><code>pulsar:constellation</code></td>
<td>You change the team</td>
<td>Adds, edits or removes a constellation, an agent or a method</td>
</tr>
<tr>
<td><code>pulsar:status</code></td>
<td>You ask</td>
<td>Says what changed and what is blocked</td>
</tr>
<tr>
<td><code>pulsar:pause</code></td>
<td>You want silence</td>
<td>Stops every agent of the repo, or starts them again</td>
</tr>
</table>

Claude runs `pulsar:sync` by itself after a change to `.skills/pulsar/` merges, so that the timers
match the repo.

In a terminal, on the machine. `pulsar install` puts the command `pulsar` in `~/.local/bin`. When
that folder is not on your PATH, it prints the full path to use instead.

<table>
<tr>
<th width="270" align="left">Command</th>
<th width="590" align="left">Does</th>
</tr>
<tr>
<td><code>pulsar install</code></td>
<td>Installs the runner. After a plugin update, it replaces the runner with the newest version in Claude Code's plugin cache, and says which version it installed</td>
</tr>
<tr>
<td><code>pulsar sync [path]</code></td>
<td>Makes the timers match <code>.skills/pulsar/</code> on the default branch, as pushed to GitHub</td>
</tr>
<tr>
<td><code>pulsar list</code></td>
<td>Every constellation on this machine, with its next start</td>
</tr>
<tr>
<td><code>pulsar run &lt;id&gt;</code></td>
<td>Starts one constellation now</td>
</tr>
<tr>
<td><code>pulsar restless &lt;constellation&gt; --hours &lt;n&gt;</code></td>
<td>Runs one constellation pass after pass until the hours end. <code>/pulsar:restless</code> starts it so that it outlives your session</td>
</tr>
<tr>
<td><code>pulsar logs &lt;id&gt;</code></td>
<td>The last sessions of one constellation</td>
</tr>
<tr>
<td><code>pulsar enable &lt;id&gt;</code>, <code>pulsar disable &lt;id&gt;</code></td>
<td>Turns the timer of one constellation on or off</td>
</tr>
<tr>
<td><code>pulsar issue &lt;n&gt;</code></td>
<td>An issue or a pull request with the text of trusted people only, and whether you answered it. The agents read through it</td>
</tr>
<tr>
<td><code>pulsar issues</code>, <code>pulsar pulls</code></td>
<td>The open issues that the agents may take, and whose each open pull request is</td>
</tr>
<tr>
<td><code>pulsar milestone create &lt;file&gt;</code></td>
<td>Writes a milestone, and refuses one with a gap. <code>edit &lt;number&gt; &lt;file&gt;</code> changes one, <code>--check</code> only says what is missing. <code>/pulsar:milestone</code> uses it</td>
</tr>
<tr>
<td><code>pulsar set &lt;setting&gt; &lt;value&gt;</code></td>
<td>Changes a setting on this machine only, with no pull request. <code>pulsar set nightly.enabled off</code> stops a constellation's timer, <code>pulsar set nightly.builder.model opus</code> changes an agent in that constellation, and <code>pulsar set builder.model opus</code> changes it in all. The more exact one wins. <code>--unset</code> returns to the repository's value, no argument lists what is set, and <code>--json</code> answers another program. An agent has <code>model</code>, <code>effort</code>, <code>method</code>, <code>max_minutes</code>, <code>max_tasks</code>; a constellation has <code>schedule</code>, <code>enabled</code>, <code>max_rounds</code>, <code>runs</code>, <code>prefer</code></td>
</tr>
<tr>
<td><code>pulsar setup</code></td>
<td>Sets up the repo of this folder: a plan, one yes, then gates that measure each step. <code>facts</code>, <code>plan</code>, <code>apply</code> and <code>status</code> are its steps</td>
</tr>
<tr>
<td><code>pulsar status</code></td>
<td>The settings the agents run with now, and the settings that wait in an open pull request</td>
</tr>
<tr>
<td><code>pulsar waiting</code></td>
<td>The pull requests that only you or the reviewer can move</td>
</tr>
<tr>
<td><code>pulsar review &lt;pr&gt;</code></td>
<td>Reviews one pull request now, even with the repo paused</td>
</tr>
<tr>
<td><code>pulsar approve &lt;pr&gt;</code></td>
<td>Posts your own approval, so the pull request can merge with no reviewer. Nobody reviewed it for you</td>
</tr>
<tr>
<td><code>pulsar pause</code>, <code>pulsar resume</code></td>
<td>Stops and restarts every timer of a repo</td>
</tr>
<tr>
<td><code>pulsar page</code></td>
<td>Connects this computer with the control page. It asks before it makes the private repository <code>pulsar-state</code>, checks each step, and names the one step that you do in the browser. Everybody uses the same page, so you host nothing. <code>--name</code> names this computer there, <code>--off</code> takes it off. <code>--site &lt;organization&gt;</code> is for a page of your own, and <code>--address &lt;url&gt;</code> for one that you host. Its report of the last 24 hours needs no setup</td>
</tr>
<tr>
<td><code>pulsar stop &lt;constellation&gt;</code></td>
<td>Ends a run after its present session</td>
</tr>
<tr>
<td><code>pulsar publish</code></td>
<td>Sends the state to the page now. The runner does this by itself</td>
</tr>
<tr>
<td><code>pulsar doctor</code></td>
<td>Checks the install item by item</td>
</tr>
<tr>
<td><code>pulsar verify</code></td>
<td>Runs each check command in the sandbox of a run, one line per result. Then it tests the GitHub login inside a real, short session. <code>--login</code> runs that test alone</td>
</tr>
<tr>
<td><code>pulsar app</code></td>
<td>Gives the agents a GitHub identity of their own. You press two buttons on GitHub, and the key comes to this computer by itself. When the app exists, it checks the app. <code>--by-hand</code> prints the steps for the browser alone</td>
</tr>
<tr>
<td><code>pulsar app --save --key &lt;file&gt;</code></td>
<td>After <code>--by-hand</code>: saves the app's Client ID and key so that only you can read them, then tests them. Run it in your own terminal</td>
</tr>
<tr>
<td><code>pulsar available</code></td>
<td>Shows the coding agents and the timer that are installed and configured here, with the fix for what is not ready</td>
</tr>
<tr>
<td><code>pulsar account [folder]</code></td>
<td>The Claude account that the repo's sessions use, by its configuration folder: <code>~/.claude</code> by default, or another such as <code>~/.claude-personal</code>. A session on another account changes nothing</td>
</tr>
<tr>
<td><code>pulsar tokens</code></td>
<td>Without an app: the token file that each role reads, a link to GitHub's page for each token, and when each token ends</td>
</tr>
<tr>
<td><code>pulsar tokens --save agents</code></td>
<td>Saves a token that you type into a hidden prompt, so that only you can read it, then checks it. Run it in your own terminal. <code>--save review</code> saves the reviewer's token</td>
</tr>
</table>

## After a plugin update

Run `/pulsar:init` again in the repo. It compares your files with the new templates, shows what
changed, and replaces only what you accept. It never overwrites a file that you changed without
showing it to you first. Then it installs the new runner and runs `pulsar doctor`. When the
timers still run an older runner, a session that you open in the repo tells you.

To update only the runner: update the plugin (`claude plugin update pulsar@lucazzola`), then run
`pulsar install` in a terminal. Do it on each computer that runs the repo's agents: a computer with
an older runner stops at its next start, and says so.

## When something is wrong

- **Nothing ran last night.** The page says what stopped, and why. Without the page, run `pulsar doctor`,
  then `pulsar list`. The usual causes: the repo
  is paused, the app's key or a token file is missing, or a token has ended.
- **A push of `.github/workflows/` is refused.** The `gh` login lacks the scope `workflow`:
  `gh auth refresh -h github.com -s workflow`.
- **A run stopped early.** The page says why: nothing to do, the budget, the usage limit of your
  plan, or a block outside the repo. `pulsar logs <id>` has the details.
- **An agent did something that you do not want.** Run `/pulsar:pause`, then change the agent's
  file or add a rule. Nothing reaches the default branch without a pull request, so you can
  revert it.

## What holds the agents

**The recommended way: the agents' own GitHub App** (`pulsar app`). The agents act as
`<app>[bot]`, not as you. The setup makes it: you press "Create" and "Install" on GitHub. The key goes
from GitHub to this computer, readable by you only. Without a terminal and a browser, do it by hand:

1. Run `pulsar app --by-hand` in a terminal, in the repo's folder. It prints the steps and, at the end, a
   link to GitHub's page for a new app, with the name and the permissions filled in.
2. In the browser, create the app. It needs no webhook and no client secret.
3. On the app's page, under "Credentials" and "Key pairs", press "New key". Your browser
   downloads the app's private key, a `.pem` file.
4. Install the app on this repo only.
5. In your own terminal, not in a Claude session, run
   `pulsar app --save --key <the full path of the .pem file>` and give the Client ID. Pulsar
   copies the key to `~/.config/pulsar/<repo>.app.pem`, readable by you only, and tests the app.
6. Delete the downloaded `.pem` file. Pulsar uses only its own copy.

With the app:

- Each session gets a token that lasts one hour. It works on this repo alone. It reads code, and
  writes only issues and comments. GitHub itself refuses a push, a merge or a review by a session.
- The runner pushes and merges for the sessions, after its checks. A push goes only to a branch of
  that agent. A merge goes only into `agents/pulsar/main`, at the commit that the reviewer
  approved. Only you merge into your default branch.
- After each run, pulsar looks whether the agents' app changed your default branch. If so, it
  stops everything and tells you.
- **A private repo on GitHub's free plan** has no branch protection. With the app, pulsar works
  there too. `pulsar doctor` says for each branch which lock holds it.
- Your workflow gives no status to a pull request of the bot.
- Where GitHub has branch protection, the setup turns it on after your merge, as a second lock.

**Each session says who it is,** with or without an app. Its commits and its records name the
agent, the constellation, the day, the run and the round. For example: `pulsar-builder
(nightly-dev 2026-12-21 01:00, run 1 of 1, round 2)`.

**On a public repo, strangers wait.** Anyone can open an issue, comment, or send a pull request
from a fork. Pulsar asks GitHub who wrote each one, and never trusts what the text says.

- An issue is work, and a comment is an answer, only from you, the agents, or a login in
  `[trust] people`.
- To let a stranger's issue in, open one of your own that says what to do.
- No agent fetches, reviews or merges a pull request from a fork.
- An issue assigned to a person is left to that person.

What this does not cover:

- A list that an agent asks `gh` for directly can still show a stranger's title or text. The agents'
  files send them to `pulsar issues`, and nothing queues such an issue.
- Text you quote or paste in your own issue counts as yours.
- A person with write access to the repo can edit your comments and issues on GitHub.
- The hook reads the text of a command. A command that hides what it does gets past it. It still
  cannot put code on GitHub.

**These hold the agents in every case:**

- **The guard** refuses what a role may not do. It keeps agents away from pulsar's files, the
  settings and tools of azimuth and parallax, your `[protect] paths`, and every file outside the
  working copy. It reads the text of a command, so it stops drift. It does not stop an agent
  that sets out to get around it.
- **The Bash sandbox** cannot write the files that the guard protects, so a shell command cannot
  change them either. It cannot read the app's key, the tokens, the runner's state or your own
  credentials (`~/.ssh`, the `gh` login).
- **Permission rules** keep Claude Code's own file tools (Read, Edit) away from the same secrets.
- **Branch protection** on your default branch, where GitHub has it. Nothing reaches it without a
  pull request.

**Without an app,** every agent acts as your GitHub user, so GitHub cannot tell an agent from you.
A private repo without branch protection then has no lock, and the setup refuses it.
Each role then reads its own token: only the reviewer's token can post `pulsar/review`. Two ways
stay open to an agent that gets around the guard:

- With `[review] scope = "agents"`, the workflow passes every pull request whose branch is not
  under `agents/pulsar/`. An agent that pushes a branch with another name gets the status. Only
  the guard holds this way shut.
- `agents/pulsar/main` has no branch protection, because the runner pushes to it at each sync
  with your login, which is also the agents' login. An agent can push to it. Your approval of its
  pull request still stands before your default branch.

The agents' own GitHub App closes both ways. `/pulsar:init` offers it first.

## Cost

By default, every agent runs on Opus 5.5 at high effort. That is not cheap. To keep the number of
sessions low, the planner makes each task one full behaviour with its tests. Set `[budget]`
before the first night, or set a smaller model in an agent's file.

## The set

Pulsar is one of three plugins. Each works alone, and they use each other when a repo has them.

- [parallax](../parallax/README.md): docs that follow the code. The agents start each session
  from these docs and keep them current.
- [azimuth](../azimuth/README.md): development rules and tickets. The agents obey its rules and
  use its work states.

## Status

Version 0.3.0. One repo has run pulsar with real timers and a real planner, builder and reviewer
loop. Version 0.1.2 carried what its update to 0.1.1 found, the agents' own GitHub App, and a
sandbox that keeps every secret from the sessions. Its new parts have passed their tests and no
real night yet: the app ran against a stand-in for GitHub only. Expect faults.
[CHANGELOG.md](CHANGELOG.md) lists the changes. [docs/design.md](docs/design.md) holds the design.

## Requirements

- A coding agent, on a personal plan. Today: Claude Code
- A timer. Today: Linux with systemd
- Python 3.11+, `git`, `gh`, `bubblewrap` and `socat`
- `openssl`, for the agents' GitHub App
- `systemd-run`, for `/pulsar:restless`

`pulsar available` shows what this computer has, and what to do for the rest. [docs/connectors.md](docs/connectors.md) says how to connect another coding agent.

## Development

```bash
bash tests/test_guard.sh
bash tests/test_runner.sh
python3 tests/test_trust.py
python3 tests/test_state.py
python3 tests/test_compare.py
python3 tests/test_package.py
python3 tests/test_connectors.py
python3 tests/test_guard_text.py
python3 tests/test_bridge.py
python3 tests/test_report.py
python3 tests/test_steady.py
python3 tests/test_install.py
claude plugin validate .
```

The site is on the branch `gh-pages`, which holds nothing else. `main` holds no site file.
`assets/site-hero.png` is a screenshot of the top of the site. Take it again when the site
changes.

## License

MIT
