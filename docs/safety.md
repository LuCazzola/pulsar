# What holds the agents, and what does not

The short version: an agent can waste your plan and write a bad change on its own branch. It cannot put code on your branch, and it cannot read your keys.

## The locks

| Lock | It stops |
|---|---|
| The agents' GitHub App | Any write of code by a session. Each session gets a token for this repo and its role, which ends with the session. It reads code, and writes at most issues and comments. GitHub refuses the rest. |
| The two roles of research | `research` pushes its own work branches, and can open no pull request. `challenge` gets a token that writes nothing on GitHub. The runner posts its points, once for each question, and only when the agent typed that command itself. |
| The runner | A push outside the agent's own work branches, a push with a protected file, a merge of a commit that the reviewer did not approve, a decision that the reviewer did not type itself, and every merge into your default branch. |
| A fresh clone for each run | Agents that touch your own checkout. |
| The Bash sandbox | Shell writes outside the working copy, network beyond `allowed_domains`, and every socket of the computer. It hides the app's key, the runner's state, `~/.ssh`, your `gh` login and the login of the coding agent. Each session has a temp folder of its own, and the others are hidden. |
| The setup sandbox | What `[environment] setup` installs: it writes in the working copy and its cache only, and sees no key and no login. It has the whole network. |
| No settings from the repository | A session loads no hook, variable, MCP server or permission that lies in the repository. The runner brings pulsar's own guard to a place where the session cannot write. Without it no session starts. |
| Your own team | A merge that changes who works on your computer. The agents, their models, rights and texts, the constellations and the methods come from the program and from `~/.config/pulsar`. A session can neither read nor write that folder. |
| A fixed list of tools | A session has no web tool, no cloud schedule, no message to other sessions, and no MCP server. A subagent works in the same copy, never in a cloud session. A tool that the guards do not know is refused. |
| Permission rules | The same secrets, for the coding agent's own file tools, which run outside the Bash sandbox. The hook `login-guard` holds `[sandbox] deny_read` for these tools, and no permission rule does. |
| The guard | What a role may not do, and edits of protected files: pulsar's own, all of `.claude/`, each `CLAUDE.md` and `AGENTS.md`, those of azimuth and parallax that decide what passes, and your `[protect] paths`. |
| Your yes on each computer | A changed setup command, sandbox, app or list of trusted people that somebody else merged. Nothing starts there until you run `pulsar accept`. The same holds for the budget, the limits, and the merge and review rules. A run that goes on already keeps the rules that you accepted. |
| Branch protection, where GitHub has it | Everything that would reach your branch without a pull request and the status `pulsar/review`. |

- A private repo on GitHub's free plan has no branch protection. The first two locks hold it. `pulsar doctor` says for each branch which lock holds it.
- Before each start and after each pass, the runner looks whether the agents' app changed your default branch. If it did, pulsar pauses and tells you. So it does for each other program that changed it, but those that you name in `[trust] bots`. After three looks in a row without an answer from GitHub, nothing starts.
- A verdict of the reviewer counts only for a commit that the reviewer's own command named by its whole number.
- A review session decides one pull request, because it ran that one's tests in its copy. The runner refuses a second verdict, and starts a new session, with a new copy, for the next one.
- A task with work on another agent's branch stays that agent's. `git checkout <branch> -- <file>` takes single files from it once its issue is closed and no pull request of it is open. The runner asks GitHub at that moment, and no answer is a no. It takes no lock, and counts as no task.
- Only you give a task to another squad, with `pulsar handover` or in the local app. A session that calls it is refused, and a comment that says it was handed over gives nothing. The pull request of a stranger on the branch of the task stops it.
- That pause ends in a terminal only, with `pulsar resume`. The page and an agent cannot end it.
- When GitHub names another default branch than this computer knows, nothing merges and nothing starts. `pulsar accept` asks you.
- A pause and a spent budget hold everything that costs: runs, single agents and interviews. A pause also holds the merges and statuses of a session that runs now. A spent budget does not. `pulsar review`, which you start yourself, works in your own pause and merges nothing. A session that told no cost counts at the highest cost of its agent in 14 days.
- A session signs its commits as the agents' app. The runner refuses to push one that names somebody else, unless GitHub has that commit already.
- Each commit and each comment of a session names the agent, the constellation, the day, the run and the round.

## A job in its box

A [job](jobs.md) is a command that an agent wrote. It can run on another computer, so the box goes there too.

| Lock | It stops |
|---|---|
| Your files alone | A repository, a merge or an agent that names a place, an image, data, the network or a limit. A file that others can read or write is refused, and so is a setting that pulsar does not know. |
| No way in for a session | A session has no key, address, connection or socket of Docker. It leaves a request, and the runner checks it. |
| One fixed program | Each command to another computer is the same few words. Values go on standard input, quoted. No text of an agent is in a command line outside the box. |
| Fixed options of `ssh` | An unknown computer, a forwarded agent or port, and a question that nobody answers. |
| The box | A job sees its own folder, the data that you named (read-only), the system's programs or its image, and its GPUs. It does not see the home folder, other jobs, logins or the variables of the user. It has no network. A folder that you name for data or programs is refused when it leads to one of these, also through a link. |
| Five limits | A place that lacks a limit on jobs, hours, GPUs, GPU hours a week or disk takes no job. A record of a job that is damaged never makes room: while one lies there, no place takes a job. Each computer counts for itself, so two computers with the same place can each use its limits in full. |
| Your command for each repository | A repository takes nothing from a place before `pulsar place allow`, at a terminal, gave it a share. No file of a repository and no request of a session names one. |
| The network by your hand | `network = true` counts only after you typed the nickname, for the file as it is now. |
| The test | No place takes a job before a test job failed to get out of its box. A change of the way in, the box or the data needs a new test. Pulsar looks at the file again just before each start. A job that runs already goes on. |
| What comes back | Links, devices, names that lead out and too much data are left out. No file can be started, and the runner starts none. |
| Names | The host, addresses, the user, the account and the folders are taken out before an agent, an issue or the page reads a text. So is each path below your home folder and pulsar's own folders, and the name of this computer. The whole text of an error stays on this computer. So it is for each answer of the runner to a session: a session sees its own folders already, and this keeps them out of what an agent copies into an issue. The end of a log goes to no issue, unless the file of the place says `public_log = true`. Agent sessions cannot open the folders of the jobs here. |
| Your own words | An agent that you ask about a job on the page reads two files, and has no tool that ends the job. A line in the log can lead it to ask for a stop. So a second session reads your message alone, without the log. Pulsar stops the job only when that one says that you asked for it. |
| Time | The place ends a job at its time. The runner ends it too, 5 minutes later. |

**What this does not cover**

- **A user in the `docker` group is as strong as root** on that computer. The options are fixed, but a hole in Docker is a hole here. A user of its own does not help against that.
- **`bwrap` has no limit of memory, CPUs or processes**, also when your file names one. Apptainer has none either. Only Docker and Podman have, and a cluster for memory and CPUs.
- **A hole in the kernel or in the GPU's driver** lets a job out of each of these boxes.
- **With `network = true`** a job can send away its code and your data. It can also reach other computers in the network of the place. With `bwrap` it reaches the servers on that computer itself.
- **Names in another form.** Pulsar finds a name as it is written. It does not find one that a job wrote in base64, cut in pieces, or put in a compressed file. A job inside a box can read the path of its own folder, and so the user's name: `pulsar place add` says when it does. A file of a place with a fault gives no words, and neither does a place that you removed. The owner and the name of the repository stay, also where a user of a machine has the same name. Words of one letter and usual words, such as `gpu` or `users`, stay: `pulsar place test` lists them.
- **With `public_log = true` the end of a log goes to the issue.** In a public repository everybody reads it there.
- **Data that a job reads** can stand in its log and its results, and so reach the agent that started it. An answer on the page can repeat a part of the log.
- **A job can waste** the GPU hours that your limits allow, and can return wrong results.
- **A limit of the disk** is measured once a minute. A fast job can write more before it is stopped. This computer measures it, so nothing measures while it is off or cannot reach the place.
- **GPUs on a cluster** are given out by the cluster. When it does not lock the others, a job can see them.
- **Your own `~/.ssh/config`** still counts, such as a `ProxyCommand`. Pulsar fixes only the options that matter here.
- **The people who run a cluster** see each job and each file there.
- **A program of the session** can leave a request for a job by itself, as it can for a push. The runner checks it the same way.

## The scratch folder of a task

It holds notes and small data that sessions on one task hand on. **Put no secret there**, and ask no agent to: software cannot know what a secret is. A session has none of yours to put there.

| Lock | It stops |
|---|---|
| The store is in the runner's state | No session reaches the folder of a task that it did not claim or start to review. A task of a stranger gets none. |
| Copies in and out | A link is not followed, and it is left out, as are a file with a second name, a device, a pipe and a socket. The runner starts and reads no file there. |
| Numbers that the runner noted | A folder that a session made itself is kept for no task. |

**What this does not cover.** The next session reads what an earlier one wrote, so a session that was led astray can leave a text that leads another one astray. The reviewer repeats what counts.

## A session and a setup

A session and the setup command get none of your tokens, and no variable that leads to your login, such as `SSH_AUTH_SOCK`, `GIT_ASKPASS`, `GIT_SSH_COMMAND` or the bus of your desktop. The same holds for `pulsar verify`. A session logs in as the agents' app.

**What this does not cover**

- **A variable with a key under an unusual name** reaches a session and a setup. Pulsar takes keys out by the names of variables, by the form of git's settings and by the form of addresses. A token in the path or the query of an address, or in an address with no `://`, stays.
- **The password of a proxy** stays in the variables `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and `FTP_PROXY`, also in small letters and as `npm_config_…`. Without it, a session behind that proxy reaches nothing.
- **`deny_read = ["/"]`** does not hide the system from the setup command, which needs its programs.

**Copies.** Only a person starts a second copy of a constellation: the guard refuses `pulsar restless` in a session. The most that run at once stands in the person's own file, which no repository and no session writes. A copy gets no right that its original has not, and `[budget]`, a pause and `free_gb` hold for all of them together.

**A run for one task.** The limit of `restless --task` is the runner's: it refuses each request to it about another task, whatever the prompt or a text of the task says. A session's own token can still write labels and comments on other issues, as in each run.

## Strangers wait

Anyone can open an issue, comment, or send a pull request from a fork on a public repo. Pulsar asks GitHub who wrote each text, and never trusts what the text says.

- An issue is work only from you, the agents, or a login in `[trust]`. An answer comes only from you or those people.
- A name in `[trust] people` gives work and answers. It cannot control pulsar.
- A name in `[trust] control` can also use a control page of its own here: start and pause runs, change settings, make milestones. The list is empty at first.
- You need no entry when you own the repository. When an organization owns it, name yourself in `control`.
- Write `login:id`, not only `login`. A person can give a login up, and somebody else can take it. The id stays. `pulsar doctor` tells you the ids.
- To let a stranger's issue in, open one of your own that says what to do.
- No agent fetches, reviews or merges a pull request from a fork.
- An issue assigned to a person is left to that person.
- GitHub lets the agents' login change your comments, and still names you as the author. So pulsar asks who changed a comment last. One that somebody else changed answers nothing.
- An issue or pull request that a stranger ever changed counts as the stranger's, also when you changed it back. Write a new one.
- A person who can push but is not in `[trust]` is a stranger too. The agents do not read, review or merge a pull request of theirs.
- Only you open the pull request that brings the agents' work into your branch, or the runner under your login. A `pulsar/review` status counts only from the agents' app or from you.
- The runs of the CI are shown without their titles, because a fork chooses those.
- A blocked issue goes back into the queue on a comment of the agents or of a trusted person only (`pulsar unblock`). The runner does the same after a pass, and asks GitHub who changed a comment that was changed. When a stranger did, or GitHub does not say who, the runner frees nothing there.
- A task that waits for a stranger's issue stays blocked when only a stranger closed it.
- The page shows no title of a stranger's merged pull request, and `pulsar issue <n>` names no file of one.
- A check run counts for nothing when its workflow run is of a pull request from a fork. In a review, the same holds for a run that a stranger caused with a pull request between two branches that are there, such as when they open it.
  - **A later push gets past this.** A run names who caused it, not who opened its pull request. So when the agents push to the branch of a stranger's pull request, its checks count for that commit. A failure there holds the commit back. A success there can stand in for a check that did not run for your own base branch. `pulsar waiting` names each pull request of a stranger: close one that you did not expect.
  - GitHub's [check runs](https://docs.github.com/en/rest/checks/runs) page says that the Checks API looks for pushes in the repository of the check alone, so a fork's run has no branch there. This note is from memory of that page, and no fork was tried for real.
  - A check of another program than GitHub Actions belongs to no workflow run, and counts as before.
  - Where the runner carries one collection branch into the next, only a fork's runs are left out.
- `gh api` shows a session only the parts of its own repo that no stranger writes. Another repo, and a page of github.com, are refused.

## Other people who can push

Whoever can merge into your default branch changes what runs on your computer. `[environment] setup` runs before the sessions, and with `setup_sandbox = false` it has your whole computer.

- Your computer keeps the settings that you accepted: `environment`, `checks`, `sandbox`, `trust`, `identity`, `protect`, `budget`, `limits`, `merge`, `review`, the time zone of the start times, and `[ci] runs_checks`.
- None of these may be a link: you would read the link, and not what it leads to. The setup, `pulsar verify` and each start refuse it.
- When they change, it asks GitHub who pushed or merged. If it was the account of this computer's own `gh` login, it takes the change and tells you in one line.
- In each other case nothing starts. The run history and the page say why. `pulsar accept` shows the difference and asks you, in a terminal only.
- Each changed setting stands there with its name, the value before and after, and one sentence that says what it decides. `OPENS MORE` marks a change that gives the repository more, such as one more host or a path that is protected no more. `may open more` marks one where pulsar cannot tell, such as a changed command. These lines stand first.
- No answer from GitHub counts as "not you".
- Who is trusted comes from the settings that you accepted, not from the newest merge.
- The settings may open no folder with keys, tools or start-up files. Then nothing starts, also after your yes.
- The owner's workflow posts `pulsar/review` for the owner alone. In an organization it does so for `[trust] control`. Everybody else's pull request waits for `pulsar approve`, or for the reviewer with `[review] scope = "all"`. It posts none for a pull request into another branch than the default one.
- That holds the agents, not a teammate. A person who can push can post the status too, or run `pulsar approve`. Only a second approval that GitHub asks for holds a person.
- While your computer accepted nothing of a repository yet, `pulsar setup` shows all that lies there and decides what runs here.
- A project can add words for one agent, in `notes/<agent>.md`. They change no right, model or limit. No agent can change them, but everybody who can merge can, with no question on your computer. They are text that an agent reads: read them in a review as you read `CLAUDE.md`.
- A team file from a colleague is data. `pulsar team take` shows each agent, what it may do, every setting and every text. A constellation that has a time here already is switched off when you take it. Read the texts: it tells an agent on your computer what to do, inside its role and the sandbox.
- With two or more people who can push, let GitHub ask for one approval, and drop it at a new commit. `pulsar setup` offers that, and `pulsar doctor` tells you when it is missing.

This does not cover the files that your setup command starts, such as a `Makefile` or a package's install script. A person who can merge can change those with no new question. Put them in `[protect] paths` against the agents, and let a second person approve against a teammate.

The yes for `[ci] runs_checks` means that nobody else who can merge stops the wait for a check that never started. A check that failed or still runs holds the merge too.

Pulsar starts no session with a rule in `[merge] owner_merges` that no file of the repository can fit, such as `/src` or `src/**`: it would keep nothing, and you would not know. The same holds for a rule in `[merge] owner_branches` that names no branch, such as `agents/*` or `refs/heads/main`. In `[protect] paths` it refuses `src/**` and `./src` for the same reason, at the setup too. There `/src` stays a place of your computer, outside the repository, so it protects no file of it.

## Updates of pulsar

The program is one file. `.claude-plugin/release` names the version of a release and the SHA-256 of its program for each processor. Beside it, `release.sig` is the owner's seal over that file. `release/installer.sh`, for a first install, and `pulsar update` read both by the same rules.

What is checked before a downloaded file runs:

- The seal is over the exact bytes of the release file, made with `ssh-keygen -Y sign` and checked with `ssh-keygen -Y verify`. It counts only for one of the owner's public keys, which are in the program and in the installer. No variable, option or file of a repository adds a key. A program with no key in it takes no release.
- The release file has one version and one digest for this processor. A second one of either, or a line in another form, is refused.
- The program is taken from the one address that the release leads to. It runs only when its SHA-256 is the one of the release file.
- From an HTTPS address, no redirect leads to an address without HTTPS. A file over 200 MB is refused, and a download ends after 10 minutes. A `curl` before version 8.4 does not hold the size limit when the server names no length.
- `pulsar update` also asks the program its version. Another one than the release names is refused.
- `pulsar update` and the installer refuse a release that is older than the installed program, also with a good seal. Two updates at once never put the older one in place. Another program under the installed version is told.
- `pulsar update --back` returns to the version before, when its program is still the installed one and starts.
- An agent's session runs neither `pulsar install` nor `pulsar update`.
- A program that a plugin holds is never run: it has no seal.
- The owner makes a release with `scripts/publish.sh`. The tagged commit must be one that `main` itself was at, with green tests. Those of its pull request count when the merge has exactly its files. A tag on another commit gets no seal.
- The command seals only files that GitHub attests as built by the release workflow from that commit, on a machine of GitHub.
- The command puts `release/installer.sh` at the public address `install.sh` together with the seal. So the installer that a person takes checks the seal from the first sealed release on.
- The command pushes nothing to `main` of pulsar. The version and the seal each go in by a pull request, after its checks passed.

What the seal holds: somebody who can write to the GitHub account, to a repository or to the release page cannot make `pulsar update` take their program.

The plan of `pulsar setup` shows the SHA-256 of the program that it installs. Your yes is for that program only. A team file that you take is shown first, and a sign that a terminal shows as nothing stands there as `?`.

The plugin `pulsar` comes from the marketplace `lucazzola`, and only when your coding agent took that from GitHub's `LuCazzola/skills` or from a folder of this computer. The marketplace names one commit of `LuCazzola/pulsar`, so a change there reaches nobody until the marketplace names it.

What is not covered:

- The first install. `install.sh` comes from the repository, so who can change it there can change what it checks. The same holds for a plugin's own files, such as its skills and hooks: no seal covers them.
- Who has a sealing key and its passphrase can make a release. There is no list of withdrawn keys: a new key reaches a computer only with a sealed release or a new first install.
- Somebody who holds back the newest release keeps you on an older one. The seal says who built a release, not that it is the newest.
- The attestation says that GitHub's workflow built a file from a commit. It says nothing about the code: what is on `main` when the release command runs gets sealed, whoever merged it.
- Who can write the files of your coding agent, or those of pulsar on your computer, can get past each check above.
- `PULSAR_SITE` and `PULSAR_DIGESTS` in your own environment name other addresses. The seal and the digest of what comes from there still hold.
- A program that you downloaded and start yourself with `install` takes the place of a newer one.

## The local app

`pulsar open` starts a small server on `127.0.0.1` ([the local app](app.md)). Each program and each user of the computer can connect to it, and so can a box that shares the network.

| Lock | It stops |
|---|---|
| A code in a private file | Another user who wants a session. The code is 48 characters, opens one session, and lasts 60 seconds. It is on no command line, in no log and in no output. |
| A header for the session | Another site in your browser. It cannot send the header to the app, and it gets no permission to read an answer. No cookie is used. |
| The name in `Host` | A site that points its own name at this computer. |
| One fixed refusal | Each request without a session. It does not name pulsar, and the start page does not either. |
| Limits | Many requests or open connections. The oldest request that is not whole goes first, so your own gets in. |
| The owner's command | An agent session that types `pulsar open`. |
| No secret in an answer | A tab that is looked at later. The screen Phones gets no token, no secret of the page, no code of another computer and no 12 characters. It gets the drawing of the code, which the browser's own 12 characters open. |
| A yes for what was shown | A yes to a plan with another number, to settings that the app did not show or that you did not open, and to settings that were merged since. A yes for another private repository than the one that the screen showed. A folder that is no repository or is one of pulsar's own. |
| A clone from the list | A clone of a repository that the last list from GitHub did not offer, and a name with a path, an option or an address in it. A folder that is there already, also a link, and one that leads into pulsar's own files. |
| A search that only reads | A program that the git settings of a found project name. The search asks git for the address of `origin` alone, and follows no link. |
| The accounts and the version | A request with another act, or with one key more. An account is one that the screen offered, so the app takes no path. An agent's session changes no account, ends no wait and changes no version. An update installs only a release with the owner's seal, and no older one. No answer holds a part of a login file. |
| One strict list of acts | A request with another act, or with one key more. Each act is the function of the terminal's command, with its refusals: a place with the network takes a job only after you typed its nickname. |
| The list of requests | A request that the phone page could not send. The app's requests are read by the same code. |
| Names from a list | A repository that is not linked, and a picture whose name is not the hash of one. |
| The guards and the sandbox of a session | A session that reads the file with the code or the app's folder, or that connects to the port. Its commands reach the hosts of `allowed_domains` only. |

What it does not cover:

- **A program that runs as you**, outside every box, can read the file with the code. Through the app it can link a repository, accept its settings and take one off. It can set the phone page up, and put a repository on it or take it off. It can move one to another account, end a wait, update pulsar and go back a version, and do what `pulsar place` does.
- **The browser of this computer** holds the token that you paste, and the code of another computer that you type. It makes the 12 characters. An extension that reads your pages reads all three.
- **A box that shares the network**, such as the setup of a repository or a job at a place with `network = true`, can connect. It gets what each stranger gets.
- **A box that sends requests without end** can slow your tab. It cannot get a session.
- **A project whose `[sandbox] deny_read` leaves your home folder open.** Its sessions can read the file with the code while it is there, for 60 seconds at most. The app's own folder stays hidden. A code gets a session only for one who reaches the port.

## The Pulsar client

The client is a window of its own. It opens no port. It starts the installed program as its child, and both speak through the pipes between them.

| Lock | It stops |
|---|---|
| Pipes in place of a port | Another user, a page in your browser, a session, and a box that shares the network. None of them holds the pipes. |
| The owner's command | An agent session that starts the program in this form. |
| One strict list of questions | A question with another word, or with one key more. Each act is the function of the terminal's command, with its refusals. |
| A repository and an account from a list | An act on a repository that is not linked, or with no name. An account that the window was not offered. A repair that no check found. |
| A yes for what was shown | A link, a change of settings or a removal that you did not see. Each yes carries the number of the question, of the look or of the text. A merged change after the look makes it void. The window sends no address to open. |
| The typed nickname | A place that gives its jobs the network by one wrong press. The window asks for the same word as the terminal. |
| No secret in an answer | A look at the window later. It gets no token, no secret of the page and no code of another computer. It makes the 12 characters itself, and they are gone after "Done". |
| One page | A page that leads the window to another address. The window shows its own files only, and words from outside stay text. |
| The window inside the program | Another window than that of your version. `pulsar open` writes its file again when one byte differs, and the seal of the release holds for both. |
| A socket that only shows | Another program that writes to the client's socket. It can bring the window up, and nothing more. The socket lies in a folder that is yours alone, which no session and no setup sees. |

What it does not cover:

- **A program that runs as you**, outside every box, can start that child itself, as it can run each command.
- **An X11 screen.** Each program that reaches the screen can press the buttons of each window, also of your terminal. The setup of a repository can reach it when your screen has a socket without a file. A session cannot.

## What this does not cover

- **Folders outside your home folder**, such as `/mnt` and `/var/log`, are readable when your user can read them. Add them to `[sandbox] deny_read`.
- **`setup_sandbox = false`** gives the setup, and each package it installs, your whole computer.
- **Your own sessions.** A session that you start in the repository loads its `.claude/settings.json`, with the hooks in it, as it does without pulsar.
- **What a session reads.** Its prompt names the `CLAUDE.md` and the skills of the commit that you accepted. The session reads the files themselves in its working copy, as text.
- **Your own `CLAUDE.md`, settings and plugins** for the coding agent are loaded into each session too, with their hooks. A private note there can reach an agent that writes in public.
- **Whether a task proves its line.** With a closed finish line, the guard sees that the "Done when" line is in the milestone. It cannot see that the task proves it, and a script gets past the guard, as past each of its rules. A chores task is read part by part, and each part is compared with the issue of its chore. A session that may write a chore of its own can still write a false `Proves:` line into it, as into each other task, and it can rewrite a whole chores task into an ordinary one without its label and first sentence. The reviewer reads that. The values come from the person's own files and milestones, never from a task, a comment or the working copy.
- **`curl` and other programs** can read any page of the hosts in `allowed_domains`, also a stranger's issue. The guard refuses the plain forms, and a script gets past it.
- **What the code brings.** Dependencies, commit messages, and a file that an instruction file names are read as they are. So is the output of the CI.
- **azimuth's `open_ticket.py`** can print the title of a similar open issue, also a stranger's.
- **The setup sandbox shares the network with your computer.** A package that the setup installs can reach a server on `localhost`, and a socket without a file, such as that of an X server. A session cannot.
- **Submodules, git LFS and `pre-commit install` in the setup.** They change git's own folder, so the setup fails, with that reason. Pulsar does not fetch submodules or LFS files for you.
- **A workflow that asks for `write` itself.** Nothing starts while GitHub gives every workflow a login that writes, unless a person must approve each change of your branch. A workflow file can still ask for that login. `pulsar doctor` names each one.
- **A workflow that uses a secret** can run the agents' code, which can then read the secret. `pulsar doctor` names each one that can start on their branches. It reads the workflow files of the default branch, not the actions that they call.
- **No answer from GitHub about the workflows** stops nothing. The other questions to GitHub do.
- **A runner that is stopped** takes its session with it, but it ends at once and tidies nothing: the session's temp folder stays, and its token for GitHub lives on until it expires, within an hour.
- **A program that starts its own session** (`setsid`) can outlive the agent's session. It stays in the sandbox, also when that session is resumed in the same copy. It can still change the files there while the new session works. A review of another pull request gets a copy of its own, which the sandbox of the earlier session does not open. No test shows that for a real coding agent.
- **A link that changes at the right moment.** A program of the session can swap a folder for a link between the guard's look and the coding agent's own file tool. The coding agent has its own rules for your SSH keys, pulsar's settings and the logins. Another file of your home folder can be read that way. This was not tried in a real session.
- **Other repositories inside a folder that you open** in `setup_writes` are looked for four levels deep, and in the first 20,000 folders, only.
- **Two people with pulsar on one repository** must name each other in `[trust] people`. Else each one's runner closes the other's pull request of the agents' work.
- **Your own git filters.** A `.gitattributes` in the repository can choose one that you installed, such as git LFS. It runs as you when pulsar makes a copy.
- **Git that the coding agent runs itself**, outside the sandbox. Pulsar keeps git's settings from the session, and refuses a command in `.git` or in a repository that the session made. A disguised `cd`, or a second working tree that is changed after the check, gets past that. Whether the coding agent then starts a program from there is not known.
- **Filters of a submodule.** A filter that a session sets in a submodule can run at `git add`. It runs inside that session's sandbox only.
- **Instructions that a session writes for itself.** A new instruction file can guide the rest of that one session. The runner does not push it, and a cut session that wrote one is not resumed.
  - A cut session compares each protected file. It cannot tell who wrote a new one in a folder that no commit has and that git does not list, such as `node_modules`. So it lets that one pass.
- **A cut session and other versions of protected files.** It goes on when they differ from its start only as one commit that the runner fetched does: the default branch, or a branch under `agents/pulsar/`. So it can go on in a copy with the older rules of such a branch. The runner pushes no change of a protected file, so only you put other versions there.
- **A fork's commit by its number.** A session can read a commit of a fork when it knows the whole hash.
- **The rules of an open question are guidance.** The plan before the numbers, the count of failed tries and the one look of `reviewer-2` stop mistakes. They are no lock against an agent that wants around them. It can write comments with a script, or call a failed try a good one. What holds is the token: such an agent still puts no code on GitHub outside its own branch.
- **The number of a loop is the session's own word** until `reviewer-2` repeats it from the commit. The command runs in the session, which can reach what it measures with. `pulsar loop` refuses a try that changes a measuring file, also one that git ignores or that a link leads to. A run that changes a measuring file and puts it back gives no number: the change time of the file shows it. Folders are not compared so, since a cache moves their time. So a run can move a measuring folder away, or a folder or link above a measuring file, and move it back, and nothing shows. The same holds for a file that it adds to a measuring folder and removes again. An empty folder that a run in the session makes is deleted, wherever it is in the working copy. It stays when the session is cut during that run, since nothing then says which folders were there before: in `May change` the next call deletes it or refuses it, elsewhere nothing does. It also stays in a folder that the sandbox closes. In a session, a file system that notes times in whole seconds can hide a quick change. It does not see a file that git ignores outside `May change` and `Measured by`, such as a checkpoint or a cache of a run. Such a file can carry a number from one run to the next. The command in a plan runs with no guard of its text, as any script of the session does, in the same sandbox and with the same token.
- **The guard reads the text of a command.** It stops drift, not an agent that sets out to get around it. The guard allows what it can read and refuses the rest, by three rules for a shell:
  - **What a shell reads is written in the call.** A shell that can take commands from a pipe, a group or another file number runs only when all of them stand in the call, with no variable, no pattern and no file in them. A word behind the shell that can be empty counts as no file. So do a `~`, a `{}`, and a name that ends in `stdin`, `stdout`, `stderr` or a number, because a `cd` can have gone into `/dev`. One quoted variable, as in `bash "$s"`, is one word, so it counts as a file. It can hold an option all the same, so what the call writes for that shell is read as commands too. The same rule holds for these:
    - A start file: `--rcfile`, `--init-file`, `BASH_ENV`, and `ENV` for a shell that is interactive or has a `-c` text.
    - The error output in a pipe, as with `2>&1` and `|&`: beside it, only `echo` and `printf` may stand in front of the shell.
    - What `env -S` splits, and what `xargs` hands on as commands or options. A quote or a `\` in such an input is refused. When a shell behind `xargs` gets the words only for a script or for data, as in `ls \| xargs bash`, and the call writes none of them, they are file names.
    - A shell that puts its output into another shell is refused.
    - `parallel` with no program of its own, with an option that the guard does not know, or with a program that makes commands of the input, such as `eval {}` or `--pipe bash`.
  - **Some everyday calls stay refused**, because the guard cannot tell that their input is only data:
    - `seq 5 \| xargs -I{} bash -c 'cargo test {}'`: a word of the input stands in the text that bash runs.
    - `find . -name '*.sh' \| xargs -I{} sh -c 'bash -n {}'`: the same, and the text starts a shell.
    - `printf '%s\n' tests/*.sh \| xargs -n1 bash`: the call writes the words, so they can be options such as `-c`.
    - `ENV=$e bash -c 'echo hi'`: `sh` reads the file in `ENV`, and hands it on to a shell that its text starts.
  - **The options of a shell are read as bash reads them**, such as `-login`, `-oe pipefail` and `-c -e <text>`. A shell with an option that the guard does not know is refused. Where the script is the name that `find` or `xargs` puts in for `{}`, such an option behind it is one of the script, as in `bash {} --quick`.
  - **The end of `$(...)` is sure.** A word that is split over two lines, a `)` in an open index or a `#` behind a `)` makes it doubtful, and the call is refused.
  - **The name of a program is no pattern.** `?h`, `*` and `@(gh)` are refused.

  - **A setting that points `gh` elsewhere counts wherever it stands:** in front of a shell, behind a wrapper, in a block or in a function. Only a program that runs none of its words carries it as text, such as `echo`, `grep`, `git commit` or `gh`. The words of `echo`, `printf` and `jq` count too where the shell can run what they print: in a line with `$(...)`, `<(...)` or backticks, through a pipe to more than a program that reads or prints, into `>(...)`, from a `coproc`, and into a variable with `printf -v`. `HOME` and `XDG_CONFIG_HOME` count only where a `gh`, a script of azimuth or a shell with one of them gets the value.

  What stays open, each for a reason:
  - A name that comes whole from a variable, such as `$x pr list`, or that the call makes itself with an alias or a copy. A reader of the text does not know the value. `$SHELL` and `$BASH` are known, and count as shells. A function or an alias with the name of a program that only reads or prints, such as `echo`, is refused.
  - A script in a file: `bash f` and `bash < f` run it. The guard does not read files.
  - What a command puts out, given to a shell as its text: `echo 'gh pr list' | bash -c "$(cat)"`.
  - A shell by a way that the guard does not know: `echo 'gh pr list' | $0`.
  - A variable that has the text of a command: `eval "$x"`, `x='$(gh pr list)'; test -v "a[$x]"`, and `read x <<'E'` with the line `a[$(gh pr list)]`, then `((x))`.
  - `bash -n $x` passes, because it checks a script and runs nothing. It runs its input when `x` is `+n`. So does `xargs bash -n`, when its input begins with `+n`.
  - A command that a variable or a setting names for a program to start, such as `PAGER='…' git log`, `git -c core.pager=…` or `PROMPT_COMMAND=… bash -i`.
  - A variable for the number of a milestone, in quotes, on a read: `gh api "repos/{owner}/{repo}/milestones/$n"`. Its value can be a longer path, such as `../issues/6`, and show a stranger's text.
  - `GH_REPO`, `GH_HOST`, `HOME` or `XDG_CONFIG_HOME` that gets its value with no `NAME=` in the call, as with `read GH_REPO`, `printf -v GH_REPO`, `for GH_REPO in …` or `set -a` with a file.
  - `HOME` or `XDG_CONFIG_HOME` in front of a program that calls `gh` where the guard does not see it: `pulsar`, a script in a file, or a program in another language.
  - Words that `echo`, `printf` or `cat` puts into a file, which a shell runs later, as `echo GH_REPO=o/r gh label list > f; bash f`. The same holds for a script of azimuth.
  - A name that `find` or `xargs` puts into a text that does not name `gh` or azimuth's scripts, as `sh -c {}` or `sh -c 'g{}'`. A program in another language that gets the name in its text is a script.
  - A text behind a program that runs it and is not in the list below, as `hyperfine`, `entr`, `npx`, `nix-shell` or `make SHELL=…`.
  - What comes to a program of the list as its input with no text in the call, as `cat f | ssh host` or `echo "$x" | su`.
  - A text of such a program that names `gh` only by a variable or a quoting that the program undoes, other than quotes, `\` and `\_`.
  - A name of azimuth's script that a pattern or a variable makes, with no `azimuth/tools/` written in front, as after `cd`, or a folder that is a pattern.
  - A body that a pipe or a program makes, such as `jq … | gh api … --input -`. The guard reads a body that the call writes out, or that a file holds. So a label or an `@name` in such a body passes for a new issue or a comment. On an issue that there is, `--input` is refused. A task in the queue, or one that the call queues, gets no new text from a pipe.
  - A text that is a variable, such as `--body "$text"`: the guard does not see an `@name` in it.
  - A file that a program of an earlier command still changes. An `@name` in a new text of `gh issue create` or `edit` behind `env -C`, which reads from another folder.
  - A link or a copy with the name of a program that only reads or prints, as `ln -s /usr/bin/env cat`. `hash -p`, an alias and a function with such a name are refused.
  - A name of the tables `BASH_ALIASES` and `BASH_CMDS` that a variable makes, as `read "${v}ES[echo]" <<< env`. By its name, a write to either is refused with `+=`, `declare`, `read`, `printf -v` and `${BASH_ALIASES[echo]:=env}`, and in any other word that begins with the name. A program that only carries the word passes, and so does `BASH_ALIASES[<name>]=` or `BASH_CMDS[<name>]=` with a name of its own. An arithmetic assignment can store only a number, and the guard does not promise to refuse it.

  **A file is judged only when the command cannot change it first.** The guard reads it before the command runs. So a call that queues a task, gives it a milestone or gives a queued one a new text refuses a file with anything beside it but a `cd`. A bare redirect, as `> file`, counts as a command. The same holds for a redirect of the call itself, and for a relative name after a `cd` to another folder, or behind `env -C`. It also holds for a file of a comment, a label or a ref. Another new text of `gh issue create` or `edit` passes as before, so its `@name` is read from the file as it was. So does a new issue from a file of `--input`, unless the file as it is now queues it or gives it a milestone.

  **A new text and a place in the queue in one line.** Each call is judged by what GitHub has before the line runs. So when one call gives an issue a new text and another queues the same issue, the new text is judged like that of a queued task, in either order.

  **The runner reads what is in the queue.** A command can write the file of a new issue after the guard read it. So after each pass the runner reads each task of the agents that has `ready-for-agent`. It goes to `needs-triage`, and a comment says why, in these cases:

  - It has no text.
  - The finish line of its milestone is closed, and its text proves no "Done when" line of it. A chores task is asked part by part.
  - Its attack cases are no numbered list, and security work is listed for it.
  - A line under "How to work" of its milestone cannot be read, and the rules above need it.

  A claim asks the same, so no session takes such a task before the runner sees it. A task that a person wrote is not looked at.

  Behind `env -S`, `watch`, `parallel`, `xargs`, `find -exec`, `ssh`, `su`, `runuser`, `sg`, `script`, `tmux` and `screen`, a text that names `gh` or one of the two scripts is refused, written out or not. The guard does not open these texts. It does read the text of `sh -c` and `flock -c`. `ssh`, `su`, `runuser`, `sg`, `script` and `tmux` also run their input. So a text that names `gh` or a script is refused when the call writes it into that input, by a pipe, `<<<` or a here-document. `ssh` and `watch` join their words, so a `gh` call behind them with a quoted blank or another sign of the shell is refused. Behind `xargs` and `find -exec`, a text that a reading program gets still passes, as in `xargs grep 'gh api'`.

  Each other word of a `gh` call, and of azimuth's two scripts, is written out, or the call is refused. An unquoted path with a `?name=value` query is one exception. So is a word in front of `gh` or of a script, or between `env` and a shell, unless it gives a value to a name that is written out. A `gh` counts wherever it stands, unless a program that only reads or prints is in front, as `grep -r gh`, `git diff`, `git add` or `sed -n '1,20p'`. A word there is another state, repository or option than the rules take it for.

  Such a command still cannot put code on GitHub. It can change issues, labels and milestones.
- **A held file can be old in a session.** After `pulsar take-in` or `pulsar switch`, the commit has the other side's protected file, and the working copy still has the one from before. The session's own checks run with that one. The checks on GitHub run with the file of the commit.
- **A second name of a file**, made with `ln`, leads a file tool to a protected or hidden file. The runner still pushes no branch that changes a protected file.
- **A session can change the text of your milestone** that way, and GitHub does not say who did it. The runner compares the milestones before and after each session. It keeps the old text and tells you, also on the page for 3 days.
  - The message names the file with the old text. `pulsar milestone edit <n> <file>` puts it back, unless it lacks a part that `pulsar milestone` asks for, or its due date is past.
  - It puts nothing back, because the change can be yours. Until you look, the next sessions follow the new text.
  - No session starts when pulsar cannot list and note the milestones first. So a GitHub error delays work.
  - The lines that choose a branch are the exception: `Branch:`, `Next:` and `Ask:`. A change during a session, or during one that was cut off, counts for nothing. No choice can name the default branch.
  - A change that you make with pulsar on the same computer is not told.
  - A milestone that the agents' app made is closed.
- **The sandbox is no security boundary**, as its own documentation says. A container would be stronger, and is not built.
- **Text that you quote or paste** in your own issue counts as yours.
- **A person with write access** to the repo can edit your issues and milestones on GitHub.
- **A list that an agent gets past the guard**, with a disguised command, can show a stranger's text. `pulsar issues` never lists such an issue as work.
- **A picture from an agent** can hold any text. It goes to your own private repository only, sealed.
- **The reviewer is a model too.** A weakened check can get past it. The page's question about your merge names each deleted test file and a changed CI: look at those yourself. It does not see a test that only got weaker.

## Two ways in for a request

The same list of requests comes in two ways. Each is read by the same code, so neither can ask for more than the list has.

| | From the phone page | At this computer |
|---|---|---|
| Who asks | The seal of your secret, and GitHub's record of who pushed | The program that you started, which runs as you |
| An agent's session | Its login reads no state repository and has no secret | It is refused, and its sandbox does not let it write pulsar's state |
| Done once | By its id, written down before it runs | The same notes, so also once between the two ways |
| Repository | Only the folder of this computer and repository | Only a repository that is linked here |

A file in the state repository cannot make itself local: the way in is decided by who calls, and not by what the request says.

## If somebody steals the page's token

What the computers write and what your devices ask is [sealed](control-page.md#the-sealed-page) with a secret that GitHub never gets. So the thief reads no title, question, cost, answer or wish, and orders nothing: a computer does a request only when it has a good seal. The thief does see:

- The names of the folders, which hold the names of your repositories and a number for each computer, the sizes and the times.

The thief can:

- Put an old state of yours back, or another file in its place. A device with the secret shows nothing of a changed, moved or plain file. An old state opens, because it was real: your page shows its time, and your computer writes its own again within a minute and tells you for 3 days.
- Show a computer that does not exist. On a device with the secret, only by putting a state of yours back.
- Stop `pulsar page` in a terminal with a new folder that only looks sealed, when none of your other computers has a state there. A computer without a secret then asks for a code. One with a secret says that your other computers seal with another one. Nothing is written. Delete the folder in the state repository.
- Delete files there, such as your requests that wait, or the note that tells your other computers of a new secret. Hold a request back by pushing over it.
- Send a request again that you sent. A computer does each one once, and none that is older than 24 hours.
- Put large files into the state repository. Your computer downloads them before it removes them.
- Put files among the requests. Each is refused unread, and the page says so.

The token opens no other repository, so the thief cannot fetch or change code with it. The sign-in checks that, but two permissions have no call that tries them without a change: **Workflows** and **Environments**. The call that tries **Pages** was not tried against the real GitHub. `pulsar-state` has no Pages site: if GitHub answers 404 for that, a token with Pages passes the check. So give the token Contents alone. No request merges into your default branch. No request changes trust, the sandbox, protected files, accounts or tokens. So bad code must still pass the reviewer, the checks and your own merge.

The thief can also put back an old state with an old question about a merge, until your computer writes the state again. So read the pull request on GitHub before you merge: GitHub shows what is really in it.

**With the secret too.** Somebody who holds an unlocked device of yours, or the token and the secret, can do all that the page does: answer and ask the agents in your name, start and stop runs and jobs, change settings and milestones, and use up your plan up to your `[budget]`. No request merges into your default branch, or changes trust, the sandbox, protected files, accounts or tokens. That somebody also reads all that the page shows. That includes parts of your project: the questions and the draft of an interview, and what an answer about a job tells of its log, some sentences at a time. The limits below make this slow. They do not stop it.

**What a request tells of its device.** A request holds a mark: a part of a hash of the device's token, inside the seal. From it nobody finds the token, and without the secret nobody reads it. The mark is **no proof**: each device has the same secret, so one could send the mark of another one. The time of the last request in `pulsar page --devices` is a help for you, and no guard rests on it.

**A device with no secret** is one that signed in with a computer of an older pulsar. It sends nothing. It still shows a plain state, so until you scan a new code on it, the thief can show it an invented computer, or change the words of a question there.

What limits an interview:

- It has no command, no network tool and no GitHub login. It reads its own copy of the default branch, and no other file of your computer.
- An `@` in the words from the page names no file: it does not reach the coding agent as an `@`.
- Each line of a draft has 200 characters at most, and "Done when" has 12 lines at most. A line that a file of the repository holds too is refused. A thief can still ask for a file in other words.
- So keep no secret in the repository.

What the page says under your name on GitHub calls nobody. Each `@name` and each `/command` in it is broken, so a bot that obeys you does not obey the page.

**How you see it.** The page lists the last requests under "Work", with their times. It marks each one that this device did not send. Your other devices are marked too. When somebody puts another request in the place of yours, the page says that yours was not done. Your computer keeps its own list of the last 1000, and no request deletes a line of it: `pulsar status` shows its last lines. It also tells you, on the page, about files that it refused unread.

**After a lost phone,** or when a token or the secret may be known, in this order:

1. Delete the device's token on [GitHub](https://github.com/settings/personal-access-tokens). Now it reaches the state repository no more. `pulsar page --devices` shows its nickname: the token is `pulsar-page-<nickname>`.
2. On one computer, run `pulsar page --new-secret` in a terminal, and scan the new code on each device that you still have. From now on, no old device and no old request does anything there. `pulsar page --lock-out <nickname>` does the same for one device of the list, after your yes, and takes it off the list. It signs no other device in.
3. On each other computer, once it says in `pulsar status` that the secret changed, run `pulsar page`, or press "Type the code" on the screen Phones of the local app. Give it the code that `pulsar page --code` shows on the first one. Until a computer has read the note of the change, it still takes the old secret, so look there too.
4. Look through "Last requests" under "Work", and undo each one that is not yours.

## If somebody steals the app's key

The key is a file on your computer that no session sees. A thief can write to each repository where the app is installed: push branches, merge where no branch protection holds, and change issues. So install the app on the repositories that pulsar works in, and never on all. `pulsar doctor` fails when it is on all. Delete the key on the app's page on GitHub, then run `pulsar app` for a new one.
