# Changelog

What changed in each release, newest first. `/pulsar:init` reads this file when it updates a repository where pulsar is already installed.

## Unreleased: 0.3.17

A security release. The whole plugin was audited, and each problem found was fixed.

**Do this after the update**

- Update Claude Code to 2.1.314 or newer: an older one lacks locks that pulsar needs, and no session starts with it.
- When an organization owns the repository, name yourself in `[trust] control`. Without it, the requests of your page are refused.
- Look at your open pull requests of the agents. One that changes a `CLAUDE.md`, an `AGENTS.md` or azimuth's `tickets/README.md` is now refused: these files are yours.
- The hooks, MCP servers, variables and permissions of the repository's own `.claude/` and `.mcp.json` do not work in agent sessions any more. Does an agent need a formatter? Name the command in its instructions. Your own sessions stay as they are.
- Update pulsar on each computer. The page also works with a computer that still has 0.3.16: it takes your answers as before.
- With a control page, run `pulsar page` once on each computer: only then the timer gets its time limit.
- Does a bot change your default branch, such as a merge queue? Name it in `[trust] bots`, else pulsar pauses.
- Look at `[environment] setup`. It now runs in a sandbox: it writes in the working copy and its cache only. `setup_writes` opens more folders. `setup_sandbox = false` switches the sandbox off.

**Fixed**

- The reviewer's own code run could approve a pull request. A `verdict` and a `merge` now count only when the reviewer typed the command itself.
- `[sandbox] deny_read` held shell commands only. It now holds the file tools too.
- `allowed_domains` was no hard limit, and a session could open a socket of the computer. Both are closed.
- A session had web tools, cloud schedules and messages to other sessions. It now has a fixed list of tools.
- `[environment] setup` ran with your whole computer. It now has a sandbox, and sees no key and no login.
- Tokens and passwords of your terminal's variables went along into a session. They stay out.
- An issue that a stranger changed still counted as its author's. It now counts as the stranger's.
- The titles of CI runs, which a fork chooses, reached the agents. `pulsar runs` shows them without titles.
- The repository's own settings could start programs outside the sandbox. An agent session takes no settings from the repository now. Pulsar brings its guard itself, and names the project's `CLAUDE.md` files and skills in the prompt.
- A closed milestone that a session opened again was not told. It is.
- A stranger's comment could put a blocked issue back into the queue. The new `pulsar unblock` believes the agents and trusted people only.
- A tool that the guards cannot read, such as `Monitor`, passed them. It is refused.
- The reviewer could follow a `CLAUDE.md` that the change under review brings. Agents cannot change instruction files now, in any folder.
- `gh issue view -R <repo> <n>` and other forms showed a stranger's issue. `gh api` now shows a session only what no stranger writes, and no other repository.
- azimuth's `edit_ticket.py` could copy a stranger's words into a file that the agents trust. The guard checks the author first.
- Reviews and comments on a line that somebody else changed still counted as their author's. They are left out.
- With Git before 2.46, malformed objects in a push were not checked. They are.
- `/pulsar:status` and `/pulsar:milestone` read strangers' issues into your own session. They use `pulsar issues` now.
- An interview from the page could pull a file into its prompt with `@`. It cannot, and it reads no login and no other state of the runner.
- An interview could read an old copy of the repository. It reads the newest default branch.
- A milestone draft is short, and carries no line copied from a file.
- Text from the page that goes out under your name calls no person and no bot.
- Your computer notices a page state that it did not write, replaces it and tells you.
- The sign-in code has 12 characters. A token is tried on every public repository, up to 500.
- A broken request could block the ones after it. It is deleted.
- Settings that somebody else merged started on your computer with no question. Now nothing starts there until you run `pulsar accept`.
- One agent started alone, and `pulsar review`, skipped the checks of a constellation. They pass them.
- The setup's yes could count for another text. It counts for one text and one runner, whose SHA-256 the plan shows.
- The owner's workflow passes the owner alone, or `[trust] control` in an organization. Everybody else's pull request, also Dependabot's, waits for `pulsar approve`.
- The sandbox settings can no longer open folders with keys, tools or start-up files.
- Links, other letter cases and merge commits got around protected files or the review.
- `install.sh` takes the newest release, and checks its digest file.
- Another program could put its own app in place of the agents' app.
- Pulsar's state and keys are closed to other users of the computer.
- Setup and update could write through a link that the repository holds. They refuse it.
- A person who can push, but whom you do not trust, counted as one of yours. They are a stranger now.
- Everybody who can push could post the review status, or open the pull request of the agents' work. Only the agents' app and you count.
- Two agents on one computer could take the same issue one after the other. The second is refused.
- `pulsar pause` with a wrong name said that it paused. It fails now, and names the repositories that are here.
- A pause stops everything that costs or writes, also in the middle of a setup.
- A pause that pulsar set itself ends in a terminal only.
- A killed session, a single agent and an interview count for the budget.
- A damaged note could hide a change of the default branch. It is an alarm now. So is another default branch on GitHub.
- One damaged file of a routine stopped all of them.
- An issue that a stranger ever changed stays a stranger's.
- An agent could write a commit in another person's name. It is not pushed.
- A session that wrote instructions for the coding agent, in any folder, is not resumed.
- `pulsar setup` ran the guard that lay in the repository, whoever wrote it. It runs its own, and a foreign guard stops it.
- The plan of a first setup did not show agents and settings that were there already. It shows them, before your yes.
- A verdict could count for a commit that the reviewer did not read. The reviewer now names the commit by its whole number.
- A protected branch switched off the check for workflows that may write. Now only a required approval does.
- A page state that somebody replaced whole stayed. Your computer writes its own again.
- A session in a terminal went on after the terminal closed. It ends with its runner.
- A hidden folder inside one of `setup_writes` was open to the setup. It stays hidden.
- `pulsar verify` could write through a link in the last commit.
- The setup could change the root `CLAUDE.md`. It cannot change an instruction file that git has.
- The old text of a milestone is kept on your computer when the page or a session changes it.
- A link in place of pulsar's files hid from the plan what it leads to. The setup, `pulsar verify` and each start refuse it now.
- `pulsar verify` ran settings that this computer did not accept. It asks you, and runs nothing without a terminal.
- The times, models and agents of a constellation could change with no question. They count as settings now. What you change on the page or with `pulsar set` needs no second yes.
- The owner's workflow passed a pull request into any branch. It passes those into the default branch only.
- The yes of the setup in Claude Code could cover other commands in the same line. It counts for one command alone.
- Somebody with the page's token could put another request in the place of yours. The page notices it, by a hash.
- Many broken requests could push real ones out of the lists. They cannot.
- An answer could go to a question that changed after you read it. It is refused.
- `pulsar review` could not post its verdict in a pause. It can now, and merges nothing.
- A tag with the name of a branch could stand in for that branch. Pulsar names each branch in full, and its clones have no tags.
- Agents could change a `.claude/` folder, an `AGENTS.md` or a `.mcp.json` in a lower folder. They cannot.
- A question to GitHub or to git with no answer could hold pulsar for ever. Each has a time limit.
- A run of several days went on when GitHub did not say who changed the default branch. It stops before the next session.
- A subagent could be asked to run elsewhere, such as in a cloud session. It works in the same copy only.
- File tools could write into a `.git` folder, and a second working tree could take git's settings from another folder. Both are refused.
- A program left over from a cut session could change git's settings after the session was resumed. It cannot.
- The plan of a setup said "in a sandbox" when a `pulsar-init` branch that was there already switched the sandbox off. It tells it now.
- A guard that could not start let the tool call pass. It stops it.
- A result that could not be saved held up the requests after it, also a pause. It does not.
- A full disk at the end of a session skipped the end of its login. It does not.

**New**

- `pulsar doctor` fails when workflows may write by default, and when the guard is not the one that pulsar ships. It also fails when several people can push and no second approval is asked for, and when the app is installed on all repositories. Setup offers that approval.
- `pulsar unblock`: puts each blocked issue whose blockers are closed back into the queue.
- `pulsar runs`: the CI's runs of a branch, and with `--log <id>` what failed in one.
- `[trust] control`: who may drive pulsar from a control page. The names in `[trust] people` only give work and answers.
- An entry of `[trust]` can be `login:id`. `pulsar doctor` tells you the ids.
- The page lists the last requests, and marks those from other devices. `pulsar status` shows the computer's own list.
- Once a day, the live page is compared with the installed one.
- `pulsar verify --login` also tests four limits of the sandbox in a real session.
- New repositories start with `deny_read = ["~"]`.
- `pulsar doctor` says when the repository's pulsar files are of an older version.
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
