---
name: init
description: Set up this repository for pulsar agents - sandbox, rules, protocol and the first agent.
disable-model-invocation: true
---

Everything you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`: the conclusion first, short sentences, lists, and no fact lost to brevity.

Set up the current repository so scheduled Claude Code agents can advance it. Templates live in `${CLAUDE_PLUGIN_ROOT}/templates`. Write everything in the target repository in English.

Two cases change the steps below; read the one that applies first.

**The repository already has work in it** (code, issues, milestones, pull requests). Nothing of it is touched without a yes. Before the interview, read and report in one short list:

- **Milestones:** each open one, checked against the table in `${CLAUDE_PLUGIN_ROOT}/skills/milestone/SKILL.md`. Name the ones the planner cannot work from and offer to complete them by that skill's interview. An open milestone the agents must leave alone gets closed or loses its due date by the user, not by you.
- **Issues:** the agents take only issues in the work state `ready-for-agent`, opened by the user, by the agents, or by a person in `[trust] people`. Open issues without a work state stay untouched; ask which ones the agents may take, and label only those.
- **Pull requests and branches:** the agents work on branches named `agents/pulsar/<agent>/<name>`. Their pull requests merge into the collection branch `agents/pulsar/main`, which the runner makes and keeps in step with the default branch. Nothing of theirs reaches the default branch by itself: the runner keeps one pull request open from `agents/pulsar/main`, and the user approves it (`pulsar approve <pr>`) and merges it when they want the default branch up to date. Existing branches are protected from the agents. Say this in these words; it is what the user must know to work beside the agents.
- **CI and checks:** use the commands the existing CI runs, so the agents' checks and the CI agree.
- **The human's own flow:** step 5 protects the default branch for administrators too. Say plainly that from then on the user also merges through pull requests, and get a yes before it.

**An older `.pulsar/` exists** (pulsar before 2026-12-20). Move it with `git mv .pulsar .skills/pulsar`, point the hook in `.claude/settings.json` at the new path, and go on as for an update.

**`.skills/pulsar/` already exists.** This is an update, not a setup: do the section "Update" at the end of this file, and none of the numbered steps it does not name.

## 1. Preconditions

- The directory is a git repository with a GitHub remote, and `gh api repos/{owner}/{repo}` succeeds.
- The working tree is clean.
- The `gh` login can push a workflow file. Step 4 adds `.github/workflows/pulsar-owner.yml`, and GitHub refuses that push without the scope `workflow`. When `gh auth status` lists `Token scopes:` without `workflow`, the user runs `gh auth refresh -h github.com -s workflow` in a terminal now, not at the last step. On a machine with no screen (over SSH) the command cannot open a browser. Tell the user before they run it: open https://github.com/login/device on any other device, type the code that the terminal shows, and keep the terminal open until it says the login is done.

Stop and say what is missing if one fails.

**The person's own steps, in one list.** Some steps only the person can do. Find out now which are done, and show one list before the interview, in three groups: done, needed now, needed later. Show it again, shorter, at each stop. The steps:

| Step | Who | Check |
|---|---|---|
| The scope `workflow` for `gh` | the person, in a terminal | `gh auth status` |
| Timers that outlive the login | the person: `loginctl enable-linger` | `loginctl show-user "$USER" -p Linger` |
| The Claude account the agents use | the person chooses; you run `pulsar account` | item 1 of step 5 |
| The AppArmor profile of bubblewrap (Ubuntu) | the person, with `sudo` | item 2 of step 5 |
| The agents' GitHub App (or two personal tokens) | the person, on GitHub and in a terminal | `pulsar app` (`pulsar tokens`) |
| Branch protection | a yes; you apply it | item 5 of step 5 |
| With the app: protection of `agents/pulsar/main` | a yes; you apply it | step 8, after the first sync |
| The answers of the interview | the person | step 3 |
| `pulsar approve <pr>`, then the merge of the setup | the person | step 8 |

When something is refused, say who refused it: GitHub (an HTTP error, a push refused by the remote), or pulsar's guard on this machine (a message that names `guard.py` or pulsar). The two need different fixes.

## 2. Sibling plugins

Pulsar works alone, and works better beside two independent plugins. Check for each, recommend it when its skill is available and its marker is absent, and wait for the user's choice:

- **azimuth** (`.skills/azimuth/azimuth.toml`, set up with `/azimuth:init`): development rules, the check commands, tickets and work states. With it, agents follow `.skills/azimuth/RULES.md` and run `.skills/azimuth/tools/check.py`; `[checks]` in `.skills/pulsar/config.toml` stays empty.
- **parallax** (`docs/parallax/parallax.toml`, set up with `/parallax:init`): docs that follow the code. With it, agents start every session from its pages and keep them current.

With azimuth present, read `[tickets] auto_file_issues` in `.skills/azimuth/azimuth.toml` and tell the user that where it says to ask first, unattended agents file an idea instead of an issue.

## 3. Interview

Ask only what the repository cannot tell you. Inspect it first (languages, manifests, existing CI, tests), then ask in one round:

- **Checks:** only without azimuth. Confirm the commands you found for test, lint and build, or ask for them. An empty repository has none yet.
- **Project rules:** rules every agent must obey beyond the built-in ones. For each, agree on what enforces it (a check command, a hook pattern). A rule with no enforcement goes into the builder's agent file as guidance instead.
- **Protected files:** what only the human changes, for `[protect] paths`. Propose the steering files, the CI workflows, and the files that decide what the checks run (test and lint configuration, tolerances); the user confirms the list. Pulsar's own files, and the settings and tools of azimuth and parallax, are protected already: do not list them.
- **Environment:** the command that builds a fresh clone, for `[environment] setup`. Run it once in a clean clone on this machine before writing it down: a lockfile for another platform fails here, not at 3 a.m. Ask whether a `plan` agent (the planner, the reporter) runs anything the setup provides; if so, set `setup_roles = ["plan", "code", "review"]`.
- **Which pull requests the reviewer decides** (`[review] scope`). Ask it as a question, with the recommendation first:
  - `agents` (recommended): only the agents' own pull requests. The user's own merge with no review, through `.github/workflows/pulsar-owner.yml`, and pulsar stays out of the user's daily work.
  - `all`: the user's too. Nothing merges without the reviewer, and a pause stops the user's merges.
- **Trusted people** (`[trust] people` in `config.toml`): who else, by GitHub login, may open work for the agents and answer their questions. Nobody by default. The text of everybody else stays away from the agents. When an organization owns the repository, name at least the user: an organization is no person, so nobody is trusted without it.
- **Constellations:** which of `nightly-dev` (planner, builder, reviewer), `morning-report` (reporter), `weekly-upkeep` (gardener, reviewer), `midday-triage` (planner) and `hotfix` (builder, reviewer; by hand only) to install (all five by default), when each starts, and the time zone.
- **Builder method:** `lion` (one session does everything; cheap, the default) or `elephant-goldfish` (the session plans and reviews, memoryless subagents implement; costs more usage, catches more). Schedules are systemd calendar expressions such as `*-*-* 03:00:00`; check one with `systemd-analyze calendar`.
- **Milestones:** when no open milestone is fit for the planner, the first one to three, each a sentence on the outcome for now; step 7 completes them.

## 4. Install files

Fill every file first, and install the guard's hook last: from then on the guard asks the person for a yes on each edit of `.skills/pulsar/`.

1. Copy `templates/pulsar/` to `.skills/pulsar/`.
2. Fill `.skills/pulsar/config.toml` (`[checks]`, `[environment] setup`, `[review] scope`, `[schedule] timezone`), each constellation's `schedule`, the builder's `method`, and the "Project rules" table in `RULES.md` from the interview.
3. Append `templates/CLAUDE.section.md` to `CLAUDE.md`, creating the file if needed.
4. Copy `templates/github/workflows/pulsar-owner.yml` to `.github/workflows/pulsar-owner.yml`, also when the scope is `all`: the workflow reads the setting and then does nothing. It runs on GitHub Actions, a few seconds for each pull request of the user; say so.
5. Merge `templates/claude/settings.json` into `.claude/settings.json`, keeping existing entries. This installs the guard's hook.

Done when `echo '{"tool_name":"Edit","tool_input":{"file_path":".skills/pulsar/RULES.md"}}' | CLAUDE_PROJECT_DIR=. python3 .skills/pulsar/hooks/guard.py` exits with status 2.

## 5. Sandbox

On a public repository, where issues can hold text written by anyone, also set `deny_read = ["~"]` under `[sandbox]` and open only what the build needs with `allow_read` and `allow_write`.

What to open, and what to keep shut:

- **A cache is fine** (`~/.cache/uv`, `~/.cache/pip`, `~/.npm`): it holds downloads, and a wrong entry costs a download.
- **A folder of installed tools is not** (`~/.local/share/uv/tools`, `~/.local/bin`, a global `node_modules`): other projects run what is in it, outside any sandbox. When a check wants to write there, point the tool at a folder inside the working copy instead: for uv, `UV_TOOL_DIR="$PWD/<a git-ignored folder>"` in the check command or the setup.
- **Never a folder above one of them.** `~/.local/share/uv` holds the tools and the credentials of uv. A Python that uv installed needs `~/.local/share/uv/python`, and only that. `pulsar doctor` fails a folder that holds a tool folder.
- **The working copy needs nothing:** each session runs in its own clone, which stands alone. Do not open pulsar's own folder (`~/.local/share/pulsar`).
- Run `pulsar verify` before you call the sandbox verified. It copies this checkout as it is now, runs the setup, and runs each check command in the sandbox of a run, with the settings a run uses. It prints one line for each check. A check that needs a path the sandbox hides fails here, not at night.

Agents run on this machine as headless sessions in auto mode. Every item must pass before the sandbox counts as verified. Show the user the list with a pass or fail for each.

1. **Runner.** Run `pulsar install`. It links the command `pulsar` into `~/.local/bin` when that folder is on the PATH, because only a Claude Code session has the plugin's `bin` folder on its PATH. When it prints a full path instead, use that path in every command you give the user to run in a terminal. `claude`, `git`, `gh`, `bwrap` and `socat` are on the PATH, and `openssl` too for the agents' app, and `loginctl show-user "$USER" -p Linger` says `yes` (otherwise timers stop when the user logs out; the fix is `loginctl enable-linger`).
   **The Claude account.** The agents' sessions draw on one Claude account's plan, and the page of step 6 lives in one account. Run `pulsar account`: it names the account the sessions use (`~/.claude` by default), whether it is logged in, and the other accounts on this machine. Ask which one the agents use, recommending the one shown, and run `pulsar account <its folder>` for another. Claude Code keeps one login in each configuration folder: `claude` uses `~/.claude`, and an alias such as `CLAUDE_CONFIG_DIR=~/.claude-personal claude` uses that folder. When this session's account (`CLAUDE_CONFIG_DIR`, `~/.claude` when unset) is not the chosen one, say that the page of step 6 must be made from a session of the chosen account, and that a session on another account in this repository changes nothing: `pulsar sync` only notes it.
2. **Bash sandbox.** `claude -p "Run the command: true" --settings '{"sandbox":{"enabled":true,"failIfUnavailable":true}}' < /dev/null` starts and succeeds. On Ubuntu it can fail with an AppArmor message about user namespaces; the fix is to install bubblewrap's AppArmor profile as described at https://code.claude.com/docs/en/sandboxing, which needs `sudo` and is the user's step.
3. **Network allowlist.** `[sandbox] allowed_domains` in `config.toml` lists GitHub plus only the hosts the project's checks need (package indexes, dataset hosts). Propose the list from the manifests and confirm it.
4. **The agents' identity on GitHub.** Two ways. Recommend the first, and say why in one line: GitHub itself then refuses a builder that approves its own work, where with the second only the guard does.

   **A. The agents' own GitHub App.** No second account. The agents act as `<app>[bot]`, and the runner asks GitHub for a token of one hour for each session, with only that role's permissions. Run `pulsar app` from the repository's folder and show its output as it is, in a code block: numbered steps, then the link alone on the last line. Do not retell the steps in your own words, and do not move the link into a sentence. Before the output, tell the user these facts in a short list:
   - The steps happen in two places: GitHub in the browser (steps 1 to 6), then their own terminal on this machine (steps 7 and 8), not this session. The command refuses to run in a Claude session, so the key never passes through the chat. Never ask for the key or a path to it in the chat.
   - They run the terminal steps from the repository's folder, or from anywhere as `pulsar app <repo>`.
   - The key is the `.pem` file that the browser downloads. It can stay where the browser put it. `pulsar app --save --key <the full path of the file>` copies it to `~/.config/pulsar/<repo>.app.pem`, readable by them only. Then they delete the downloaded file: pulsar uses only its own copy. A lost key is replaced with a new key on GitHub and a new `--save`.
   - Nothing else is needed on GitHub: no webhook (the Webhook URL stays empty) and no client secret.
   - When the browser is on another computer (the machine is reached over SSH), they copy the file over with `scp`, or paste the key into the hidden prompt of `pulsar app --save`.

   When the user says it is done, run `pulsar app` again: with the app saved it tests the key, the installation and a token for each role, one line each. When no line says FAIL:
   - Write `github_app = "<the app's name, as the command prints it>"` under `[identity]` in `config.toml`.
   - Tell the user that step 8 protects `agents/pulsar/main` after a yes: the runner makes that branch at the first sync, after the merge.
   - When personal token files exist, the runner no longer reads them: tell the user to delete the tokens on GitHub and the files.

   **B. Personal tokens, one per role,** for a user who wants no app. Run `pulsar tokens` and show its output to the user as it is. It prints the file names the runner reads for this repository, two links to GitHub's page for a new token, and the steps. Each link fills in the token's name (`<repo>-pulsar-agents`, `<repo>-pulsar-review`), an end in 90 days and the permissions. The user still chooses "Only select repositories" and this repository on the page: GitHub takes no link parameter for it. The two tokens:

   | File | Token | Why |
   |---|---|---|
   | `<name>.env` | Read and write on contents, issues and pull requests. **No** commit statuses. | Every role reads it. A session that builds or plans cannot post the status that unlocks a merge, whatever it runs. |
   | `<name>.review.env` | The same, plus read and write on commit statuses. | Only the reviewer's sessions read it. |

   The user saves each token with `pulsar tokens --save agents` and `pulsar tokens --save review`, in their own terminal. The input is hidden, and the file gets mode 600. Never ask for a token in the chat, and never read or print a file's contents: the command refuses to run in a Claude session. After the save it asks GitHub whether the token reads the repository, when it ends, and whether it can post a commit status. The token for every role must not; the reviewer's must. Run `pulsar tokens` again to see that no line says `problem`. The remote must be HTTPS with `gh auth setup-git` in place so `git push` uses the same token. Without the files, sessions fall back to the user's full GitHub login, which fails this item, and the preflight refuses to start a constellation.
5. **Branch protection.** The default branch requires a pull request, requires the status check `pulsar/review`, and applies to administrators (`enforce_admins`), because without an app the agents push with the user's own GitHub identity. Read the current state with `gh api repos/{owner}/{repo}/branches/<default>/protection`. If it is missing, show the exact change and apply it only after the user agrees. Give the status its source with `"checks":[{"context":"pulsar/review","app_id":-1}]`, never with `contexts`: `-1` is any source, and here the user's workflow, `pulsar approve` and the reviewer all post it. With `contexts`, GitHub picks the app that posted the status last and refuses the others. Applying it also stops the user from pushing to the default branch directly; say so. With `[review] scope = "agents"` the user's own pull requests get the status from the workflow and merge as before; only the agents' wait for the reviewer. With `"all"`, say this too: nothing merges without the reviewer's status, so while pulsar is paused the user's own pull requests cannot merge either. `pulsar waiting` lists them, `pulsar review <pr>` reviews one during a pause, and `pulsar approve <pr>` is the user's own approval when no reviewer can run.
6. **Guard hook.** The check at the end of step 4 passed.
7. **Labels.** Create the label `ci` (`gh api repos/{owner}/{repo}/labels`). The work-state labels depend on azimuth:
   - **With azimuth:** create none. Azimuth owns the states and may give a state another label name (`[labels]` in `.skills/azimuth/azimuth.toml`); a second label for the same state would show an issue in two states. Run `python3 .skills/azimuth/tools/set_state.py --stray`: it lists state labels the mapping does not use. Offer to delete each, after moving its issues with `set_state.py`.
   - **Without azimuth:** one label per work state: `ready-for-agent`, `in-progress`, `in-review`, `changes-requested`, `blocked`, `ready-for-human`.

8. **Checks and login in the sandbox.** `pulsar verify` passes for every check and for the login: it ends with a short session that reads GitHub and tries a push without making it. After a change to the app or a token, `pulsar verify --login` runs that test alone. It prints how long each check took and the total: write the total as `[ci] check_minutes`. A session may then run one shell command 1.5 times as long; without the key, Claude Code stops a command after 2 minutes and a long check never finishes.
9. **Time.** Ask whether the CI on GitHub runs the same full checks on every pull request. When it does, set `[ci] runs_checks = true`: the reviewer takes the CI's result and does not run the checks a second time. When the checks take more than 10 minutes, each task costs that time at least twice (the builder before the pull request, the reviewer or the CI before the merge). Propose, and write on a yes:
   - builder: `max_minutes` = 60 + 3 × the check time; `max_tasks` = 2, or 1 when the checks take more than 30 minutes.
   - reviewer: `max_minutes` = 30 + 2 × the check time when it runs the checks itself, else 60; `[ci] wait_minutes` = the CI's own time plus 15.
   - Say what it means for a night: `nightly-dev` runs up to `max_rounds` rounds of builder and reviewer. Name the hour when the last round can end, and move the reporter's schedule after it when the two would meet.

When all pass, set `[sandbox] verified` to today's date. If any fails, leave it empty and tell the user what remains.

## 6. The project on a phone

The human checks the project from a phone on a page named `<repo>:Pulsar`, an artifact in their Claude account. It shows the report, what waits for them, milestones, open work, constellations and the last runs. The runner keeps it current by itself: after each constellation pass it writes the state to a Claude Sheet in the user's account, and the page reads that sheet through Claude Docs. This works the same for a public and a private repository, and nothing goes to GitHub. Each write is one short session.

Creating the page needs tools to publish an artifact. Without them, say that the page must be created from a session that has them, and go on. The user may also want no page. On a yes:

1. Create an artifact of the Sheets type titled `<repo>:Pulsar data`, and put its link in `sheet` under `[report]` in `.skills/pulsar/config.toml`.
2. Copy `${CLAUDE_PLUGIN_ROOT}/templates/artifact/index.html`. Replace `__OWNER__` and `__REPO__`, and `__SHEET__` with the sheet's link. Replace `__LOGO__` with the repository's logo as a `data:image/...;base64,` URI (png, jpeg, webp, gif or svg, at most 300 kB; look for an image named `logo` and for the first image of the README, and the user confirms), or with nothing when there is none: the page then shows the first letter of the name.
3. Publish it with the title `<repo>:Pulsar`, then declare its capability: `{"mcp": {"servers": [{"server": "Claude Docs", "tools": ["read"]}]}}`.
4. Give the user the link once. The page is empty until the first pass. `pulsar publish` fills it now: a Claude session writes the sheet, which takes two or three minutes.

## 7. Milestones

First the milestone `Issueless`, in every repository: it holds every open issue no other milestone claims, it is never closed, and the planner works through it after the dated milestones. Create it when it is missing, with no due date:

```bash
gh api "repos/{owner}/{repo}/milestones" -f title="Issueless" -f description="Every open issue that no other milestone claims. Its goal is its name: no open issue left. Always open; the planner fills it, questions its oldest issues against the code, and moves an issue out when another milestone needs it."
```

Tell the user what it does to existing issues: the planner puts each open issue of theirs that has no milestone into it, and closes the ones the code has overtaken, each with its evidence.

Write each milestone from the interview as `${CLAUDE_PLUGIN_ROOT}/skills/milestone/SKILL.md` describes: the same interview, description and command. The planner writes the tasks on its first run. Later milestones come from `/pulsar:milestone`.

## 8. Commit and hand over

Commit the new files on a branch named `pulsar-init` and open a pull request (the default branch is now protected). The workflow that passes the user's own pull requests is in this pull request, so it does not run for it yet: tell the user to run `pulsar approve <pr>` for this one, then to merge it and to say so. Then use the `sync` skill: it creates the timers, and the collection branch `agents/pulsar/main`. If the user merges it later, the timers appear at the next session opened in this repository, through the hook installed in step 4. `pulsar run <repo>-nightly-dev` starts a first run by hand.

**With the agents' app,** protect each collection branch once it exists (`agents/pulsar/main`, and the `target` of any constellation under `agents/pulsar/`): a pull request and the status `pulsar/review` required, administrators not bound, because the runner brings the default branch in with the user's own login at each sync. With the app's tokens no agent can then push to it. Show the change and apply it only after a yes: `gh api -X PUT repos/{owner}/{repo}/branches/<branch>/protection --input -` with `{"required_status_checks":{"strict":false,"checks":[{"context":"pulsar/review","app_id":<the app's id>}]},"enforce_admins":false,"required_pull_request_reviews":{"required_approving_review_count":0},"restrictions":null}`. The app's id is the number that `pulsar app` prints beside its name. Never use `contexts` here: GitHub then takes the status from the app that posted it last, such as GitHub Actions, and refuses every merge of the reviewer (HTTP 405). `pulsar doctor` checks the source, and prints the command that corrects it.

## Update

For a repository where pulsar is already installed. Nothing is replaced without a yes, and a file the user changed is never overwritten unseen. The agents keep their timers during the update; pause them first (`pulsar pause`) when a run could start in the middle, and resume at the end.

1. **Compare.** Run `python3 "${CLAUDE_PLUGIN_ROOT}/scripts/compare.py"`, and read `${CLAUDE_PLUGIN_ROOT}/CHANGELOG.md` from the installed version up. Tell the user the installed version and the plugin's, then what is new in a few lines, then four lists:
   - **The same**: a count.
   - **Changed by the user**: `yours` (the template did not change: it stays) and `changed` (the template changed too).
   - **New or changed in the templates**: `new` and `update` (the user never touched these).
   - **Left old at the last update**: `behind`, in one line with the paths. Nobody changed these, and the template did not change since. Replace one only on a yes.
2. **Files.** Offer `new` and `update` together; on a yes, `compare.py --apply <path> …`. For each `changed` file show `compare.py --diff <path>` and let the user take the template, keep theirs, or merge the two by hand. `yours` stays. A constellation renamed in the templates is offered as a rename of the user's file, keeping its schedule. An agent file the user tuned (model, effort, limits) keeps those lines when the rest is taken from the template.
3. **Rules.** `RULES.md` is compared row by row, and the rows under "Project rules" are the user's. For each row marked `update`, `new` or `changed`, show the installed row and the template's row together and replace or add it only on a yes. A row marked `taken` is a new rule of pulsar whose number the user gave to a rule of their own: on a yes, move the user's rule to the next free number, change every mention of its old number in the repository, and add pulsar's row under its own number.
4. **Configuration.** Add each key that `config.toml` lacks, with the template's comment and default. Every new key is off or neutral by default; name the ones that change what the agents do and ask for each: `[trust]` (whose issues and answers the agents take, as in step 3), `[merge]` (which pull requests the owner merges), `[budget]`, `[notify]`, `[ci]` (step 5, items 8 and 9: run `pulsar verify` to measure the checks). `[review] scope` is the exception, and is always a question (the one of step 3): a repository set up before it behaves as `all`, and `agents` is the recommended answer. With `agents`, install the workflow (step 4, item 4) in the same update.
5. **Shared files.** For `merge` on `.claude/settings.json`, add or correct the hooks the report lists and keep every other entry. For the section in `CLAUDE.md`, replace only that section.
6. **The runner.** Run `"${CLAUDE_PLUGIN_ROOT}/bin/pulsar" install`. It replaces the installed runner; when `pulsar doctor` (step 9) said the installed copy differs from the plugin's and the user patched it by hand, say that the patch is lost and ask first.
7. **Branches.** When the installed files still say `claude/`, the agents' branches move to `agents/pulsar/`, and their pull requests merge into `agents/pulsar/main` and no longer into the default branch. Say so, and say what the user does from now on: approve the one pull request from `agents/pulsar/main` when they want the default branch up to date. A constellation file that names `target` keeps it; offer to drop the line when it names the default branch. Open pull requests from `claude/` branches stay valid: the reviewer finishes them into the default branch or closes them. Do this step after a pause, and resume after the merge.
8. **Identity and GitHub.** Run `pulsar account`, and ask about the account as item 1 of step 5 says when other accounts are logged in on this machine. When the agents have no app, offer it once, with the reason (item 4 of step 5); a user who keeps personal tokens needs a token for the reviewer alone (`pulsar doctor` shows it). With an app and `[identity] github_app` empty, write it, and protect the collection branches as step 8 ("Commit and hand over") says. Create the milestone `Issueless` when it is missing (step 7). With azimuth installed, create no state label: its own update does that. Without it, create the label of each state added since (`blocked`).
9. **Check.** Run `pulsar doctor . --plugin "${CLAUDE_PLUGIN_ROOT}/bin/pulsar"`, then `pulsar verify --login`, and `pulsar verify` when the checks, the setup or `[sandbox]` changed. Report each line that says FAIL with its fix, and fix what the user accepts. `pulsar doctor` reads `.skills/pulsar/` from the default branch on GitHub: a line about a change that is only in this update's pull request (such as `[identity] github_app`) fails until that pull request merges. Say so, and name those lines apart from the real faults. Do not call the update done while a line fails without the user's word that it may.
10. **The page.** When `[report] sheet` is set, build the page again from `templates/artifact/index.html` with the same placeholders and publish it to the same artifact, then `pulsar publish`. Open it and look at it.
11. **Finish.** Run `compare.py --stamp`. Commit on a branch, open a pull request, and after it merges run the `sync` skill. A restless run that is going reloads the new runner by itself at its next run. Report what was replaced, what was kept and what is left open.
