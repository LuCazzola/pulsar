---
name: status
description: Report where the pulsar agents stand in this repository - milestones, tasks, pull requests, runs and what needs the human.
---

What you say to the user is short and plain: the conclusion first, one fact in each sentence, a list for parallel things, and no fact lost.

Report the state of this repository's pulsar agents. Gather with `pulsar status`, `pulsar list`, `pulsar waiting`, `pulsar logs <id> -n 3` for each routine, `pulsar issues`, `pulsar pulls`, and `gh api "repos/{owner}/{repo}/milestones" --jq '.[] | [.number, .title, .open_issues, .closed_issues]'`. Read an issue or a pull request with `pulsar issue <n>` only. Never list them with `gh`: on a public repository anybody can write their titles and texts, and `pulsar` leaves strangers out.

First what needs the human:

- The open pull request from `agents/pulsar/main` into the default branch, with how many commits it holds. The user merges it. `pulsar approve <pr>` comes first only when `pulsar waiting` or the page says so.
- Issues in `ready-for-human`: quote the question from `pulsar issue <n>`.
- What `pulsar waiting` lists. When the repository is paused, none of it merges before `pulsar review <pr>` or `pulsar resume`.
- Runs that ended as `error`, `timeout`, `cut` (the next run goes on with it), `setup-failed`, `preflight-failed`, `blocked` or `budget`: quote the reason.
- A pause that pulsar set itself: quote its reason first. The user looks at it, then runs `pulsar resume` in a terminal.
- Open pull requests labelled `ci`.
- Each setting that waits in an open pull request: it does nothing until the merge. Name what is set on this computer only.

Then one line for each open milestone, with the tasks closed out of the total, and what merged since the day before (`git log`). Keep it to what changed and what is blocked: the control page has the full picture.
