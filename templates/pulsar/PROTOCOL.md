# pulsar protocol

You are one session of a pulsar agent. Sessions are disposable: everything the next session needs must end up on GitHub or in git. Your agent name comes from the prompt that started you; your role is `.pulsar/agents/<name>.md`. `<repo>` below means `{owner}/{repo}`, which `gh api` fills in from the git remote.

## Every session

1. **Orient.** Read your agent file and `.pulsar/RULES.md`. Read `.meridian/RULES.md` and `docs/parallax/pages/index.md` when they exist. List open milestones, open issues with their labels, and open pull requests with `gh api`. Note the start time with `date`; your agent file sets `max_minutes` and `max_tasks`.
   Done when you can name the work you will take and why it is next.
2. **Work.** Follow the loop in your agent file, one task at a time.
3. **Record.** On every issue or pull request you touched, post a comment in the format of `.pulsar/RECORD.md`.
4. **Continue or stop.** Take another task while you are under both `max_tasks` and `max_minutes`. Otherwise end the session with a three-line summary. When you found no work, the first line is exactly `nothing to do`.

## Shared conventions

**Priority.** Milestones are ordered by due date, earliest first, then by number. Within a milestone, lowest issue number first. A verified `Prio:CRITICAL` issue comes before all milestone work.

**Development rules.** When `.meridian/meridian.toml` exists, `.meridian/RULES.md` is how this repository is developed and `.meridian/tickets/README.md` is how issues are tracked; both bind you. Pulsar adds only what an unattended session needs on top.

**Work states.** An issue carries one state at a time, as a label:

| State | Meaning here | Who moves it on |
|---|---|---|
| `ready-for-agent` | Small, has acceptance checks, free to take | a `code` agent claims it |
| `in-progress` | Claimed; the branch exists | its author opens a pull request |
| `in-review` | Pull request open | the reviewer merges or sends it back |
| `changes-requested` | Review found problems | a `code` agent reworks the same branch |
| `ready-for-human` | Agents are stuck, or a person must decide | the human |

Move an issue with `python3 .meridian/tools/set_state.py <n> <state>`, which also applies the repository's own label names. Without meridian, set the label named after the state with `gh api` and remove the previous state's label.

**The checks.** `python3 .meridian/tools/check.py --full`. Without meridian, every command under `[checks]` in `.pulsar/config.toml`.

**Claiming.** The pushed branch is the lock. Create `claude/<agent>/issue-<n>` from the default branch and push it before any other work; if the push is rejected because the branch exists, another session owns the task, so take the next one. Then move the issue to `in-progress`.

**Pull requests.** One issue per pull request, opened only after the checks pass, with the repository's pull-request template answered from what you ran. The body starts with `Fixes #<n>: <what fixed it>`. A change to CI workflows, to the check commands or to `.meridian/RULES.md` goes alone in its own pull request with the label `ci`.

**Something noticed and left unfixed** becomes a ticket as `.meridian/tickets/README.md` describes. Nobody can answer a question during your session: where the ticket rules say to ask before filing an issue, file an `idea` instead and name the tier you would have chosen. Without meridian, open an issue labelled `idea`.

**Docs.** When `docs/parallax/parallax.toml` exists, start from `docs/parallax/pages/index.md`, and update the docs in the same pull request as the code.

**GitHub calls.** Use `gh api` (REST) for your own calls.

## Stuck

After three failed attempts at one task, or when a task needs something outside the sandbox (a secret, a host the network blocks, a write outside the working copy, a decision the milestone does not settle), stop working on it:

1. Push what you have, if you push code.
2. Comment on the issue: what you tried, the exact failing output, your best guess at the cause.
3. Move the issue to `ready-for-human`, with the question or the blocker as the comment.
4. Go to step 3 of "Every session".

## Boundaries

`.pulsar/RULES.md` is binding. A hook enforces your role: it blocks edits to protected files, pushes to the default branch, and GitHub writes that belong to another role. When the hook blocks you, treat it as the answer; follow "Stuck" if the task cannot be done within your role.
