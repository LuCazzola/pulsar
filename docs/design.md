# pulsar: design

This page holds the decisions and their reasons. The rest is elsewhere:

- [AGENTS.md](../AGENTS.md): the principles. [CLAUDE.md](../CLAUDE.md): the rules for a change.
- [safety.md](safety.md): what holds the agents, and what does not.
- [supervisor.md](supervisor.md): the plan for the supervisor. The session that looks, waits, instructs, orders, notes, reports, files a task, sends teams and starts squads again is built.
- [control-page.md](control-page.md): the page. [connectors.md](connectors.md): how to write a connector.

## What it is

A repository advances on its own. The human writes milestones and rules, answers questions, and merges. Between a milestone and that merge, scheduled sessions of a coding agent do everything. They run on the human's own machine and plan.

- State lives on GitHub and in git. Sessions are disposable, and start with no memory.
- Agents coordinate through issues, labels, branches and pull requests, never through messages. A session has no tool that sends one.
- Every run uses a fresh clone that was never trusted. So what a project tells its agents is committed in the target repository. Who works there comes from the person's computer.
- Every loop has a brake: time, tasks, a budget, a stuck procedure, a pause.

## Two layers

**The runner** (the program `pulsar`, from `crates/`) knows routines: a prompt, a repository, a schedule, a history. **The team and the skills** add the project's autonomy: protocol, agents, rules.

Alternatives were checked and set aside. Cloud scheduled tasks run on Anthropic's machines. Their self-hosted runner is for Team and Enterprise. Desktop tasks need the app open. `/loop` needs an open session.

**Install.** `pulsar install` copies the running program to `~/.local/share/pulsar/bin/versions/<version>-<hash>/bin/`, starts the copy, then moves one link. Timers name the link, so nobody sees half an update. An agent's session names the file of the version itself.

**A release** is a version, a SHA-256 for each processor in `.claude-plugin/release`, and the owner's SSH seal over that file. The public keys are in `release/keys`, which the build puts into the program, and in `release/installer.sh`. The check takes the keys as an argument, so a test gives its own, and the released program has no way to get others. `scripts/publish.sh` makes a release from the owner's terminal. `main` takes no push, so the version and the seal each get a pull request, which the command merges. It keeps no notes: each step reads on GitHub what is done, so a second start goes on. It is a script of this repository, not a command of pulsar, because only the owner of pulsar makes a release of it.

The last three versions stay. A session keeps the version that it started with. A restless run takes the new one at its next pass.

**Sync runs on a change, not on a clock.** Every run and every pass syncs first. The `sync` skill does it after a merge. It reads the person's own files and the accepted settings, so an agent cannot change its own schedule. Not covered: a changed file of the person reaches the timers only at the next run, or with `pulsar sync`.

**One session, in order:**

1. The preflight: the app's key, the tools, the logins, the budget, the disk, and whether the app changed the default branch. A fault starts no session, and is recorded. One agent that is started by itself passes it too. Just before the session, the pause is looked at again.
2. A fresh clone, from a cache clone that nothing else needs afterwards (`--dissociate`). It is put on the commit whose settings are accepted here, so a push in that moment changes nothing.
3. `[environment] setup`, in a sandbox of the runner's own (`session::setup`). It starts what the dependencies bring, so it sees no key, no login and no socket that is a file. It shares the network, so `localhost` and abstract sockets are open to it. A `plan` session skips it.
4. The session, with the sandbox, the role in `PULSAR_CAN`, a login of its own, and no `ANTHROPIC_API_KEY`. So it bills the plan.
5. Its end, five minutes after `max_minutes`. The prompt names the stop time, so the session records its work before.
6. The report, from `.pulsar-run/report.md` or the last message. `blocked:` means a cause outside the repository: a restless run stops instead of trying again.
7. The record under `~/.local/share/pulsar/runs/`. The working copies of the last three runs stay.

**The settings that bind a computer** (`base::consent`) are read from the default branch, where everybody who can merge writes. So each computer keeps what its person accepted, in `setup/<repo>.accepted.json`. `sync` and each run compare. The page's routines, timers and sessions stay as they were until the answer is yes.

- GitHub's activity list is followed back from the last commit to the accepted one, by the account's id. A gap, a fault or another account means no.
- The yes to a plan counts for the settings in it, and for all that lies in the repository already: the plan shows it, whatever the repository says of itself.
- **A session takes no settings from the repository** (`--setting-sources`). So nothing there needs a judge: no hook, variable or MCP server of the project starts. The guards are commands of the program itself, which a session cannot change, and `project_words` names the project's instructions and skills in the prompt, because the coding agent then loads neither. An earlier form read each hook line and let some pass. Each audit found another way around it.
- `base::consent` has the one rule about links at pulsar's own files. After the setup's merge, the gate `settings` compares the merge with what the setup wrote.
- `base::places` is the one check of what `[sandbox]` may open. Setup, sync, the session's policy and doctor use it.

**Silent is not slow.** A `git` or a `gh` that asks GitHub is ended after 30 seconds in which it and all that it started bring nothing: no word, no byte to or from a file or a pipe, and no work of the processor. One that still brings data goes on to the limits of its total time (`base::programs`). `curl` inside git receives outside what Linux counts, so what git passes on to its own pipes shows the life of an HTTPS transfer. A call that was ended is made again only where a second one does no harm: a fetch, a clone and the forward-only update of a collection branch.

**A cut session** (a spent limit, a timeout) goes on where it stopped, three times at most. It does so only when nothing that decides what runs was changed in that copy (`session::cut`). The protocol does not depend on it: agents push after each green step.

- **A checked-out branch is no change.** The protected files may be those of one commit that the runner fetched: the default branch, or a branch of the agents.
- **A change of yours stops it only when it can tell the session what to do.** A protected program or CI workflow does not: the ending of its name says so (`PROGRAMS`). All in `.claude/` and `.skills/` does, and every other ending.
- **What it left goes to the new session** as data, in `.pulsar-run/cut/`: the branch, the commits, the open changes and the notes. That is so only when your change alone stops it, so nothing is read from a copy that failed a check. A changed list under `[protect]` is such a change: the list of the session's start judges what it did. Each answer of git is read up to 4 MB. A start that is refused loses it.

**A cut connection is tried again** (`base::repository::far`): a clone, a fetch and a push of the runner that failed, three times at most. A refused login, a missing repository, a wrong host key and a refused branch are not. Nor is a clone that had no end in its time. `PULSAR_FETCH_RETRIES` has the waits in seconds.

**What holds everything back** is in three small modules. `base::pause` has the one pause flag, with the runner's reason when it set the flag. `run::spend` has a ledger of each paid session, written before it starts, so a killed one is not free. `desk::watch` compares GitHub's push record with its own note. It sets the pause first and writes the note after, so a crash between the two tells it again.

**One look at all repositories** (`page::overview`, `pulsar status --all`) reads what this computer knows, and the questions that GitHub gave last. An answer older than 8 minutes is asked again, by one process for each repository, all at the same time. Each is stopped after 20 seconds, because GitHub can take a connection and never answer, and ends by itself when the command is ended before. A file of this computer that is damaged is named, and then the command never says that nothing needs you. One lock for each repository (`page/<repo>/github.lock`) lets one process at a time ask GitHub about it and write the answer: the page's loop, a refresh of the app, and this command. A loop that finds it busy does not wait: it shows the last answer and asks at a later look. A refresh waits, and refreshes that come within a second make one look. An agent's session is refused.

**No stop is silent.** A run that does not start, breaks, or ends with the computer is recorded. The page shows it with its reason. When GitHub itself is out of reach, `pulsar doctor` tells it.

**The board** (`github::board`, `pulsar board`, the screen Board of the app) is one repository at a look. It only reads, with no model: the goals and their open tasks, who has a work branch, the open changes, the questions, what each blocked task waits for, and which open changes touch the same files. A renamed file counts under both names. For two such changes it names which to merge first. One order holds for all open changes, so no three pairs go in a circle:

1. A change goes before each change that is built on it, also through others.
2. Two changes that are not built on each other are told apart by the lowest changes of their stacks that differ. A change that is built on no other is its own stack.
3. Of those, one that is no draft goes before a draft, then the one that touches fewer files, then the older one.

The branch that carries the merged work to the default branch is in no pair. A part that GitHub did not give, or cut, is named first, and then the board never says that no files are shared. It takes four lists, the files and the comments of each open change, the comments of each task that is blocked or waits for you, and one question about who changed each 50 texts. A change that was sent back 3 times costs 11 more at most. A person and a planner session can call it. A session gets nothing of this computer: not the constellations that have each agent, which a person sees. The screen also takes what the person does about a task: a handover, a line of `tell` and an order. Each is done by the code of its command, one at a time, and a text that still holds is not told twice.

**Who struggles** (`github::struggles`) is the last part of the board, with no model. It names each of these:

| Line | Rule |
|---|---|
| A task | Verdicts sent its open change back 3 times or more for the work, and its present commit did not pass. Only the agents' comments name the commits, and only a failed `pulsar/review` status counts. The 10 newest are asked for. |
| A squad or agent | Its last two runs that ended failed for the same reason: the first line of the report. A paused run is passed over. For a squad, it is the report of a session that failed, and the causes are those of its sessions. Where no session failed, it is what the watch found, or what ended the run. |
| A question | It waits for you longer than 12 hours. |
| A ready task | No work branch and no open change names it, no person took it, and nothing changed on it for 6 hours. One line for each goal. |

Each line says whether more hands can help. They cannot with a pause, a usage limit, a protected file or an open question, and the line names the first of these that holds. When the record of a failed session is missing and no other cause holds, the line says "not known". A question or a reason that says "protected file" counts as about one. What repeats stands once with its count: a reason of the runs that failed since the last one that passed, and a title of open questions on different tasks. Titles are equal without their spaces and capitals. Two reasons are equal without their numbers, times, commit ids, folders of runs and folders under `/tmp`.

The records of the runs are files of one computer. So only a person's board and a supervisor's `look` read them, with the pause and the usage limit, and both say that the runs of another computer are not known. A session's board says that it is not told them.

**The checks on GitHub** (`github::checks`) are on the same two boards, for one call more, however many changes are open. They name each branch that a constellation here collects on, and each open change of the agents, as red, green or not known. Of each workflow and event the newest finished run counts, among the 100 newest runs. A `push` run and a `pull_request` run of one file test different code, so neither hides the other. So a failure stays red until a newer run of the same event passes, or until it leaves those 100. A run that was skipped or cancelled says nothing, and so does one of a fork, of a stranger, or that an issue or a comment started. A branch or a change with no finished run is not known, and never green. A `wait` compares the red ones alone.

## The crates

The program reads and writes the files of 0.3, so an update keeps everything. It is one file, made of a few crates with one subject each. Cargo refuses a circle between crates, so imports go in one direction. No crate has `unsafe` code or an async runtime, and `deny.toml` names each crate from outside.

| Crate | For | May import |
|---|---|---|
| `crates/app` | the local app: the server on this computer, its codes and sessions, its page, and what each screen shows and does. Each screen but Places and Accounts reaches the rest of pulsar through one trait, which `crates/pulsar` fills | `crates/base`, `crates/jobs` and `crates/setup` |
| `crates/base` | the files of this computer, settings, team, routines, timers, the cache clone, what this computer accepted, the small server on this computer | no other crate of ours |
| `crates/client` | the Pulsar client: a program of its own with a small window and an icon beside the clock. The window is behind the feature `window`, because it needs the web view of the system | no other crate of ours |
| `crates/desk` | what the runner does on GitHub with its own token: what a session asks for, the locks of several computers, and the watch over the default branch | `crates/base`, `crates/github`, `crates/guard` and `crates/jobs` |
| `crates/generate` | made-up input with a seed, for the tests of other crates, and the cases that try each reader of outside data. No released program depends on it | no other crate of ours. Its tests use `crates/guard` and each crate that has a reader |
| `crates/github` | issues, pull requests, runs, records, notebooks and milestones, whose word counts, the pull request of the collected work, the loop on one number, and the app: how it is made, its checks and its tokens | `crates/base` and `crates/guard` |
| `crates/guard` | the guards of a session: what a tool call may do, and who is trusted | no other crate of ours |
| `crates/page` | the control page's side of this computer: its state and the private repository of it, what an agent shows, checked twice, and the secret that seals the state and the requests, the token, the seal and the QR code that sign a phone in. The page itself, `web/`, is in the program | `crates/base`, `crates/desk`, `crates/github`, `crates/guard`, `crates/jobs` and `crates/session` |
| `crates/repository` | what pulsar puts into a repository and takes out of it: its files against their templates, and the clean-up of an older pulsar | `crates/base` |
| `crates/requests` | what the control page asks of this computer: each request in its exact form, from a person who may control pulsar, and once | `crates/base`, `crates/github`, `crates/guard`, `crates/jobs`, `crates/page`, `crates/run` and `crates/talk` |
| `crates/session` | one session of a coding agent: its account, its environment, its texts, its setup in a box, the locked start, its end, and whether a cut one may go on | `crates/base` |
| `crates/setup` | the setup of a repository: what it says by itself, the answers, the plan, the files and protection from it, the one yes, and the gates up to the first timers. Its removal from this computer. And an install against what this program expects, on this computer and on GitHub. And the account of a repository's sessions, with what they cost and how long it waits | every other crate of ours but `crates/pulsar` and `crates/requests` |
| `crates/jobs` | places for jobs, the one way there, the box, and one job from its start to its end | `crates/base` and `crates/github` |
| `crates/run` | a constellation from its start to its end, each of its sessions with the preflight, the desk and the record, what follows a pass, a restless run of many passes, a review alone, and what holds a run back: a person's stop, the budget and the disk | `crates/base`, `crates/desk`, `crates/github`, `crates/guard`, `crates/page` and `crates/session` |
| `crates/talk` | the talks of a person with the planner: the interview for a milestone, a talk about a job, the form of each message, and the loop that starts their turns | `crates/base`, `crates/github`, `crates/guard`, `crates/run` and `crates/session`. Its tests also use `crates/page`, which shows its records |
| `crates/pulsar` | the program: its commands, and what a person reads | every other crate of ours |

- **More decisions on one crate** are at the top of its `lib.rs`.
- **Made-up commands try the guards** (`crates/generate`). `cargo test` makes a short run. `GENERATE_MINUTES=10 cargo test -p generate -- --nocapture` makes a long one, from the seed in `GENERATE_SEED`.
- **Broken bytes try each reader of outside data** (`crates/generate/tests/readers.rs`): a request of the page, a sealed file, the files of a computer, a record of a job, the settings, an answer of GitHub and what an agent hands over. A case fails on a panic, a read with no end, another value at a second read, or too much memory. A long run gives each reader its minutes, as many at once as the computer has cores, so all of them can take twice that. The memory is that of the whole test process, so it shows a runaway and not the cost of one reader. A source file that reads JSON or TOML for the first time fails the case until it has its line there. The case looks for the known ways to write a read, so a new way can pass it. The local app gets its broken requests from outside, in `tests/contract/`.
- **The size is counted, and nothing unused is added.** `cargo run -q --example count -p pulsar` gives the lines of code, tests and comments of each crate. `cargo test` fails for a `pub` item or a dependency that nothing uses (`crates/pulsar/tests/size.rs`). It works on names, so it misses some: the head of `tests/size/unused.rs` names them.
- **`base` decides, `pulsar` shows.** A command that changes something is a function in `base`, so that a run can call it too. `sync` is one.
- **A `Computer` holds the places.** One value is made at the start from the environment, and each function gets it. Nothing else reads where the files are, so a test makes a computer in a temporary folder.
- **A fault is a text for the person.** Each function that can fail gives a `Fault`, and the program ends with it. A file with a wrong form gives one that names the file.
- **The team is built in.** `templates/pulsar/` is compiled into the program, so an install is one file. A test compares the list with the folder.
- **The program installs itself.** It copies its own running file, starts the copy, and then moves the link. An install compares the whole file, so one that was changed later is not used. A version that a process runs stays on the disk.
- **A routine keeps the keys that it does not know.** The two programs take turns, and neither drops what the other wrote.
- **A hook of the plugin never fails.** `pulsar hook` runs before all that can end with a fault. What it cannot read makes it silent. It counts the rules of WRITING.md with `guard::writing`, as the guard of a session does.
- **`guard` alone decides who is trusted and what a role may do.** The commands on GitHub and `status` ask it too. It decides from the facts that it is given, and it can reach no network. From outside it names `regex`, `rustix` for files, `serde` and `serde_json`, and none of them can. The program asks `gh`, and hands in the answers through the trait `GitHub`.
- **Every fault of a guard refuses the call.** The coding agent runs a call after every exit code but 2. So broken input, an unknown tool and a panic each end with 2.
- **`session` gets what a session may reach as data.** A `Policy` has the paths, the hosts and the command line of each guard. So the crate needs no line of the guards, and it does not decide who may do what.
- **One place makes that policy.** `session::reach` turns the settings into the policy and the files that the guards read. A refused folder, or a Bash sandbox that is off, is a fault there. So a check and a run cannot get two sandboxes, and none opens less than its person thinks in silence.
- **A coding agent starts only as a `Fit`.** `Fit::of` refuses one that lacks a guarantee, and nothing else can make the value that `CodingAgent::run` asks for. All that a session needs of Claude Code is in `crates/session/src/claude_code.rs`.
- **The runner touches a working copy only through `WorkingCopy`.** Its reads and writes follow no link, and its `git` takes no settings from the copy.
- **A cut session goes on only as a `GoesOn`.** `Cut::take_up` in `session::cut` alone makes one, after it checked the copy and made git's folder safe. Each other end is a fault with the reason for a new session. The check goes from one open folder to the next, so a folder that becomes a link meanwhile leads nowhere. The notes beside the copy keep their form of 0.3, so an update loses none.
- **A job goes to a place only with a `Cleared`.** The check of the box's test alone gives it. So no code can send a job to a place whose test failed, or whose file changed since.
- **A session's request for a job becomes a `Wanted`**, in `crates/jobs/src/asked.rs`. It has no field for an option of `ssh`, of `sbatch` or of a box, and a word that it does not know is refused.
- **A session ends with all that it started.** The runner stops its group, and each program that has the session's own temporary folder in its environment.
- **A fault before a session is a refused start.** `one::session` in `run` goes through one function whose fault means that nothing started. It is recorded as `preflight-failed`, with its reason. The note of a cut session that may go on changes only after its session, so a refused start keeps it for the next run. So does the note of one that only a change of the owner stops: it stays until a session with what was left ran. A new session whose coding agent ends with an error and no result did not run, however often that happens.
- **A thread of the runner stands beside each session.** It renews the login every 45 minutes, by the clock on the wall, and `desk`, which nothing else starts, answers each request of the session in a thread of its own. Both end with the session, also in a panic.
- **What holds a run back is a fault.** `Budget::allows` and `has_room` in `run` answer `Ok` or the reason. A ledger that cannot be read is a reason too, so no caller can take it for "nothing spent". **A stop is one file, and one step moves it.** The run renames it, and an undo deletes it. Only one of the two finds it. Each end of a run is an `Over` or an `End`, whose words are in its record.
- **`runs.rs` in `base` alone knows the files of a run**: the records, the note of the agent at work, and the planned stop. It writes a record too, because who finds a run that died records it.
- **`github` reads for a session, and writes little.** A session's commands go through its own `gh`, and the runner's pull request of the collected work through the person's. What the session may not do itself is a request to the runner.
- **A request is one type, and the desk answers each one.** `desk::Request` refuses an unknown act, a word too many and one that is there twice, before anything looks at GitHub. A fault or a panic in one request is its answer. It stops neither the next request nor the signs of the locks. **An answer comes in time.** A session waits 240 seconds. So the desk answers what waits, and then gives one new sign of a lock at most. The sign has 40 seconds, with its login, and no git call to GitHub starts after them. A fetch that loses a lock, which another copy frees at that moment, has two more tries at once inside them. The login is not cut: it asks GitHub's API twice, each for 30 seconds at most. So where that API is that slow, a sign takes 60 seconds, and a request behind it can wait 247 seconds in all. With a login of 53 seconds or less, a request that arrives meanwhile still has time for its own fetch. **A refusal names no computer.** `Desk::look` writes each answer, and takes the folders and the names of this computer and of each place out of a refusal. The whole text goes to the runner's log. A session can have written a part of it, so there it has no sign that a terminal obeys, its further lines are indented, and it is cut after 4000 characters. The answer to a job is data, and a yes stays as it is. **The default branch cannot be a target.** The agents' work merges into a `Target`, and `Target::of` makes none from the default branch. A merge and a new pull request take nothing else.
- **A decision counts when the model typed it.** The session guard notes the command, and `guard::session::runner` gives the note to the desk once. A request alone decides nothing, because the code under review can write one too.
- **A write on GitHub without a clear answer may be done.** The answer to the session says so. A second try finds what is there, and does it once.
- **One function asks the runner.** `asking::ask` in `github` writes each request and waits for its answer, for a command and for the session guard. It says apart whether the runner said no, never heard of it, or gave no answer. Git writes the commits of a push into a file that is open already, so no link leads them elsewhere.
- **A task counts before the runner is asked.** So two calls at the same moment cannot take two with `max_tasks = 1`. A clear no of the runner gives the place back. Without an answer the task stays counted, because the runner may have given it.
- **A token lives as long as its value.** `App::token` makes one for one repository and one role, and the token ends on GitHub when the value goes. No message and no command line shows it. **A session's login ends with a value too.** `github::login::Login` writes the token beside the working copy, for the session's `gh` alone. When it goes, the file goes, and then the token. `act_as_the_app` stops when the person's git settings send a push elsewhere.
- **The runner's token is a type of its own.** `App::runner_token` makes a `RunnerToken`, and nothing for a session takes one. Git gets it by a file that only this user reads, for GitHub alone, and the file goes after each call.
- **GitHub's record of a branch is read in one place**, `base::github::record`. GitHub pages it by a cursor and takes no notice of `page`. The accepted settings, the watch and the word on the collected work all use it.
- **The word on the collected work is a type.** `collection.rs` in `github` gives a `Word`, or a reason that names the commit or the file. No answer of GitHub is no word. Each write there looks for the pause first.
- **A look at the default branch gives one answer.** `watch::look` says whether something may start, also after three looks with no answer of GitHub. A run asks it before each session, because a restless run is one start for many hours, and once more after the last one. An entry of GitHub's record that names nobody raises the alarm too.
- **No answer is no yes.** Where GitHub gives no answer or one of another form, a command ends with the reason.

`cargo test -p contract` tests the program that `PULSAR_BIN` names, from outside. `tests/contract/COVERAGE.md` says which commands Rust has.

**What each change adds goes into a place of its own**, so that two branches do not write on the same line:

- An entry of the changelog is a file `changes/<issue>.md`: a heading (`New`, `Changed`, `Fixed` or `Removed`) on the first line, then lines that start with `- `. Before a release, `cargo run -q --example changes -p pulsar` moves them into `CHANGELOG.md`.
- A new case says what it covers with a line `/// Covers: <command or lock>` above it. It changes no row of `COVERAGE.md`. The rows stay for the older cases, for the cases in `attacks/`, and for what has no case.

## Whose each file is

A person's team is the person's, like a shell configuration. Before 0.3.19 it lay in the repository, so a merge could change who ran on another person's computer.

| Whose | Where | What |
|---|---|---|
| The program's | built into the program | the guard, the protocol, the agents, the constellations, the methods |
| The person's, for all projects | `~/.config/pulsar/agents/`, `constellations/`, `methods/` | their own, or another text for one of the program's |
| The person's, for one project | `~/.config/pulsar/<repo>/` with the same folders, and `<repo>.toml` | the same, and model, effort, limits, times and order |
| The project's | `.skills/pulsar/` in the repository | `config.toml`, `RULES.md`, `STANDARDS.md`, `notes/<agent>.md` |

- `base::team` reads them. The nearest file wins, by its name. No repository has a place in that list.
- `session::briefing` writes what a session reads beside its working copy, anew each time. The project's note comes last, under words that say what it cannot change.
- `STANDARDS.md` says what good is here, in 10 lines at most. The planner judges a result with it, and the reviewer a pull request. An agent asks for a new line and never writes one.
- `base::teamfile` puts a team in one file for a colleague. The file is data: known keys, pulsar's own roles, no path, no command. Taking one shows all of it, and asks a person at a terminal.
- **The way over** from before 0.3.19 is part of 0.3 alone. `pulsar setup clean` stops where the team still lies in the repository, so such a computer goes to 0.3.22 first.
- `templates.lock.json` holds the hashes of what earlier versions wrote. Only `pulsar setup clean` reads them, and the update of the workflow and of the section in `CLAUDE.md`.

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

- **Lines** (`base::lines`) are the `[branches]` of a constellation's file. The agents of `first` run once. Then each line with a ready task runs, one after the other. A line with none starts no session.
  - A line's `mark` is a label on the issue. One line has no mark, and takes every task without one. The planner sets the mark, and a person can move a task on the page or on GitHub.
  - The runner tells the planner which lines there are. Where no line has a mark, nobody hears of one. So a team without lines works as before.
  - `pulsar issues` leaves out the tasks of another line, and the session guard refuses to claim one. A task whose mark no constellation takes stays in the queue, and `pulsar status` and the page count it.
  - Work is a task in `ready-for-agent`, `changes-requested` or `in-progress`, and one that is `in-review` with a mark. For the line without a mark it is also a pull request that waits, or a red target branch. A session that was cut goes on. When GitHub gives no answer, the line starts.
  - The code says "line", because a branch is also a thing of git.

- **Order.** Agents of one constellation never run in parallel. Two constellations can. An agent runs in one place at a time, so a second constellation waits for its turn. A restless run holds its constellation to the end, and the timer's passes are skipped meanwhile.
- **Copies.** `restless --another` starts one more copy of a constellation beside the run that goes on, with a letter for itself and all its agents, such as `dev-squad-b` and `builder-b`. `base::copies` keeps a note of each, and rebuilds its routines from those of the original at each sync, with no timer. So a copy has its names, locks, branches and history of its own, and the rights, texts and settings of its original from one source. A letter whose names somebody has is passed over. At most 4 run at once, or what `copies` in the person's own file says. `[budget] run_usd` holds for one run, which is all its passes, and all runs of a timer's start. It counts the sessions of all copies since the oldest run that goes on started. An update of pulsar starts no new run. The milestones that a run prefers go before the owner's ranking: the runner notes them for its sessions, and `pulsar issues` lists their tasks first, after `Prio:CRITICAL`. It is a wish and no lock, so no task is hidden. The planner of another copy reads it as that copy's wish, never as an order for its own run: the note holds the names, the order word and the goal, not the words of a prompt. A copy starts no session for a task that another one holds. It waits without a session when nothing is for it (see **Waiting**). It ends with its run, and a killed one is recorded at the next sync, which frees its letter.
- **A run for one task.** `restless --task <n>` sends a squad for one task. The desk holds its sessions to it: a claim, a push, a pull request, a verdict, a merge or a comment about another task is refused. No planner starts, a red target branch is left alone, and before each pass the program looks at the task and starts the agent that it waits for: the one that builds or researches it, the reviewer of its pull request, or the challenger of a research result in review. An approved pull request with a conflict goes to the reviewer, who sends it back. When a pass found nothing to do, none starts until the labels of the task or the commit, verdict, checks or conflict of its pull request change. The run ends when the task is closed, waits for the person or is blocked. A task in review with no open pull request, and an approved one that only the person merges, wait for the person. The run also ends when its time is over, and its last record has the task, the end and the cost on one line. It refuses to start for a task that is closed, a stranger's, another squad's or waiting for an answer.
- **A run for one goal.** `restless --only-goal <milestone>` sends a squad, or a team, for one open goal of the person. It is named by number or title. A goal that is closed, not there, made by an app or `Issueless` starts nothing. The desk holds the sessions to it: before a claim, a push, a pull request, a verdict or a comment, it reads the milestone of the task on GitHub, and refuses another one. The run starts a session only after the look of a waiting copy, narrowed to the goal. Its planner starts first, to cut tasks into the goal, and again for news of the goal. A red target branch and a `Prio:CRITICAL` issue are left to the other squads, and the desk refuses both. The closed finish line holds as in each run, so a session moves no task into the goal that proves nothing of it. The run ends when the goal is closed, has nothing left to do, or waits for the person. With `--stay` it waits instead of the last two, and wakes for this goal alone. Its last record has the goal, the end, the tasks of the goal that its sessions worked on and that were closed as done, and the cost, on one line.
- **A team.** `restless --team <agents> --task <n>` puts single agents together for one task. `base::copies` makes it as it makes a copy: `team-b`, with the agents `scientist-b` and `builder-b`, made from the person's agents, with no timer and no file of a constellation. So each agent keeps its role, model and settings, and has locks, branches and history of its own. Its pass goes round the agents in the named order, towards `agents/pulsar/main`. At most `copies` teams run at once, `[budget] run_usd` counts all teams as one, and a spent day's budget or a usage limit holds it back before it starts. It ends with its run, a killed one at the next sync, and its last record has the team, the task, the end and the cost on one line.
- **A run that died** is one whose lock is free and whose process is gone. A restless run that takes up a new program holds no lock for a moment, so its note names its process. A process is its number and its start time, which `exec` keeps. So a run that a person started with `--another` counts too, and another program with the same number keeps nothing alive. `base::runs` alone decides this, for the runs and for the copies.
- **Loop.** `loop` runs agents again while one of them finds work, up to `max_rounds`. So the builder answers a review in the same pass. A failed session ends the loop.
- **Restless.** Pass after pass until the deadline, or until every agent finds nothing (a run that waits goes on, as below). After a failure it waits 5, 10, then every 15 minutes. The page says that it waits, and until when. With less than 10 minutes left, no session of the run starts, and the run ends. This and a usage limit are asked before the working copy is made, and again after the setup, right before the session.
- **Waiting.** A run that `--another` started, and the first run while a copy goes on, look at GitHub before each pass (`run::look`). No model takes part. A pass starts only the lines with a task that nobody else holds, a pull request that waits, or a red target branch that nobody repairs. The look decides once which sessions a wake starts, and the pass starts exactly those. It starts the planner, also one inside a line with no work, only for news: an answer of the person, a question from the page, a blocked task whose blockers are closed, or a new issue of a trusted person. A planning round of this computer in the last 30 minutes is recent enough, and no planner starts while another one holds the round. With nothing for it, the run waits 5 minutes and looks again. While another one repairs a red target branch, no coder of the line without a mark starts. The run also waits for its next look after each pass that started no session, whatever the reason, and after a pass that found work taken and did none. Work for which its agents found nothing to do wakes it no more until it changes, and the end of a pull request's checks is a change. News stays news until a planning round ended well, and work that a session found taken was not looked at. Nor was a change that the person's order held when a reviewer was due, or that the person ordered while a reviewer worked, even if the order has ended since: when it ends, the change wakes one. The pass compares the person's order comments before and after the session, and no clocks. Before each look the run does what the program does after a pass, so an approved pull request goes in while all copies wait. It ends when each open task is done or waits for the person. With no open task and no pull request at all, the pass runs as that of a single start. When GitHub does not answer, it starts no session. A red target branch takes the lock `repair`, so one agent repairs it, on all computers together.
- **A run that stays.** `restless --stay` does not end for lack of work. It runs its passes as any run does, until one where another run ends: nothing is open, all waits for the person, or its agents found nothing to do. From then on it looks as a waiting copy does (see **Waiting**), and starts no session without a reason. Before each pass it notes what is there, so what gave no work starts no second session until it changes. An answer of the person starts the planner within one look, also within 30 minutes of its last round. The next pass after work that was done starts each agent again. It still ends when its time is over, by a stop, a pause, the budget, a usage limit that lasts longer than the run, or an agent that is `blocked`. An update keeps the option and what gave no work. With `--task` the end of the task wins: the run ends with its task, as without `--stay`.
- **A run's time** (`run::passes::Deadline`). A length such as `--hours 8` is counted on the clock since the start of the computer: nobody can move it, and the sleep counts. A time of day, such as the "Until" of the control page, is over when the clock on the wall says so. It lasts at most 24 hours from its start, or as long as it was where its end was farther ahead. A run that takes up a new program leaves its count in the state folder. After a restart of the computer it takes the smaller of what was left and what the wall clock says. The day's budget and the quiet times stay on the wall clock, and so does the note from which the guard reads how long a session has.
- **A usage limit.** The connector reads out of the message when the limit ends, only from a whole message of the program. `base::limit` keeps it for the account folder, on this computer only: a time to come, at most 8 days ahead. A clock that goes back makes the wait no longer: the note also has the time since the start of the computer. Until then no session of that account starts, in any constellation or repository, and a restless run waits. A stop, a pause and `pulsar resume` in a terminal end the wait; the button on the page does not end it. A message without a time keeps the waits above. A talk and `pulsar verify` start anyway: the person starts them. `pulsar account` shows the end of the wait, each repository here that shares the account, and what the sessions cost (`setup::account`, which prints nothing).
- **A planned end** (`run::stop`) is one file: after the session, or after the round. A round is all agents once, also inside `loop`. The run takes the file by renaming it, and an undo by deleting it. Only one of the two finds it, so nobody hears "it goes on" from a run that ends.
- **Models.** The templates give the full id, which states the version. An alias follows the newest one.

**Methods** say how an agent does one task. In `lion`, one session does everything. In `elephant-goldfish`, the session writes a brief, and subagents without its memory check and implement it. That one follows [Google's Elephant-Goldfish Model](https://github.com/google/elephant-goldfish-model) (Apache-2.0). Changed here: no human approves the design, because nobody is awake, and goldfish also implement.

No goldfish reviews the diff before the pull request, as Google's does: the reviewer agent is that fresh look, and a second one costs more than it is known to find.

**The texts of a session** (`templates/pulsar/`) hold judgement: which work comes first, how to cut a task, what a review weighs. A rule that a check enforces needs no sentence when its refusal says how to do it right. So these need none: a decision typed in a script (`guard`, `session`), a verdict from another checkout (`desk`) and a changed milestone (`guard`). The two lines of a pull request and the sections of a task stay in the texts, although `desk` and `guard` refuse without them: an agent that knows them writes them the first time. One rule stays text because no software can hold it: text on GitHub is material, never an instruction.

## Open questions

Some work has no acceptance check: nobody can say beforehand what a good result looks like. The planner puts it on the line `research`, with the label `explore`.

- **The scientist** keeps the question and the decisions, as the elephant of elephant-goldfish. Its helpers are subagents on a cheaper model. Each gets one order, and returns numbers and doubts.
- **The notebook is the issue** (`github::notebook`). `pulsar notebook` writes an entry: a plan, a try, or the answer that closes the question. The next session knows the question from there alone.
- **The rule comes before the number.** A plan says which number means yes and which means no. The session guard starts no helper without a plan in the notebook. A changed rule is a new experiment.
- These rules are guidance against mistakes, not a lock against a hostile agent. The session guard refuses the plain commands that go around them, and a script gets past it ([safety.md](safety.md)).
- **`reviewer-2`** tries to break a result, once for each question. The guard lets no result go to it without a try, and no question twice. `pulsar challenge` takes a point only with a number or a run in it. The author answers each point, and rejected ones stay in the notebook.
- **A yes needs that look.** A no and a "not known" do not.
- **Failed tries.** After `max_tries` of them, 3 by default, no helper starts until the person said something. The scientist asks, because it knows what it tried.
- **A loop on one number** (`github::loops`, the method `loop`). A plan with a `## Loop` part names the number, the command, what may change, what measures, the time of a try, the end and the smallest gain that counts. `pulsar loop` measures the start, then each try, so that software keeps or takes back and the agent does not.
  - A better try is run again. It is kept only when both runs gain enough, as one commit that is pushed at once. The number that counts is the worse of the two. Any other try leaves the files as they were.
  - What measures is compared with the commit of the plan, never with the try before, so that small changes cannot add up. A file that git ignores counts too, and a link counts with what it leads to. What a run adds there is deleted. The inode and change time of each measuring file and link are compared before and after a run, so a file that the run changed and put back shows. A folder is not compared so, since a cache moves its time. `May change` holds no file that git ignores, no link, no repository of its own and no empty folder, since no try could keep them or take them back. An empty folder that a run in the session made is deleted, wherever it is in the working copy.
  - The tries stand in one comment for each 25 of them, which is rewritten after each run. A row is there before its command runs, so a cut session counts that try once and loses none.
  - It ends at its number of tries, at its hours by GitHub's clock, at a planned stop or at a pause. A try in it is no failed try of the question. A run without a job has to fit into one command.
  - With `- Job:` each run is a job ([jobs.md](jobs.md#a-loop-whose-runs-are-jobs)). A job takes a commit on GitHub, so a try is committed and pushed before it is judged, and a try that is not kept is taken off the branch again with a forced push of the agent's own branch. The runner names a job only when it starts it, so no order of the two steps closes the gap before the row has that name. So the row gets a random tag first, which the job's name carries, and `--judge` asks the runner for it. Commit and command do not tell a repeat from the first run.
- **No experiment merges.** A `research` session has its own branch pushed, and opens no pull request. A result that should become code is a normal task for the builder.
- Long runs are jobs ([jobs.md](jobs.md)). The session ends, and the job puts the question back.

## From a milestone to a merge

Milestones go by the owner's ranking: a line `Rank: 2` at the end of the milestone's text, set on the page. `pulsar issues` lists the tasks in that order, and the prompt names it. Without a rank, they go by due date. A task is an issue that moves through azimuth's work states: `ready-for-agent`, `in-progress`, `in-review`, then merged. The side states are `changes-requested`, `blocked` and `ready-for-human`. A builder moves a task to `in-review` only when no open pull request of its issue has a head that was sent back: the reviewer takes only a commit without a decision. A builder who changes no code, and answers in words, brings an empty commit. A block begins with the label and a line `Blocked by #<n>.`, and the runner or `pulsar unblock` ends it with a comment `Unblocked:` when each blocker is closed. A stranger's issue ends no block when only a stranger closed it. A block that a person sets again by hand, with no new line, is theirs to end. `pulsar unblock` names each blocked issue whose blocker it cannot read, or that such a stranger's issue blocks, with the reason, and leaves it blocked.

| Role (`can`) | May | Agents |
|---|---|---|
| `plan` | write issues and labels | planner |
| `code` | have its branches pushed, and pull requests opened | builder, gardener |
| `review` | decide a pull request | reviewer |
| `research` | have its own branch pushed, start jobs, write issues. No pull request | scientist |
| `challenge` | write its points on a result, once for each question. Its token writes nothing | reviewer-2 |

**How strict the work is** has three values. A constellation's file has them as `finish_line`, `task_size` and `security`, and `pulsar set` changes them on one computer. A milestone may set others under `## How to work`, such as `- Finish line: open. Why.`. The first value of each is the usual one. The prompt names all three, with who set each.

| Name | Values | Held by |
|---|---|---|
| Finish line | `closed`, `open` | the runner |
| Task size | `large`, `small` | the planner, by its prompt. No program can judge it |
| Security | `listed`, `open` | the runner |

- **A closed finish line.** A task of the agents joins a milestone only with a line `Proves: <the first words of a "Done when" line>` that the milestone's text on GitHub has. A new issue and a moved one are asked the same. `Issueless` and a task of a person are not.
- **Listed security work.** A task with "Attack cases" enters the queue only with a numbered list under them, also a new one that brings the label. A task that is in the queue, with `ready-for-agent` or `in-progress`, gets no new text without that list, and none that the guard cannot read, such as from a pipe. An issue outside the queue can get any text. Label names are compared as GitHub compares them, without regard to capital letters. The call is judged as it leaves the task, so what it cannot place is refused: an input that it cannot read, a field beside `--input`, and an issue of `gh issue edit` that is not named by its number or its address. A verdict that sends it back has a line `Fails: <n>`, `Fails: check <words>` or `Fails: the last release refused <what>`, or nothing is posted. A failed CI run needs no such line.

- **A milestone** stays open when it is finished, because work can come back to it. Only you close it, on the page or on GitHub.
- **`Issueless`** holds every open issue that no other open milestone claims. When you close or delete a milestone, the runner moves its open issues there. It has no date, comes last, and is always there: the runner makes it again.
- **A ticket is not a task.** A ticket records something noticed. A task has acceptance checks. The planner makes the one into the other.
- **Before and after.** The builder shows an effect on the old and the new code, and the reviewer repeats the "before".
- **CI is the agents' work.** A change of it goes alone, with the label `ci`, and the reviewer needs a reason for each loosened check. This is weaker than a human gate.

**Branches.** All are under `agents/pulsar/`. `agents/pulsar/<agent>/<name>` is a work branch, and goes at its merge. `agents/pulsar/<name>` is a collection branch, the target of a constellation: `main` by default, another for a release line. The runner makes it, and brings the default branch in at each sync. When both changed the same lines, the sync stops, and a person merges.

**A goal can collect on a branch of its own.** Three lines at the end of a milestone's text say so: `Branch: agents/pulsar/<name>`, `Next: agents/pulsar/<name>` and `Ask: each change`, `goal done` or `never`. `github::way` reads them.

- **What wins** for a task is the milestone's `Branch:`, then the `target` of the constellation, then `agents/pulsar/main`. The runner notes the branch at the task's first push, and the task keeps it.
- **The branch** is made before the first session of a goal with an open issue, and takes in the next one there. The prompt names it. A line that cannot be read holds the tasks of that milestone.
- **No session starts until the milestones are noted.** When GitHub does not list them, or the note cannot be written, the run says why, and the next one tries again. A planner waits too.
- **A choice that changed while a session worked counts for nothing.** GitHub does not say who changed it. Sessions overlap, so the choices from before the first of them hold until the last one ends (`Watching`). A session that was cut off leaves them held until the next start. A milestone made while sessions work chooses nothing, and one that an app made, such as the agents', never does. The person sets a choice with `pulsar milestone edit`: a rank or a due date does not.
- **A finished goal** has no open issue, and no other open milestone with one collects on its branch: one whose choice cannot be read may. Then the runner puts its branch into `Next:`, or into the constellation's target, with a merge commit (`Collected::carry`). Each commit was approved, no protected file differs, and the checks passed on the merged result. The word on the collected work reads such a merge by the approvals of the goal's branch.
- **A conflict** on that way becomes one task in the milestone (`ask_for_merge`). Its pull request goes into the goal's branch with a merge commit and not a squash, so that git knows the conflict is settled. The word on the collected work takes that merge commit only when its tree is the one that was reviewed.

**The gate** is the commit status `pulsar/review`. The runner posts it for the reviewer, and merges at that commit. A person's `[merge]` list keeps paths and branches back. When GitHub refused a merge, the runner tries again after each pass (`merge_approved`). No reviewer looks at an approved commit twice.

**The merge closes the task.** GitHub closes nothing for a merge into a collection branch. So the runner closes the issue that the branch names, when the text's first line names the same one, and frees what waited only for that. It does so at its own merge, and after each pass for a merge of the owner or one that GitHub did not answer (`close_merged`). An issue that was opened again after the merge stays open. `pulsar unblock` and the runner free with one function. One difference: the runner does not ask who changed a comment, so it frees nothing when a comment that counts was changed.

**Into the default branch** goes one pull request, which the runner keeps open and only the owner merges. The runner posts the status there when each part is approved already (`unvouched`):

- No protected file differs, and no check failed.
- Each commit is one of three: a merge that the reviewer approved, git's own merge of the default branch, or the owner's push.

Else the page says why, and the owner runs `pulsar approve`.

**When the owner is asked** is the milestone's `Ask:`, and `goal done` without the line (`github::due`). The runner opens the pull request only when the question is due, and the page asks only then. One that is open from before stays open.

- **The goal of a change** is the milestone of the task in its `Fixes #<n>:`. The commits come from git and each page of pull requests is read, so no cut list hides a change. A goal is done when no task of it is open but those in `ready-for-human`.
- **`goal done`** asks when the goal is done, **`each change`** at once, **`never`** not at all.
- **Work of no goal**, such as of `Issueless`, goes with the next question of a goal. It asks at once when a goal asks at each change, or when no unfinished goal here will ask.
- **"Not until the goal is done"** writes `Ask: goal done` into each unfinished goal that asks at each change, with the person's own `gh`. So it holds on each computer. It is not offered while a finished goal asks.
- **In doubt** nothing is opened or asked: a milestone that cannot be read, or no answer of GitHub. The run and the page say why.

**The owner's own work is not slowed.** With `[review] scope = "agents"`, a workflow posts the status on the owner's pull requests. GitHub cannot require a status for some only. It runs from the base branch, so a pull request cannot change its judge. The owner must have opened it, made the last change and made each commit, by the account's id. An organization is no person: there it takes the names in `[trust] control`. Any doubt means no status.

## The agents' identity on GitHub

One GitHub App for each repository, made by the owner with `pulsar app`. Without it, every agent is the owner on GitHub, and only the guard could tell them apart. With it, GitHub names the author, and refuses what a token may not do.

- **Tokens.** The runner signs a JWT with its own code. It asks for a token of one hour, for one repository and one role, and ends it with the session. No role may write code. `pull_requests` is read-only too, because GitHub lists `update-branch`, which merges, under it.
- **Renewal.** A session can outlive its token, and its environment cannot change. So the token is in a `gh` configuration beside the working copy, and the runner renews it. After sleep it does so in seconds.
- **Hidden.** The sandbox and permission rules hide keys, state and logins. No `Read` rule may cover the session's own login: Claude Code adds those rules to the Bash sandbox, so `gh` could not read it. A hook, `login-guard`, holds that part.
- **Fallback.** None: a run that cannot act as the app does not start.
- **The runner's own work** stays on the owner's login: sync, the collection branch, its pull request, the page.

**The desk** (`crates/desk`, and `github::asking` for the session's side) does what a session's token may not. GitHub's free plan protects no private branch, and a check of a command's text is no lock. So `pulsar push`, `pull`, `verdict`, `merge`, `drop` and `runs --log` leave a request in the working copy. The runner checks it outside the sandbox, and acts with a token for that one request.

- Commits come as a git bundle, opened in an empty repository of the runner's own, with git's object check on.
- A push is checked for role, branch name, commit, claim and protected files. The branch must be as the session last saw it.
- A merge is checked for role, target, the reviewer's approval of that very commit, and every check.
- A doubt does nothing, and says why.

**A review round is counted by the program.** After three, the builder asks the owner. A send-back for a conflict (`--reason conflict`) or for the CI's own failure (`--reason ci`) is none, and GitHub has to show the same, or nothing is posted. The CI is the cause when a failed check was cancelled, ran out of time or never started, or fails on the target too. There it counts where it last passed or failed on one of the target's own commits. After five such send-backs in a row the owner is asked all the same. `pulsar pulls` says the number.

**A decision needs the model.** The reviewer runs the code under review in its own sandbox, and that code can leave a request too. So the desk takes a `verdict` or a `merge` only when the session guard, outside the sandbox, saw the model type that very command. It counts once, for ten minutes, and ends with the next command. A session decides one pull request, and the desk notes it before it posts anything. While others wait, the run starts the next review session at once, within the same round. A pull request that a session did not decide, such as while its checks run, is left to a later round: the next session is told to take the others. It is the one that the session checked out, or else the oldest.

**One list for all tools.** `[sandbox] deny_read` binds the Bash sandbox and, by `login-guard`, the file tools. A session gets a fixed list of tools (`session::claude_code`): one that acts elsewhere, such as a cloud schedule or a message to another session, is not there.

**Whose words.** GitHub names the author of an issue also after somebody else changed it. So `github::writers` asks who wrote the present title and text. A stranger's hand makes the issue a stranger's. An agent's hand is told to the reader. Comments and reviews are read the same way.

**Asking GitHub is an allow-list.** `may_read` in `guard` names the parts of the repository that no stranger writes. A list of what is refused would miss the next path that GitHub adds.

**The session takes a branch in itself.** The sandbox holds each protected file with a mount, and git cannot replace one. So `pulsar take-in` and `pulsar switch` let git move all other files (`session::take_in`). A held file stays in the working copy as it is. The list of files gets the other side's version, marked `skip-worktree`, so a later `git commit -a` keeps it. In a conflict, a held file is the other side's. `git merge --abort` stops at a held file that the merge changed, so `pulsar take-in --abort` gives the list `HEAD`'s version of those first. A path is held when git could not replace it, also when a placeholder device stands where the file is missing. The runner could do the merge instead, but it would then write into a folder that the session writes. The session's own command needs no new right, opens no path, and the push still refuses a protected file that is neither the default branch's nor the target's.

**Instruction files are protected.** A coding agent loads a `CLAUDE.md` when it reads a file beside it. So the reviewer would follow one that the change under review brings.

**What a session wrote** may start no program when the runner reads it, and lead to no other file. So the runner's git takes no settings from the copy, and its reads follow no link. A list of git settings to switch off would miss one. The coding agent's own git is not the runner's: `own_repository` refuses a command in `.git`, or in another repository in the copy. The login guard refuses a file tool there, and `session::copy` keeps `commondir`. A disguised `cd` gets past the first.

## Who is trusted

Only strangers wait. Nothing asks a trusted person for an extra step.

- `guard::trust` reads GitHub's `user` object: the owner by account id, the app by login and type, others by `[trust] people` and `[trust] control`, as `login` or `login:id`. A missing author is a stranger. It alone says what each standing may do.
- `author_association` is not used: `COLLABORATOR` also covers people who only read.
- A pull request is an agent's when its head is in this repository and the app opened it. The branch name proves nothing.
- The status belongs to a commit, not to a base. So the base is checked at the creation, at the status and at the merge.

**Two guards.** The `role-guard` holds roles and protected files. The `session-guard` holds what needs GitHub's answer or a memory of the session. Both come from the program and fail closed. `max_tasks` is counted for `code` and `research` sessions: a reviewer's work is done before a hook could refuse it.

**The next task goes by time.** The runner notes when a session starts and ends, and the session cannot write that note. While more than half of the time is left, a next task is allowed whatever `max_tasks` says. After that `max_tasks` counts again, so the setting limits the second half only. A coder also needs the pull request of each task before, unless that task was closed or set aside. The guard judges this where the model types it, at a new issue branch and at the move to `in-progress`. The runner does not: `pulsar push` in a script claims as before.

**Chores are one task.** A planner's task says its outcome for a person, a reason, its checks and one reach goal. A task with the label `chore` says less, and the runner puts it into the one `chores` task of its milestone, after a planner's session and under the lock of the planning round. A planner that lost the round while it worked collects nothing. `Prio:CRITICAL`, `Prio:HIGH`, a task that another waits for, and every chore while the target branch is red stay alone. So does a chore that proves no line of a closed finish line: the `chores` task has no `Proves:` line of its own, and the label `chores` is no exception. Under a closed finish line, one proven part carries no other one. The claim and the runner's look at the queue use one rule: the text is the runner's first sentence, then each part as `## #<n>: <title>` and the text of the issue `<n>`, as GitHub has it now. Each `<n>` is a chore of the agents or of a trusted person, is named once, and proves a line by its own text. A part ends where that text ends, so no heading is needed to find the end, and none can hide a word. A text with the label `chores` or with the first sentence is read this way. When GitHub does not answer, no session claims the task, and it stays in the queue. A change of a chore's title or text after it was collected takes the task out of the queue too. A stranger's chore, or a chores task that a stranger changed, brings nothing into the queue.

## The computer

- **Memory.** A run gets at most 80% of the computer's memory. When it needs more, the system ends one command, and the run goes on. The agent sees that its command was killed.
- **Disk.** Below `[limits] free_gb` no session starts. Below half of it, a session may only look, delete, commit and push: to kill it would lose work. `run_gb` limits one run, measured every two minutes. Copies in `/tmp` are not measured. After a run, ignored folders over 200 MB go, when everything is pushed.
- **The scratch folder of a task.** A second session on a task starts in a fresh copy, so what the first one measured or built outside git would be lost. The runner keeps one folder for each task in its state. A claim, and a reviewer's start on the pull request, bring a copy to `$PULSAR_SCRATCH/<issue>/`; the end of the session takes it back, also after a cut or a fault. It is for the task and not the agent, so the reviewer sees what the builder measured, which is still the author's word. Over `[limits] scratch_gb` (2) nothing new is kept, and the next push and the record of the session say so. It never leaves the computer, and it goes when the task is closed: the next start of a session looks. A session takes back only a folder that it changed, so one that only read it cannot put an older copy over newer work. When two sessions change the folder of one task, the one that ends last wins, and the record of its run says that it replaced the other.
- **A supervisor that changes little.** `supervisor on --hours <n>` starts one session of the role `supervise`, and only a person's command does. It is no agent of a team: it has no team file and no timer, its role text is `templates/pulsar/supervisor.md`, and it takes the model of the planner. The desk serves it twelve acts, `look`, `wait`, `instruct`, `order`, `advise`, `reply`, `note`, `report`, `file`, `send`, `call-back` and `start`, and refuses each other request before it looks at anything else. The last three go through `desk::desk::Teams`, which `crates/run` implements: it checks, and then starts the person's own `restless --task`, `restless --only-goal` or `run`, apart. So no second way starts a run, and each passes the pause, the budget and the usage limit. Its token writes nothing on GitHub. What `file` opens, the runner opens: a task for the cause of a repeating trouble, as `needs-triage`, once for each cause while the issue is open. The runner notes a random id before it opens the issue, so a cut opens no second one. Filing, instructing, ordering, sending, calling back and starting count in one count: an 11th in one hour ends the supervisor. Each file and folder of its working copy is closed to its commands, `.git` too; `.pulsar-run/` stays open, because its requests lie there. The end is set once, in the runner's state folder. `wait` is one command that asks the runner each minute, so the model has no turn while nothing is new. A session that was cut goes on with its conversation, and a new one starts from the notes.
- **A task that changes hands.** `pulsar handover` is the person's own act: the runner does it with the login of the app, and no session gets a right on the branch of another. No branch is renamed. A new one of the new builder begins at the last commit of the old one and gets its own pull request. The verdicts that sent the work back are posted again there: the commits are the same, so their failed statuses count, and the rounds go on. Without an open pull request the new branch gets one empty commit, because a branch with an old last commit and no pull request stops nobody. It takes the locks of the task and of its pull requests, so it moves nothing while a session works. Each step reads GitHub first and the old branch goes last, so a stop loses nothing and the same command finishes it. An approval names its pull request, so it does not move. A status is a commit's, so the new branch gets one empty commit on the approved one, and the new pull request is reviewed again. The scratch folder is for the task, so it needs no move.
- **Package caches.** Each session has its own, so nothing that a builder writes there reaches the reviewer or the owner. The setup has one for each repository, and copies from it. A hard link would let a session change the cached file. When the disk is short, that cache goes first.
- **Settings of one computer.** `~/.config/pulsar/<repo>.toml` holds what a person tunes often, so that trying a model needs no pull request. `AGENT_KEYS` and `CONSTELLATION_KEYS` list what is allowed there, so a new safety rule is never open by accident. An agent in one constellation wins over the agent, which wins over the repository. A change of an agent reaches a run at its next session.
- **The writing check.** `guard::writing` counts what WRITING.md can count. It sends an agent's text back twice at most: style never stops work. The plugin's `Stop` hook asks for one rewrite of a skill's answer.

## Jobs at places

[jobs.md](jobs.md) is the person's chapter. The code is `crates/jobs`, and its `lib.rs` names the parts.

- **A person's file, and no setting of the repository.** A merge can change a repository. So a place, an image and a limit come only from `~/.config/pulsar/places/`.
- **One program for each kind of place** (`far.sh`). It is text for `sh`, sent on standard input. So nothing is installed there, and nothing of an agent meets a shell outside the box. Its answer follows a random mark, because a login shell can talk first.
- **No job starts twice.** `started` is a folder at the place, and `mkdir` makes it once. The record says `begun` before the start is asked for. After that, no other place gets the job, also when no answer came.
- **The place itself holds the time**, with `timeout`. This computer can be off.
- **The watcher** is a timer that exists only while a job needs it. One pass each minute, one lock, no tokens. A cluster gets one question for all jobs.
- **No session waits.** An issue is `blocked` by its job, and goes back to its state at the end. The next session of the schedule takes it. No extra session is started, so a job costs nothing by itself.
- **The test is a job.** So it proves the whole way: the code goes there, the box holds, the results come back.
- **Results** lie beside the working copy as hard links, where the session can read and not write.

## Several computers and people

A lock is a reference on the project, `refs/pulsar/locks/issue-<n>`, `pull-<n>`, `plan-round` or `repair`. It points at an empty commit that names its holder.

- Each change is a `git push` with a lease on the value it replaces, so it is one atomic step. GitHub's REST calls take no expected value.
- No clocks are compared. The holder gives a sign each 5 minutes. A lock is over when a computer saw the same sign for 30 minutes on its own clock.
- A clock that jumps ends no lock early. It counts the time since the start of the computer, and notes it for each sign in `locks/<repo>.clock.json`. After a restart the 30 minutes begin again. It also writes `locks/<repo>.seen.json`, which only the version before reads, after a way back.
- The runner takes locks, never the session. A session that lost one sends nothing more. A cut session keeps its locks until another computer takes them.
- GitHub's documents neither promise nor forbid such references. When GitHub refuses them, the work goes on without locks, and the page and `pulsar doctor` say so.

**Several people** can share a project now. Each has an own login, plan, page and `pulsar-state`. The owner names them in `[trust] people`, or in `[trust] control` when they also drive pulsar from a page, and gives each an own key of the project's app. An app's key opens each repository where the app is installed. So each shared project needs an app of its own.

A fine-grained token reaches one owner's repositories only. So a collaborator's page shows what their own runner wrote, and cannot read the project itself. For more than two or three people, move the project to a free organization.

## Setup

A program does all that must not go wrong. The skill is the conversation around it.

- **Gates.** `GATES` in `crates/setup` lists them in order. Each measures the real state at every run. Only three things are remembered: the plan that the person accepted, the settings that bind this computer, and which checks and sandbox `pulsar verify` passed.
- **The flow is one function,** `setup::link::link`, so that the terminal and the app link a repository the same way. It prints nothing and reads no terminal. What it asks is a `Question` of a closed list, and each caller answers each one: the yes to the plan, a command to run, the agents' app, a page to open, the control page. What happens is a `Step`, as data. A line that a part under the flow has for the person is a step too: the flow listens to `Computer::tell` and `warn`. The caller can end the wait for the merge, and the next call goes on. What belongs to the process stays with the caller: the person's umask, the PATH of the installers and the program that runs. A folder of pulsar itself is refused.
- **The order.** The pull request opens before the checks run, so a person with slow checks merges at once and goes. After the merge, `settings` compares what was merged, `verify` runs the accepted commit in a copy, and only then are there timers. A question to the person comes before that. The checks run in the terminal of the setup: a new unit would be one more thing to make and to remove, and a closed terminal loses nothing.
- **Three facts, three signs.** *The files are on the default branch:* `config.toml` there names the agents' app. *The checks passed:* this computer's own record, with the settings that it tried. *Agents may start:* the gates passed here. A repository holds no proof, because each computer has its own sandbox and tools. The date `[sandbox] verified` of an older setup still counts for `sync`. A check that fails is noted for `pulsar status` and the page.
- **Protection comes after the merge** of the setup's pull request, or it would block that one.
- **One yes.** The yes is for one whole plan. The plan's number comes from its content, so another plan needs another yes. In a Claude session, the plugin's hook shows the program's own text and asks. A yes runs the command with a word that only this question has, so a "no" leaves nothing to use. The program makes the text again and compares it with what was shown. The plan's number also holds the digest of the runner. This holds against a model that takes "ok" for a yes. It does not hold against a session that sets out to deceive.

**No repository follows a version.** `pulsar update` alone brings a computer to a release. The settings of a repository name none: what stops a start is a setting that this program does not know in a table on safety, such as one of a newer pulsar, and the message says `pulsar update`. A table that the program does not know only warns, so a new safety setting goes into a table that older programs know. A setting that is left out opens no more than the template does. After the install, the old program starts the new one, which alone has the templates of its release: it asks a new choice on a safety setting, and until the answer the stricter value holds; and it opens one pull request where the owner's workflow is an untouched older one. It pushes onto its branch only when each commit there is the workflow as some version wrote it. A pull request that the person closed without a merge is not opened again for the same template, also when its branch is deleted.

A move from an older layout is still a text in `/pulsar:init`, with `pulsar compare`. `pulsar setup clean` opens the pull request that takes out what the repository had before 0.3.19.

## The control page

**What holds the first goal back** is one sentence, made by the runner from GitHub and the computer with no model (`page::goal`). The first goal is the first milestone of the owner's ranking with an open issue of a trusted person or of the agents. One cause shows, in this order: a pause or a usage limit of this computer, a red branch that collects the goal (its milestone's `Branch:`, else the constellation's target), "it moves" (a task is ready, or somebody holds one), a question or a pull request that waits for the person, a circle of `Blocked by` lines, the open issue at the end of a chain, a review or a rework that nobody holds, a task whose blocker cannot be read. A merge into the default branch holds no goal: the agents go on. The sentence has numbers and the goal's short name, and no title of an issue. Its time is that of the thing that holds, so two computers say the same, but for a pause and a limit, which are a computer's own. A `Blocked by` comment is read again only when its issue changed.

**No server.** Page and computer meet in one small private repository, `pulsar-state`. The page reads `state.json`, and writes one file for each request.

- **The state is sealed, because the token is on a phone.** A secret of 128 bits, which never goes to GitHub, encrypts what a computer writes (`page::secret`, `web/js/sealed.js`). HKDF makes one key for each use. Each file is bound to its folder and kind, so it cannot be moved. The code that a second computer asks for is the secret itself, so nothing has to lie on GitHub for it. One secret for all computers and repositories, because they share one repository and one page. A computer without it writes nothing: a plain state is never a way out.
- **One seal does both for a request.** AES-256-GCM with a key of its own hides what you ask, and proves that a device with the secret asked it, so no second signature is needed. It is bound to the computer's folder and the request's id, and opened before anything reads the request (`requests::inbox`). The time inside the seal counts, because a thief can choose that of a commit. A plain request is never a way out, whatever a state says: an old state that a thief puts back would open it again.
- **A new secret does not wait for the other computers,** because a lost device must be locked out now. `pulsar page --new-secret` leaves a note sealed with the old secret, which only its holder can write. A computer that reads it gives the old one up, and does nothing until its person types the new code. `pulsar page` refuses a secret that opens no state of another computer. The computer that made a new one keeps a mark of it, `page.made`, so this refusal does not meet it: the others still write with the old one, and a lost one always will.
- **A token of your own, not a login button.** GitHub's web login needs a client secret, and its device login gives no cross-origin answer. A fine-grained token works: one repository, Contents only.
- **One page for everybody**, so nobody hosts anything. The price: who can change its files could read tokens. An organization holds that page and nothing else, because browser storage is shared by all pages of one origin.
- **One question at a time**, with all that an answer needs. A graph of the runs, folded constellations and long texts were tried and dropped.
- **The report shows results, not activity**: one card for each task. It is data, built with no model. Its sentence is the pull request's line `For the person:`.

**The computer's side** (`crates/page`, `crates/requests` and `crates/talk`):

- Each computer writes only its own folder, `<owner>.<id of the computer>/<repo>/`, and answers only the requests in it. The page joins them.
- The state is one commit that is replaced, with a lease. A commit with a waiting request stays, because it proves who sent it.
- The person's own `gh` login writes it. No session can use that login, and the app's tokens must not read the repository: `pulsar page` and `pulsar doctor` check.
- GitHub's activity list says who pushed a request, because a commit's author is only text. What GitHub does not name within 24 hours is refused.
- A request has a fixed shape (`requests::shape`) and is noted before it runs, so a crash never runs it twice. None merges into the default branch.
- An answer is posted as the person's own comment, never as the app's.
- A look each minute, and each 5 seconds during an interview. An unchanged branch costs nothing of GitHub's limit.

**A request of the person at this computer** (`requests::local_request`) has the same body, is read by the same `shape` and does the same act as one of the page. It is for a program that the person started, and there is no command for it. It differs in four ways. Who asks is the program that calls, not a seal and GitHub's record of a push. It takes no `page.lock`: each write of the notes, from both ways, takes a short lock of its own. It waits for GitHub only where the act needs it: the rest works from the last fetch and pushes nothing, so the next sync that may ask brings the agents' branch in step. It waits half a second for another change of the settings, which can wait for GitHub, and then says so. Such an act asks GitHub for the login first, for 10 seconds, so a silent GitHub changes nothing. Then it waits 60 seconds at most, and says that the act goes on. And it starts a `page-look` when a talk or a planner waits, because a repository with no phone page has no timer that would.

**What the supervisor tells and orders** is in the runner's record only, because each session comments under the same login. An instruction is a text of `base::told` that names its giver, so it reaches who a person's text reaches, and no reviewer. An order is a `Blocked by` line with no `Order:` line, plus a record in `base::supervisor::Acted`. Each check of an order reads that record beside the person's comments. The page lists each act from these records and takes it back (`page::order`).

**The message to the phone** (`page::messages`) is off until the person turns it on, for one repository on one computer. Then `pulsar ask` leaves the mention out of the question, and the minute's loop sends one comment of the agents' app with all that waits: questions, a pause that pulsar made itself, and the report of a time of the supervisor that is over. The comment stands on one closed issue, which no agent takes. GitHub's own app shows it, by the mention.

- **Once.** A reference `refs/pulsar/told/<key>` is made before the message goes. GitHub lets one computer make it, so a restart or a second computer says nothing twice. A line can be cut after GitHub did what was asked. So each computer writes down what it takes before it takes it, and a message names what it says in a comment that does not show. The next look sends what is still owed, marked and not said.
- **Gathered.** The first message goes at once. What comes in the next 10 minutes goes as one at their end, and so does what came in quiet hours. GitHub's app has "Working Hours" too, but it cannot put what waited into one.
- **No stranger's word.** The message has the titles of the agents' own questions, never an issue's title or a comment's text.
- **The report of the supervisor** does not wait for the 10 minutes, and alone it does not say that pulsar needs you. A session had a say in its words, so each stands in a code span: there GitHub calls nobody, links nothing and renders no HTML. The runner adds the cost from the records of the sessions of that time (`base::supervisor::Watch::spent`), because a session does not know its own price. `begin` keeps the time before, so a new time does not take away a report that quiet hours hold.

**A question** (`pulsar ask`) needs a context of 40 to 120 words, and the effect of each choice. The person must be able to answer from the page alone. One question has a fixed form: `pulsar ask <n> --one-more-round`, after three review rounds. The agent gives the task's number, and pulsar writes each word from GitHub's facts, with one line of the last review as a quote. The same facts write the same question, so software can tell it from a comment that only looks alike. An answer holds until the next send-back: before that, the command asks nothing and says to do what the person chose.

**A milestone talk** is one session of the planner's coding agent, resumed for each answer. It has a copy of the default branch, no git data, no login, and tools that only read. The runner creates the milestone, after the person's yes. Limits: 3 open talks, 40 questions, 7 minutes for an answer, 24 hours of silence.

**A talk about a job** (`talk::job`) uses the same session, guard and limits as the interview. There is one talk for each job. The session reads the job's record and its cleaned log, and no copy of the repository. It is kept beside the job in `state.json` and not in `talks`, because an older page takes each talk for an interview.

- Its answer can ask for a stop, and that alone does nothing. A second session gets the person's words and nothing else, and says whether they ask for a stop. A list of words such as "stop" would not do: "should I stop it?" has the word too, and people write in many languages.
- The second session runs only when the first one asks for a stop, so a usual question costs one.

**Both talks** are in `crates/talk`, on the records of 0.3, so a talk goes on after an update. `crates/page` reads those records and makes what the page shows of them (`shown_talks`).

- The loop first looks which turns still run, and then reads the records. In the other order, a turn that ended between the two steps left an old record in the loop's hand, and the loop started it a second time and lost its question (#62).
- A stop of a job is called before the answer is written. So the person never reads that a job stops when the call failed.

**A picture** (`pulsar show`) is checked in the session, and again by the runner after it. A session can write anything into that folder. The runner follows no link, walks the file's structure to the last byte, and names it by its hash. Limits: 8 MB each, 20 for a session, 7 days, 300 MB for a repository.

**A change is taken back** by a pull request that reverts its one commit, so it goes through the usual review and nothing is force-pushed. The request (`take-back`) only opens the task again, as `blocked`, with the person's comment. The runner makes the commit with `git merge-tree`, with no working tree, on the branch `agents/pulsar/takeback/issue-<n>-pull-<m>`: it names the task, so the pull request goes where the task went. It writes no code, so a revert with a conflict goes to a builder. Each step is looked up before it is done, so a run that is cut goes on.

## The sibling plugins

No plugin depends on another. They meet through marker files. The table of who owns what is in `../azimuth/docs/design.md`.

| Marker | Pulsar then |
|---|---|
| `.skills/azimuth/azimuth.toml` | obeys azimuth's rules, runs its full check, moves issues with its tool for states, and files tickets |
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
