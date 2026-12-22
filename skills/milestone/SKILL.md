---
name: milestone
description: Write a milestone the pulsar agents can work from - interview the user about an outcome, then create or edit the GitHub milestone.
argument-hint: "[the idea, or the number of a milestone to edit]"
disable-model-invocation: true
---

Everything you say to the user follows `${CLAUDE_PLUGIN_ROOT}/templates/pulsar/WRITING.md`: the conclusion first, short sentences, lists, and no fact lost to brevity.

Request: $ARGUMENTS

A **milestone** is the only instruction the agents get from the human. The planner reads its description at night, with nobody to ask, and cuts it into tasks. Every gap in it becomes a question that blocks work until the morning, or a guess. Your job is to close the gaps now, by **interview**, and then write the milestone.

## 1. Look before you ask

Read what the repository can tell you, so that you ask the user only for decisions:

- the code the idea concerns, and its tests
- the open and closed milestones with their issues: `gh api "repos/{owner}/{repo}/milestones?state=all"`
- `.skills/pulsar/RULES.md`, and `.skills/azimuth/` and `docs/parallax/` when they exist

The milestone `Issueless` is pulsar's own: it holds the open issues no other milestone claims. Never edit, close or date it here, and never write a second one.

A fact you can look up is never a question. With a number as the request, read that milestone and interview only for what it lacks.

## 2. Interview

Interview the person relentlessly, until you both mean the same thing. See the milestone as a **tree**: each decision opens the decisions that hang off it. Follow one branch to its end, then take the next.

**One question in each message.** Ask the question that the most other open decisions depend on, and wait for the answer. Never send a list of questions, and never the table itself.

- Ask with the question dialog (the tool `AskUserQuestion`) when this session has it: one question for each call, two to four answers, your recommended one first and marked as such. Without it, write the question, then your recommended answer on a line of its own that "yes" accepts.
- A message holds the question, the reason in one sentence when it is not plain, and nothing else. At most 60 words. No summary of what is settled so far.
- Start with the outcome. After each answer, look at the tree again: what did it settle, and what did it open? The next question comes from the answer, not from a fixed list.
- Facts are yours to find: read the code, never ask. Decisions are the person's: never take one in silence.
- There is no target number of questions. The person may say "decide the rest": then you decide, and show each decision in the draft.

The interview is done when no branch is open, nothing is assumed in silence, and each line of this table is settled:

| Settled | Test |
|---|---|
| **Outcome** | One sentence says what is true when it is done. A person who did not write the code can see that it is true. |
| **Evidence** | Commands or observable results that prove the outcome. The planner closes the milestone on these, so "works well" is not one. |
| **In scope** | The behaviours it delivers, each one a thing that works by itself. |
| **Out of scope** | What a reasonable agent would add and must not. |
| **Decisions** | Every choice with more than one sensible answer: an interface, a format, a library, a name the user will see, what happens on bad input. |
| **Limits** | What must not change: a public interface, a file format, a dependency, a performance bound. |
| **Order** | What must exist first, and a due date. The agents work the milestones by due date, earliest first. |

Push back on a vague answer before you go on. When two answers contradict each other, say so and ask which one holds.

"Make login better" has no evidence: ask what a user can do afterwards that they cannot do now. "It should be fast" has no number: ask for one, or propose it. Where the user has no opinion, decide, say what you decided, and write it down as a decision: a recorded choice costs nothing, an open one costs a night.

## 3. Check the size

Count the behaviours in scope. Each becomes about one task: one builder session, one reviewer session, one pull request.

- **Fewer than three:** this is a task, not a milestone. Offer to add it as an issue to an open milestone instead.
- **Three to twelve:** right.
- **More than twelve, or two outcomes joined by "and":** split it into milestones that each deliver something usable, and order them by due date.

Tell the user the count. It is the cost: a milestone of ten behaviours is about twenty sessions, more with review rounds.

## 4. Write it and show it

Write it to a file outside the repository's tracked files, such as `/tmp/milestone.md`. The first line is the title, the outcome in a few words. The next lines are the short name (6 words at most), one plain sentence (20 words at most) and the due date; leave the date out for none. The control page shows the first two, and GitHub shows them on top of the description. Propose both yourself. The description follows:

```markdown
# <the outcome in a few words>
Short: <a name of 6 words at most>
Plain: <one sentence for a person outside the project>
Due: <YYYY-MM-DD>

<Outcome: one sentence.>

## Done when
- <command or observable result>

## In scope
- <behaviour>

## Out of scope
- <thing not to build>

## Decisions
- <choice>: <what was decided, and why in a few words>

## Limits
- <what must not change>
```

Leave out "Out of scope", "Decisions" or "Limits" when it has nothing in it. Run `pulsar milestone create <file> --check`: it names each gap, and you close it with one more question. Then show the user the title, the outcome, the evidence, the number of tasks and the due date, in ten lines at most, and offer the full text. Create nothing until they say yes.

## 5. Create it

```bash
pulsar milestone create <file>
```

It refuses a milestone with no short name, no plain sentence, no outcome, no "Done when" or no scope, and sends the due date so that GitHub keeps the day. Never create or edit one with `gh api`: nothing checks it then.

To edit, run `pulsar milestone edit <number> <file>` with the whole new text. Without the line `Due:` the date stays, and `Due: none` removes it. An edit to a milestone the agents already work on does not change its existing issues: say so, and name the open issues that the edit makes wrong.

Then say when work starts: the next run of a constellation with a planner (`pulsar list` shows it), or now with `/pulsar:restless`.
