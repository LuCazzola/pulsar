# pulsar: design

This page holds the decisions and their reasons. The rest is elsewhere:

- [AGENTS.md](../AGENTS.md): the principles. [CLAUDE.md](../CLAUDE.md): the rules for a change.
- [safety.md](safety.md): what holds the agents, and what does not.
- [control-page.md](control-page.md): the page. [connectors.md](connectors.md): how to write a connector.

## What it is

A repository advances on its own. The human writes milestones and rules, answers questions, and merges. Between a milestone and that merge, scheduled sessions of a coding agent do everything. They run on the human's own machine and plan.

- State lives on GitHub and in git. Sessions are disposable, and start with no memory.
- Agents coordinate through issues, labels, branches and pull requests, never through messages. A session has no tool that sends one.
- Every run uses a fresh clone that was never trusted. So what a project tells its agents is committed in the target repository. Who works there comes from the person's computer.
- Every loop has a brake: time, tasks, a budget, a stuck procedure, a pause.

## Two layers

**The runner** (`bin/pulsar` starts it, `pulsar_core/` is it) knows routines: a prompt, a repository, a schedule, a history. **The team and the skills** add the project's autonomy: protocol, agents, rules.

Alternatives were checked and set aside. Cloud scheduled tasks run on Anthropic's machines. Their self-hosted runner is for Team and Enterprise. Desktop tasks need the app open. `/loop` needs an open session.

**Install.** `pulsar install` copies the runner to `~/.local/share/pulsar/bin/versions/<version>-<hash>/`, then moves one link. Timers, hooks and sessions name the link, so nobody sees half an update.

The last three versions stay. A session keeps the version that it started with. A restless run takes the new one at its next pass.

**Sync runs on a change, not on a clock.** Every run and every pass syncs first. The `sync` skill does it after a merge. It reads the person's own files and the accepted settings, so an agent cannot change its own schedule. Not covered: a changed file of the person reaches the timers only at the next run, or with `pulsar sync`.

**One session, in order:**

1. The preflight: the app's key, the tools, the logins, the budget, the disk, and whether the app changed the default branch. A fault starts no session, and is recorded. One agent that is started by itself passes it too (`run_alone`). Just before the session, the pause is looked at again.
2. A fresh clone, from a cache clone that nothing else needs afterwards (`--dissociate`). It is put on the commit whose settings are accepted here, so a push in that moment changes nothing.
3. `[environment] setup`, in a sandbox of the runner's own (`setupbox.py`). It starts what the dependencies bring, so it sees no key, no login and no socket that is a file. It shares the network, so `localhost` and abstract sockets are open to it. A `plan` session skips it.
4. The session, with the sandbox, the role in `PULSAR_CAN`, a login of its own, and no `ANTHROPIC_API_KEY`. So it bills the plan.
5. Its end, five minutes after `max_minutes`. The prompt names the stop time, so the session records its work before.
6. The report, from `.pulsar-run/report.md` or the last message. `blocked:` means a cause outside the repository: a restless run stops instead of trying again.
7. The record under `~/.local/share/pulsar/runs/`. The working copies of the last three runs stay.

**The settings that bind a computer** (`pulsar_core/consent.py`) are read from the default branch, where everybody who can merge writes. So each computer keeps what its person accepted, in `setup/<repo>.accepted.json`. `sync_repo` and `do_run` compare. The page's routines, timers and sessions stay as they were until the answer is yes.

- GitHub's activity list is followed back from the last commit to the accepted one, by the account's id. A gap, a fault or another account means no.
- The yes to a plan counts for the settings in it, and for all that lies in the repository already: `consent.shown` puts it into the plan, whatever the repository says of itself. 
- **A session takes no settings from the repository** (`--setting-sources`). So nothing there needs a judge: no hook, variable or MCP server of the project starts. `bring_guard` puts the program's own guard beside the working copy, and `project_words` names the project's instructions and skills in the prompt, because the coding agent then loads neither. An earlier form read each hook line and let some pass. Each audit found another way around it.
- `consent.refuse_links` is the one rule about links at pulsar's own files. After the setup's merge, the gate `settings` compares the merge with what the setup wrote.
- An install from before 0.3.17 takes the settings that it finds, once.
- `pulsar_core/places.py` is the one check of what `[sandbox]` may open. Setup, sync, the session's policy and doctor use it.

**A cut session** (a spent limit, a timeout) goes on where it stopped, three times at most. It does so only when nothing that decides what runs was changed in that copy (`as_left`). The protocol does not depend on it: agents push after each green step.

**What holds everything back** is in three small modules. `pause.py` has the one pause flag, with the runner's reason when it set the flag. `spend.py` has a ledger of each paid session, written before it starts, so a killed one is not free. `watch.py` compares GitHub's push record with its own note. It sets the pause first and writes the note after, so a crash between the two tells it again.

**No stop is silent.** A run that does not start, breaks, or ends with the computer is recorded. The page shows it with its reason. When GitHub itself is out of reach, `pulsar doctor` tells it.

## The crates of the Rust program

The move from Python to Rust goes in steps, and both programs read and write the same files meanwhile. The Rust program is one file, made of a few crates with one subject each. Cargo refuses a circle between crates, so imports go in one direction. No crate has `unsafe` code or an async runtime, and `deny.toml` names each crate from outside.

| Crate | For | May import |
|---|---|---|
| `crates/base` | the files of this computer, settings, team, routines, timers, the cache clone, what this computer accepted | no other crate of ours |
| `crates/desk` | what the runner does on GitHub with its own token: what a session asks for, the locks of several computers, and the watch over the default branch | `crates/base`, `crates/github` and `crates/guard` |
| `crates/github` | issues, pull requests, runs, records, notebooks and milestones, whose word counts, the pull request of the collected work, and the app: how it is made, its checks and its tokens | `crates/base` and `crates/guard` |
| `crates/guard` | the guards of a session: what a tool call may do, and who is trusted | no other crate of ours |
| `crates/page` | the control page's side of this computer: its state and the private repository of it, what an agent shows, checked twice, and the token, the seal and the QR code that sign a phone in. The page itself, `web/`, is in the program | `crates/base`, `crates/desk`, `crates/github`, `crates/guard`, `crates/jobs` and `crates/session` |
| `crates/repository` | what pulsar puts into a repository and takes out of it: its files against their templates, and the clean-up of an older pulsar | `crates/base` |
| `crates/requests` | what the control page asks of this computer: each request in its exact form, from a person who may control pulsar, and once | `crates/base`, `crates/github`, `crates/guard` and `crates/run` |
| `crates/session` | one session of a coding agent: its account, its environment, its texts, its setup in a box, the locked start, its end, and whether a cut one may go on | `crates/base` |
| `crates/jobs` | places for jobs, the one way there, the box, and one job from its start to its end | `crates/base` and `crates/github` |
| `crates/run` | a constellation from its start to its end, each of its sessions with the preflight and the record, a restless run of many passes, a review alone, and what holds a run back: a person's stop, the budget and the disk | `crates/base`, `crates/desk`, `crates/github`, `crates/guard`, `crates/page` and `crates/session` |
| `crates/talk` | the talks of a person with the planner: the interview for a milestone, a talk about a job, the form of each message, and the loop that starts their turns | `crates/base`, `crates/github`, `crates/guard`, `crates/run` and `crates/session` |
| `crates/pulsar` | the program: its commands, and what a person reads | every other crate of ours |

- **`base` decides, `pulsar` shows.** A command that changes something is a function in `base`, so that a run can call it too. `sync` is one.
- **A `Computer` holds the places.** One value is made at the start from the environment, and each function gets it. Nothing else reads where the files are, so a test makes a computer in a temporary folder.
- **A fault is a text for the person.** Each function that can fail gives a `Fault`, and the program ends with it. A file with a wrong form gives one that names the file.
- **The team is built in.** `templates/pulsar/` is compiled into the program, so an install is one file. A test compares the list with the folder.
- **The program installs itself.** It copies its own running file, starts the copy, and then moves the link. An install compares the whole file, so one that was changed later is not used. A version that a process runs stays on the disk.
- **A routine keeps the keys that it does not know.** The two programs take turns, and neither drops what the other wrote.
- **A `Team` in a file passed each check.** `teamfile.rs` in `base` makes one only from data that it checked, for `save` and for `take`. So no computer writes a team that another one refuses.
- **A person's own JSON keeps its order.** `ordered.rs` reads it so, and a clean-up of `.claude/settings.json` moves none of its lines.
- **A hook of the plugin never fails.** `pulsar hook` runs before all that can end with a fault. What it cannot read makes it silent. It counts the rules of WRITING.md with `guard::writing`, as the guard of a session does.
- **`guard` alone decides who is trusted and what a role may do.** The commands on GitHub and `status` ask it too. It decides from the facts that it is given.
- **`guard` can reach no network.** From outside it names `regex`, `rustix` for files, `serde` and `serde_json`, and none of them can. The program asks `gh`, and hands in the answers through the trait `GitHub`.
- **Every fault of a guard refuses the call.** The coding agent runs a call after every exit code but 2. So broken input, an unknown tool and a panic each end with 2.
- **Real bash tests the reader of a command.** `shell/search.rs` in `guard` makes short texts from the signs that bash treats in a special way. Bash runs each one with a stand-in for `gh`. Where the stand-in starts, both guards must see the call. Where a guard refuses the text, the call does not run either.
- **A guard in doubt refuses.** A command's name is one plain word, such as `git` or `"$HOME/bin/tool"`: `shell.rs` does not work out what `g${x}h` or `g''h` is. A text with a form that the reader does not know is refused too, and the refusal says what to write. An earlier form rebuilt each way in which bash can put a name together, and three reviews in a row found one more. A name that is one whole variable, such as `$CC`, passes, because compilers and tools are called like that.
- **A guard starts in less than 10 ms.** The median of 20 starts on one command was 4.4 to 6.9 ms for `session-guard`, 7.1 to 7.9 ms for `role-guard`, and 5.1 to 5.7 ms for `login-guard`. That was on 2026-12-25, in three rounds on 20 processors with a load of 67. No test asserts it, because a slow computer would fail by chance.
- **`session` gets what a session may reach as data.** A `Policy` has the paths, the hosts and the command line of each guard. So the crate needs no line of the guards, and it does not decide who may do what.
- **One place makes that policy.** `session::reach` turns the settings into the policy and the files that the guards read. A refused folder, or a Bash sandbox that is off, is a fault there. So a check and a run cannot get two sandboxes, and none opens less than its person thinks in silence.
- **A check's result is a file.** `session::checks` gives each check a file for its output and one for its exit code. No word of an output is read as a result. A check that writes the file of another check on purpose is not stopped: both run in one sandbox.
- **A coding agent starts only as a `Fit`.** `Fit::of` refuses one that lacks a guarantee, and nothing else can make the value that `CodingAgent::run` asks for. All that a session needs of Claude Code is in `crates/session/src/claude_code.rs`.
- **The runner touches a working copy only through `WorkingCopy`.** Its reads and writes follow no link, and its `git` takes no settings from the copy.
- **A cut session goes on only as a `GoesOn`.** `Cut::take_up` in `session::cut` alone makes one, after it checked the copy and made git's folder safe. Each other end is a fault with the reason for a new session. The check goes from one open folder to the next, so a folder that becomes a link meanwhile leads nowhere. The notes beside the copy have the form of Python's `note_start`.
- **What an agent shows is checked twice, by the same code.** `pulsar show` in the session and `Store::collect` in the runner both make a `Medium` and an `Item`, and nothing else can make them. The runner opens each folder of the session by its handle, so a link that comes later leads nowhere.
- **The token of a phone cannot be printed.** `Token`, `Phone` and `Link` have no `Debug` and no `Display`. Only a token that passed the check becomes a `Phone`, and a `Link` takes nothing else. Only 403 and 404 say that a permission is missing. GitHub's limit, a fault of its server and each other answer leave a doubt, and no token passes with one.
- **A job goes to a place only with a `Cleared`.** The check of the box's test alone gives it. So no code can send a job to a place whose test failed, or whose file changed since.
- **What runs at a place stays a text for `sh`**, `crates/jobs/src/far.sh`, the same as Python's. So a place needs nothing installed, and either program can end a job that the other started. A test compares the two texts.
- **A session's request for a job becomes a `Wanted`**, in `crates/jobs/src/asked.rs`. It has no field for an option of `ssh`, of `sbatch` or of a box, and a word that it does not know is refused.
- **A job's record says how it ends before its folder at the place goes.** A crash between the two would else make a finished job a lost one. When the place goes silent before that, the job closes with this end after an hour.
- **A session ends with all that it started.** The runner stops its group, and each program that has the session's own temporary folder in its environment.
- **A fault before a session is a refused start.** `one::session` in `run` goes through one function whose fault means that nothing started. It is recorded as `preflight-failed`, with its reason.
- **A thread of the runner stands beside each session.** It renews the login every 45 minutes, by the clock on the wall, and it answers each request of the session. It ends with the session, also in a panic.
- **What holds a run back is a fault.** `Budget::allows` and `has_room` in `run` answer `Ok` or the reason. A ledger that cannot be read is a reason too, so no caller can take it for "nothing spent". **A stop is one file, and one step moves it.** The run renames it, and an undo deletes it. Only one of the two finds it. Each end of a run is an `Over` or an `End`, whose words are in its record.
- **`runs.rs` in `base` alone knows the files of a run**: the records, the note of the agent at work, and the planned stop. It writes a record too, because who finds a run that died records it.
- **`github` reads for a session, and writes little.** A session's commands go through its own `gh`, and the runner's pull request of the collected work through the person's. What the session may not do itself is a request to the runner.
- **A request is one type, and the desk answers each one.** `desk::Request` refuses an unknown act, a word too many and one that is there twice, before anything looks at GitHub. A fault or a panic in one request is its answer. It stops neither the next request nor the signs of the locks.
- **The default branch cannot be a target.** The agents' work merges into a `Target`, and `Target::of` makes none from the default branch. A merge and a new pull request take nothing else.
- **A decision counts when the model typed it.** The session guard notes the command, and `guard::session::runner` gives the note to the desk once. A request alone decides nothing, because the code under review can write one too.
- **A write on GitHub without a clear answer may be done.** The answer to the session says so. A second try finds what is there, and does it once.
- **One function asks the runner.** `asking::ask` in `github` writes each request and waits for its answer, for a command and for the session guard. It says apart whether the runner said no, never heard of it, or gave no answer. Git writes the commits of a push into a file that is open already, so no link leads them elsewhere.
- **A task counts before the runner is asked.** So two calls at the same moment cannot take two with `max_tasks = 1`. A clear no of the runner gives the place back. Without an answer the task stays counted, because the runner may have given it. Python's guard counts a refused task too.
- **The page that takes the app's key hands on, and decides nothing.** `newapp` in `github` listens on `127.0.0.1` during this one step. Each answer goes to the one loop that uses the code, so a code is used once. The form is at a secret address, because it holds the `state`.
- **A check of the app has three ends.** It passed, it is wrong with its repair, or GitHub did not say. `app_checks` gives these as data, and "not known" is never a pass.
- **A token lives as long as its value.** `App::token` makes one for one repository and one role, and the token ends on GitHub when the value goes. No message and no command line shows it. **A session's login ends with a value too.** `github::login::Login` writes the token beside the working copy, for the session's `gh` alone. When it goes, the file goes, and then the token. `act_as_the_app` stops when the person's git settings send a push elsewhere.
- **The runner's token is a type of its own.** `App::runner_token` makes a `RunnerToken`, and nothing for a session takes one. Git gets it by a file that only this user reads, for GitHub alone, and the file goes after each call.
- **GitHub's record of a branch is read in one place**, `base::github::record`. GitHub pages it by a cursor and takes no notice of `page`. The accepted settings, the watch and the word on the collected work all use it.
- **The word on the collected work is a type.** `collection.rs` in `github` gives a `Word`, or a reason that names the commit or the file. No answer of GitHub is no word. Each write there looks for the pause first.
- **A look at the default branch gives one answer.** `watch::look` says whether something may start, also after three looks with no answer of GitHub. A run asks it before each session, because a restless run is one start for many hours. An entry of GitHub's record that names nobody raises the alarm too.
- **No answer is no yes.** Where GitHub gives no answer or one of another form, a command ends with the reason.

`cargo test -p contract` tests the program that `PULSAR_BIN` names, from outside. `tests/contract/COVERAGE.md` says which commands Rust has.

## Whose each file is

A person's team is the person's, like a shell configuration. Before 0.3.19 it lay in the repository, so a merge could change who ran on another person's computer.

| Whose | Where | What |
|---|---|---|
| The program's | the runner's package | the guard, the protocol, the agents, the constellations, the methods |
| The person's, for all projects | `~/.config/pulsar/agents/`, `constellations/`, `methods/` | their own, or another text for one of the program's |
| The person's, for one project | `~/.config/pulsar/<repo>/` with the same folders, and `<repo>.toml` | the same, and model, effort, limits, times and order |
| The project's | `.skills/pulsar/` in the repository | `config.toml`, `RULES.md`, `STANDARDS.md`, `notes/<agent>.md` |

- `pulsar_core/team.py` reads them. The nearest file wins, by its name. No repository has a place in that list.
- `briefing.py` writes what a session reads beside its working copy, anew each time. The project's note comes last, under words that say what it cannot change.
- `STANDARDS.md` says what good is here, in 10 lines at most. The planner judges a result with it, and the reviewer a pull request. An agent asks for a new line and never writes one.
- `teamfile.py` puts a team in one file for a colleague. The file is data: known keys, pulsar's own roles, no path, no command. Taking one shows all of it, and asks a person at a terminal.
- **The way over** (`crossing.py`) runs once for each repository, at the first start of 0.3.19. It reads the commit that this computer accepted. The settings go over at once, because this computer had accepted them. Pulsar's own text stays the program's. What the project added to it, and each text that pulsar did not write, waits for a yes in `pulsar accept`: before 0.3.19 nobody was asked about texts. An agent that has only such a text stays in its constellation, and does not start. Without that commit nothing starts: the program's team would run in place of the person's.
- `templates.lock.json` holds the hashes of what earlier versions wrote. Only the way over and `pulsar setup clean` read them, and the update of the workflow and of the section in `CLAUDE.md`.

## Constellations

A constellation is the unit that is scheduled and shared: agents in a fixed order, or in lines, under one schedule.

| Shipped | Agents | When |
|---|---|---|
| `dream-team` | planner, then the lines `build` and `research` | 01:00, every day |
| `dev-squad` | planner, then `build`: builder and reviewer | by hand |
| `research-lab` | planner, then `research`: scientist and reviewer-2 | by hand |
| `code-gardeners` | gardener, reviewer | Sunday, 05:00 |
| `task-radar` | planner | 13:00, Monday to Friday: the human's answers reach the queue before the night |
| `bug-squad` | builder and reviewer in a loop | by hand |

- **Lines** (`lines.py`) are the `[branches]` of a constellation's file. The agents of `first` run once. Then each line with a ready task runs, one after the other. A line with none starts no session.
  - A line's `mark` is a label on the issue. One line has no mark, and takes every task without one. The planner sets the mark, and a person can move a task on the page or on GitHub.
  - The runner tells the planner which lines there are. Where no line has a mark, nobody hears of one. So a team without lines works as before.
  - `pulsar issues` leaves out the tasks of another line, and the session guard refuses to claim one. A task whose mark no constellation takes stays in the queue, and `pulsar status` and the page count it.
  - Work is a task in `ready-for-agent`, `changes-requested` or `in-progress`, and one that is `in-review` with a mark. For the line without a mark it is also a pull request that waits, or a red target branch. A session that was cut goes on. When GitHub gives no answer, the line starts.
  - The code says "line", because a branch is also a thing of git.
- **Old names** (`names.py`), in the Python program only: the Rust program knows none of them. Before 0.3.19 these were `nightly-dev` or `dev-cycle`, `weekly-upkeep`, `midday-triage` and `hotfix`. An old name finds the new constellation, on the page, in a command and in `<repo>.toml`. A team that runs under an old name keeps it, with its history.

- **Order.** Agents of one constellation never run in parallel. Two constellations can. An agent runs in one place at a time, so a second constellation waits for its turn. A restless run holds its constellation to the end, and the timer's passes are skipped meanwhile.
- **Loop.** `loop` runs agents again while one of them finds work, up to `max_rounds`. So the builder answers a review in the same pass. A failed session ends the loop.
- **Restless.** Pass after pass until the deadline, or until every agent finds nothing. After a failure it waits 5, 10, then every 15 minutes.
- **A planned end** (`stopping.py`) is one file: after the session, or after the round. A round is all agents once, also inside `loop`. The run takes the file by renaming it, and an undo by deleting it. Only one of the two finds it, so nobody hears "it goes on" from a run that ends.
- **Models.** The templates give the full id, which states the version. An alias follows the newest one.

**Methods** say how an agent does one task. In `lion`, one session does everything. In `elephant-goldfish`, the session writes a brief, and subagents without its memory check and implement it. That one follows [Google's Elephant-Goldfish Model](https://github.com/google/elephant-goldfish-model) (Apache-2.0). Changed here: no human approves the design, because nobody is awake, and goldfish also implement.

No goldfish reviews the diff before the pull request, as Google's does: the reviewer agent is that fresh look, and a second one costs more than it is known to find.

## Open questions

Some work has no acceptance check: nobody can say beforehand what a good result looks like. The planner puts it on the line `research`, with the label `explore`.

- **The scientist** keeps the question and the decisions, as the elephant of elephant-goldfish. Its helpers are subagents on a cheaper model. Each gets one order, and returns numbers and doubts.
- **The notebook is the issue** (`notebook.py`). `pulsar notebook` writes an entry: a plan, a try, or the answer that closes the question. The next session knows the question from there alone.
- **The rule comes before the number.** A plan says which number means yes and which means no. The session guard starts no helper without a plan in the notebook. A changed rule is a new experiment.
- These rules are guidance against mistakes, not a lock against a hostile agent. The session guard refuses the plain commands that go around them, and a script gets past it ([safety.md](safety.md)).
- **`reviewer-2`** tries to break a result, once for each question. The guard lets no result go to it without a try, and no question twice. `pulsar challenge` takes a point only with a number or a run in it. The author answers each point, and rejected ones stay in the notebook.
- **A yes needs that look.** A no and a "not known" do not.
- **Failed tries.** After `max_tries` of them, 3 by default, no helper starts until the person said something. The scientist asks, because it knows what it tried.
- **No experiment merges.** A `research` session has its own branch pushed, and opens no pull request. A result that should become code is a normal task for the builder.
- Long runs are jobs ([jobs.md](jobs.md)). The session ends, and the job puts the question back.

## From a milestone to a merge

Milestones go by the owner's ranking: a line `Rank: 2` at the end of the milestone's text, set on the page. `pulsar issues` lists the tasks in that order, and the prompt names it. Without a rank, they go by due date. A task is an issue that moves through azimuth's work states: `ready-for-agent`, `in-progress`, `in-review`, then merged. The side states are `changes-requested`, `blocked` and `ready-for-human`.

| Role (`can`) | May | Agents |
|---|---|---|
| `plan` | write issues and labels | planner |
| `code` | have its branches pushed, and pull requests opened | builder, gardener |
| `review` | decide a pull request | reviewer |
| `research` | have its own branch pushed, start jobs, write issues. No pull request | scientist |
| `challenge` | write its points on a result, once for each question. Its token writes nothing | reviewer-2 |

- **A milestone** stays open when it is finished, because work can come back to it. Only you close it, on the page or on GitHub.
- **`Issueless`** holds every open issue that no other open milestone claims. When you close or delete a milestone, the runner moves its open issues there. It has no date, comes last, and is always there: the runner makes it again.
- **A ticket is not a task.** A ticket records something noticed. A task has acceptance checks. The planner makes the one into the other.
- **Before and after.** The builder shows an effect on the old and the new code, and the reviewer repeats the "before".
- **CI is the agents' work.** A change of it goes alone, with the label `ci`, and the reviewer needs a reason for each loosened check. This is weaker than a human gate.

**Branches.** All are under `agents/pulsar/`. `agents/pulsar/<agent>/<name>` is a work branch, and goes at its merge. `agents/pulsar/<name>` is a collection branch, the target of a constellation: `main` by default, another for a release line. The runner makes it, and brings the default branch in at each sync. When both changed the same lines, the sync stops, and a person merges.

**The gate** is the commit status `pulsar/review`. The runner posts it for the reviewer, and merges at that commit. A person's `[merge]` list keeps paths and branches back. When GitHub refused a merge, the runner tries again after each pass (`merge_approved`). No reviewer looks at an approved commit twice.

**Into the default branch** goes one pull request, which the runner keeps open and only the owner merges. The runner posts the status there when each part is approved already (`unvouched`):

- No protected file differs, and no check failed.
- Each commit is one of three: a merge that the reviewer approved, git's own merge of the default branch, or the owner's push.

Else the page says why, and the owner runs `pulsar approve`.

**The owner's own work is not slowed.** With `[review] scope = "agents"`, a workflow posts the status on the owner's pull requests. GitHub cannot require a status for some only. It runs from the base branch, so a pull request cannot change its judge. The owner must have opened it, made the last change and made each commit, by the account's id. An organization is no person: there it takes the names in `[trust] control`. Any doubt means no status.

## The agents' identity on GitHub

One GitHub App for each repository, made by the owner with `pulsar app`. Without it, every agent is the owner on GitHub, and only the guard could tell them apart. With it, GitHub names the author, and refuses what a token may not do.

- **Tokens.** The runner signs a JWT with `openssl`. It asks for a token of one hour, for one repository and one role, and ends it with the session. No role may write code. `pull_requests` is read-only too, because GitHub lists `update-branch`, which merges, under it.
- **Renewal.** A session can outlive its token, and its environment cannot change. So the token is in a `gh` configuration beside the working copy, and the runner renews it. After sleep it does so in seconds.
- **Hidden.** The sandbox and permission rules hide keys, state and logins. No `Read` rule may cover the session's own login: Claude Code adds those rules to the Bash sandbox, so `gh` could not read it. A hook, `login-guard`, holds that part.
- **Fallback.** None: a run that cannot act as the app does not start.
- **The runner's own work** stays on the owner's login: sync, the collection branch, its pull request, the page.

**The desk** (`pulsar_core/desk.py`, and `asking.py` for the session's side) does what a session's token may not. GitHub's free plan protects no private branch, and a check of a command's text is no lock. So `pulsar push`, `pull`, `verdict`, `merge`, `drop` and `runs --log` leave a request in the working copy. The runner checks it outside the sandbox, and acts with a token for that one request.

- Commits come as a git bundle, opened in an empty repository of the runner's own, with git's object check on.
- A push is checked for role, branch name, commit, claim and protected files. The branch must be as the session last saw it.
- A merge is checked for role, target, the reviewer's approval of that very commit, and every check.
- A doubt does nothing, and says why.

**A decision needs the model.** The reviewer runs the code under review in its own sandbox, and that code can leave a request too. So the desk takes a `verdict` or a `merge` only when the session guard, outside the sandbox, saw the model type that very command. It counts once, for ten minutes, and ends with the next command.

**One list for all tools.** `[sandbox] deny_read` binds the Bash sandbox and, by `login-guard`, the file tools. A session gets a fixed list of tools (`SESSION_TOOLS`): one that acts elsewhere, such as a cloud schedule or a message to another session, is not there.

**Whose words.** GitHub names the author of an issue also after somebody else changed it. So `writers_of` asks who wrote the present title and text. A stranger's hand makes the issue a stranger's. An agent's hand is told to the reader. Comments and reviews are read the same way.

**Asking GitHub is an allow-list.** `MAY_GET` names the parts of the repository that no stranger writes. A list of what is refused would miss the next path that GitHub adds.

**Instruction files are protected.** A coding agent loads a `CLAUDE.md` when it reads a file beside it. So the reviewer would follow one that the change under review brings.

**What a session wrote** may start no program when the runner reads it, and lead to no other file. So `session_git` runs git with an empty configuration, and `plain_file` follows no link. A list of git settings to switch off would miss one. The coding agent's own git is not the runner's: `own_repository` refuses a command in `.git`, or in another repository in the copy. The login guard refuses a file tool there, and `hold_git` keeps `commondir`. A disguised `cd` gets past the first.

## Who is trusted

Only strangers wait. Nothing asks a trusted person for an extra step.

- `standing()` reads GitHub's `user` object: the owner by account id, the app by login and type, others by `[trust] people` and `[trust] control`, as `login` or `login:id`. A missing author is a stranger. `MAY` says what each standing may do.
- `author_association` is not used: `COLLABORATOR` also covers people who only read.
- A pull request is an agent's when its head is in this repository and the app opened it. The branch name proves nothing.
- The status belongs to a commit, not to a base. So the base is checked at the creation, at the status and at the merge.

**Two guards.** `guard.py` holds roles and protected files. The `session-guard` holds what needs GitHub's answer or a memory of the session. Both come from the program and fail closed. `max_tasks` is counted for `code` and `research` sessions: a reviewer's work is done before a hook could refuse it.

## The computer

- **Memory.** A run gets at most 80% of the computer's memory. When it needs more, the system ends one command, and the run goes on. The agent sees that its command was killed.
- **Disk.** Below `[limits] free_gb` no session starts. Below half of it, a session may only look, delete, commit and push: to kill it would lose work. `run_gb` limits one run, measured every two minutes. Copies in `/tmp` are not measured. After a run, ignored folders over 200 MB go, when everything is pushed.
- **Package caches.** Each session has its own, so nothing that a builder writes there reaches the reviewer or the owner. The setup has one for each repository, and copies from it. A hard link would let a session change the cached file. When the disk is short, that cache goes first.
- **Settings of one computer.** `~/.config/pulsar/<repo>.toml` holds what a person tunes often, so that trying a model needs no pull request. `AGENT_KEYS` and `CONSTELLATION_KEYS` list what is allowed there, so a new safety rule is never open by accident. An agent in one constellation wins over the agent, which wins over the repository. A change of an agent reaches a run at its next session.
- **The writing check.** `writing_faults()` counts what WRITING.md can count. It sends an agent's text back twice at most: style never stops work. The plugin's `Stop` hook asks for one rewrite of a skill's answer.

## Jobs at places

[jobs.md](jobs.md) is the person's chapter. The code is `pulsar_core/jobs/`, and its first lines name the parts.

- **A person's file, and no setting of the repository.** A merge can change a repository. So a place, an image and a limit come only from `~/.config/pulsar/places/`.
- **One program for each kind of place** (`far.py`). It is text for `sh`, sent on standard input. So nothing is installed there, and nothing of an agent meets a shell outside the box. Its answer follows a random mark, because a login shell can talk first.
- **No job starts twice.** `started` is a folder at the place, and `mkdir` makes it once. The record says `begun` before the start is asked for. After that, no other place gets the job, also when no answer came.
- **The place itself holds the time**, with `timeout`. This computer can be off.
- **The watcher** is a timer that exists only while a job needs it. One pass each minute, one lock, no tokens. A cluster gets one question for all jobs.
- **No session waits.** An issue is `blocked` by its job, and goes back to its state at the end. The next session of the schedule takes it. No extra session is started, so a job costs nothing by itself.
- **The test is a job.** So it proves the whole way: the code goes there, the box holds, the results come back.
- **Results** lie beside the working copy as hard links, where the session can read and not write.

## Several computers and people

A lock is a reference on the project, `refs/pulsar/locks/issue-<n>`, `pull-<n>` or `plan-round`. It points at an empty commit that names its holder.

- Each change is a `git push` with a lease on the value it replaces, so it is one atomic step. GitHub's REST calls take no expected value.
- No clocks are compared. The holder gives a sign each 5 minutes. A lock is over when a computer saw the same sign for 30 minutes on its own clock.
- A clock that jumps ends no lock early in the Rust program. It counts the time since the start of the computer, and notes it for each sign in `locks/<repo>.clock.json`. After a restart the 30 minutes begin again. For Python on the same computer it also writes `locks/<repo>.seen.json`, and never reads that file. The Python program counts a jump forward as time that passed.
- The runner takes locks, never the session. A session that lost one sends nothing more. A cut session keeps its locks until another computer takes them.
- GitHub's documents neither promise nor forbid such references. When GitHub refuses them, the work goes on without locks, and the page and `pulsar doctor` say so.

**Several people** can share a project now. Each has an own login, plan, page and `pulsar-state`. The owner names them in `[trust] people`, or in `[trust] control` when they also drive pulsar from a page, and gives each an own key of the project's app. An app's key opens each repository where the app is installed. So each shared project needs an app of its own.

A fine-grained token reaches one owner's repositories only. So a collaborator's page shows what their own runner wrote, and cannot read the project itself. For more than two or three people, move the project to a free organization.

## Setup

A program does all that must not go wrong. The skill is the conversation around it.

- **Gates.** `GATES` in `scripts/setup.py` lists them in order. Each measures the real state at every run. Only three things are remembered: the plan that the person accepted, the settings that bind this computer, and which checks and sandbox `pulsar verify` passed.
- **The start.** `[sandbox] verified` is written after every gate before it. The date alone starts nothing: `sync` makes the first timers only when the gates passed on this computer.
- **Protection comes after the merge** of the setup's pull request, or it would block that one.
- **One yes.** The yes is for one whole plan. The plan's number comes from its content, so another plan needs another yes. In a Claude session, the plugin's hook shows the program's own text and asks. A yes runs the command with a word that only this question has, so a "no" leaves nothing to use. The program makes the text again and compares it with what was shown. The plan's number also holds the digest of the runner. This holds against a model that takes "ok" for a yes. It does not hold against a session that sets out to deceive.

An update of the repository's files is still a text in `/pulsar:init`, with `scripts/compare.py`. `pulsar setup clean` opens the pull request that takes out what the repository had before 0.3.19.

## The control page

**No server.** Page and computer meet in one small private repository, `pulsar-state`. The page reads `state.json`, and writes one file for each request.

- **A token of your own, not a login button.** GitHub's web login needs a client secret, and its device login gives no cross-origin answer. A fine-grained token works: one repository, Contents only.
- **One page for everybody**, so nobody hosts anything. The price: who can change its files could read tokens. An organization holds that page and nothing else, because browser storage is shared by all pages of one origin.
- **One question at a time**, with all that an answer needs. A graph of the runs, folded constellations and long texts were tried and dropped.
- **The report shows results, not activity**: one card for each task. It is data, built with no model. Its sentence is the pull request's line `For the person:`.

**The computer's side** (`pulsar_core/bridge/`):

- Each computer writes only its own folder, `<owner>.<id of the computer>/<repo>/`, and answers only the requests in it. The page joins them.
- The state is one commit that is replaced, with a lease. A commit with a waiting request stays, because it proves who sent it.
- The person's own `gh` login writes it. No session can use that login, and the app's tokens must not read the repository: `pulsar page` and `pulsar doctor` check.
- GitHub's activity list says who pushed a request, because a commit's author is only text. What GitHub does not name within 24 hours is refused.
- A request has a fixed shape (`SHAPES`) and is noted before it runs, so a crash never runs it twice. None merges into the default branch.
- An answer is posted as the person's own comment, never as the app's.
- A look each minute, and each 5 seconds during an interview. An unchanged branch costs nothing of GitHub's limit.

**A question** (`pulsar ask`) needs a context of 40 to 120 words, and the effect of each choice. The person must be able to answer from the page alone.

**A milestone talk** is one session of the planner's coding agent, resumed for each answer. It has a copy of the default branch, no git data, no login, and tools that only read. The runner creates the milestone, after the person's yes. Limits: 3 open talks, 40 questions, 7 minutes for an answer, 24 hours of silence.

**A talk about a job** (`job_talks.py`) uses the same session, guard and limits as the interview. There is one talk for each job. The session reads the job's record and its cleaned log, and no copy of the repository. It is kept beside the job in `state.json` and not in `talks`, because an older page takes each talk for an interview.

- Its answer can ask for a stop, and that alone does nothing. A second session gets the person's words and nothing else, and says whether they ask for a stop. A list of words such as "stop" would not do: "should I stop it?" has the word too, and people write in many languages.
- The second session runs only when the first one asks for a stop, so a usual question costs one.

**Both talks in Rust** are in `crates/talk`, on the same records, so either program goes on with a talk that the other began.

- The loop first looks which turns still run, and then reads the records. In the other order, a turn that ended between the two steps left an old record in the loop's hand, and the loop started it a second time and lost its question (#62).
- A stop of a job is called before the answer is written. So the person never reads that a job stops when the call failed.

**A picture** (`pulsar show`) is checked in the session, and again by the runner after it. A session can write anything into that folder. The runner follows no link, walks the file's structure to the last byte, and names it by its hash. Limits: 8 MB each, 20 for a session, 7 days, 300 MB for a repository.

## The sibling plugins

No plugin depends on another. They meet through marker files. The table of who owns what is in `../azimuth/docs/design.md`.

| Marker | Pulsar then |
|---|---|
| `.skills/azimuth/azimuth.toml` | obeys azimuth's rules, runs its `check.py --full`, moves issues with its `set_state.py`, and files tickets |
| `docs/parallax/parallax.toml` | starts each session from the docs, and wants them changed with the code |

Without azimuth, pulsar uses `[checks]` and plain labels of the same names. Where azimuth would ask before a public issue, an unattended agent files an idea. All plugins share `.skills/`, so a repository's root gains one entry.

## Decided against

- **Merging on green CI alone.** CI cannot judge whether a change does what the issue asked.
- **A local dashboard** (removed 2026-12-20), and **a page in the owner's Claude account with a sheet** (removed in 0.2). That one started a session with the owner's connectors on texts that strangers can write. No session has a connector now.
- **Journal files in the repository.** Records are comments on the issues.
- **Codex CLI as a second agent** (read, not tried, 2026-12-22). It has a sandbox, a list of hosts and a login on a plan. But its documentation calls its hooks "a useful guardrail, not a complete enforcement boundary". A failed hook can let the call go on. It tells no cost.

## Not tried for real

Jobs over SSH and on Slurm ran against stand-ins for `ssh` and the scheduler. The boxes `bwrap` and Docker are real in the tests. Podman and Apptainer were never run.

These ran against a stand-in for GitHub only:

- The agents' app and the desk inside the sandbox: a push, a merge, a session's own push that GitHub refuses.
- A session of more than an hour, which needs a new token.
- The locks, and the computer's side of the page.

Ideas for later: parallel builders, a check that skips a session with nothing to do, a container.

## Platform facts

Checked against the Claude Code docs on 2026-12-19, and in a real session on 2026-12-22 where noted.

- `claude -p` uses the plan's login unless `ANTHROPIC_API_KEY` is set. Auto mode, with nobody to answer, denies what it blocks.
- In a folder never trusted, a project's hooks and `deny` rules load. Its `allow` rules do not.
- User-level plugins load in local `-p` runs. The agents' files still point to files in the repository, so a run works without the plugins.
- A hook that ends with another code than 2 lets the call pass.
- The sandbox of 2.1.356 holds each folder above a denied path, so a command cannot replace it (real session). Plain `bwrap` does not.
- On Ubuntu, AppArmor blocks bubblewrap until it has a profile. The session then refuses to start.
