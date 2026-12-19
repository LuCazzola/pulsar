---
name: status
description: Report where the pulsar agents stand in this repository - milestones, tasks, pull requests, runs and what needs the human.
---

Everything you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`: the conclusion first, short sentences, lists, and no fact lost to brevity.

Report the state of this repository's pulsar agents. Gather with `pulsar list`, `pulsar logs <id> -n 3` for each routine, and `gh api` for open milestones, open issues with their labels and open pull requests.

Lead with what needs the human: issues in `ready-for-human` (quote the question from the last comment), runs whose outcome is `error`, `timeout` or `setup-failed` (quote the reason), and open pull requests labelled `ci`. Then one line per open milestone with tasks closed out of total, and what merged since the previous day.

Keep it to what changed and what is blocked. The page `<repo>:Pulsar` in the Claude app is the place for the full picture.
