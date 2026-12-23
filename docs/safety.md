# What holds the agents, and what does not

The short version: an agent can waste your plan and write a bad change on its own branch. It cannot put code on your branch, and it cannot read your keys.

## The locks

| Lock | It stops |
|---|---|
| The agents' GitHub App | Any write of code by a session. Each session gets a token for this repo and its role, which ends with the session. It reads code, and writes issues and comments. GitHub refuses the rest. |
| The runner | A push outside the agent's own work branches, a push with a protected file, a merge of a commit that the reviewer did not approve, a decision that the reviewer did not type itself, and every merge into your default branch. |
| A fresh clone for each run | Agents that touch your own checkout. |
| The Bash sandbox | Shell writes outside the working copy, network beyond `allowed_domains`, and every socket of the computer. It hides the app's key, the runner's state, `~/.ssh`, your `gh` login and the login of the coding agent. Each session has a temp folder of its own, and the others are hidden. |
| The setup sandbox | What `[environment] setup` installs: it writes in the working copy and its cache only, and sees no key and no login. It has the whole network. |
| A fixed list of tools | A session has no web tool, no cloud schedule, no message to other sessions, and no MCP server. A tool that the guards do not know is refused. |
| Permission rules | The same secrets and `[sandbox] deny_read`, for the coding agent's own file tools, which run outside the Bash sandbox. |
| The guard | What a role may not do, and edits of protected files: pulsar's own, all of `.claude/`, each `CLAUDE.md` and `AGENTS.md`, those of azimuth and parallax that decide what passes, and your `[protect] paths`. |
| Your yes on each computer | A changed setup command, sandbox, guard, role, app or list of trusted people that somebody else merged. Nothing starts there until you run `pulsar accept`. |
| Branch protection, where GitHub has it | Everything that would reach your branch without a pull request and the status `pulsar/review`. |

- A private repo on GitHub's free plan has no branch protection. The first two locks hold it. `pulsar doctor` says for each branch which lock holds it.
- Before each start and after each pass, the runner looks whether the agents' app changed your default branch. If it did, pulsar pauses and tells you.
- Each commit and each comment of a session names the agent, the constellation, the day, the run and the round.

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
- An issue that a stranger changed after you wrote it counts as the stranger's.
- The runs of the CI are shown without their titles, because a fork chooses those.
- A blocked issue goes back into the queue on a comment of the agents or of a trusted person only (`pulsar unblock`).
- `gh api` shows a session only the parts of its own repo that no stranger writes. Another repo, and a page of github.com, are refused.

## Other people who can push

Whoever can merge into your default branch changes what runs on your computer. `[environment] setup` runs before the sessions, and with `setup_sandbox = false` it has your whole computer. A repository's own hooks run outside the sandbox.

- Your computer keeps the settings that you accepted: `environment`, `checks`, `sandbox`, `trust`, `identity`, `protect`, what each agent may do, the guard, and the files that name programs, such as `.claude/settings.json`.
- When they change, it asks GitHub who pushed or merged. If it was the account of this computer's own `gh` login, it takes the change and tells you in one line.
- In each other case nothing starts. The run history and the page say why. `pulsar accept` shows the difference and asks you, in a terminal only.
- No answer from GitHub counts as "not you".
- The settings may open no folder with keys, tools or start-up files. Then nothing starts, also after your yes.
- The owner's workflow posts `pulsar/review` for the owner alone. In an organization it does so for `[trust] control`. Everybody else's pull request waits for `pulsar approve`, or for the reviewer with `[review] scope = "all"`.
- With two or more people who can push, let GitHub ask for one approval, and drop it at a new commit. `pulsar setup` offers that, and `pulsar doctor` tells you when it is missing.

This does not cover the files that your setup command starts, such as a `Makefile` or a package's install script. A person who can merge can change those with no new question. Put them in `[protect] paths` against the agents, and let a second person approve against a teammate.

## Updates of pulsar

- `install.sh` takes the newest release tag. When the release has a digest file, it checks the files against it.
- The plan of `pulsar setup` shows the SHA-256 of the runner that it installs. Your yes is for that runner only.
- The runner comes from the marketplace `lucazzola` and from no other plugin of that name.
- An update of the plugin itself comes through your coding agent, from the repository of the plugin. Who can write there can change what runs on your computer. The digest file is in the same place as the release, so it does not stop such a person.

## What this does not cover

- **Folders outside your home folder**, such as `/mnt` and `/var/log`, are readable when your user can read them. Add them to `[sandbox] deny_read`.
- **`setup_sandbox = false`** gives the setup, and each package it installs, your whole computer.
- **A hook script that starts another file.** Pulsar checks the script that a hook names, and its folder. It does not follow what the script starts.
- **Your own `CLAUDE.md` and plugins** for the coding agent are loaded into each session too. A private note there can reach an agent that writes in public.
- **`curl` and other programs** can read any page of the hosts in `allowed_domains`, also a stranger's issue. The guard refuses the plain forms, and a script gets past it.
- **What the code brings.** Dependencies, commit messages, and a file that an instruction file names are read as they are. So is the output of the CI.
- **azimuth's `open_ticket.py`** can print the title of a similar open issue, also a stranger's.
- **The guard reads the text of a command.** It stops drift, not an agent that sets out to get around it. Such a command still cannot put code on GitHub. It can change issues, labels and milestones.
- **A session can change the text of your milestone** that way, and GitHub does not say who did it. The runner compares the milestones before and after each session. It keeps the old text and tells you, also on the page for 3 days.
  - It puts nothing back, because the change can be yours. Until you look, the next sessions follow the new text.
  - A change that you make with pulsar on the same computer is not told.
  - A milestone that the agents' app made is closed.
- **The sandbox is no security boundary**, as its own documentation says. A container would be stronger, and is not built.
- **Text that you quote or paste** in your own issue counts as yours.
- **A person with write access** to the repo can edit your issues and milestones on GitHub.
- **A list that an agent gets past the guard**, with a disguised command, can show a stranger's text. `pulsar issues` never lists such an issue as work.
- **A picture from an agent** can hold any text. It goes to your own private repository only.
- **The reviewer is a model too.** A weakened check can get past it. The page's question about your merge names each deleted test file and a changed CI: look at those yourself. It does not see a test that only got weaker.

## If somebody steals the page's token

GitHub names you as the sender, so the runner cannot tell the thief from you. The thief can:

- Read the state: titles of issues and pull requests, questions, costs.
- Change the state, so that your page shows something false for a short time. Your computer sees that it did not write it. It writes its own again within a minute, and tells you on the page for 3 days.
- Show a computer that does not exist. The page does not know that it is false.
- Read parts of your project. An interview for a milestone reads the whole repository, and its questions and its draft go to the page. The limits below make this slow. They do not stop it.
- Answer the agents in your name, and make milestones. The agents then work on what the thief wrote.
- Start runs that use up your plan, pause the agents, change models and times.
- Remove a constellation from a computer, or make one from the agents that the repository has. A new agent, or what an agent may do, needs a pull request.

The token opens no other repository, so the thief cannot fetch or change code with it. No request merges into your default branch. No request changes trust, the sandbox, protected files, accounts or tokens. So bad code must still pass the reviewer, the checks and your own merge.

The thief can also change the words of a question about a merge, until your computer writes them again. So read the pull request on GitHub before you merge: GitHub shows what is really in it.

What limits an interview:

- It has no command, no network tool and no GitHub login. It reads its own copy of the default branch, and no other file of your computer.
- An `@` in the words from the page names no file: it does not reach the coding agent as an `@`.
- Each line of a draft has 200 characters at most, and "Done when" has 12 lines at most. A line that a file of the repository holds too is refused. A thief can still ask for a file in other words.
- So keep no secret in the repository.

What the page says under your name on GitHub calls nobody. Each `@name` and each `/command` in it is broken, so a bot that obeys you does not obey the page.

**How you see it.** The page lists the last requests under "Work", with their times. It marks each one that this device did not send. Your other devices are marked too. Your computer keeps its own list, which the thief cannot change: `pulsar status` shows its last lines.

Delete the token on [GitHub](https://github.com/settings/personal-access-tokens), then run `pulsar pause`.
