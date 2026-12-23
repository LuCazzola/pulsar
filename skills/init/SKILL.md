---
name: init
description: Set up this repository for pulsar agents, or update an older setup. `pulsar setup` does the work and checks it; this skill is the conversation around it.
disable-model-invocation: true
---

Everything you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`: the conclusion first, short sentences, lists, and no fact lost to brevity.

The program `pulsar setup` finds, writes, checks and refuses. You supply judgement, show what it says, and explain a fault. The user gives one yes, the steps in the browser, and the first milestone.

**`.skills/pulsar/` or `.pulsar/` already exists:** go to "Update". One exception: when the installed version is the plugin's own and only this computer is new, do the setup.

## Setup

1. **The plan.** Run `pulsar setup plan`. It changes nothing in the repository or on GitHub. It finds a value for every setting and prints the exact changes. What it could not settle is under "Read this".
2. **Answers.** The plan is good as it is, unless you see that it is wrong. Read the repository: correct a check or a setup command that the README or the CI contradicts, and settle each item under "Read this". Ask the user only what the repository cannot tell, one question in a message. Write only what differs to a JSON file outside the repository, and run the plan again with `--answers <file>`. The names are those of `config.toml`, such as `{"checks": {"test": "make test"}, "sandbox": {"allow_read": ["~/.cache/x"]}}`, and `timezone`, `schedules`, `account`. A wrong name is refused with the right ones.
3. **The yes.** Show the last plan as it is, in a code block. Say in one line which value you changed, and why. Do not ask for a yes in the chat. Run the command on the plan's last line, by itself: Claude Code then shows the plan to the user and asks. That answer is the one yes. When this session cannot show the question, the program prints the command for the user's own terminal.
4. **The user's part.** The program prints one line for each gate: `pass`, `you` (only the user can do it), `wait`, or `FAIL`. Give the user all lines with `you` in one list, each command exactly as printed. In their own terminal, `pulsar setup` offers to run each of them.
5. **Go on.** When the user says it is done, run `pulsar setup apply`. It measures every gate again and goes on where it stopped, with no new yes. The checks run in real sessions, and the program waits up to 12 hours for the merge: run it in the background. Give the user the address of the pull request.
6. **The end.** After the merge, the program protects the branches, makes the timers and runs `pulsar doctor`. When all gates pass, name `pulsar page`, for the user's own terminal: it shows the agents' work and takes answers, on a phone too. Offer `/pulsar:milestone`. Say when the first agents start. `/pulsar:restless` starts them now.

## When a gate does not pass

- `FAIL` is yours: read the reason, correct the cause, and run `pulsar setup apply` again. A check that fails in the sandbox needs a cache or a host opened (`allow_read`, `allow_write`, `allowed_domains`), or a tool pointed at a folder in the working copy. Change it through a new plan, so the user sees it.
- Say who refused: GitHub (an HTTP error), pulsar's guard on this computer (a message that names it), or the program.

**Never by hand:** the timers, `[sandbox] verified`, branch protection, tokens and keys, the program's own record. A gate that you cannot make pass stays open, and you say so.

## The agents' GitHub App

The agents act as `<app>[bot]`, so GitHub itself refuses a builder that approves its own work. The setup makes the app itself when this computer has a browser: the user presses "Create", then "Install". Else the user runs `pulsar app` in their own terminal: it takes one address out and one back.

- Neither a key nor an address with `code=` passes through this chat. Never ask for one.
- Nothing else is needed on GitHub: no webhook and no client secret.
- One more computer for the same project: `pulsar app` says where to get a key, and the user runs `pulsar app --key <file>`.

## Update

Nothing is replaced without a yes, and a file that the user changed is never overwritten unseen. The agents keep their timers. When a run could start in the middle, pause them first (`pulsar pause`), and resume at the end. An old `.pulsar/` moves first: `git mv .pulsar .skills/pulsar`, and the hook in `.claude/settings.json` gets the new path.

1. **Compare.** Run `python3 "${CLAUDE_PLUGIN_ROOT}/scripts/compare.py"`, and read `${CLAUDE_PLUGIN_ROOT}/CHANGELOG.md` from the installed version up. Tell the user the two versions, what is new in a few lines, then four lists:
   - **The same**: a count.
   - **Changed by the user**: `yours` (the template did not change: it stays) and `changed` (the template changed too).
   - **New or changed in the templates**: `new` and `update` (the user never touched these).
   - **Left old at the last update**: `behind`, in one line with the paths. Replace one only on a yes.
2. **Files.** Offer `new` and `update` together; on a yes, `compare.py --apply <path> …`. For each `changed` file show `compare.py --diff <path>` and let the user take the template, keep theirs, or merge the two by hand. A constellation renamed in the templates is offered as a rename of the user's file, keeping its schedule. An agent file that the user tuned (model, effort, limits) keeps those lines when the rest is taken from the template.
3. **Rules.** `RULES.md` is compared row by row, and the rows under "Project rules" are the user's. For each row marked `update`, `new` or `changed`, show the installed row and the template's row together, and replace or add it only on a yes. A row marked `taken` is a new rule of pulsar whose number the user gave to a rule of their own. On a yes, move the user's rule to the next free number, change every mention of its old number in the repository, and add pulsar's row under its own number.
4. **Configuration.** Add each key that `config.toml` lacks, with the template's comment and default. The defaults change nothing. Name the keys that change what the agents do, and ask for each: `[trust]`, `[merge]`, `[budget]`, and `[ci] runs_checks` (true when the CI on GitHub runs the same full checks). `[review] scope` is the exception, and is always a question: a repository without it behaves as `agents`, which is also the recommended answer. With `agents`, copy `templates/github/workflows/pulsar-owner.yml` to `.github/workflows/`. Delete `[report] sheet` and `[notify]`: they do nothing since 0.2.
5. **Shared files.** For `merge` on `.claude/settings.json`, add or correct the hooks that the report lists, and keep every other entry. In `CLAUDE.md`, replace only the section `## pulsar`.
6. **Branches.** When the installed files still say `claude/`, the agents' branches move to `agents/pulsar/`, and their pull requests merge into `agents/pulsar/main`, no longer into the default branch. Say so: from now on the user merges the one pull request from `agents/pulsar/main`. A constellation file that names `target` keeps it; offer to drop the line when it names the default branch. The reviewer finishes or closes the open pull requests from `claude/` branches. Pause before this step.
7. **The app.** Without the app, no agent runs. When it is missing, the user runs `pulsar app`; then write its name in `[identity] github_app`.
8. **The pull request.** When the checks, the setup or `[sandbox]` changed, let the user run `pulsar verify` in their own terminal first: it runs settings that this computer did not accept yet, so a person says yes. Write the total that it prints as `[ci] check_minutes`. Run `compare.py --stamp`, commit on a branch, and open a pull request. Tell the user that a computer with an older runner starts no agent after the merge, until item 9 is done there.
9. **After the merge,** on each computer that runs this repository's agents: `pulsar setup plan`, and its command after the user's yes, as in "Setup". It replaces the runner, makes what is missing on GitHub (labels, the milestone, protection), runs the checks again when their settings changed, brings the timers in step and runs `pulsar doctor`. The account, the schedules and the settings stay as they are. When it says that somebody changed the installed runner, ask before you replace it: the change is lost.

Report what was replaced, what was kept and what is left open.
