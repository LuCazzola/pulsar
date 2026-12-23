---
name: init
description: Set up this repository for pulsar agents, or update an older setup. `pulsar setup` does the work and checks it; this skill is the conversation around it.
disable-model-invocation: true
---

Everything you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`: the conclusion first, short sentences, lists, and no fact lost to brevity.

The program `pulsar setup` finds, writes, checks and refuses. You supply judgement, show what it says, and explain a fault. The user gives one yes, the steps in the browser, and the first milestone.

**`.skills/pulsar/` or `.pulsar/` already exists:** this is an update. Go to "Update". Move an old `.pulsar/` first with `git mv .pulsar .skills/pulsar`, and point the hook in `.claude/settings.json` at the new path. One exception: when the version is the plugin's own and only this computer is new, do the setup below.

## Setup

1. **The plan.** Run `pulsar setup plan`. It changes nothing in the repository or on GitHub. It finds a value for every setting, and prints the exact changes, with what it could not settle under "Read this".
2. **Answers.** The plan is good as it is, unless you see that it is wrong. Correct a check or a setup command that the README or the CI contradicts, and settle each item under "Read this", by reading the repository. Ask the user only what the repository cannot tell, one question in a message. Write only what differs to a JSON file outside the repository, `{"checks": {"test": "make test"}}`, and run the plan again with `--answers <file>`. A wrong name is refused with the names to use. They are `checks`, `environment` (`setup`), `sandbox` (`allowed_domains`, `deny_read`, `allow_read`, `allow_write`), `protect` (`paths`), `review` (`scope`), `trust` (`people`), `ci` (`runs_checks`), `timezone`, `schedules`, `method`, `account` and `identity`.
3. **The yes.** Show the last plan as it is, in a code block. Say one line: which value you changed, and why. Do not ask for a yes in the chat. Run the command on the plan's last line, by itself: Claude Code then shows the plan to the user and asks. That answer is the one yes.
   - The user wants another value: write it to the file and make a new plan.
   - The user does not want one of the actions on GitHub: leave its name out of `--allow`. The setup then waits at that gate.
   - The question cannot be shown in this session: the program says so and prints the command for the user's own terminal.
4. **The user's part.** The program prints one line for each gate: `pass`, `you` (only the user can do it), `wait`, or `FAIL`. Give the user all lines with `you` in one list, each command exactly as printed. In their own terminal, `pulsar setup` offers to run each of them. For `identity`, see "The agents' GitHub App".
5. **Go on.** When the user says it is done, run `pulsar setup apply`. It measures every gate again and goes on where it stopped, with no new yes. It runs the checks in real sessions, which can take longer than one Bash call: run it in the background, and report when it ends.
6. **The merge.** The program opens the pull request, prints its address and waits for the merge, for 12 hours at most. Give the user the address. After the merge, the program protects the branches, makes the timers and runs `pulsar doctor`, with no word from anybody. When it has ended before the merge, run `pulsar setup apply` again.
7. **The control page.** When all gates pass, name `pulsar page`, for the user's own terminal. It shows the agents' work and takes answers, on a phone too. They host nothing.
8. **The first milestone.** Offer `/pulsar:milestone`. Say when the first agents start. `/pulsar:restless` starts them now.

## When a gate does not pass

- `FAIL` is yours: read the reason, correct the cause, and run `pulsar setup apply` again. A check that fails in the sandbox needs a cache or a host opened (`allow_read`, `allow_write`, `allowed_domains`), or a tool pointed at a folder in the working copy. Change it through a new plan, so the user sees it.
- Open a cache, never a folder of installed tools or keys. The program refuses those.
- `you` with a command for `sudo`: the user runs it.
- Say who refused: GitHub (an HTTP error), pulsar's guard on this computer (a message that names it), or the program.
- `pulsar setup status` shows all gates at any time.

**Never by hand:** the timers, `[sandbox] verified`, branch protection, tokens and keys, the program's own record. A gate that you cannot make pass stays open, and you say so.

## The agents' GitHub App

The agents act as `<app>[bot]`, so GitHub itself refuses a builder that approves its own work. The setup makes the app itself when this computer has a browser: the user presses "Create", then "Install". Else the user runs `pulsar app` in their own terminal: it takes one address out and one back.

- Neither a key nor an address with `code=` passes through this chat. Never ask for one.
- Nothing else is needed on GitHub: no webhook and no client secret.
- `pulsar app --by-hand` prints the long way, for the browser alone.

A user who wants no app answers `{"identity": "tokens"}`, and `pulsar tokens` shows the steps for two personal tokens. With them only the guard, not GitHub, keeps a builder from its own approval.

## Update

For a repository where pulsar is already installed. Nothing is replaced without a yes, and a file the user changed is never overwritten unseen. The agents keep their timers during the update; pause them first (`pulsar pause`) when a run could start in the middle, and resume at the end.

1. **Compare.** Run `python3 "${CLAUDE_PLUGIN_ROOT}/scripts/compare.py"`, and read `${CLAUDE_PLUGIN_ROOT}/CHANGELOG.md` from the installed version up. Tell the user the installed version and the plugin's, then what is new in a few lines, then four lists:
   - **The same**: a count.
   - **Changed by the user**: `yours` (the template did not change: it stays) and `changed` (the template changed too).
   - **New or changed in the templates**: `new` and `update` (the user never touched these).
   - **Left old at the last update**: `behind`, in one line with the paths. Nobody changed these, and the template did not change since. Replace one only on a yes.
   A file marked `data` is the user's own: say nothing about it.
2. **Files.** Offer `new` and `update` together; on a yes, `compare.py --apply <path> …`. For each `changed` file show `compare.py --diff <path>` and let the user take the template, keep theirs, or merge the two by hand. `yours` stays. A constellation renamed in the templates is offered as a rename of the user's file, keeping its schedule. An agent file the user tuned (model, effort, limits) keeps those lines when the rest is taken from the template.
3. **Rules.** `RULES.md` is compared row by row, and the rows under "Project rules" are the user's. For each row marked `update`, `new` or `changed`, show the installed row and the template's row together and replace or add it only on a yes. A row marked `taken` is a new rule of pulsar whose number the user gave to a rule of their own: on a yes, move the user's rule to the next free number, change every mention of its old number in the repository, and add pulsar's row under its own number.
4. **Configuration.** Add each key that `config.toml` lacks, with the template's comment and default. Every new key is off or neutral by default; name the ones that change what the agents do and ask for each: `[trust]` (whose issues and answers the agents take; the user and the agents always count), `[merge]` (which pull requests the owner merges), `[budget]`, `[ci]` (run `pulsar verify`, and write the total it prints as `check_minutes`; `runs_checks = true` when the CI on GitHub runs the same full checks). `[review] scope` is the exception, and is always a question: a repository set up before it behaves as `all`, and `agents` is the recommended answer. With `agents`, copy `templates/github/workflows/pulsar-owner.yml` to `.github/workflows/` in the same update.
5. **Shared files.** For `merge` on `.claude/settings.json`, add or correct the hooks the report lists and keep every other entry. For the section in `CLAUDE.md`, replace only that section.
6. **The runner.** On each computer that runs this repository's agents: tell the user so, because one with the old runner stops after the merge. Here, run `"${CLAUDE_PLUGIN_ROOT}/bin/pulsar" install`. It replaces the installed runner; when `pulsar doctor` (item 9) said the installed copy differs from the plugin's and the user patched it by hand, say that the patch is lost and ask first.
7. **Branches.** When the installed files still say `claude/`, the agents' branches move to `agents/pulsar/`, and their pull requests merge into `agents/pulsar/main` and no longer into the default branch. Say so, and say what the user does from now on: merge the one pull request from `agents/pulsar/main` when they want the default branch up to date. A constellation file that names `target` keeps it; offer to drop the line when it names the default branch. Open pull requests from `claude/` branches stay valid: the reviewer finishes them into the default branch or closes them. Do this step after a pause, and resume after the merge.
8. **Identity and GitHub.** Run `pulsar account`, and ask which account the agents use when others are logged in on this machine; `pulsar account <folder>` changes it. When the agents have no app, offer it once, with the reason (see "The agents' GitHub App"); a user who keeps personal tokens needs a token for the reviewer alone (`pulsar doctor` shows it). With an app and `[identity] github_app` empty, write it, and protect each collection branch after a yes to the exact change: `pulsar doctor` prints the command when the source of `pulsar/review` is wrong, and "Branch protection" below has the body. Create the milestone `Issueless` when it is missing, with the description that `scripts/setup.py` holds. With azimuth installed, create no state label: its own update does that. Without it, create the label of each state added since (`blocked`).
9. **Check.** Run `pulsar doctor . --plugin "${CLAUDE_PLUGIN_ROOT}/bin/pulsar"`, then `pulsar verify --login`, and `pulsar verify` when the checks, the setup or `[sandbox]` changed. Report each line that says FAIL with its fix, and fix what the user accepts. `pulsar doctor` reads `.skills/pulsar/` from the default branch on GitHub: a line about a change that is only in this update's pull request (such as `[identity] github_app`) fails until that pull request merges. Say so, and name those lines apart from the real faults. Do not call the update done while a line fails without the user's word that it may.
10. **The page.** Name `pulsar page` when this repository is not on the control page yet. Delete `[report] sheet` and `[notify]` from `config.toml`: they do nothing since 0.2, and the user can delete the old page and its sheet in Claude.
11. **Finish.** Run `compare.py --stamp`. Commit on a branch, open a pull request, and after it merges run the `sync` skill. A restless run that is going reloads the new runner by itself at its next run. Report what was replaced, what was kept and what is left open.

### Branch protection

For an update only: `pulsar setup` does this itself. Show the change, and apply it after a yes with `gh api -X PUT repos/{owner}/{repo}/branches/<branch>/protection --input -`. GitHub replaces the whole protection: send again each setting that is there now.

- A collection branch, with the app: `{"required_status_checks":{"strict":false,"checks":[{"context":"pulsar/review","app_id":<the app's id>}]},"enforce_admins":false,"required_pull_request_reviews":{"required_approving_review_count":0},"restrictions":null}`. `gh api apps/<the app's name> --jq .id` gives the id.
- The default branch: the same with `"app_id":-1` (any source, because the workflow, `pulsar approve` and the reviewer all post there) and `"enforce_admins":true`.
