---
name: init
description: Set up this repository for pulsar agents, or update an older setup. `pulsar setup` does the work and checks it; this skill is the conversation around it.
disable-model-invocation: true
---

What you say to the user is short and plain: the conclusion first, one fact in each sentence, a list for parallel things, and no fact lost.

The program `pulsar setup` finds, writes, checks and refuses. You supply judgement, show what it says, and explain a fault. The user gives one yes, the steps in the browser, and the first milestone.

**No `pulsar` command:** the plugin holds no program. The user runs this in a terminal, in the repository, and it starts the setup:

```bash
curl -fsSL https://raw.githubusercontent.com/LuCazzola/pulsar/main/install.sh | sh
```

**`.skills/pulsar/` or `.pulsar/` already exists:** go to "Update". One exception: when the repository has the version of `pulsar --version` and only this computer is new, do the setup.

## Setup

1. **The plan.** Run `pulsar setup plan`. It changes nothing in the repository or on GitHub. It finds a value for every setting and prints the exact changes. What it could not settle is under "Read this".
2. **Answers.** The plan is good as it is, unless you see that it is wrong. Read the repository: correct a check or a setup command that the README or the CI contradicts, and settle each item under "Read this". Ask the user only what the repository cannot tell, one question in a message. Write only what differs to a JSON file outside the repository, and run the plan again with `--answers <file>`. The names are those of `config.toml`, such as `{"checks": {"test": "make test"}, "sandbox": {"allow_read": ["~/.cache/x"]}}`, and `timezone`, `schedules`, `account`. A wrong name is refused with the right ones.
3. **The yes.** Show the last plan as it is, in a code block. Say in one line which value you changed, and why. Do not ask for a yes in the chat. Run the command on the plan's last line, by itself: Claude Code then shows the plan to the user and asks. That answer is the one yes. When this session cannot show the question, the program prints the command for the user's own terminal.
4. **The user's part.** The program prints one line for each gate: `pass`, `you` (only the user can do it), `wait`, or `FAIL`. Give the user all lines with `you` in one list, each command exactly as printed. In their own terminal, `pulsar setup` offers to run each of them.
5. **Go on.** When the user says it is done, run `pulsar setup apply`. It measures every gate again and goes on where it stopped, with no new yes. The program waits up to 12 hours for the merge, and then the checks run in real sessions: run it in the background. Give the user the address of the pull request at once. They do not wait for the checks.
6. **The end.** After the merge, the program protects the branches, runs the checks, makes the timers and runs `pulsar doctor`. A check that fails there starts no agent: correct it as under "When a gate does not pass". When all gates pass, name `pulsar page`, for the user's own terminal: it shows the agents' work and takes answers, on a phone too. Offer `/pulsar:milestone`. Say when the first agents start. `/pulsar:restless` starts them now.

## When a gate does not pass

- `FAIL` is yours: read the reason, correct the cause, and run `pulsar setup apply` again. A check that fails in the sandbox needs a cache or a host opened (`allow_read`, `allow_write`, `allowed_domains`), or a tool pointed at a folder in the working copy. Change it through a new plan, so the user sees it.
- Say who refused: GitHub (an HTTP error), pulsar's guard on this computer (a message that names it), or the program.

**Never by hand:** the timers, branch protection, tokens and keys, the program's own record. A gate that you cannot make pass stays open, and you say so.

## The agents' GitHub App

The agents act as `<app>[bot]`, so GitHub itself refuses a builder that approves its own work. The setup makes the app itself when this computer has a browser: the user presses "Create", then "Install". Else the user runs `pulsar app` in their own terminal: it takes one address out and one back.

- Neither a key nor an address with `code=` passes through this chat. Never ask for one.
- Nothing else is needed on GitHub: no webhook and no client secret.
- One more computer for the same project: `pulsar app` says where to get a key, and the user runs `pulsar app --key <file>`.

## Update

Nothing in the repository is replaced without a yes. The team is this person's own: it lies on their computer, went over by itself at the first start of this version, and keeps its times, models and limits. Texts that the project had changed wait for this person's yes: they run `pulsar accept` in their own terminal. Say so first. When a run could start in the middle, pause (`pulsar pause`), and resume at the end. An old `.pulsar/` moves first: `git mv .pulsar .skills/pulsar`.

1. **Compare.** Run `pulsar compare`, and read [the changelog](https://github.com/LuCazzola/pulsar/blob/main/CHANGELOG.md) from the repository's version up. Tell the user the two versions, and what is new in a few lines.
2. **Old files.** Lines with `old` are from before 0.3.19: agents, constellations, the guard, texts, hooks. This version does not use them. It also cannot bring them over to this computer: when `setup clean` stops for that reason, the user goes to 0.3.22 first. `pulsar setup clean` opens the pull request that takes them out. It asks a person, so the user runs it in their own terminal, after `pulsar accept`. It also adds `notes/<agent>.md` with what the project had written for an agent, and keeps the project's own rules. Read those notes with the user. The pull request waits until everybody who runs pulsar here has this version: an older one stops without these files.
3. **The rest.** Offer `new` and `update` together; on a yes, `pulsar compare --apply <path> …`. For `changed`, show `pulsar compare --diff <path>` and let the user choose. In `CLAUDE.md`, replace only the section `## pulsar`.
4. **Configuration.** Add each key that `config.toml` lacks, with the template's comment and default. The defaults change nothing. Name the keys that change what the agents do, and ask for each: `[trust]`, `[merge]`, `[budget]`, and `[ci] runs_checks` (true when the CI on GitHub runs the same full checks). `[review] scope` is always a question: a repository without it behaves as `agents`, which is also the recommended answer. Delete `[report] sheet` and `[notify]`: they do nothing since 0.2.
5. **The app.** Without the app, no agent runs. When it is missing, the user runs `pulsar app`; then write its name in `[identity] github_app`.
6. **The pull request.** When the checks, the setup or `[sandbox]` changed, let the user run `pulsar verify` in their own terminal first: it runs settings that this computer did not accept yet, so a person says yes. Write the total that it prints as `[ci] check_minutes`. Run `pulsar compare --stamp`, commit on a branch, and open a pull request.
7. **After the merge,** on each computer that runs this repository's agents: `pulsar setup plan`, and its command after the user's yes, as in "Setup". It replaces the runner, makes what is missing on GitHub, runs the checks again when their settings changed, and runs `pulsar doctor`. When it says that somebody changed the installed runner, ask before you replace it: the change is lost.

Report what was replaced, what was kept and what is left open.
