# What holds the agents, and what does not

The short version: an agent can waste your plan and write a bad change on its own branch. It cannot put code on your branch, and it cannot read your keys.

## The locks

| Lock | It stops |
|---|---|
| The agents' GitHub App | Any write of code by a session. Each session gets a token for this repo and its role, which ends with the session. It reads code, and writes issues and comments. GitHub refuses the rest. |
| The runner | A push outside the agent's own work branches, a push with a protected file, a merge of a commit that the reviewer did not approve, and every merge into your default branch. |
| A fresh clone for each run | Agents that touch your own checkout. |
| The Bash sandbox | Shell writes outside the working copy, and network beyond `allowed_domains`. It hides the app's key, the runner's state, `~/.ssh`, your `gh` login and the login of the coding agent. Each session has a temp folder of its own. |
| Permission rules | The same secrets, for the coding agent's own file tools, which run outside the Bash sandbox. |
| The guard | What a role may not do, and edits of protected files: pulsar's own, all of `.claude/`, those of azimuth and parallax that decide what passes, and your `[protect] paths`. |
| Your yes on each computer | A changed setup command, sandbox, guard, role, app or list of trusted people that somebody else merged. Nothing starts there until you run `pulsar accept`. |
| Branch protection, where GitHub has it | Everything that would reach your branch without a pull request and the status `pulsar/review`. |

- A private repo on GitHub's free plan has no branch protection. The first two locks hold it. `pulsar doctor` says for each branch which lock holds it.
- Before each start and after each pass, the runner looks whether the agents' app changed your default branch. If it did, pulsar pauses and tells you.
- Each commit and each comment of a session names the agent, the constellation, the day, the run and the round.

## Strangers wait

Anyone can open an issue, comment, or send a pull request from a fork on a public repo. Pulsar asks GitHub who wrote each text, and never trusts what the text says.

- An issue is work only from you, the agents, or a login in `[trust] people`. An answer comes only from you or those people.
- To let a stranger's issue in, open one of your own that says what to do.
- No agent fetches, reviews or merges a pull request from a fork.
- An issue assigned to a person is left to that person.
- GitHub lets the agents' login change your comments, and still names you as the author. So pulsar asks who changed a comment last. One that somebody else changed answers nothing.

## Other people who can push

Whoever can merge into your default branch changes what runs on your computer. `[environment] setup` runs before the sessions, outside the sandbox and with your login.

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
- Answer the agents in your name, and make milestones. The agents then work on what the thief wrote.
- Start runs that use up your plan, pause the agents, change models and times.
- Remove a constellation from a computer, or make one from the agents that the repository has. A new agent, or what an agent may do, needs a pull request.

The thief cannot reach the code or another repository with that token, and no request merges into your default branch. No request changes trust, the sandbox, protected files, accounts or tokens. So bad code must still pass the reviewer, the checks and your own merge.

Delete the token on [GitHub](https://github.com/settings/personal-access-tokens), then run `pulsar pause`.
