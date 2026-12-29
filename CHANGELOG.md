# Changelog

What changed in each release, newest first. `/pulsar:init` reads this file when it updates a repository where pulsar is already installed.

## 0.5.0

**New: the Pulsar client**

- `pulsar open` and the icon in the app menu open a small window of its own for the setup of this computer. It links a repository, takes one off, signs a phone in, and shows accounts, places for jobs, health and updates. It hides beside the clock and opens no port. The same install and the same update bring it. It needs WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`).
- Without WebKitGTK, or with `pulsar open --browser`, the local app opens in your browser. It also shows what needs you and a board of the work, and it runs your squads.

**New: you direct the squads**

- `pulsar tell` tells a squad one thing about a task, and it hears it before its next step. `pulsar order` says which of two tasks goes first. `pulsar told` lists both and takes them back. The page has them too.
- `pulsar handover` gives a stuck task to another squad, with its branch and its review rounds.
- `pulsar restless` has `--task` for one task alone, `--team` for single agents together, and `--stay` for a squad that stays until its time is over.
- `pulsar board` shows who works on what, which open changes touch the same files, who struggles and what repeats.
- A merged change can be taken back from the page with two taps. Its task opens again.

**New: the supervisor**

- `pulsar supervisor on --hours <4, 8, 12 or 24>` starts one session that watches a repository while you are away. It is off until you start it. It can advise you under a question, tell a squad something, order two tasks, send a team, start a stopped squad again and file the cause of a trouble. It writes no code, merges nothing and answers no question for you. You can take back what it told and ordered. [docs/supervisor.md](docs/supervisor.md) says what is built, and what is still a plan.

**New: smaller things**

- `pulsar set messages on` sends one message to your phone for what waits, with quiet hours.
- `pulsar status --all` shows what needs you in all repositories. `pulsar account` shows what the sessions cost, and until when a usage limit holds.
- `pulsar page --devices` lists the signed-in devices, and `--lock-out` shuts a lost one out.
- `pulsar setup remove` takes one repository off this computer. `pulsar doctor --repair` does the repairs that need no decision. `pulsar place limit` changes the limits of a place.
- `pulsar update` says what is new. `pulsar accept` says in plain words what each changed setting does.
- The page shows the week of each goal, and about when it is done.

**Changed**

- What you do at this computer is done at once, with no wait for GitHub.
- A review session decides one pull request, and the next one starts at once. A conflict, or a failure of the CI alone, uses up no review round.
- A `gh` or `git` that is silent for 30 seconds is ended, and `pulsar status` says so. It also says what a full disk or a clock that went back stopped.
- With a closed finish line, each part of a chores task proves its own "Done when" line.

**Fixed**

- The code that signs a phone in fits the window of the terminal: larger where there is room, with the words beside it where the window is low. Before, it could say that a window was too small which was not.
- `pulsar page` shows no code that the page cannot open yet. The page says when a code is from a newer pulsar than itself. Before, it said that the right characters were wrong.
- A sign-in counts as soon as the token is good, also when you close the terminal at the code.
- Two squads that start for one goal in the same second both start their planner.
- A session whose runner was killed gets a record that says so. A restless run keeps its length when the clock of the computer jumps.
- `run_usd` counts a run from its start, over all its passes.
- The files that the setup adds get the rights of your shell, and git's index keeps its own.

`pulsar update --back` in a terminal returns to 0.4.1.

## 0.4.1

**New**

- The milestones that a run prefers now go before your ranking, and `pulsar issues` in its sessions lists their tasks first. So two copies with different priorities work on two goals, and each helps the other when its own has nothing ready. A red branch and `Prio:CRITICAL` still come first.
- In the app, "Start another" starts one more copy of a constellation. Its card then shows each copy with its letter, its end, what goes first, its task and its own stop, and "Stop all".
- A copy with nothing to do waits without a session, and looks at GitHub every 5 minutes. So does the first run while a copy goes on. It goes on when a task is ready, a pull request waits or the planner has something new. It ends when each open task is done or waits for you. `pulsar status` and the page say since when it waits, and for what. One copy repairs a red target branch.
- `pulsar restless <constellation> --hours <n> --another` starts one more copy beside a run that goes on, with its own hours, priorities and stop. Its names end in a letter, such as `builder-b`. At most 4 run at once; `copies = <n>` in this computer's file for the repository changes that. A second start without `--another` now ends at once, also while a timer's pass runs: before, it waited.
- The control page and `pulsar status` show the branch of each goal, how many changes it is ahead, where it goes next and when you are asked. You change the three on the page of the goal, or with `pulsar milestone way`. The interview for a new milestone asks for them in one question.
- The first screen of the app and `pulsar status` say what holds the first goal back, and since when.
- A loop on one number for the scientist: a plan with a `## Loop` part, then `pulsar loop`. It keeps a try only when it is better twice, as a commit, and takes each other one back.
- A try of that loop can be a job at a place, with the line `- Job:` in `## Loop`, so that it may take hours.
- How strict the work is: `finish_line`, `task_size` and `security` in a constellation, or `## How to work` in a milestone. With the usual values, a task of the agents joins a milestone only with a line `Proves:` of one of its "Done when" lines.
- `pulsar unblock` names each blocked task whose blocker it cannot read, with the line that frees it. The first screen and `pulsar status` name such a task too.
- Each task has a scratch folder that its next session finds again, in `$PULSAR_SCRATCH/<issue>/`, until the task is closed. `[limits] scratch_gb` (2) limits one.

**Changed**

- The control page on a phone has one switch for each constellation. It starts and stops a timer, or a run by hand. A card says when it runs next, what it did last, what waits and what it did today. Buttons stay on one line, and each one to GitHub is black with its mark.
- The runner answers a session before it gives a new sign of its locks, and signs one lock at a time. So a slow line makes no answer come too late.
- A refusal of the runner names no folder, user or computer of yours. The whole text stays in its log.
- A loop keeps the row of a try when nobody knows whether its job started, and `--judge` looks for the job. A damaged record of a job no longer reads as "no job started": `--judge` then says what you do with the record.
- When your change makes a new session start in place of a cut one, what the cut one left reaches it also when a start is refused first: by the setup, a pause or a usage limit. Before, it was lost.
- The protocol copies the "before" commit with a shared clone. `git worktree add` fails in a session's sandbox. The clean-up of a full disk judges such a clone by what the working copy has on GitHub.
- The texts that each session reads are 30% shorter: the protocol and the files of the planner, the reviewer and the builder. An agent that you changed yourself stays as it is. The agents now name Claude Opus 5.6.
- A session's first `git checkout -b` or `git switch -c` makes its branch in one step, also inside the sandbox. The branch gets no upstream.
- The guard reads a file before the command runs, so it refuses a text from a file that the same command can change: write the file first, then send it in a command of its own. This holds for a task that is queued or joins a milestone, and for a comment.
- The control page shows news, such as settings that this computer took, apart from what stopped, with a button "Close". A changed list of a setting shows what was added and taken away.
- A session that was cut goes on also after it checked out a branch of an agent with other versions of protected files, and after your change of a protected program or workflow. After your change of a text or of the list under `[protect]`, the new session gets the branch, commits and notes of the cut one.
- A `git clone`, `fetch` or push of the runner that failed is tried again, three times at most. A refusal is not.
- A fetch for a request of a session that failed is tried again too, twice at most. It ends after 187 seconds at most. A push of a session keeps one try.
- A reviewer's `Fails:` line may name several attack cases, such as `Fails: 1, 2`, and may go on after `.` or `:`.
- `pulsar switch` and `take-in` take an empty read-only file of the sandbox for a placeholder, not for a version of the file. They add each line to `.git/info/exclude` once.
- A loop on one number counts no run that changed a measuring file and put it back, and no try with an empty folder in `May change`. An empty folder that a run made is deleted. A session that was cut after the push of a try goes on with `pulsar loop` alone.
- The end of a job's log goes to no issue, also in a private repository, unless the file of the place says `public_log = true`. A text for the control page names no path and no machine of this computer.
- What your computers write into `pulsar-state` is encrypted with a secret that GitHub never gets. On each computer, run `pulsar page`, then scan the new code on each device. A second computer asks for the code that `pulsar page --code` shows on the first.
- What you ask from the page is sealed with that secret too, so the token of the page alone orders nothing. Load the page again after the update: a plain request of an older page is refused. After a lost device, `pulsar page --new-secret` locks it out.
- The question about a merge into your default branch comes when a goal says so. Without a line `Ask:` in its milestone, that is when its last task is closed. `Ask: each change` asks as before, and `Ask: never` not at all. A new third answer, "Not until the goal is done", is kept in the milestone.
- A session's guard refuses a `gh` call that is hidden behind `hash -p`, `BASH_ALIASES`, or the input or the joined words of `ssh`.
- The guard also refuses a call that writes Bash's table of aliases by its name, and a `gh` call that `watch` joins from words.
- After you change a protected file, each open branch of an agent can still take it in. A session has two new commands for that: `pulsar take-in` and `pulsar switch`. `pulsar take-in --abort` takes a merge with conflicts back.
- `pulsar update` alone brings a computer up to date: no repository needs a change for a version. It opens one pull request where the owner's workflow is an untouched older one. A new repository gets no line `version`, and an older line decides nothing.
- A setting that the program does not know in a table on safety, such as `[sandbox]` or `[review]`, stops the start and says `pulsar update`.
- Settings without `[sandbox] deny_read` now hide the home folder, as the template does.
- `pulsar update` and `install.sh` take only a release with the owner's seal. They need `ssh-keygen` (the package `openssh-client`).
- `pulsar update` refuses a release that is older than the installed program. It runs no program that a plugin holds. `pulsar update --back` still returns to the version before, with no network.
- The setup does not offer a command again after your "no" to it.
- Where the checks did not pass on this computer, the refusal says so and names `pulsar setup`.
- `pulsar install` names the process of a run also when one read of the system's lock list misses its lock.
- A session's guard reads a label in other letters as the same label, such as `AFK` for `afk`. A task in the queue gets no new text without its numbered list of attack cases, and no text from a pipe.

**Fixed**

- A squad that waits reads the open tasks once in each look. Before, a task that appeared at that moment could start a second session for nothing.
- The runner's log says that GitHub refused a push only when git or GitHub said so. A push that had no time, had no end or could not start git now names that cause.
- A constellation with `runs` above 1 stays at work between two runs of one start. Before, the page called it idle there, a Stop was refused, and a stop after a run could leave it shown at work.
- A planner reads what another copy prefers as the wish of that copy, and no longer as an order for its own run. So a copy with `*fast`, `*any` or `*even` does not switch off your ranking in the others.
- `pulsar status` says why a run starts no session, such as after a failed pass or for a usage limit. Before, it said `at work: it starts`.
- A branch name of a goal has 120 signs at most. A longer one is refused, so the control page never writes a cut name into a goal.
- What a cut session left reaches a later session also when the coding agent of a new one fails at its start. Before, it was lost.
- A restless run that takes up an update is no longer recorded as dead by a look that comes at that moment.
- Git shows an agent each commit as it is, also when code under review put another one in its place with `git replace`.
- The role guard reads a call of `git` or `gh` the same behind any program that starts it, and with the repository between its words.
- The release command seals only files that a machine of GitHub built. It puts the installer that checks the seal at its public address together with the first seal.

## 0.4.0 (2026-12-26)

Pulsar is one program, written in Rust. It needs no Python and no `openssl`.

**Do this after the update**

1. A computer with 0.3.22 runs `install.sh` once, by the install command of the README. `pulsar update` of 0.3 cannot bring 0.4.0. While a run or a talk of 0.3 works there, it changes nothing, and names the command that ends it. Your settings, keys, timers and run history stay.
2. A repository that still has its agents in it, from before 0.3.19: update to 0.3.22 first. 0.4.0 cannot move your team to your computer, and `pulsar setup clean` stops.

**New**

- `pulsar update --back` goes back to the version that was installed before, when its program is still there and starts. Your settings, keys, timers and run history stay. To return, run the command that it prints.

**Fixed: security faults of 0.3.22**

Merges:

- A rule in `[merge]` that cannot be read or fits nothing, such as `"/src/"`, counted as no rule, and the agents merged. Now no run starts with it.
- GitHub's list of files alone decided who merges, and it can show a newer commit than the one that merges. Now the approved commit is compared too.
- A merge by somebody else could switch off `[ci] runs_checks` with no question to you.

Sessions and setups:

- `[sandbox] deny_read` on a folder above your home, such as `/home`, did not hide your home from the setup command.
- Keys in variables reached sessions and setups, such as `DOCKER_AUTH_CONFIG`, `GITHUBTOKEN` or an address with a login in it.
- A setup or a session could leave a huge file, and pulsar took all of it into memory, with no limit.
- A setup could make git read the objects of another folder of your computer.
- `pulsar verify` gave your `GIT_ASKPASS`, `SSH_ASKPASS`, `GIT_SSH_COMMAND` and desktop bus to the setup command and to the session of its checks.
- A session of an agent could start `pulsar install` and `pulsar update` from a copy of the program.

Guards:

- An agent could read a stranger's issue with a trailing `/` or `%69ssues` in the path.
- An agent could reach another repository with `{owner}/other`, `GH_REPO` or `GH_HOST`.
- An agent could read raw comments, also those of strangers, with `gh issue view --comments=true`.
- A label, a branch name or an `@name` in a text from a file or from the input was not checked.
- A reviewer could check out a commit behind `timeout`, `sudo`, `flock` and such, without claiming its pull request.
- `env -iS'…'`, `git subtree push` and `git filter-branch --tree-filter` passed unseen.
- A command that `echo` sent to `bash "$f"` passed unread.

What you see and what reaches you:

- The question before your yes read `[a](b)` in a command as a link, and left out its end.
- A line break in a setting of the repository made a line of its own in the plan of a setup.
- The plan of a setup kept its number when what the setup command may open changed.
- A team file of a colleague could hide text on your screen that a model still reads.
- Somebody with the page's token could write control sequences to your terminal.
- A far computer that runs a job could fill your disk through its error output.

**Changed**

- The site is at https://lucazzola.github.io/pulsar/, from the branch `gh-pages` of this repository.
- `LuCazzola/skills` keeps only the marketplace's entry of pulsar. Its releases `pulsar-v<version>`, up to 0.3.20, are gone; the tags `v<version>` here have those versions.
- The installer's old address in `LuCazzola/skills` is gone too. Use `https://raw.githubusercontent.com/LuCazzola/pulsar/main/install.sh`.
- The plugin holds the skills and the hooks. The program holds the texts, the agents and the control page's files.

**What is different from 0.3.22**

Stricter:

- A constellation's name from before 0.3.19, such as `dev-cycle`, is an unknown name. Your own file of that name no longer takes the place of `dev-squad`.
- A cut session starts anew, where 0.3.22 went on with it, in these cases: a changed protected file such as `CLAUDE.md`; a link, `alternates` or a file with a second name in git's folder; a cut rebase; a `__pycache__` among git's hooks; a changed list of protected files.
- The guards refuse a command whose name is no plain word, such as `g${x}h`, and a call that they cannot read.
- A call of `gh`, or of azimuth's `set_state.py` and `edit_ticket.py`, with a variable or a pattern in it is refused. Only a text, a `--jq` and the number of a milestone that is read can be a variable, in quotes.
- A wrong value in `[budget]` or `[limits]`, such as `daily_usd = "5"`, holds sessions back and is named. So does a damaged line of the cost ledger.
- `verify` names each refused folder of `[sandbox]` and starts no session. It shows the last 20 lines of a failed check. Its session cannot push for real.
- An account whose `settings.json` cannot be read starts no session.
- `verify` needs a remote on GitHub.
- The setup refuses a `[protect] paths` rule that no run takes, such as `src/**`.
- A commit that puts a file that only you merge back to its text on the default branch waits for you too.
- `hook setup-consent` refuses input that it cannot read and that names the start of a setup.
- When GitHub gives no answer, `doctor` now fails three items that it passed: who is trusted, who controls pulsar, and whether the owner's workflow knows the app.
- `doctor` finds a changed program without `--plugin`.
- The setup replaces no plain file that stands in the place of the installed program. It stops, and names `pulsar install`.
- `page` takes no token of a phone when GitHub cannot say what it may do.
- A damaged `seen.json` stops the requests of the page. A request with a time more than 15 minutes ahead is refused.
- A damaged note of a run or of a planned stop ends `status` and `stop`, and names the file.
- `notebook --answer` needs `--text`. `record`, `ask` and `notebook` also refuse an `@name` right behind a code span.
- `app` keeps no file that is not the private key of an app. When GitHub does not tell the app's permissions or repositories, its check fails.

Other behaviour:

- A lock of another computer ends by this computer's time since its start. A jump of the clock ends none early.
- A restless run goes on after a fault in one pass. A cut session that the usage limit holds back is tried again.
- The run record also has a pause, a deadline and a stop between passes, and the reason why each cut session did not go on.
- A cut planner that finds the planning round taken goes on with its note at the next run.
- A task that another agent has no longer counts against `max_tasks`.
- `update` also compares the plugin with the installed program, so an old plugin takes no newer program away.
- `sync` writes a damaged routine file again.
- `team save` writes nothing when an agent lacks `model` or `effort`.
- `setup plan` changes nothing on this computer. It ends with the reason when `config.toml` on the default branch is not valid TOML.
- When GitHub does not say who can push to a protected default branch, `doctor` notes that it does not know whether one person can change it alone. 0.3.22 left the line out.
- `doctor` notes a file in the state repository that is not pulsar's, and names it. 0.3.22 passed it.
- At a terminal, the setup looks for programs in `~/.local/bin` too, also when your `PATH` lacks it.
- `PULSAR_PREFLIGHT=off` no longer switches off the preflight of `run`.
- When a pause for an alarm cannot be written, the run still says who changed the default branch.
- A damaged `questions.json` no longer ends the planner's run.
- The page says when the index of its pictures is damaged.
- `page --off` changes nothing where the page was not set up.
- `publish` writes one repository, and does no request of the page.
- The page's loop says when it cannot build the state of one repository, and writes the others.
- The default branch watch reads more than the newest 100 changes.
- `issue` shows a line break in a file name as `?`.
- Words from the page open and end no HTML comment on GitHub.
- `waiting` ends with the reason when GitHub gives no answer. It shows no title of a stranger.
- `app` no longer names personal tokens from before 0.3.
- A milestone that was opened again is called that, and not "closed".

## 0.3.22 (2026-12-24)

The setup of a second computer, and of a public project, goes through without help.

**Do this after the update:** `pulsar update` on each computer. In a public project where your own pull requests get no status `pulsar/review`, also run `pulsar setup`.

**Fixed**

- GitHub blocks workflows on `pull_request_target` in a public repository by default. So the workflow that passes your own pull requests did not start, and they could not merge. The setup now adds a policy that allows it for this one file, after your yes. `pulsar doctor` tells you when it is missing.
- The setup asked for a new sign-in of the phone on each computer and for each project. It now asks whether a device is signed in already, and Enter ends the step.

**For who works on pulsar**

- `python3 tests/run.py` runs all suites in parallel. GitHub runs them on each pull request.

## 0.3.21 (2026-12-24)

Pulsar has its own repository again: `LuCazzola/pulsar`. Its history came along.

**Do this after the update:** nothing. You install and update it as before, from the marketplace `lucazzola`.

**Changed**

- The installer is at `https://raw.githubusercontent.com/LuCazzola/pulsar/main/install.sh`. The old address still works.
- Releases have the tag `v<version>`. The earlier ones stay in `LuCazzola/skills`, as `pulsar-v<version>`.
- The marketplace names one commit of this repository. A change here reaches a computer only when the marketplace names it.
- The page looks for a new release, and shows the stars and forks, of this repository.

## 0.3.20 (2026-12-24)

One project on several computers: you see each one, and none stays behind without a word.

**Do this after the update**

1. On each computer, run `claude plugin marketplace update lucazzola && claude plugin update pulsar@lucazzola && pulsar install`. From this version on, `pulsar update` does all of that.
2. Then run `/pulsar:init` in each project. It writes the version that the project needs.

**Added**

- The page shows, at the top of each project, its computers and the version of pulsar on each, also when there is only one.
- When a computer is older than the newest release, or than another computer of the project, the page names it and the command to run there. The page cannot run it.
- `pulsar update`: the newest plugin, then its runner.

**Changed**

- A computer that is older than the project needs starts no session there, also in a run that goes on already. Before, only the start of a run looked at this. It tries again later, so a restless run goes on after the update.

**Fixed**

- The limit of memory of 0.3.19 reached only timer files that changed for another reason. Now each sync brings an older timer file up to date.

## 0.3.19 (2026-12-24)

Your team is yours: who works on your computer, and with which texts, does not come from a repository any more.

**Do this after the update**

1. Update the plugin and run `pulsar install` on each computer. The team goes over by itself at the next start: the same agents, times, models and limits. One line says so.
2. Run `pulsar accept` in a terminal on each computer when that line names texts. You had changed a text of pulsar in the repository, or had an agent or a method of your own there, and nobody was ever asked about those. It shows each text and asks. Until your yes pulsar's own text runs, and an agent that has only its own text does not start.
3. When everybody who runs pulsar in a repository has this version, run `pulsar setup clean` there. It opens a pull request that takes pulsar's old files out. Until its merge they stay, and only older versions read them. It shows what goes out and asks you, so run it in a terminal.
4. A computer with an older version does not protect `notes/` and `STANDARDS.md`: its agents can change them in a pull request. So write these files when every computer has 0.3.19, or name them in `[protect] paths` before.

**Changed**

- Who works on your computer is your own choice, like a shell configuration. The agents, constellations, methods, the guard and the texts come from the program. Your own are in `~/.config/pulsar/agents/`, `constellations/` and `methods/`, or in `~/.config/pulsar/<repo>/` for one project. A repository's are never used, so nobody changes your agents with a merge.
- `pulsar accept` asks only about the settings that a project shares: setup, checks, sandbox, trust, protected files, merge and review rules, limits, and now the time zone, because it moves each start.
- The setup writes three files in a repository, and no hook in `.claude/settings.json`.
- The times of the constellations and longer sessions for slow checks go into your own file, not into the repository.

**Added**

- `notes/<agent>.md` in a repository: what a project adds for one agent. It is text and changes no right. What your project had written into an agent's file becomes such a note after your yes: the pull request of `pulsar setup clean` offers it, and your own copy is used until the merge.
- `STANDARDS.md` in a repository, optional: what good is here, in 10 lines at most. The planner and the reviewer judge with it. Only a person changes it.
- `pulsar team save <file>` and `pulsar team take <file>`: your agents, teams and methods for a colleague. Taking one shows all of it and asks you. One that has a time on your computer is taken switched off. It comes from a file only, never from an address.
- `pulsar setup clean`.

- A constellation can have lines: after the planner, only the line with a ready task runs. `[branches]` in its file says which. A label on the issue says which line takes it, and you can change that on the page: tap a line in the map, and it shows its tasks. A constellation without them works as before.

- Research. `dream-team` is the constellation of a new setup: the planner gives clear tasks to the builder, and open questions to the new `scientist`. The issue is its notebook, and the rule for yes and no stands there before the numbers. `reviewer-2` then tries to break the result. No experiment merges by itself. `research-lab` has this line alone, and `dev-squad` the builder's.
- `max_tries` of an agent: how many tries on one question may fail before you are asked. 3 when nothing is set.

**Fixed**

- A command that takes all the memory no longer ends the whole run. A run gets at most 80% of the computer's memory, and only the command that is too large is ended.

**New names**

- `nightly-dev` and `dev-cycle` are `dev-squad`, `hotfix` is `bug-squad`, `midday-triage` is `task-radar`, `weekly-upkeep` is `code-gardeners`. An old name goes on working in commands, in your settings file and on the page. A team that you have under an old name keeps it.
- You have the new constellations too, switched off. `pulsar constellation back dream-team` or the page starts with them.

**Gone**

- Comparing and accepting the repository's copies of pulsar's texts, and `SHOW.md`: write in `notes/builder.md` what deserves a picture.

**Not tried for real:** no session has run `scientist` or `reviewer-2` yet. Their limits on experiments are guidance in a text, not a lock.

## 0.3.18 (2026-12-24)

Long jobs on other computers and in containers, and a runner in parts that a person can read.

**Do this after the update**

1. Run `pulsar install` on each computer. With a control page, its files must be new too.
2. Do you want long jobs? Read `docs/jobs.md`, then run `pulsar place add`. Without that, no job can start.

**Added**

- Long jobs. An agent can start a long command, such as a training run, and end its session. It runs on this computer, on another computer over SSH, or on a Slurm cluster. The runner watches it without tokens, brings the results back, and puts the issue back into the queue. `docs/jobs.md` is the chapter for you.
- `pulsar place add` connects a place, in your terminal. Nothing changes before you do that. Only your own files name a place, its images, its data and its limits. No repository can.
- Each job runs in a closed box: `bwrap`, Docker, Podman or Apptainer. It has no network, no home folder and no login. A place takes no job before a test showed what its box holds back. `docs/safety.md` says what a box does not hold.
- The issue of a public repository gets the state, the time and the job's id only. Agents, issues and the page read a nickname. The names of the computer, the user, the account and the folders are taken out of each text.
- The page shows the jobs and the places of all your computers, under "Work". Without a place and a job, nothing is new there.
- "Stop" at a job asks once, then ends it. It needs no agent, and works in a pause.
- "Ask about it" at a job: an agent reads its log and answers on the page. It can end the job only when your own message asks for that.

**Changed**

- The runner is in parts that a person can read. `bin/pulsar` had 5,800 lines and has 260, and the setup program had 1,600 and has 180. Each subject has its own module. What stood in two places stands in one. Commands, files, timers and state stay as they were.
- The guard of a session starts faster.
- "Restless" and "Stop after this session" are two things on the page. Restless off: the agents of this round finish, then no new round starts. Stop: the run ends after the present session, and Restless goes off with it.
- The card shows the end that is planned, with "Undo". Until the run has ended, "Undo" or the Restless switch lets it go on to its old end time. When it is too late, the page says so.
- In a terminal: `pulsar stop <constellation>`, with `--round` or `--undo`. `pulsar status` shows what runs and the planned end.
- Page and computer can have different versions. An older computer gets only the stop after the session, and its card has no "Undo". An older page shows each planned end as "Stops after this session".
- `pulsar install` starts the new runner once before it uses it. When that one does not start, the old one stays, and the command says why.
- The page has a footer: whose sign-in it is, "Lock" and "Forget this device", then the links. It stands at the bottom of short pages too.

**Fixed**

- `pulsar doctor` and `pulsar setup` compare the installed runner also by Python's cache files. A changed one was not seen.
- Pulsar took each pull request of the agents for one that somebody who is not trusted had changed. The reviewer did not see its title and text, and the page refused an answer to it. Pulsar counts only the changes of the title and the text now.
- After a stop on the page, the Restless switch was blocked until the session ended.
- `pulsar verify` said FAIL for the two lines of the GitHub login while the repository was paused. It tests them now, also in a pause. A pause still stops each write to GitHub.
- `pulsar page` did not start with Python 3.11, because of one line in the sign-in.
- On a narrow phone, the title "Milestones" broke in the middle of the word.

**Not tried for real:** SSH and Slurm ran against stand-ins. Podman and Apptainer were never run.

## 0.3.17 (2026-12-24)

A security release. The whole plugin was audited, and most problems found are fixed. `docs/safety.md` says what holds the agents, and what does not.

**Do this after the update**

1. Update Claude Code to 2.1.314 or newer. No session starts with an older one.
2. Update the plugin and run `pulsar install` on each computer. With a control page, run `pulsar page` there once too, so that its timer gets a time limit. The page still works with a computer that has 0.3.16.
3. Then run `/pulsar:init` in each repository: the guard, the agents' texts and the owner's workflow are new.
4. Look at `[environment] setup`. It now runs in a sandbox, and writes in the working copy and its cache only. `setup_writes` opens more folders. `setup_sandbox = false` switches the sandbox off.
5. Does an agent need a hook, an MCP server or a variable from the repository's `.claude/` or `.mcp.json`? These do not work in agent sessions any more. Name the command in the agent's instructions instead. Your own sessions stay as they are.
6. Does an organization own the repository? Name yourself in `[trust] control`, else the requests of your page are refused.
7. Does a bot change your default branch, such as a merge queue? Name it in `[trust] bots`, else pulsar pauses.
8. Look at the open pull requests of the agents. One that changes a `CLAUDE.md`, an `AGENTS.md`, a `.claude/` folder or azimuth's `tickets/README.md` is refused now: these files are yours.

**Changed**

- Settings that somebody else merged start nothing on your computer until you run `pulsar accept`. That covers the setup command, the sandbox, trust, the guard, the merge rules, and the agents and times of each constellation.
- An agent session takes no settings from the repository. Pulsar brings its guard itself, from the commit that you accepted. The prompt names the project's `CLAUDE.md` files and skills.
- Pulsar pauses when any program changed your default branch, not only the agents' app. A pause that pulsar set itself ends in a terminal only, with `pulsar resume`.
- The owner's workflow passes the owner alone, or `[trust] control` in an organization. Each other pull request, also Dependabot's, waits for `pulsar approve`.
- A person who can push, but whom you do not trust, is a stranger to the agents.
- A killed session, a single agent and an interview count for the budget.
- New repositories start with `deny_read = ["~"]`.

**Fixed: what a session could do**

- Code that the reviewer ran could approve a pull request. A `verdict` and a `merge` count only when the reviewer typed the command itself, for a commit that it names.
- `deny_read` held shell commands only, and `allowed_domains` was no hard limit. Both hold now.
- A session had web tools, cloud schedules and messages to your other sessions. It has a fixed list of tools, and its subagents work in the same copy.
- A session could change instruction files in lower folders and files in `.git`, or commit in another person's name. That is refused.
- Links, other letter cases and merge commits got around protected files.
- Secrets in your terminal's variables went along into a session. They stay out.
- The setup command saw your keys and logins. In its sandbox it does not.

**Fixed: what strangers could do**

- An issue, a review or a comment that a stranger changed still counted as its author's. An issue now counts as the stranger's, and the others are left out.
- Some commands showed a stranger's words to an agent: `gh issue view -R`, `gh api`, the titles of CI runs. They are refused, or shown without these words.
- A stranger's comment could put a blocked issue back into the queue.
- Everybody who can push could post the review status that counts. Now the agents' app and you can.

**Fixed: setup and update**

- `pulsar setup` ran the guard that lay in the repository. It runs its own, and a foreign guard stops it.
- The plan shows the settings and agents that are there already, and the SHA-256 of the runner. Your yes counts for that plan only.
- Setup, update and `pulsar verify` could write through a link of the repository. They do not.
- `install.sh` takes the newest release, and checks its digest file when there is one.

**Fixed: the control page**

- An answer could go to a question that changed after you read it. It is refused.
- Your computer notices a page state that it did not write, replaces it and tells you.
- A broken request, or a result that could not be saved, held up the requests after it, also a pause.
- An interview could pull a file into its prompt with `@`, and read an old copy of the repository.
- What the page writes under your name on GitHub calls no person and no bot.

**Fixed: reliability**

- A question to GitHub with no answer could hold pulsar for ever. It has a time limit.
- A pause stops everything that costs or writes, also in the middle of a setup. With a wrong name, `pulsar pause` fails.
- Two agents on one computer could take the same issue one after the other.
- One damaged file of a routine stopped all of them.

**New**

- `pulsar accept`: shows settings that somebody else changed, and lets this computer use them.
- `pulsar unblock`: puts each blocked issue whose blockers are closed back into the queue.
- `pulsar runs`: the CI's runs of a branch, and with `--log <id>` what failed in one.
- `[trust] control`: who may drive pulsar from a control page. The names in `[trust] people` only give work and answers. An entry can be `login:id`.
- The page lists the last requests, and marks those from other devices. `pulsar status` shows the computer's own list.
- `pulsar doctor` finds more: workflows that may write, a guard that is not pulsar's, a missing second approval, an app on all repositories, and old pulsar files.
- `pulsar verify --login` also tests four limits of the sandbox in a real session.
- Once a day, the live page is compared with the installed one.
- README: how to uninstall.

## 0.3.16 (2026-12-23)

**Changed**

- The page writes each part of a constellation's name with a capital letter: "Nightly-Dev". Files and commands keep the small letters.
- "Now" fills the width with columns of two and one constellations. When they do not all fit, the sky goes on to the right: slide it. A phone shows five at once.
- "Skies are clear", with a moon, when nothing waits for you.

## 0.3.15 (2026-12-23)

**Fixed**

- An answered question stays answered. Before, a note that the planner left on the issue later came back to the page as the same question. Only a new question of an agent opens it again.
- The page forgets the text of an answer when it is sent, so an old answer does not stand in the next question.

## 0.3.14 (2026-12-23)

**Changed**

- "Edit" on the page is the one place where constellations change. It has "New", "Change", "Remove" and "Bring back", so the constellations themselves show less. Nothing goes out before "Save" at the bottom.
- Each screen inside another one has an arrow back, before its title.
- The title counts in digits: "Your call on 4 things".
- The two "New" buttons are orange.
- The report is a list that opens. Each constellation is one line with what it shipped. A tap shows its results, and a tap on a result shows the text, the picture and your questions.
- "Change" gives a constellation other agents, another order or another time, on one computer. One that starts by hand can get a time. In a terminal: `pulsar constellation agents`.

## 0.3.13 (2026-12-23)

**Added**

- `/pulsar:agent` defines a new kind of agent, by a short interview. `pulsar agent <file>` says what is wrong with an agent's file before it is merged.
- The page makes and removes constellations. "New" puts the agents of the project in an order, with a name and a time. "Remove" asks first, and one of the repository can come back. Both hold for one computer, and change no file of the repository. In a terminal: `pulsar constellation add`, `remove` and `back`.

## 0.3.12 (2026-12-23)

**Changed**

- The order of the milestones is locked. "Change order" shows the arrows, and the page asks before it saves.

## 0.3.11 (2026-12-23)

**Fixed**

- The sign-in takes clicks again. Since 0.3.9 the layer with the stars lay over the form.
- The tests now click with a mouse at the place on the screen, and look on each page for a control that something covers.

## 0.3.10 (2026-12-23)

**Changed**

- The sign-in says what the browser keeps, and how to delete it. The page has no cookies and no tracking.

## 0.3.9 (2026-12-23)

Only you close a milestone. Update the repository's files with `/pulsar:init`: the old planner still closes them.

**Changed**

- A finished milestone stays open, because work can come back to it. The guard refuses an agent that closes one. The page has a button "Close it".
- When you close or delete a milestone, its open issues go to `Issueless`. The runner does that now, not the planner. It also makes `Issueless` again when somebody deleted it.
- The sign-in form stands in the middle of the window, on each size of screen.

## 0.3.8 (2026-12-23)

**Changed**

- The sign-in says each step: where to run `pulsar page`, what to scan, and how to save the page as an app. The link to GitHub is a button at the bottom, with the stars and forks.

## 0.3.7 (2026-12-23)

**Changed**

- Milestones have a ranking. You change it on the page "Work" with two arrows, and several can share one number. The agents follow it. Without a rank, they go by due date as before.
- A restless run can go for something else: the most merges, even progress on all milestones, or what the agents choose. In a terminal: `--prefer "*fast"`, `"*even"` or `"*any"`.
- To sign in on a computer, type `here` under the code in the terminal, and the page opens there. The field for a link is gone.
- The page links to pulsar on GitHub, and its column is half as wide again in a wide window.
- "Restless" has a row of its own under each constellation.
- You choose its end in a calendar, not a number of hours. A request that comes late still ends at that time.
- The sign of "Restless" is one light that runs through the whole ∞.

## 0.3.6 (2026-12-23)

The control page waits for nobody, and each constellation starts by itself.

**Fixed**

- After "OK" on a merge, the page goes to the next question at once. Before, it asked for the same merge until the computer had seen it.
- No message stays on top after an answer. A bar shows only while "Undo" is possible.
- The models are those that your login has now, each with its version. Claude Code tells them, at no cost. Before, pulsar had a fixed list with names such as "Opus".
- Two constellations that use the same agent take turns. Before, the second one skipped that agent without a word on the page.

**Changed**

- The sign-in says what pulsar is, with the pulsar behind it.
- Each constellation has "Run once" and a "Restless" switch, also one without a loop. "Stop after this session" is red.

## 0.3.5 (2026-12-23)

The builder's two methods, after a comparison with [Google's Elephant-Goldfish Model](https://github.com/google/elephant-goldfish-model). Run `/pulsar:init` for the new texts.

**Fixed**

- The builder reviews its whole change. Both methods used a plain diff, which leaves out new files and all that is already committed.
- The brief of `elephant-goldfish` goes on the issue. Before, it was lost with a session that was cut for good.

**Changed**

- The goldfish that checks a brief first says what it understood, so a clear brief for the wrong change shows. It also names a test that would pass although the change is wrong.
- The builder checks a finding in the code before it obeys it. When the finding is wrong, it writes down why, with file and line. That holds for a review of its pull request too, and the reviewer then checks the point again.

## 0.3.4 (2026-12-23)

**Security**: smaller gaps, from the list in [docs/safety.md](docs/safety.md). Update the runner, then run `/pulsar:init` for the new guard.

- When the text of a milestone changes while an agent works, pulsar keeps the old text and tells you. GitHub does not say who did it, so pulsar puts nothing back. A change that you make with pulsar on that computer is not told.
- Pulsar closes a milestone that the agents' app made.
- The planner cannot delete a milestone, or send a new text from a file while it closes one.
- An agent cannot list pull requests with `gh`, or read one from a fork. `pulsar pulls` lists them.
- The question about your merge names each deleted test file and a changed CI.
- The GitHub token of a session ends with the session, not up to an hour later.

## 0.3.3 (2026-12-23)

- In a terminal, pulsar's lines have color: a green `[PASS]`, a red `[FAIL]`, and the details indented below. Commands and addresses stand out.
- `pulsar page` asks for a nickname of the device. The token on GitHub gets the name `pulsar-page-<nickname>`, so you know which one to delete.
- Pipes, logs and agent sessions get the same plain text as before. `NO_COLOR=1` turns the color off.

## 0.3.2 (2026-12-23)

**The control page**

- A password of 12 characters or more takes the place of the PIN. Your present PIN still opens your sign-in; scan a new code to choose a password.
- The page takes no token by hand any more. It takes only the encrypted sign-in from `pulsar page`.
- The page and the README say why the page is safe.

**Security**, after an audit. Update the runner, then run `/pulsar:init` for the new guard.

- Each session has a temp folder of its own. Before, all sessions of Claude Code shared one with yours, so an agent could read or delete your files there.
- A comment of yours that somebody else changed is no answer any more. GitHub lets the agents' login change it, and goes on to name you.
- No session reads the file with the coding agent's login, also when `deny_read` is empty.
- Agents cannot change anything in `.claude/`, or `.mcp.json`: hooks, skills and agents that later sessions start.
- `pulsar doctor` fails when GitHub lets each workflow write code and nothing protects your default branch.
- Update parallax to 0.1.11 too: its hook ran git outside the sandbox.

## 0.3.1 (2026-12-23)

- `pulsar page` accepts a state repository whose files were all deleted. Before, it took the empty repository for somebody else's.

## 0.3.0 (2026-12-23)

- **Several computers work on one repository together**, and none takes what another has.
  - The runner holds a lock for each task, each pull request under review and the planning round.
  - A computer that stops loses its locks after 30 minutes. Its session then sends nothing more.
  - `pulsar doctor` takes one lock and frees it, to see that GitHub allows it.
  - A second computer needs its own key of the same app: `pulsar app` says how.
- **The page shows the agents of each computer under its name**, with their own switches. "Pause" at the top is for all of them.
  - `pulsar page` asks for that name, and `--name` changes it. `pulsar page --take-over` is gone.
  - A computer with 0.2 can work beside one with 0.3. Update the control page before the runner.
- **An update no longer reaches the sessions of a pass that is running.** 0.2.0 has this fault: stop a restless run before you update from it, and start it again after.

**Removed**

- **Personal tokens for the agents** (`pulsar tokens`). The agents act as their GitHub App, or do not start. `pulsar app` makes it.
- `pulsar app --by-hand` and `--save`. A second computer takes its key with `pulsar app --key <file>`.
- `pulsar enable` and `disable`. Use `pulsar set <constellation>.enabled on` or `off`. What is off stays off.
- `pulsar add` and `remove`. An agent comes from a file in `.skills/pulsar/`. The next sync removes a routine without one, and keeps its text as `<id>.removed`.
- The special treatment of files from before 0.1.10. A missing `[review] scope` now means `agents`.
- The `morning-report` constellation and its `reporter`: the control page has the report. A repository that has them keeps them.
- `pulsar setup facts`, `pulsar setup status --json` and `--allow`. One yes covers the whole plan.
- The setup answers `identity` and `method`, and `false` for a constellation. An empty schedule makes one that runs by hand only.

## 0.2.0 (2026-12-23)

**Removed**

- The old page with its sheet, and the notices on the phone (`[report] sheet`, `[notify] push`). `pulsar page` takes their place, and GitHub's app tells you of a question. Delete the two settings: `pulsar doctor` names them.
- Questions in your own sessions. `pulsar set questions on` turns them on, on one computer. Agent sessions keep each refusal.

**The control page**

- See what needs you, answer it, steer the agents, and make a milestone in a short interview. Everybody uses one page, <https://lucazzola-pulsar.github.io>. [docs/control-page.md](docs/control-page.md) says how.
- `pulsar page` connects this computer, and signs your phone in with a QR code. It makes one private repository, `pulsar-state`, after your yes. All your repositories share it.
- No request merges into your default branch. The page opens the pull request on GitHub, and you merge it there.
- The report has one item for each task of the last 24 hours. No model writes it, so it costs nothing. You can ask about an item.
- `pulsar show`: an agent shows you a picture, a video or a chart. `.skills/pulsar/SHOW.md` is yours, and says which results deserve one.
- `pulsar ask`: an agent's only way to ask you. The question has its context and the effect of each answer. The planner takes your answer in a few minutes.
- The page says what does not run, and why.

**Safety**

- **No session can write code on GitHub.** `pulsar push`, `pull`, `verdict`, `merge` and `drop` ask the runner, which checks the request and does it. A `git push` of an agent is refused, with the command to use.
- **A private repository on GitHub's free plan works.** `pulsar doctor` says for each branch which lock holds it.
- When the agents' app itself changed the default branch, pulsar pauses and tells you.
- A guard that breaks, is gone, or never ends stops the call of an agent.
- Each session has its own package caches, and never writes in yours.
- A session does not start when a settings file sends it to API billing.
- More rules are held by software. A queued issue needs "Context", "Acceptance checks" and a milestone. A session leaves a record on each task. A text with an `@` mention is refused.

**Setup and settings**

- One command installs all, with no plugin: `install.sh`. The setup makes the agents' app with two buttons, waits for your merge, and offers the page.
- `pulsar available` tells which coding agents and timers are ready here. `pulsar set <constellation>.<agent>.harness` chooses one. [docs/connectors.md](docs/connectors.md) says how to connect another.
- `pulsar stop <constellation>` ends a run after its present session.
- `pulsar set` refuses a model or an effort that the coding agent does not have.
- `pulsar milestone` wants two more lines: `Short:`, a name of 6 words at most, and `Plain:`, one sentence.

**Changed**

- Pulsar approves its pull request into your branch itself. Each part of it must be approved, no protected file may differ, and no check may have failed. Else the page says why, and you run `pulsar approve`.
- The reviewer approves your own pull requests with `[review] scope = "all"`, and you merge them.
- A builder writes a line `For the person: <one plain sentence>` in each pull request.

**Fixed**

- No stop is silent. A failed sync, a crash, and a run that ended with the computer are shown.
- A fault of one repository no longer stops the page for the others. A request reaches a computer that slept.
- An update during a run no longer breaks it: a session keeps the version that it started with.
- After sleep, a session gets a new GitHub token in seconds, not in up to 45 minutes.
- Two repositories with one name and two owners work side by side. The second is `<owner>-<name>` here.
- Pulsar could take unsaved work for saved, when a file changed in the same moment as git's list of files.
- The guard no longer asks about text that does not run, such as a commit message.

**The update needs**

- `pulsar install` **on each computer** that runs the agents. A computer with the old runner stops at its next start after the update is merged.
- The new files that `/pulsar:init` offers: `hooks/guard.py`, the hook line in `.claude/settings.json`, `PROTOCOL.md`, `RULES.md`, `RECORD.md`, `WRITING.md`, and the agents. With the old texts, an agent is refused once and told the new way.
- `pulsar page` on each computer that should serve the page. Without it, everything goes on as before.

## 0.1.12 (2026-12-22)

A session can no longer reach outside its sandbox through files that the runner trusts.

**Fixed**

- The runner ran git in folders that a session wrote. A setting in such a folder could start a command as you, outside the sandbox. Now git takes no configuration from there.
- An agent's pull request could go into the default branch, get `pulsar/review` and merge.
  - A pull request must name the constellation's target as its base, in the command.
  - The status and the merge are refused for an agent's pull request with another base.
  - The reviewer no longer merges a person's pull request into the default branch, also with `[review] scope = "all"`. It still posts the status, and you merge.
- A cut session trusted its old working copy. It goes on only when its protected files are as they were, and as the default branch has them. If not, a new session starts, and the run says why.
- A report that is a link is not read. A link could put the text of another file in the run's summary.
- `pulsar run <agent>` and `pulsar review` give the session the target branch of its constellation.

**The update needs**

- `pulsar install`, on each computer. It holds from the next session on.
- `/pulsar:init` in each repository, for the same git fix in `.skills/pulsar/hooks/guard.py`.
- A session that was cut before the update starts anew. What it pushed is kept.

## 0.1.11 (2026-12-22)

Setup is a program now, and asks for one yes.

**New**

- `pulsar setup` finds the values, shows one plan, and does it after your yes. Before, a model followed a text of 187 lines, with nine interview questions and about eight more on the way.
  - `facts` prints what it found, as JSON, and changes nothing. `plan` checks the answers and prints the exact changes. `apply` does them. `status` measures every gate.
  - A step counts as done only when its check passes. A setup that stops goes on with `pulsar setup apply`. A second run changes nothing.
  - An unknown key, a wrong schedule, a missing program, or a folder of tools or keys opened to the sandbox is refused, with the fix.
  - `CLAUDE.md` and `.claude/settings.json` get pulsar's part. Everything else in them stays.
  - What reaches GitHub needs its name in `--allow`: `labels`, `push`, `pr`, `protect`. In a Claude session, a hook of the plugin shows you the plan and asks.
- Branch protection keeps the settings that were there, and comes after you merge the setup. You need no `pulsar approve` for that pull request.

**Changed**

- `/pulsar:milestone` interviews until no decision is open. The next question comes from your last answer. It looks up the facts itself, and still asks one question in each message.
- `pulsar sync` makes the first timers of a repository only when every gate of the setup passed on this computer. An install with timers here, or with files from before 0.1.11, goes on as it was. A second computer runs `pulsar setup` once.
- The home folder is hidden from the sandbox on private repositories too, in a new setup.
- Setup makes no page for the phone. A replacement comes later. A page that exists goes on working.
- `pulsar doctor` reads the GitHub address as you wrote it, also when your git config rewrites it.

**The update needs**

- `pulsar install`. Nothing changes in your repository's files but the version and one comment.

## 0.1.10 (2026-12-22)

Software now holds what only text held before: who wrote a text, what a pull request shows, how much a session takes.

**New**

- `pulsar milestone create|edit <file>` writes a milestone. It refuses one with no outcome, no "Done when" or no scope, and names each gap. The due date goes out at noon, so GitHub keeps the day.
- `pulsar verify` ends with a real, short session that tests the GitHub login inside the sandbox: `gh` reads the repository, and `git` may push (a dry run). `pulsar verify --login` runs that test alone. `pulsar doctor` starts no session and says that the login is not tested. Faults like the one of 0.1.2 to 0.1.8 now show before a run.
- `pulsar set <setting> <value>` changes a setting on your machine only, with no pull request. It is kept in `~/.config/pulsar/<repo>.toml`.
  - `nightly.enabled off` stops the timer of a constellation, and `nightly.schedule "Tue 03:00"` moves it.
  - `nightly.builder.model opus` changes an agent in that constellation only, and `builder.model opus` in all of them. The more exact one wins.
  - A changed agent holds from the next session, also in a restless run that is going on. A changed schedule holds at once.
  - An agent has `model`, `effort`, `method`, `max_minutes` and `max_tasks`. A constellation has `schedule`, `enabled`, `max_rounds`, `runs` and `prefer`.
  - The repository's values stay the defaults, and nothing is moved for you.
  - A safety rule cannot be set there: review, protected paths, the sandbox and the trusted people stay in the repository. A wrong value is refused, and nothing changes.
  - `--json` gives one JSON object and an exit code, for another program.
- `pulsar status` shows the settings in use, and each setting that waits in an open pull request. A setting on a branch does nothing until the merge.
- With `[notify] push`, you get a notification when a run is blocked in its first pass, such as by a login that fails.
- `/pulsar:milestone` asks one short question in each message, with a recommended answer. It uses the question dialog when the session has it. Before, it sent every question at once.
- `pulsar record <n>` posts an agent's comment from its fields, with the header line.
- Software counts the words of what you read: 20 in a sentence, three sentences in a paragraph. Code, tables, links and quotes are left alone.
  - An agent's pull request, question or report that breaks it is sent back with the sentences to split, twice at most.
  - In your own session, while a pulsar skill is in use, a long answer is sent back once, never twice. More than one question in a message counts too.
- The hook `session-guard` also holds these rules. Each refusal says how to do it right.
  - A pull request of an agent has the section "Before and after", or a line `No effect claimed: <why>`.
  - A `code` session takes at most `max_tasks` issues.
  - Each subagent names its model, and gets no more effort than the session.
  - Without the agents' app, a comment has the header line. Without the line it would read as yours.
- `[limits]` guards the disk. No session starts with less than `free_gb` free (5 by default). Below half of that, a running session may only look, delete, commit and push. `run_gb` limits what one run holds; it is off by default.
- When a run ends, its folders over 200 MB that git ignores are deleted, such as `.venv`. Files that are not committed stay, and so does a copy with work that is not pushed.

**Fixed**

- A stranger can no longer answer for you. On a public repository, the planner took any comment without an agent's header line as your answer. Now GitHub's own data says who wrote a text, never the text itself.
  - Trusted are you, the agents' app, and the logins in the new setting `[trust] people`. When an organization owns the repository, name yourself there: until then the agents take nobody's issues.
  - `pulsar issue <n>` shows an issue or a pull request with the text of trusted people only, and says whether you answered. `pulsar issues` and `pulsar pulls` list the open ones.
  - A new hook of the runner, `session-guard`, refuses an agent that queues or claims a stranger's issue, or that reads raw comments. When the author cannot be read, it refuses too.
  - An issue assigned to a person is that person's: the agents leave it.
- A pull request from a fork is never an agent's, whatever its branch is called. Before, a fork with a branch under `agents/pulsar/` passed for one, and the reviewer would have run its code. With the agents' app, the app must also have opened it. The hook refuses to fetch, review or merge a fork's pull request, and `pulsar review <pr>` refuses it too.
- A session that waits for a background subagent is no longer stopped after 10 minutes. Claude Code stopped it, and pulsar recorded `success` for unfinished work. The session's own `max_minutes` still ends it. When Claude Code stops one all the same, the run is recorded as `cut`, and the next run of that agent goes on with it.
- `pulsar doctor` checks which app `pulsar/review` must come from. A branch protection that names the wrong app, such as GitHub Actions, makes GitHub refuse every merge (HTTP 405), and doctor compared only the status's name. It now prints the command that corrects it. On the default branch any source is right, because your workflow, `pulsar approve` and the reviewer all post there. `/pulsar:init` sets both.
- An approved pull request that GitHub did not merge is no longer lost. After each run the runner merges it, with no model.
  - It takes only an agent's pull request into the constellation's own collection branch. The reviewer's own approval must be on the present head, and every check must have passed.
  - It names that head to GitHub, so a push in between stops the merge.
  - It leaves what `[merge]` keeps for you, and never merges into the default branch.

**The update needs**

- `pulsar install`, then `/pulsar:init` for the agents' new texts and `[trust]`. The hook works at once, also with the older texts: its refusals say which command to use. An agent may lose a call or two to them until its texts are updated.
- With the agents' app: a pull request that the agents opened before the app existed counts as yours. Merge it or close it yourself.
- Run `pulsar doctor`. When it fails the source of `pulsar/review`, run the command it prints.

## 0.1.9 (2026-12-22)

The agents can use their GitHub App again, and their login is better kept.

**Fixed**

- An agent that acts as the GitHub App can log in. In 0.1.2 to 0.1.8 every such session ended `blocked`: "`gh` has no GitHub login". A permission rule kept the file tools off the login, and Claude Code applies such a rule to the Bash sandbox too, so `gh` could not read it either.
- The login is no longer inside the working copy. It is in a folder beside it, so a search through the files cannot show it and a commit cannot take it.
- A hook of the runner (`login-guard`) now keeps the login from the file tools and from a command that names it. In the runner's state, a file tool reaches its own session's working copy only. A fault in the hook refuses the call.

Run `pulsar install` to get the fix. Nothing changes in your repository's files.

## 0.1.8 (2026-12-22)

The Claude account of the agents, chosen once for each repository.

**Fixed**

- The Claude account of the agents is chosen, not taken from the last session that synced. A timer used to take `CLAUDE_CONFIG_DIR` from whatever session or terminal ran `sync`, and a session opened in the repository on another account moved every timer to it. Now each repository has one account, `~/.claude` by default. `pulsar account <folder>` sets another (such as `~/.claude-personal`), and every session of the repository uses it: the timers, `pulsar run`, `review`, `verify`, the page's sheet and the notifications. A sync from another account only notes it. A repository whose timers already named an account keeps it.
- `pulsar doctor` checks that the agents' account is logged in. `/pulsar:init` asks which account the agents use, and says when this session's account is another.

## 0.1.7 (2026-12-21)

What the first repository found while it moved to the agents' GitHub App, and checks that take longer than a few minutes.

**Fixed**

- `pulsar install` says that the runner is already the newest when it is. It used to tell you to update the plugin as well.
- A check that takes longer than 2 minutes now finishes. Claude Code stops a shell command after 2 minutes by default and 10 at most, and the runner did not raise that. `[ci] check_minutes` says how long the full checks take; a session may run one command 1.5 times as long, never less than 10 minutes, and its prompt says how long the checks take. `pulsar verify` gives each check an hour, prints how long each one took, and gives the total to write.
- The reviewer waits for CI checks that are still running, every 5 minutes up to `[ci] wait_minutes` (45 by default). Past that it leaves the pull request to the next review session, with no status. Before, a check without a result could send a good pull request back.
- With `[ci] runs_checks = true`, the reviewer takes the CI's result for the head commit and does not run the same checks a second time. When the commit has no CI run, it runs them itself.
- Every way that time stops work reaches you:
  - A session stopped at its `max_minutes` says so, and says whether the checks' time is the cause and what to change.
  - A check stopped by the shell's timeout ends the session as `blocked`, with the minutes and `[ci] check_minutes`. It is not run again, and no code changes for it.
  - A pull request left because its CI was still running gets one comment for each head commit, and a line in the reviewer's summary.
- `/pulsar:init` writes `[ci]` from `pulsar verify`, and, when the checks take more than 10 minutes, proposes the builder's and the reviewer's `max_minutes` and `max_tasks` for that time.
- No comment in the files that pulsar installs is longer than three lines (azimuth's rule D3): the guard's list of the siblings' files, and the head of `pulsar-owner.yml`. Take both in the update.
- `pulsar sync` no longer warns of missing token files when the agents have their GitHub App.
- On a phone, the head of the page `<repo>:Pulsar` follows the light and dark theme. It stayed navy in the light theme. `/pulsar:init` publishes the page again in the update.
- `pulsar doctor` says that `[identity] github_app` is missing on the default branch, and that the line passes once the pull request of `/pulsar:init` merges. `/pulsar:init` names such lines apart from the real faults.

## 0.1.6 (2026-12-21)

**Fixed**

- `pulsar install` in a terminal updates the runner. The command `pulsar` there is the installed copy, so it used to install itself again and still say "installed". It now takes the newest pulsar in Claude Code's plugin cache, and says which version it installed and from where. When the cache has no newer one, it says to update the plugin first.

## 0.1.5 (2026-12-21)

Faults found while the first repository installed its GitHub App.

**Fixed**

- `pulsar app` says which step is missing when the app is not installed on the repository, instead of GitHub's bare 404.
- `pulsar app` and `pulsar tokens` read the remote's URL as written in the repository. A `url.<base>.insteadOf` rule in the git configuration no longer hides the GitHub name.

## 0.1.4 (2026-12-21)

Faults found while the first repository made its GitHub App.

**Fixed**

- The link of `pulsar app` turns the webhook off. Before, GitHub left "Active" ticked and asked for a Webhook URL that the agents do not need.
- The steps of `pulsar app` say where the private key is now: "Credentials", then "Key pairs", then "New key". GitHub moved it from the app's first page.
- The steps are split between the browser and your own terminal, and the link stands alone at the end. They say where pulsar keeps its copy of the key (`~/.config/pulsar/<repo>.app.pem`), that you delete the downloaded file afterwards, and that the app needs no webhook and no client secret.
- `/pulsar:init` and the README give the same facts before you start.

## 0.1.3 (2026-12-21)

**Fixed**

- `/pulsar:init` protects `agents/pulsar/main` after the first sync, in step 8. Before, it tried in step 5, when the branch does not exist yet, and GitHub answered 404. `/pulsar:constellation` offers the same protection for a new collection branch when the agents have their app.
- The guard leaves `docs/parallax/mkdocs.yml` open to agents again: `/parallax:sync` adds each new page to its nav.
- An update offers the agents' app once, with the reason, to a repository that still uses personal tokens.
- `/pulsar:init` checks that `openssl` is on the PATH when the agents use their app.
- The README lists every command, the workflow, the labels and `Issueless` that `init` adds, and its tables fill the page.

## 0.1.2 (2026-12-21)

**New**

- The agents can have a GitHub identity of their own: a GitHub App, made by you in three minutes with `pulsar app`, with no second account. The agents then act as `<app>[bot]`. Each session gets a token of one hour, for this repository alone, with only its role's permissions, renewed while it runs. GitHub itself refuses a builder that posts `pulsar/review` or pushes to `agents/pulsar/main`. Commits carry the agent's name. `/pulsar:init` offers it first; personal tokens stay the fallback. Not run on GitHub yet: tested against a stand-in for its API.
- `pulsar app` prints GitHub's page for a new app, filled in (name, permissions, no webhook, only on your account), and the steps, also for a machine reached over SSH. `pulsar app --save --key <file>` stores the Client ID and the key with mode 600, refuses to run in a Claude session, and tests the key, the installation and a token for each role, one line each.
- `[identity] github_app` in `config.toml` names the app. The owner's workflow then gives no status to a pull request that the app's bot opened or pushed to, whatever its branch. Rule 8, the planner, the builder and the reviewer accept the bot's issues as the agents' own, and no other bot's.
- `pulsar doctor` checks the app, the protection of `agents/pulsar/main`, and that `[identity] github_app` names it.
- No agent session can read `~/.config/pulsar`, with the token files and the app's key. With an app, none reads `~/.config/gh`, the owner's login, either. The guard refuses a command that names `GH_CONFIG_DIR`.
- A run as the app does not start when the owner's git config would send its push over SSH, with the owner's key.
- Each agent session can be told apart on GitHub. Its commits carry `pulsar-<agent> (<constellation> <day> <time>, run <n> of <m>, round <r>)`, and the header line of each comment it writes carries the same words. The run's record keeps them too, so a commit or a comment leads to the run's logs. GitHub gives one login to the whole app, and a token has no name of its own.
- From a review of the app: no agent session reads the token files, the app's key, the runner's state (other sessions' working copies and their tokens), the owner's gh login, `~/.git-credentials` or `~/.ssh`, with a command or with a file tool. The Bash sandbox did not cover the file tools before. With an app, the session gets no SSH agent and no password prompt, and runs need the Bash sandbox. The guard refuses git `credential` and `gh auth login`. A token is never left behind: not by the renewal at the end of a session, nor by a run that systemd stopped. The owner's workflow gives no status to a pull request with a commit of the bot. `doctor` sees `pushInsteadOf` too. A resumed session keeps its GitHub identity in the prompt.
- The page on a wide screen. It was the phone page made wider, with three columns of very different lengths. Now it is laid out as an app. A side bar at the left edge, in the colours of the theme, holds the repository, the theme button, the menu (Today, Work, Agents) and the state of the agents. One area is on screen at a time, under its title and the four figures. Today shows what waits for you beside the report, Work shows milestones, tasks and pull requests in three columns, and a constellation shows its facts beside its flow and the agent's setup. A tap on the open agent closes its setup. The page on a phone keeps its layout; the count of things that wait for you is now a small badge on the Today tab.
- The side bar lists the sections of the area on screen under it, and the constellations under their section. A click goes there.
- A dot before the name of a constellation says its state: green when its timer is on, beating when it is at work now, orange when the agents are paused, hollow when only a person starts it. A constellation whose timer is off says so beside its schedule.
- The facts of a constellation (starts, next start, runs per start, merges into) are short lines with no boxes. They take about half the height.
- Runs shows the last 3 runs, in one column. A button shows up to 8.
- Motion. An area, the sections in the side bar, an agent's setup and the extra runs rise into place when they come on screen, and fade when they leave. A change of theme is soft. Only what the person just changed moves; a reload of the state moves nothing. With "reduce motion" set on the device, nothing moves.
- In a narrow card, the tags of a task or a pull request go under its title. The title no longer breaks inside a word.
- The phone page has a button for the light and the dark theme, in its header, as the website has. Without a choice the page follows the theme of the app or the device. The choice stays on that device. `/pulsar:init` builds the page again with it (step "The page").

**Fixed**

- After `compare.py --stamp`, a file left old was called `yours`, and a later template change made it `changed`. Now the comparison looks in every release. A file left old at the last update is `behind`: named in one line, offered again only when the template changes.
- The setup checks the scope `workflow` of the `gh` login in its first step. GitHub refused the push of `pulsar-owner.yml` at the last step without it. `pulsar doctor` has a line for it.
- `pulsar verify` runs each check command as a run does: a copy of the checkout as it is, the setup, the Bash sandbox of a run. One line per check. `init` runs it before it writes `[sandbox] verified`; a session no longer builds the check by hand.
- `pulsar install` links the command `pulsar` into `~/.local/bin` when that folder is on the PATH. Before, `pulsar approve <pr>` in a terminal said "command not found". When it cannot link, it prints the full path.
- `pulsar publish` says at once that the write takes two or three minutes. It printed nothing for over two minutes, and `init` said "at once".
- `init` shows the person's own steps in one list at the start (done, needed now, needed later), and again at each stop. When something is refused, it says who refused it: GitHub, or pulsar's guard.
- The rule table in `RULES.md` had an empty line, and rule 12 showed as plain text.
- `pulsar doctor` fails a sandbox that opens a folder above a tool folder or a credentials folder, such as `~/.local/share/uv`. A Python that uv installed needs `~/.local/share/uv/python`, and only that.
- `init` fills the files first and installs the guard's hook last, so the guard does not ask for a yes on each file of the setup.
- The runner makes the collection branch only when the default branch has pulsar files of 0.1.1 or later. Before that merge, the agents merge into the default branch as the old files say.
- A session opened in a repository with pulsar says in one line when the timers run an older runner than the plugin.
- `pulsar tokens` gives a link to GitHub's page for each token, filled in with a name (`<repo>-pulsar-agents`, `<repo>-pulsar-review`), an end in 90 days and the permissions, and the steps in order. The user had to find out alone what to make, and where.
- `pulsar tokens --save agents|review` writes a token file from hidden input, with mode 600, and refuses to run in a Claude session, so a token never goes through the chat. Then it asks GitHub whether the token reads the repository, when it ends, and whether it can post a commit status: the token for every role must not, the reviewer's must.
- A missing token for the reviewer alone is a FAIL in `pulsar doctor`, no longer a note: with one token for every role, a builder holds the token the reviewer approves with. `doctor` has one line for each token: whether it works, when it ends, whether it posts a commit status where it must not.
- The page shows when each token ends, in Agents. A token that does not work, or ends within two weeks, waits for you on Today.
- The setup tells a user on a machine with no screen (SSH) how to finish `gh auth refresh`: the device page on another device, and the code from the terminal.
- A command could change what a file-editing tool may not, the guard itself included: the guard reads the text of a command, and a `sed -i` on `guard.py` turned it off for the rest of the session. The runner now gives the Bash sandbox of each session `denyWrite` for every file the guard protects, so the operating system refuses the write. Not run in a real sandbox yet.
- The guard keeps agent sessions from the files of the sibling plugins that decide what passes: azimuth's `azimuth.toml`, `RULES.md`, `tools/` and `.githooks/`, and parallax's `parallax.toml`, `tools/` and `requirements.txt`. The docs, the nav in `mkdocs.yml` and azimuth's ideas stay open to agents. A person's own session is not asked about them.
- An agent session edits no file outside its working copy but the temp folder. A file-editing tool could otherwise change Claude Code's own settings and hooks, for the agents and for the person.
- The README says what holds the agents, and the two ways that stay open while every agent acts as your GitHub user.

## 0.1.1 (2026-12-21)

Faults found when the first repository moved from meridian to azimuth.

**Fixed**

- After `compare.py --stamp`, the next comparison counts from the recorded version. It took every release before, so it asked again about files already decided.
- A timer no longer keeps the whole PATH of the session that made it. It gets the runner's folder, then that PATH without temporary folders, the plugin cache and the session folders of Claude Code. The next `sync` rewrites the units.

**Changed, and needs a step on update**

- The guard binds the agents, not you. A session you start yourself now works as it does without pulsar: your pushes, your merges and the files of `[protect] paths` pass. The guard asks for a yes in two cases only: an edit of one of pulsar's own files, and `pulsar approve`. `PULSAR_HUMAN=1` skips those questions; a session in `bypassPermissions` is refused there. Take the new `hooks/guard.py` in the update to get this.
- In a repository that also has azimuth, update in this order: `pulsar install` from the updated plugin, then `/azimuth:init`, then `/pulsar:init`. The runner comes first because it must know the folder azimuth moves to.

- The agents no longer merge into your default branch. Their branches are now `agents/pulsar/<agent>/<name>` (they were `claude/…`), and their pull requests merge into the collection branch `agents/pulsar/main`. The runner makes that branch, brings your default branch into it at each sync, and keeps one pull request open from it into the default branch. You approve that one (`pulsar approve <pr>`) and merge it, with a merge commit, when you want the default branch up to date. A constellation that names `target` keeps its target. Branches under `claude/` that are still open stay the agents'.
- When your default branch and `agents/pulsar/main` changed the same lines, the sync stops and names the files. Merge the default branch into `agents/pulsar/main` by hand and push; the agents start again after that.
- `[review] scope` says which pull requests the reviewer decides. The new default, `"agents"`, is the agents' own only: yours merge with no review, also during a pause. `.github/workflows/pulsar-owner.yml` posts the status on them. A repository set up before this behaves as `"all"` until `/pulsar:init` asks you; with `"all"` nothing changes.

**New**

- Preferred milestones. `prefer = ["<milestone title>"]` in a constellation file names the milestones it moves first, and `pulsar restless <constellation> --prefer "<title>"` does it for one run. It is a preference, not a rule: repairs and review rounds keep their place, and the agents take other work when those milestones are done or have nothing ready.
- `pulsar approve <pr>` posts your own approval as the status `pulsar/review`, and says that the owner approved. Use it when no reviewer can run: a pause, or an update in progress. No agent session may run it.
- The runner knows its version. A constellation does not start when the repository's pulsar files come from a later version than the runner, and the page says why. `pulsar doctor` has a line for it. `/pulsar:init` or `pulsar install` from the plugin replaces the runner.

## 0.1.0 (2026-12-21)

The first release from the single repository, `LuCazzola/skills`. The version numbers of the three plugins restart here.

**Changed, and needs a step on update**

- Install from the new marketplace: `/plugin marketplace add LuCazzola/skills`, then `/plugin install pulsar@lucazzola`. Remove the plugin installed from the old repository.
- The plugin meridian is now named azimuth. Pulsar reads the rules, the checks and the label names from `.skills/azimuth/azimuth.toml`. In a repository still set up as meridian, run `/azimuth:init` first: it moves the folder. Until then pulsar works as it does without that plugin.
- The phone page has the colours of the site, navy and gold, in a light and a dark form. It follows the device. An installed page keeps its old colours until `/pulsar:init` writes the page again.
- A repository set up before this release updates as before: `/pulsar:init` compares it with every earlier template.

## Before the single repository

These releases came from the plugin's own repository, under the numbers shown.

### 0.1.0 (2026-12-20)

From the first repository that ran pulsar with real timers and restless runs.

**Changed, and needs a decision on update**

- The reviewer merges every pull request it approves, the owner's too. To keep some for yourself, set `[merge] owner_merges` (paths) or `owner_branches` (target branches) in `config.toml`.
- A token per role. `<name>.env` is read by every role and carries no commit-status permission; `<name>.review.env` carries it and is read only by the reviewer. `pulsar tokens` prints the exact names.
- A constellation does not start when its preflight fails: a missing or readable token file, no access to the repository, a tool missing from the PATH. Before, sessions fell back to your full GitHub login.
- Agent sessions start without connectors, and the guard blocks connector tools and direct use of the token. The hook's matcher in `.claude/settings.json` changed.
- A session stops and asks you only for what only you can give. A choice the code or the milestone can settle, the agent settles and records.
- Every pull request that claims an effect shows it before and after (rule 12).
- The milestone `Issueless` holds every open issue no other milestone claims. The planner fills it and closes issues the code has overtaken, each with its evidence.

**New**

- `pulsar doctor`, `pulsar tokens`, `pulsar waiting`, `pulsar review <pr>`.
- `runs = N` in a constellation: N runs at each start.
- `[budget] daily_usd / run_usd` and `[notify] push`, both off by default.
- The work state `blocked`, with meridian 0.2.0 or as a label of that name: a task that waits for another issue. The planner releases it when the other closes.
- A session whose first report line starts `blocked:` ends as `blocked`, and a restless run stops with that reason.
- The planner releases what a cut session left: an issue in progress with no work, an empty branch.
- The page: one entry for each run with a line for each agent; constellations on a timer apart from those started by hand; a restless run with its number and end; pull requests that wait for you or for the reviewer; the day's cost.
- `/pulsar:init` on an installed repository compares, shows and applies only what you accept (`scripts/compare.py`).

**Fixed**

- The guard read the pushed branch from the wrong folder when a command changed folder first.
- A milestone's due date fell on the day before in time zones east of UTC.
- A working copy depended on the cache clone, which the sandbox hides. It now stands alone.
- Two runs that fetched the cache clone at once could fail. The fetch takes a lock and tries again.
- A report was the session's last message, which could be a closing remark. It is now the file `.pulsar-run/report.md`.
- With meridian, init created state labels under pulsar's names beside meridian's.
- A restless run kept the runner it started with after `pulsar install`. It now starts the new one.
- The page showed a pause without saying that it stops merges.
- `environment.setup_roles` and the sandbox's cache folders are explained where they are set.

### 0.0.1

The first version.
