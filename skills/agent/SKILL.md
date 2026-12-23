---
name: agent
description: Define a new kind of pulsar agent for this repository, or change one, by a short interview.
argument-hint: "[what the agent should do]"
disable-model-invocation: true
---

What you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`.

Request: $ARGUMENTS

An **agent** is one file, `.skills/pulsar/agents/<name>.md`: a job, a role and a limit. It runs only as a member of a constellation.

## 1. Look

Read the agents in `.skills/pulsar/agents/` and `.skills/pulsar/PROTOCOL.md`. When one of them does the job already, say so, and offer to change that one.

## 2. Interview

Ask one short question at a time, with the answer you recommend, and wait. What the files tell you is no question. Settle these:

- **The job**, in one sentence.
- **Its work.** Where each task comes from. The builder takes every `ready-for-agent` issue, so another agent that writes code makes its own issues, as `gardener.md` does.
- **Done.** What a person can see when one task is finished.
- **Never.** What it must leave alone.
- **Its constellation**, and its place in the order. An agent that writes code needs a reviewer after it.

Choose the rest yourself, and say it in one line: the name, the role, the model, the effort and the limits.

## 3. Write

```markdown
---
name: <lower-case, one word>
can: <plan: issues and labels | code: branches and pull requests | review: decides pull requests>
model: <as the other agents>
effort: <as the other agents>
max_minutes: <a session's limit>
max_tasks: <tasks in one session>
---
You <the job, in one sentence of 20 words at most>.

<What it takes first. What one task is. When a task is done. What it never does.>
```

- `can` is the narrowest role that does the job. The sandbox and the guard enforce it, so the text does not repeat it.
- The first sentence is what the control page shows of the agent.
- The rules that all agents share are in `PROTOCOL.md`. Leave them there.
- Optional: `method`, the name of a file in `.skills/pulsar/methods/`, and `harness`, another coding agent.

Run `~/.local/share/pulsar/bin/pulsar agent <file>`, and repair what it names. Show the user the file, and wait for a yes.

## 4. Finish

Add the agent to its constellation's `agents` in the same change, when it goes into one of the repository. Commit on a branch and open a pull request. When it is merged, use the `sync` skill: the agent is then also in the list under "New" on the control page.

When an edit is refused, `pulsar set questions` is on: tell the user to turn it off with `pulsar set questions off`, and stop.
