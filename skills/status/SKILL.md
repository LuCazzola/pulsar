---
name: status
description: Report where the pulsar agents stand in this repository - milestones, tasks, pull requests, runs and what needs the human.
---

Everything you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`: the conclusion first, short sentences, lists, and no fact lost to brevity.

Report the state of this repository's pulsar agents. Gather with `pulsar status` (the settings in use, and those that wait in an open pull request), `pulsar list`, `pulsar waiting`, `pulsar logs <id> -n 3` for each routine, and `gh api` for open milestones, open issues with their labels and open pull requests.

Lead with what needs the human: the open pull request from `agents/pulsar/main` into the default branch, with how many commits it holds (the user merges it; `pulsar approve <pr>` comes first only when the page names a commit that the reviewer did not approve), issues in `ready-for-human` (quote the question from the last comment), each pull request `pulsar waiting` lists (when the repository is paused, say that none of them can merge until `pulsar review <pr>` or `pulsar resume`), runs whose outcome is `error`, `timeout`, `cut` (the next run goes on with it), `setup-failed`, `preflight-failed`, `blocked` or `budget` (quote the reason), and open pull requests labelled `ci`. Name what is set on this machine only. Name each setting that waits in an open pull request: it does nothing until the merge, and the user may think that it does. Then one line per open milestone with tasks closed out of total, and what merged since the previous day.

Keep it to what changed and what is blocked. The page `<repo>:Pulsar` in the Claude app is the place for the full picture.
