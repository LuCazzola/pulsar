# pulsar: design

Status (2026-12-20): everything below is written and has automated tests. Version 0.1.0 carries the faults and requests of the first repository that ran pulsar with real timers, a real planner, builder and reviewer loop, and restless runs. Version 0.1.1 (2026-12-21) moves the agents' merges to a collection branch and keeps pulsar out of the owner's own work. Version 0.1.2 (2026-12-21) gives the agents their own GitHub App, tags each session on its commits and records, and keeps every secret from the sessions. Versions 0.1.3 to 0.1.8 make the skills, and the steps of `pulsar app`, agree with it. Version 0.1.9 repairs the app's login, which the first real run with it found hidden from `gh`. Version 0.1.10 moves rules from the agents' texts into software; the session guard has run in tests only. Version 0.1.11 makes the setup a program; it has run in tests only. Version 0.1.12 closes four ways out of the sandbox or into the default branch, which a review found. Not yet done: a real run of 0.1.0 to 0.1.8, and of the app on GitHub; its new parts (preflight, budget, notices, `doctor`, the update path) passed their tests and no real night.

## What it is

pulsar is a Claude Code plugin that makes a repository advance on its own. The human writes milestones and rules; scheduled Claude Code sessions ("agents") plan, build, review, merge and maintain, on the human's own machine and subscription.

Scope: an agnostic core, a GitHub remote, a personal plan. One connector of each kind ships today: Claude Code, and systemd on Linux. See "Connectors" below.

## Division of labour

- **The human** writes milestones and rules, answers `ready-for-human` questions, and reads the page on the phone.
- **The agents** do everything between a milestone and a merged change, including CI/CD and merging.
- **The sandbox** is what makes that autonomy acceptable. It is verified before any agent is scheduled.

## Principles

1. **State lives on GitHub and in git.** Sessions are disposable and start with no memory.
2. **The target repository is self-contained.** Every run uses a fresh clone that was never trusted, so everything needed at run time is committed there.
3. **Agents coordinate through shared state, not messages.** Issues, labels, branches and pull requests are the coordination layer.
4. **Rules are enforced, not requested.** Anything that must hold is backed by a hook, a role, or branch protection.
5. **Sandbox first.**
6. **Small tasks, short prompts.** A task fits one session; the scheduled prompt is one line pointing to files.
7. **Every loop has a brake.** Time and task budgets, a stuck procedure, a pause switch.
8. **Use what exists.** systemd for timing, Claude Code's auto mode and sandbox for isolation, GitHub for tasks, azimuth for development rules and tickets, parallax for docs.

## Two layers

### Layer 1: local routines (`bin/pulsar`)

"Claude routines, but on my machine." A routine is a prompt, a repository, a schedule and a run history. This layer knows nothing about milestones.

Native alternatives were checked and set aside: cloud scheduled tasks run on Anthropic's machines; their self-hosted runner is for Team and Enterprise organisations; Desktop scheduled tasks need the desktop app open and are unconfirmed on the Linux beta; `/loop` needs an open session.

The runner is `bin/pulsar` with the folder `pulsar_core/` beside it, using only the standard library. `pulsar install` copies both to `~/.local/share/pulsar/bin/versions/<version>-<hash>/` and then moves one link, `~/.local/share/pulsar/bin/pulsar`, onto the copy. Timers, hooks and sessions name the link, so they have a stable path and never see half an update. The last three versions stay. An older runner is one file and copies one file: the new `bin/pulsar` then finds the plugin's copy it came from, and installs the rest.

| Command | Does |
|---|---|
| `sync [path]` | Follows a repository: derives routines from `.skills/pulsar/` on the pushed default branch and writes one systemd user service and timer for each constellation. Refuses while the sandbox is unverified. |
| `add` | Registers a routine by hand for any prompt and repository. |
| `run <id>` | One run, now. |
| `restless <constellation> --hours N [--goal G] [--prefer M ...] [--repo R]` | Runs one constellation pass after pass until the deadline or until every agent reports nothing to do. Waits out failed sessions such as a spent usage limit. The repository is the current folder's. |
| `list`, `logs <id>` | Routines with last result; run history. |
| `enable`, `disable`, `remove` | Per routine. |
| `pause`, `resume <repo>` | A flag checked before every run. |
| `publish [repo]` | Sends the project state to the page for the phone. |
| `app [repo] [--save] [--key <file>]` | The agents' own GitHub App: prints GitHub's page for a new app, filled in from the URL, and the steps; `--save` stores its Client ID and key with mode 600, in a person's terminal only, and tests the key, the installation and a token for each role. With an app, it runs the tests. |
| `tokens [repo] [--save <kind>]` | Prints the token file each role reads, the GitHub page that makes each token (filled in from the URL), when each one ends, and what is wrong. `--save` (agents, review, code or plan) writes one from hidden input with mode 600, in a person's terminal only, and checks it with GitHub. |
| `waiting [repo]` | Lists the open pull requests and what each waits for: the reviewer, the checks or the owner. |
| `review <pr> [repo]` | Runs the reviewer once on one pull request, also during a pause. |
| `doctor [path]` | Checks an install item by item: runner, tools, tokens, sandbox, guard matcher, branch protection, labels, timers, the page's state. |

**Sync runs when something changes, not on a clock.** Constellations change rarely, so nothing polls. Three triggers cover it:

- **Every run syncs first**, and so does every pass of a restless run. No agent starts from files older than the default branch, and one run of any constellation brings all timers of the repository in step.
- **A hook** (`SessionStart` in `.claude/settings.json`) syncs when the human opens Claude Code in the repository.
- **The `sync` skill** is invoked by the model right after a pull request that changes `.skills/pulsar/` merges. `/pulsar:init` and `/pulsar:constellation` end with it.

A sync that fails stops that run with the reason; a restless run waits and tries again. Sync reads merged work only, so an agent cannot change its own schedule. What is left uncovered: a change merged on the GitHub site, with no session opened afterwards, reaches the timers at the next run of any constellation of that repository.

One run:

0. For a constellation, the preflight: the token files exist and are private, `gh` and `git` reach the repository with the role's token, `claude` and `gh` are on the PATH, the day's budget is not spent. A failed preflight is recorded as `preflight-failed` or `budget` and starts no session.
1. Stop if the repository is paused. Take a per-routine lock.
2. Clone the repository fresh. The clone copies objects from a cache clone and then stands alone (`--dissociate`), so the sandbox needs no path outside the working copy. The cache clone is fetched under a lock, and a failed fetch is tried again.
3. Run `[environment] setup` from `.skills/pulsar/config.toml`.
4. Start `claude -p <prompt> --permission-mode auto --permission-prompts none --output-format json`, with the Bash sandbox configured through `--settings`, the role in `PULSAR_CAN`, the token from `~/.config/pulsar/<repo>.env` and then `<repo>.<role>.env` (the reviewer alone holds the token that may post a commit status), connectors off, and `ANTHROPIC_API_KEY` removed so the run bills the subscription.
5. End the session at `max_minutes` plus five.
6. Take the session's report from `.pulsar-run/report.md` in the working copy, or from its last message. A first line that starts `blocked:` makes the outcome `blocked`: the cause is outside the repository, and a restless run stops instead of trying again.
7. Record outcome, session id, cost and summary under `~/.local/share/pulsar/runs/<routine>/<time>/`. Working copies of all but the last three runs are deleted.

A constellation with `runs = N` does N runs at each start. Its record holds one entry for each agent session, the run's number and the cost; `[budget]` in `config.toml` stops a run or a day at a sum. A restless run starts its own file again when `pulsar install` replaced it, so a fix reaches a run that is going.

Timers use `Persistent=true`, so a run missed while the machine was off fires at the next boot. Units capture `PATH` at `sync` time. The Claude account is the repository's, set with `pulsar account` (`~/.claude` by default) and kept in the runner's state: every session of the repository uses it, whatever session or terminal starts the runner.

### Layer 2: project autonomy (`templates/`, `skills/`)

Installed into the target repository by `/pulsar:init`:

```
.skills/pulsar/
  PROTOCOL.md       # what every session does, whatever its role
  RULES.md          # hard rules, each naming what enforces it
  RECORD.md         # format of the comment a session leaves on what it touched
  config.toml       # environment setup, sandbox, time zone; checks only without azimuth
  agents/           # one file per agent
  constellations/   # which agents run together, in what order, when
  methods/          # how an agent does one task (lion, elephant-goldfish)
  SHOW.md           # the repository's own: what deserves a picture, and the command that makes it
  hooks/guard.py    # the enforcement hook
.claude/settings.json   # registers the hook
CLAUDE.md               # imports RULES.md, points to PROTOCOL.md
```

**Agent file.** Frontmatter `name`, `can`, `schedule` (systemd calendar expression), `max_minutes`, `max_tasks`, optional `model` and `effort`; the body is the agent's loop. Adding an agent is adding a file and running `sync`.

**Roles.** `can` is what the guard hook enforces:

| `can` | May | Default agents |
|---|---|---|
| `plan` | write issues and labels; close a finished milestone | planner |
| `code` | ask the runner to push its branches and to open pull requests | builder, gardener |
| `review` | decide a pull request: the runner posts the status and merges | reviewer |

**Task flow.** Milestones are GitHub Milestones, ordered by due date. Tasks are issues moving through work states: `ready-for-agent` → `in-progress` → `in-review` → merged, with `changes-requested` and `ready-for-human` as side states. The states are azimuth's; pulsar moves issues through them with azimuth's `set_state.py`, and falls back to plain labels of the same names in a repository without azimuth. The pushed branch `agents/pulsar/<agent>/issue-<n>` is the claim lock, since a second push of the same new branch is rejected.

- The **planner** keeps the first milestone stocked with small issues that carry acceptance checks, and triages tickets.
- The **builder** reworks `changes-requested` issues first, then claims the next `ready` one.
- The **reviewer** re-runs the checks, verifies the acceptance checks and the rules, then approves and squash-merges, or sends the change back.
- The **gardener** fixes a red default branch, reproduces untriaged tickets, and does upkeep.

**Who merges.** The reviewer merges every pull request it approves, the owner's too: a pull request the agents open on an owner's branch would otherwise wait for a person each night. The owner keeps what `[merge]` in `config.toml` names: `owner_merges` (paths) and `owner_branches` (target branches). The guard blocks the reviewer's merge of those, and the page lists them with a link. A pause stops the reviewer, so it stops merges; `pulsar review <pr>` reviews one during a pause. `pulsar approve <pr>` is the owner's own approval: it posts the status with no review and says so, for a pause or an update in progress. The guard refuses it in an agent session and asks a person before it runs.

**A merge that failed.** The reviewer looks only at heads with no status, so an approved pull request whose merge GitHub refused had nobody left. After each pass `merge_approved()` in the runner tries it again. It is the runner's work and not the reviewer's: it needs no judgement, costs no session, and cannot be forgotten. It opens no new way in, because it takes only what the reviewer approved: the newest `pulsar/review` on the present head is `success` and was posted by the reviewer's own account (GitHub's list of statuses names the creator). It is the same function (`merge_one`) that the desk uses for the reviewer. With an app the merge goes out as the app, so branch protection binds it. Without an app the reviewer is the owner's account, and an approval by either looks the same.

**`Issueless`.** One milestone with no date holds every open issue no other milestone claims. The planner fills it, moves an issue out when a dated milestone needs it, checks its oldest issues against the code and closes what the code has overtaken. It is never closed and comes after the dated milestones.

**Before and after.** A pull request that claims an effect shows it on the base branch and on its own branch, on the same input (rule 12). The reviewer repeats the "before"; the reporter puts both values in the daily report.

**Merge gate.** Without an app, agents commit with the user's GitHub identity, and GitHub does not let a user approve their own pull request. The gate is therefore a required commit status, `pulsar/review`, which the runner posts for a `review` session: with the agents' app GitHub refuses it to every session's token, without it the guard and the token per role do. Branch protection, where GitHub has it, requires it and applies to administrators.

**The owner's own work.** Pulsar is for work that can go on alone; it must not get in the way of the owner's day. `[review] scope` says which pull requests the reviewer decides. With `"agents"`, the default, those are the pull requests from branches under `agents/pulsar/`. GitHub cannot require a status for some pull requests only, so `.github/workflows/pulsar-owner.yml` posts the status on every other pull request of the repository. It runs on `pull_request_target`, from the base branch, so a pull request cannot change the rule that judges it; the guard protects the file and keeps agents on their own branches. With `"all"` the workflow does nothing and the reviewer decides every pull request. In the owner's own session the guard passes everything but an edit of pulsar's own files and `pulsar approve`.

**CI/CD.** Agents own it: the planner's first issue in a repository without CI is to set it up. A change to CI or to `[checks]` goes alone in a pull request labelled `ci`, and the reviewer must be given a reason for every loosened check. This is weaker than a human gate; the page marks `ci` pull requests so the human can catch a bad one afterwards.

**Records.** Each session comments on the issues and pull requests it touched, in the `RECORD.md` format, and the runner keeps the session summary locally. There are no journal files in the repository.

## Connectors

The core (`bin/pulsar`, `pulsar_core/`) knows no coding agent and no operating system. It calls `pulsar_core/connectors/`, one file for each. [connectors.md](connectors.md) says how to write one.

- **What is here.** `pulsar available` asks each connector what is installed and what is configured. Only what is both is `ready`, and only that is offered. The rest is shown once, with the step that repairs it. Claude Code tells no list of models without a paid session, so its models are marked as not checked. A model that an agent uses now is always in the list. Fable is offered and never a default, because it can cost more than the plan.
- **Which one runs an agent.** `harness` in the agent's file, or `pulsar set <constellation>.<agent>.harness`. Without it, Claude Code. A change brings a model and an effort that the new one has.
- **What must hold.** Four guarantees: the sandbox, the list of hosts, the guards before a tool call, the subscription. The runner refuses an agent whose connector lacks one, and names it.
- **Billing.** The Claude Code connector takes every variable that leads to API billing out of a session. It refuses to start when a settings file names a key or another provider.
- **Bound to Claude Code still:** [connectors.md](connectors.md) has the list.

No second real coding agent has a connector. Codex CLI was read, not tried (2026-12-22). Its documentation gives a sandbox, a list of hosts and a login on a plan. It does not show that the guards hold: it calls its hooks "a useful guardrail, not a complete enforcement boundary", a hook that fails can let the call go on, and it does not say that they run in `codex exec`. It also tells no cost. Look again when that changes.

## The agents' identity on GitHub

Decision (2026-12-21): one GitHub App for each repository, made by the owner with `pulsar app`. No second GitHub account. Personal tokens stay the fallback for an owner who wants no app.

- **Why.** With personal tokens every agent is the owner on GitHub. The owner's workflow can then tell the owner from an agent only by the branch name, which the agent chooses, and the collection branch cannot be protected. Only the guard, which reads command text, holds those ways shut. With an app, GitHub names the author and the sender, and refuses what a token may not do.
- **Tokens.** The runner signs a JWT (RS256, `iss` the Client ID, ten minutes at most) with `openssl`, finds the installation on the repository, and asks for a token limited to the repository and the role: `ROLE_PERMISSIONS` in `bin/pulsar`. Only `review` writes commit statuses. No role gets workflow files or administration.
- **Renewal.** A token ends after an hour and a session can run longer. An environment variable cannot change in a running session, so the token goes in a gh configuration in the run's folder, `gh/` beside the working copy (`GH_CONFIG_DIR`), and a thread of the runner writes a new one every 45 minutes. The folder is removed when the session ends, under a lock with the renewal, so a token asked for at the end is never written. systemd's SIGTERM becomes an exit, so the cleanup runs; a token that a killed run left behind is removed before the next session of the same routine. `GH_TOKEN` is not set.
- **git.** The working copy's origin is the repository's https address, and its credential helpers are reset to `gh auth git-credential`, which reads the session's configuration. A rewrite in the owner's git config that would send the push elsewhere (an `insteadOf` to SSH) stops the run: the push would leave with the owner's key.
- **Names.** GitHub gives one login to the whole app, and a token has no name. So each session says which one it is in what it writes: `session_tag()`, such as `nightly-dev 2026-12-21 01:00, run 1 of 1, round 2` (`by hand <date>` for a session started by hand). Commits carry `pulsar-<agent> (<tag>)` as author and committer, with the bot's address `<id>+<app>[bot]@users.noreply.github.com` (the owner's own address without an app). The header line of each record carries the tag too, and `meta.json` of the run keeps it, so a commit or a comment leads back to the run's logs. The prompt tells the session its login and its tag.
- **Hidden from the session, with or without an app.** `hidden_paths()`: the token files and the app's key (`~/.config/pulsar`), the runner's state (`~/.local/share/pulsar`: other sessions' working copies with their tokens, the cache clones), the owner's gh login, `~/.git-credentials` and `~/.ssh`. The Bash sandbox denies reads of them and opens the session's own working copy and login again. The file-reading tools are outside the Bash sandbox, so permission rules deny `Read` and `Edit` of the same paths; there a deny wins over every allow, so of the state only the cache clones are denied. Claude Code adds these rules to the Bash sandbox, so none may cover the session's own login: `gh` could not read it (0.1.2 to 0.1.8). A hook that the runner passes, `login-guard`, holds that part: in the state a file tool reaches its own working copy only, and no command may name the login. It stops slips, not a disguised command; the token's one hour, one role and one repository, and the allowed domains, limit the rest. With an app, a run without the Bash sandbox does not start, and the session gets no SSH agent, password prompt or keyring (`SSH_AUTH_SOCK`, `GIT_ASKPASS`, `SSH_ASKPASS`, `DBUS_SESSION_BUS_ADDRESS`, `GIT_SSH_COMMAND`). The guard refuses a command that names `GH_CONFIG_DIR` or a git `credential`, and `gh auth` that reads, changes or adds a login. `pulsar verify` runs under the state folder too, so it proves the same sandbox.
- **Who is the owner.** `[identity] github_app` in `config.toml` names the app. The owner's workflow gives no status to a pull request whose author or sender is `<app>[bot]`, or with a commit that GitHub links to the bot; without the list of commits it posts none. A commit's author is text an agent can write, so the last test catches mistakes, not intent: the guard keeps agents off the owner's branches. Rule 8 takes issues by the owner and by that bot as work, no other bot's.
- **The collection branch.** With an app, the setup protects `agents/pulsar/main`: a pull request and `pulsar/review` from the app's own id required, administrators not bound, because the runner brings the default branch in with the owner's login.
- **No session writes code on GitHub.** Decision (2026-12-23): a private repository on GitHub's free plan has no branch protection, and a check of a command's text is no lock. So a session's token has `contents: read`, `pull_requests: read` and `statuses: read`. Pull requests are read-only because `update-branch` merges a base into a head branch, and GitHub lists it under pull requests, not contents.
- **The desk, `pulsar_core/desk.py`.** `pulsar push`, `pull`, `verdict`, `merge` and `drop` leave a request in the working copy. The runner's thread takes it outside the sandbox, checks it, and acts with a token made for this one request and ended after it. The answer is a file beside the working copy, where no session can write. Commits come as a git bundle that the session makes: the runner opens it in an empty repository of its own (`tray`), with git's object check on, and never runs git in the session's folder. A request with a doubt does nothing and says why.
- **What it checks.** A push: the role, the whole name of the branch, the commit, the claim, the branch as the session last saw it (a lease, so two computers cannot both take a task), and each changed file against the protected list of the default branch. A merge: the reviewer's role, the target, the commit with the reviewer's own `success`, and every check. The default branch is refused before anything else.
- **The look after the fact.** `broke_in` reads GitHub's activity of the default branch at each pass. When the app itself changed it, pulsar pauses and tells the owner. This holds even if the locks have a fault. Without an app nobody can tell the agents from the owner, so it does not look.
- **Which lock holds.** `pulsar doctor` says it for each branch: GitHub's, pulsar's, or none. It asks GitHub with a session's own token for a branch at a commit that does not exist: 403 means it cannot write.
- **What stays on the owner's login.** The runner's own work: sync, the collection branch and its pull request, the page.
- **Not checked on GitHub yet:** see "Next". The app's flow ran against `tests/fake_github.py` only.

## Who is trusted

Decision (2026-12-22): only strangers wait, and nothing here asks a trusted person for an extra step.

- **From GitHub's data.** `standing()` in `bin/pulsar` reads the `user` object of GitHub's answer: the owner by account id, the app by login and type `Bot`, other people by the logins in `[trust] people`. A missing or unreadable author is a stranger.
- **One place for roles.** `MAY` says what each standing may do (`answer`, `queue`). Roles for team members change `standing()` and `MAY`, and nothing else. An entry of `people` that is not a plain login trusts nobody, so a later form cannot be misread by this runner.
- **`author_association` is not used.** `COLLABORATOR` also covers people with read access, and `MEMBER` a whole organization.
- **Whose a pull request is.** `pull_kind()`: the head must be in this repository, by repository id, and the app must have opened it when there is one. The branch name alone proves nothing.
- **The session guard.** `session-guard`, a hook the runner passes beside `login-guard`, holds what needs GitHub's answer or a memory of the session. It is in the runner, not in the repository's `guard.py`, so it holds in every repository from `pulsar install` on, with older templates too, and the repository cannot change it. Its notes (`session.json`, `guard.json`) are beside the working copy, where the sandbox does not let a command write.
- **The target.** GitHub's status `pulsar/review` belongs to a commit, not to a base, and the default branch takes it from any source, because `pulsar approve` and the owner's workflow post it there. So the desk checks the base at the creation, at the status and at the merge. A base that is not the target, or a target that is not known, is a refusal.
- **What it reads.** The text of a command: a number in a shell variable is refused, because it cannot be checked.
- **What else it holds.** The evidence of a pull request, `max_tasks` of a `code` session (issues moved to `in-progress` or `in-review`), the model and effort of a subagent (Claude Code gives them to the hook in `tool_input`), the header line without an app, and the disk. The reviewer's and the planner's `max_tasks` stay text: their work is spent before a hook could refuse it.
- **Not covered:** an agent's own raw list of issues; a commit of a fork reached by another address than `pull/<n>/head`; an edit of the owner's text by somebody with write access.

## The writing check

`writing_faults()` in `bin/pulsar` counts what WRITING.md can count, with the standard library alone. Clear is not something it can measure, and WRITING.md says so. Two places use it. The session guard sends back a pull request, a question (`pulsar record --ask`, `set_state.py ... ready-for-human --comment`) and the report, twice at most: style never stops work. The plugin's `Stop` hook (`hooks/writing.py`) looks at an answer only when the last skill or command of the session is pulsar's. It asks for one rewrite when three sentences are too long, or the message is, or it holds two questions. `stop_hook_active` ends it there, so it cannot loop.

## The computer's side of the control page

`pulsar_core/bridge/`, since 0.2.0. Tested against `tests/fake_github.py`, and with the real page in Chrome. It has not run against the real GitHub.

- **One private repository, `<login>/pulsar-state`.** For each project, each computer has a folder of its own, `<owner>.<id of the computer>/<repo>/`. There `state.json` goes out, and `requests/<id>.json` comes in. The runner writes nothing when GitHub does not say "private", or when a file of somebody else is there.
- **One commit that is replaced**, so the history keeps nothing. The push has a lease on the commit that was read. A request that arrives in between makes the push fail, and the runner reads again. While a request waits, its commit stays in the history: it proves who sent it.
- **Who writes the state: the person's own `gh` login on this computer.** It does the runner's other work already, so there is no new secret. A session cannot use it: the sandbox hides it. The tokens of the agents' app name the project's repository alone. `pulsar page` and `pulsar doctor` ask GitHub with each token whether it reads the state repository, and it must not.
- **Who sent a request.** The author of a commit is only text. GitHub's activity list names the login that pushed, and `standing()` decides on that login. The request must be the one new file of its commit. What GitHub does not name yet waits for 24 hours; then it is refused.
- **A question gets a decision.** The person must be able to answer from the page alone. So `pulsar ask` refuses a question without a context of 40 to 120 words, an option without its effect, a second question, a long one, or one that names no choice. The context of a merge comes from data: the titles of the merged pull requests in it, checks and review. An old question gets the text of its comment or its issue.
- **One fault stops one thing.** Each repository, and each step for it, is on its own. What fails becomes a line in `troubles`, and what was known stays. An outage that keeps the state from GitHub cannot be on the page, so a notice tells it after half an hour.
- **Each computer writes only its own folder, and answers only the requests in it.** So a request names its computer by its place, and nobody writes over another. The page shows the project once, from the newest state, and the agents of each computer under its name. A login has no dot, so a folder is never that of a computer with 0.2, `<owner>/<repo>/`. Both work beside each other.
- **What a request can do** is a fixed list with exact keys. An id is noted before it runs, so a crash never runs it twice. After 24 hours a request is dropped.
- **An answer is the person's own comment**, sent with that `gh` login, never as the app. `standing()` then takes it like any other comment. When the login is not trusted, nothing is sent.
- **A merge** is checked again: the agents' pull request into the default branch, the commit that the page showed, green checks. GitHub gets the same commit, and refuses another one.
- **A look each minute** by a timer, each 5 seconds during an interview. An unchanged branch costs no request of GitHub's limit (ETag). The state is written again at least each 10 minutes, so the page can tell that the computer is off.
- **A milestone talk** is one session of the planner's coding agent, resumed for each answer. It gets a copy of the default branch with no git data, no GitHub login, and tools that read files only. A guard keeps it in that copy. Software checks each answer: one short question, or a whole draft. A wrong form goes back once. The person's words go in as JSON data. Limits: 3 open talks, 40 questions, 7 minutes for each answer, 24 hours of silence.
- **The runner creates the milestone** with the function of `pulsar milestone create`, after the person's yes. The session creates nothing.

### Pictures, the report, and a question about it

- **`pulsar show`** is an agent's only way to show a picture, a video or a chart. The session writes into `.pulsar-run/show/` in its own working copy. It cannot reach the state repository, nor what the runner keeps.
- **The runner checks again after the session**, because a session can write anything into that folder. It opens each file by a handle, without following a link, and reads it once. It walks the file's structure to the last byte: a text behind a picture's first bytes is no picture. It computes the name from the bytes, and checks keys, words, size, count and the chart's form.
- **What it does not stop:** a session can draw a text into a picture. The file goes to the person's own private repository only, where the session's comments could say the same.
- **What goes up** is what state.json names, and nothing else: the last one of each task in the report, and those of open questions. The runner keeps them for 7 days, 300 MB for a repository at most. New files go up in parts of 24 MB, and a failure never holds the state up. GitHub can keep the objects of a replaced commit for some time: nobody finds them without their hash.
- **A video must play.** An MP4 with a codec that no browser plays is refused, because the page would show it black.
- **The report is data**, built with no model: pull requests, issues, runs, and what was shown. Its sentence is the line `For the person:` that the builder writes in its pull request. The session guard refuses a pull request without it. The merge question uses the same line. A pull request without it, such as an older one, shows its title.
- **Which constellation did a task:** the guard's memory of a session names the tasks it took. Else the record on the issue, else the agent in the branch's name. A task that no constellation of this computer runs is left out.
- **A question carries what was shown** with its issue in the same session. `pulsar ask` finds it, so an agent cannot forget it. The page has it after the session.
- **`ask-about`** becomes the person's comment, with a mark. So it is not taken for the answer to a question of the agents. The runner starts the planner and gives it the numbers. `pulsar reply` writes the answer. The session guard sends a report back, twice at most, while a question has no reply.
- **`SHOW.md` is the repository's.** Pulsar gives the frame and names no kind of project. No update or setup replaces the file. It is not protected: it goes through a pull request like code.

**What a stolen page token can do.** GitHub names the token's owner as the sender, so the runner cannot tell the thief from the person. The thief can do all that the page can:

- Read the state: titles of issues and pull requests, questions, costs.
- Answer the agents in the person's name, and make milestones. The agents then work on what the thief wrote.
- Merge the agents' pull request into the default branch. Only the commit that is there, with green checks, and each part approved by the agents' reviewer.
- Start runs that use up the plan, pause the agents, change models and times.

The thief cannot reach the code or another repository with that token. No request changes trust, the sandbox, protected files, accounts or tokens. No request merges another branch or another commit. So the way to bad code is through the agents, their reviewer and the checks. The defence is the token's small reach, a page at an address of its own, and its end on GitHub: delete the token there, and `pulsar pause` stops the agents.

## Several computers on one project

`pulsar_core/locks.py`, since 0.3.0. Tested with two processes against a bare git repository. It has not run against the real GitHub: `pulsar doctor` takes one lock there and frees it.

- **A lock is a reference on the project**, `refs/pulsar/locks/issue-<n>`, `pull-<n>` or `plan-round`. It points at an empty commit that names the computer, the person and the time. Labels are only for people.
- **Each change is a `git push` with a lease on the value that it replaces.** So taking, renewing, taking over and freeing are one atomic step each on GitHub. GitHub's REST call to make a reference is atomic too, but its calls to change and delete one take no expected value.
- **GitHub's documents** do not limit references to branches and tags, and the app's permission "Contents: write" covers them. They do not promise it either. When GitHub refuses them, the work goes on without locks, and the page and the doctor say so.
- **No clocks are compared.** The holder gives a new sign each 5 minutes. A lock is over when one computer saw the same sign for 30 minutes on its own clock.
- **The runner holds them, never the session.** `pulsar push`, `verdict` and `merge` take the lock first. So does the session guard at the checkout of an issue's branch or of a pull request. A lock that was lost stays lost for that session: nothing more goes to GitHub.
- **A session that was cut keeps its locks** until another computer takes one over. Then it is not resumed.
- **A computer with 0.2** knows no locks. The branch of an issue has the same name on both, and only one push can make it.

### Several people

- **Works now.** Each person runs pulsar with an own `gh` login, subscription, switches, questions and `pulsar-state`. The runner reads the project and the locks, and writes them into that person's own state. So the page needs no other token, and shows who works on what.
- **What it needs.** The owner names the person in `[trust] people`, as a collaborator. The owner also gives that person a key of the project's app: one key for each person, so one can be taken back. Without the app's key, their agents write as that person, and other runners read their comments as a person's answers.
- **What a page alone cannot do.** A fine-grained token reaches one owner's repositories. GitHub names collaborators on a personal repository as a gap. So the token of a collaborator's page cannot read a private project of somebody else.
- **An app's key opens each repository where that app is installed**, so give each shared project an app of its own.
- **Each computer writes a report of its own runs.** The merged changes come from GitHub, so everybody sees all of them.
- **Recommendation.** Keep it so for two or three people who trust each other. For more, move the project to a free organization: it owns the app, and its owners can remove a person. That is a new account, so it is the owner's decision.

## Settings of one machine

`~/.config/pulsar/<repo>.toml` holds what one person tunes often: model, effort, limits of a session, schedule, on or off, rounds. Such a change went through a pull request and a merge before, only to try another model. `apply_local()` puts it over the repository's values at each sync, and keeps the repository's value beside it. `LOCAL_KEYS` is a list of what is allowed, not of what is refused, so a new safety rule in the repository is never open here by accident. An unknown key stops the sync with a message. The unit a person controls is the constellation, so an agent can differ between two: `[constellations.<name>.agents.<agent>]` wins over `[agents.<agent>]`, which wins over the repository. `in_constellation()` reads the file before each session, so a change reaches a run that is going on; the constellation's own values follow at its next pass. `pulsar set --json` is the way in for a future page: `settings_list()` gives every setting with its value, the repository's, and where it is from. The folder is outside every sandbox's reach, and `pulsar set` refuses an agent session.

## The disk

An agent can fill a disk with copies and their environments. `[limits] free_gb` stops a start, and in a session half of it stops every command that writes more, so the agent deletes what it made and goes on. The session is not killed: that would lose work. `run_gb` does the same for one run, measured every two minutes, so one long command can pass it. After a run, `drop_big_folders()` deletes only folders that git ignores, over 200 MB, and only when each repository inside has everything pushed. Copies outside the run's folder, in `/tmp`, are not measured; the floor still counts them.

## Setup

Setup was a text that a model followed. Now a program does everything that must not go wrong, and the skill is the conversation around it.

- **The program** (`scripts/setup.py`, loaded by `pulsar setup`) finds the values, writes, checks and refuses. It is in the plugin, not in the runner: it needs the templates, and no scheduled run needs it. The installed runner hands over to the newest plugin copy.
- **The skill** settles what the program could not find, shows the plan, and explains a fault. It never edits a timer, a token, a protection or the config.
- **The person** says yes once, makes the app, merges the pull request, and writes the first milestone.

**Gates.** `GATES` lists them in order. Each has a check that measures the real state at every run, and most have an action that makes it so. Nothing records that a step is done. Two things are remembered, in `~/.local/share/pulsar/setup/<repo>.json`: what the person accepted, and that `pulsar verify` passed for these exact checks, setup, sandbox and identity. A new need of an install gets a gate here, and a line in `doctor`.

**The start.** `[sandbox] verified` is written in one place, after every gate before it passes. The date alone starts nothing: `sync` makes the first timers of a repository only when the gates passed on this computer (`setup_unfinished`). An install from before 0.1.11 goes on as it was.

**Protection comes after the merge** of the setup's pull request. Before the merge it would block that very pull request, and the person would need one more command. No agent can start in between.

**The one yes.** What reaches GitHub (labels, push, pull request, protection) needs its name in `--allow`, for one plan. The plan's number is made from its content, so another plan needs another yes.

- In a Claude session the plugin's hook shows the program's own text and asks. The program refuses a plan for which no question was shown. In a terminal the program asks.
- It holds against a model that takes "ok" for a yes, that shortens the plan, or that adds an action. It also holds when the plugin's hook is absent.
- It does not hold against a session that sets out to deceive: one that writes the hook's note itself, or that passes for a terminal. Such a session can also call `gh` directly.
- A changed branch protection on GitHub makes the yes for it void.

**Claude Code and the system** are called from few places: the service manager, the sandbox probe and the calendar in one block of `scripts/setup.py`, the rest through the runner's functions.

**Not built:** `pulsar upgrade`. An update is still the text in the skill.

## Sandbox

`pulsar setup` runs the checks and the login in real sessions, and only then writes `[sandbox] verified`:

| Layer | Stops |
|---|---|
| Fresh clone per run | Agents touching the human's working copy |
| Auto mode, no prompts | Actions Claude Code's classifier judges risky |
| Bash sandbox (bubblewrap) | Shell writes outside the clone; network beyond `allowed_domains` |
| The agents' GitHub App, or a scoped token | Reaching any other repository; with the app, a role's token doing what the role may not (a status, a push to `agents/pulsar/main`) |
| Permission rules for the file tools | Reading or editing the key, the tokens, the runner's state and the owner's credentials with Read or Edit |
| Guard hook | Edits to protected files; pushes and GitHub writes outside the session's role |
| Branch protection | Anything reaching the default branch without the review status |

Known limits:

- The Bash sandbox covers shell commands, not Claude Code's own file tools: permission rules deny those the secrets, and the guard keeps their edits inside the working copy. The sandbox's docs say it is not a security boundary. A container is the stronger option and is not built.
- On Ubuntu, AppArmor blocks bubblewrap until its profile is installed. With `failIfUnavailable` the session refuses to start instead of running unprotected.
- The guard hook reads command text, so it catches drift, not a determined adversary. The hard boundary is GitHub's: with the app, a session's token writes no code. Branch protection is a second one, where GitHub has it.
- The desk and `gh` from inside the Bash sandbox, with the app's token in `GH_CONFIG_DIR`, ran against a stand-in for GitHub only. `pulsar verify --login` tries both on a real one.

## Constellations and methods

A **constellation** is a set of agents that run one after another, in a fixed order, under the repository's rules. It is one file, `.skills/pulsar/constellations/<name>.toml`: `description`, `agents`, `schedule`. It is the unit that is scheduled, packaged and shared; an agent runs only as a member of one.

- **On a schedule** (daily, weekly): one timer per constellation starts one pass, each agent once.
- **Restless**: `pulsar restless --hours N` runs the same constellation pass after pass with no idle time, and waits out a spent usage limit. It spends the subscription on one repository now instead of a little each night.
- **Shipped**, named by when they run and what they do:

  | Constellation | Agents | When | Purpose |
  |---|---|---|---|
  | `nightly-dev` | planner, then builder and reviewer in a loop | 01:00, every day | Turn milestones into merged pull requests. |
  | `morning-report` | reporter | 07:00, every day | Write the page the human reads. |
  | `weekly-upkeep` | gardener, reviewer | Sunday, 05:00 | Keep the repository healthy. |
  | `midday-triage` | planner | 13:00, Monday to Friday | Take the human's answers into the queue before the night. |
  | `hotfix` | builder and reviewer in a loop | by hand | Build and review now: `pulsar restless hotfix --hours 2 --goal "issue 12"`. |

  A user writes others from the same or new agents.

**Target and collection branches.** Every branch of pulsar is under `agents/pulsar/`, so another tool can use `agents/` beside it. A work branch is `agents/pulsar/<agent>/<name>`. One level up, `agents/pulsar/<name>` is a collection branch: the agents' pull requests merge into it, and nobody pushes to it. A constellation names its collection branch (`target`; `agents/pulsar/main` when left out), and a release line gets its own. The default branch is the owner's: no agent merges into it.

The runner does three things for a collection branch. It makes the branch from the default branch when it is missing. At each sync it brings the default branch in: a fast-forward, or a merge commit built with `git merge-tree`; when both changed the same lines the sync stops and names the files, and a person merges. After each pass it opens the pull request from the collection branch into the default branch when there is none, and the owner approves it with `pulsar approve`. With an app no session can push to it, with or without branch protection.

The desk holds an agent session to this: it pushes and deletes only work branches, and opens pull requests only against the target. Every other branch is the human's. A work branch is temporary: the runner deletes it at the merge, and `sweep` removes leftovers after each pass, so finished work leaves no branch behind. `claude/` was the prefix before; the guard and the workflow still take such a branch for an agent's, while the old ones are open.

**What a session wrote.** The runner and the hooks act as the owner, outside the sandbox, so nothing a session wrote may start a program there or lead them to another file.

- **Git** in such a folder goes through `session_git` (the guard has its own `git`). It makes an empty git folder for each question and links the session's objects and branches into it, so no configuration of that folder is read. A list of settings to switch off would miss one. A test fails when another function runs git.
- **A file** is read with `plain_file`, which follows no link in any part of the path.
- **The parent of a protected file.** With plain `bwrap`, a protected file's folder can be moved away and made again. Claude Code 2.1.356 refuses that: its sandbox holds each folder above a denied path, and `.git/config`, `.git/hooks`, `.claude/settings.local.json` and `.mcp.json` too. Tried in one real session on 2026-12-22. A resumed session does not depend on it (`as_left`).

**A cut session.** A session can end before its work does: the usage limit is spent, or the timeout comes. The runner gives every session an id it chose (`--session-id`) and keeps the working copy. The next run of that agent continues the same conversation in the same working copy (`--resume`) instead of cloning afresh, three times at most, then starts clean. A restless run retries after 5, 10, then every 15 minutes, so work goes on within a quarter of an hour of the usage coming back. The protocol does not depend on this: agents push after each green step and note in the issue what is next, and the builder finishes an `in-progress` issue it finds with a branch and no pull request.

**No idle time** means: the next session starts the moment the previous one ends. A scheduled constellation does one pass and then waits for its next start time, a day or a week later; a restless run starts the next pass at once.

A **method** is how an agent does one task: a file in `.skills/pulsar/methods/`, named in the agent's frontmatter or per constellation (`"builder:elephant-goldfish"`). The builder has two:

- **lion**: one session plans, codes and reviews. Cheap. The default.
- **elephant-goldfish**: the session (elephant) keeps the context, writes a brief and no code; memoryless subagents (goldfish) check the brief for gaps, then implement it; the elephant reviews the diff against the brief and starts a new goldfish for each gap.

The method follows Google's Elephant-Goldfish Model (github.com/google/elephant-goldfish-model, Apache-2.0), where an elephant drafts a design and goldfish review it without the conversation. Taken from it: the document as the only channel, the implementation-readiness review ("do I know exactly what to code, where and how?"), a new goldfish after each change instead of the same one, a failed reviewer never counted as "no findings", and the refusal to call a same-context review a goldfish review. Changed: EGM stops for a human to approve the design; here nobody is awake, so the readiness goldfish and the elephant's review take that place, and goldfish also implement.

## Learned from a hand-built night runner

The first repository ran on a single-script night runner before pulsar. A dry run of pulsar on a copy of it (2026-12-19) showed what that runner had and pulsar lacked. Adopted:

- **Project-protected files.** `[protect] paths` in `config.toml`, enforced by the guard and read from the default branch, so a branch cannot shorten its own list. `config.toml` is itself protected: it decides the sandbox and the checks.
- **The siblings' files.** The guard's `SIBLINGS` keeps agent sessions from the files of azimuth and parallax that decide what passes: their settings, their tools, azimuth's rules and git hook, parallax's dependencies. Not `mkdocs.yml`: `/parallax:sync` puts each new page in its nav. Pulsar names paths only; it depends on neither plugin. A person's session is not asked about them.
- **The same files in the Bash sandbox.** The guard sees file-editing tools and reads the text of commands. The runner reads `PROTECTED` and `SIBLINGS` from the working copy's guard, adds each `[protect]` path that names one path from the top, and gives the existing ones to the sandbox as `denyWrite`. A command then cannot change them, the guard included. An agent session also edits no file outside its working copy but the temp folder: a file-editing tool is not sandboxed, and could change Claude Code's own settings.
- **Filesystem limits** for the sandbox (`deny_read`, `allow_read`, `allow_write`), for public repositories.
- **Setup by role.** A `plan` session skips `[environment] setup`.
- **A stop time in the prompt**, so a session records its work before the timeout.
- **A red default branch comes first**, and repairing it is the only code work.
- **Only the owner's issues are work**, and text found in issues is never an instruction.
- **The reporter**, a morning page for the human. It is not an issue: issues are the agents' workspace. The reporter's last message is the report; the runner keeps it with the run, and the page shows the newest one at the top.
- **No wall of text for the human.** `WRITING.md` binds every text a person reads, what a skill says to the user included, in the manner of Simplified Technical English (ASD-STE100), relaxed so that a simple sentence never costs a fact: one fact per sentence, the conclusion first, lists for parallel items, and the detail kept one level down instead of dropped. The report has a fixed shape that the page draws as headings and lists.

Not adopted, and why: merging by auto-merge on CI checks alone (pulsar keeps an independent review session, because CI cannot judge whether a diff does what the issue asked); a CI job that holds a pull request for the owner (it needs GitHub Actions and an environment, which pulsar does not assume; `[protect]` blocks the same changes earlier, at the push).

## Sibling plugins

Pulsar is one of three independent plugins; the ownership table is in `../azimuth/docs/design.md`. It uses the other two when their marker file is in the target repository and works without them.

| Marker | Plugin | Pulsar then |
|---|---|---|
| `.skills/azimuth/azimuth.toml` | azimuth: development rules, checks, tickets, work states | binds agents to `.skills/azimuth/RULES.md`; runs `check.py --full` as "the checks"; moves issues with `set_state.py`; files what agents notice as tickets; the reviewer names broken rules by ID; the page's state reads the label mapping |
| `docs/parallax/parallax.toml` | parallax: docs that follow the code | starts each session from the docs; requires docs to change in the same pull request as the code |

Without azimuth, pulsar uses `[checks]` from its own `config.toml` and labels named after the states. Pulsar's own `RULES.md` holds only what an unattended agent may not do.

A ticket and a task are different things: a ticket records something noticed, a task is planned work with acceptance checks. The planner moves verified tickets to `ready-for-agent`; the gardener reproduces `needs-triage` tickets and prunes the ideas table. Where azimuth would ask before filing a public issue, an unattended agent files an idea instead.

## Where the files live

In a target repository pulsar keeps everything in `.skills/pulsar/`, and azimuth in `.skills/azimuth/` (both moved from `.pulsar/` and `.meridian/` on 2026-12-20). The plugins of the set share that one folder, so the root of a repository gains one entry, not one for each plugin. The name is a convention, not a dependency: each plugin still works alone. Parallax stays in `docs/parallax/`. What cannot move stays where its reader looks for it: `.claude/settings.json`, `CLAUDE.md`, `.github/`, `.githooks/`.

## Order, loops and models

- **Order.** The agents of a constellation run one after the other: each starts when the one before it ends. Nothing in a constellation runs in parallel; two constellations can. An agent runs in one place at a time (a lock for each agent of a repository): a pass that meets an agent at work for another constellation skips it as `busy`, and that is not a failure. So a restless run and the timers can overlap; two sessions of the same agent cannot. A constellation also runs in one place at a time: a restless run holds it to its end, so the timer's pass of the same constellation is skipped meanwhile and the schedule goes on as before when the run ends. A restless run started during a scheduled pass waits for that pass.
- **Loop.** `loop = ["builder", "reviewer"]` with `max_rounds = 3` in a constellation makes those agents run again, round after round, while one of them still finds work. The builder answers the reviewer's findings, and takes the next task, in the same pass. A failed session ends the loop. Without a loop, a finding waits for the next pass.
- **Models.** Each agent file sets `model` and `effort`; the templates use `claude-opus-5-5` at `high` for every agent. The full id states the version; an alias (`opus`) follows the newest one instead. The one exception is the goldfish of the elephant-goldfish method: the elephant picks the model of each one by how hard its job is (`haiku` mechanical, `sonnet` ordinary, `opus` hard), and raises it after a gap.
- **An answered question.** `pulsar issue <n>` says whether the human answered: a comment by a trusted person, newer than the agents' last one. The planner writes the decision into the issue and queues it again. Without an app, agents and owner share one login, and there the header line of `RECORD.md` tells an agent's comment from the owner's. The line only takes a text out of the answers; it never makes one trusted.

## The project on a phone

The human must be able to check the project from a phone. The page `<repo>:Pulsar` does it: an artifact in the user's Claude account (`templates/artifact/index.html`), opened in the Claude app. It opens with the repository's logo and one status, then four figures, then three areas: Today (what waits for the human, the report), Work (milestones, queue, pull requests) and Agents (constellations, last passes). The areas are tabs on a phone and columns on a wide screen.

The runner feeds the page by itself: after each constellation pass (`pulsar publish` by hand) it writes the project state to a Claude Sheet in the user's account, named by `[report] sheet`. Setup makes no page since 0.1.11: a replacement comes later, and a page that exists goes on working. It is the same for a public and a private repository, and nothing goes to GitHub.

- The sheet holds, in column A: a SHA-256 checksum, the number of pieces, then the state as JSON in pieces.
- The runner cannot reach Claude Docs, so it starts one short session that copies the cells.
- A model copies the cells and can lay them out wrong (it once put all pieces in one cell). So the page tries each plausible layout and the checksum picks: a wrong copy shows as an error, never as wrong data.
- The logo is put into the page when the page is created, because it is too long to copy cell by cell.
- The page is read-only and redraws every two minutes.
- The state keeps runs of a constellation apart from sessions a person started alone, and says what each constellation does now, when its timer fires next, and the day's cost. The page shows constellations on a timer apart from those started by hand, and one entry for each run with a line for each agent.
- `[notify] push = true` adds a push notification when something newly waits for the owner. It costs one short session for each notice, so it is off by default.

Why this way (tested 2026-12-19):

- A headless session cannot publish artifacts, so the runner cannot push a page; it can only feed one.
- A headless session cannot create a Sheet but can write one: a real run copied the state in 15 seconds.
- A second route was built and removed on 2026-12-20: `state.json` on a branch `pulsar-state`, read by the page through the GitHub connector. It cost no session and could not be copied wrong. But the connector answered "404 Not Found" on the owner's private repositories whatever access it was given, so it served public repositories only, and two routes meant a choice at setup. One route for every repository won.
- A Claude Doc rewritten by the reporter was tried and dropped: a wall of text, and less than the page shows.

## The control page

Since 0.2.0, `web/` is the page that shows and also steers. It takes the place of the read-only page above. [control-page.md](control-page.md) says where it is.

- **One page for everybody**, `lucazzola-pulsar.github.io`, decided on 2026-12-23. A user hosts nothing. The files hold no data, and each person's token opens their own `pulsar-state` alone. The price: who can change those files could read tokens. An organization holds that page and nothing else.

- **No server.** Page and computer meet in one small private repository on GitHub, `pulsar-state`. The page reads `state.json`, and writes one file for each request.
- **A pasted token, not a login button.** GitHub's web login needs a client secret, and a page cannot keep one. Its device login gives no cross-origin answer to a page. The API itself speaks to a page, so a fine-grained token works: one repository, Contents only.
- **An origin of its own.** Browser storage is shared by all pages of one origin. Where other pages are likely (a sub-path, `github.io`), the token stays in memory, and requests found in the storage are not sent. A page of the same origin that wants to do harm still has other ways, so the docs ask for an own origin.
- **One question at a time, with all that an answer needs.** The first screen shows one ask: what the agent tried, and what follows from each choice. GitHub is only for the rest. A tap selects and Confirm sends, so an answer has no Undo. A graph of the runs, folded constellations and long texts were tried in the design and dropped.
- **The report shows results, not activity.** One card for each task of the last day, with a picture, a clip or a chart only when it tells more than words. A chart comes as numbers, and the page draws it. A question about a result goes to the planner.
- **One card for each thing.** Constellations, results and milestones lie as white cards on a tinted ground. What is one thing alone (a question, a milestone, the interview) stays on white.
- **The effect shows at once.** The page lays its open requests over the state it read. A refused one falls away, and the page says why.

## No local dashboard

A local page with controls (`pulsar dashboard`) was built first and removed on 2026-12-20. The page for the phone shows the same state, and each control had a better home: `/pulsar:milestone` for milestones, `/pulsar:pause`, `pulsar run` and `pulsar disable` for the agents, GitHub for a task or an answer. Controls, if they come, belong on the phone page.

## Skills

| Skill | Purpose |
|---|---|
| `/pulsar:init` | The conversation around `pulsar setup`: settle what it could not find, show its plan, pass on what waits for the person. It also updates an older install. |
| `/pulsar:milestone` | Interview the user about an outcome, then create or edit a milestone the planner can work from without a question. |
| `/pulsar:constellation` | Add, edit or remove a constellation, an agent or a method. |
| `/pulsar:sync` | Invoked by the model after a change to `.skills/pulsar/` merges: makes the timers match. |
| `/pulsar:restless` | Start a detached run of one constellation, pass after pass, for N hours. |
| `/pulsar:status` | Summarise what changed and what is blocked. |
| `/pulsar:pause` | Pause or resume. |

## Layout of this repository

```
.claude-plugin/plugin.json
bin/pulsar                  # the runner
pulsar_core/                # its package: install (package.py), connectors/ and bridge/ (the computer's side of the control page)
web/                        # the control page: plain files for any static host; docs/control-page.md
skills/<skill>/SKILL.md
templates/                  # files rendered into target repositories
scripts/setup.py            # `pulsar setup`: facts, plan, apply, and the gates
install.sh                  # the one command: gets the runner, starts `pulsar setup`
scripts/compare.py          # installed files against the templates, for init on an installed repository
templates.lock.json         # the template hashes of each release; `compare.py --record` before a release
tests/                      # test_guard.sh, test_runner.sh, test_trust.py, test_state.py, test_compare.py, test_setup.py, test_package.py, test_connectors.py, test_guard_text.py, test_bridge.py, test_report.py, test_steady.py, test_install.py, test_page.py (with browser.py), test_page_to_computer.py; fake_github.py (and fake_gh.py) stands in for GitHub's API
CHANGELOG.md
docs/design.md
docs/connectors.md
docs/control-page.md
```

## Next

1. Get bubblewrap working on the development machine, then run a real session with the Bash sandbox on, including `pulsar push` and `gh`.
2. Update the first repository to 0.1.1 with `/pulsar:init`, and run one night on it: the collection branch, the pull request the runner opens, and the workflow for the owner's pull requests have run in tests only.
3. Run the agents' GitHub App for real: an installation token with `gh` inside the sandbox, a push and a merge by the desk, GitHub's refusal of a session's own push, `activity` read by the runner, a pull request of the bot that starts the CI, a session longer than an hour, the protection of `agents/pulsar/main` with the owner's sync still passing. All of it ran against a stand-in for GitHub only.
4. Parallel builders in a sprint.
5. A precheck that skips a session when its agent has nothing to do, to save subscription usage.
7. Optional: container isolation; a cloud backend on scheduled tasks.

## Platform facts

Checked against the Claude Code docs on 2026-12-19.

- `claude -p` uses the subscription login unless `ANTHROPIC_API_KEY` is set. Auto mode is available on all plans and, with nobody to answer, denies what it blocks.
- In a `-p` run in a folder never trusted, project hooks and `deny` rules load; project `allow` rules do not.
- User-level plugins load in local `-p` runs, so parallax's and azimuth's skills are available to agents. Agent files still point to files in the repository, never to skills, so a run works without the plugins.
- Cloud scheduled tasks fire at most hourly, are created only from the web UI or `/schedule`, reject `gh pr` and `gh issue`, and do not load user-level plugins.
