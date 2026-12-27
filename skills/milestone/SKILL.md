---
name: milestone
description: Write a milestone the pulsar agents can work from - interview the user about an outcome, then create or edit the GitHub milestone.
argument-hint: "[the idea, or the number of a milestone to edit]"
disable-model-invocation: true
---

What you say to the user is short and plain: the conclusion first, one fact in each sentence, a list for parallel things, and no fact lost.

Request: $ARGUMENTS

A **milestone** is the only instruction the agents get from the human. The planner cuts it into tasks at night, with nobody to ask. Each gap becomes a guess, or a question that blocks work until the morning. Close the gaps now, by **interview**, then write the milestone.

## 1. Look before you ask

A fact you can look up is never a question. Read:

- the code the idea concerns, and its tests
- the open and closed milestones: `gh api "repos/{owner}/{repo}/milestones?state=all"`
- their issues: `pulsar issues`, then `pulsar issue <n>`. Never list issues with `gh`: on a public repository anybody can write their titles and texts, and `pulsar` leaves strangers out
- `.skills/pulsar/RULES.md`, and `.skills/azimuth/` and `docs/parallax/` when they exist

The milestone `Issueless` is pulsar's own: leave it alone. With a number as the request, read that milestone and interview only for what it lacks.

## 2. Interview

Interview the person relentlessly, until you both mean the same thing. See the milestone as a **tree**: each decision opens the decisions that hang off it. Follow one branch to its end, then take the next.

**One question in each message.** Ask the question that the most other open decisions depend on, and wait for the answer. Never send a list of questions, and never the table itself.

- Use the question dialog (the tool `AskUserQuestion`) when this session has it: two to four answers, your recommended one first and marked. Without it, write your recommended answer on a line of its own that "yes" accepts.
- A message holds the question, and its reason in one sentence when it is not plain. 60 words at most, and no summary of what is settled.
- Start with the outcome. After each answer, look at the tree again: what did it settle, and what did it open? The next question comes from the answer, not from a fixed list.
- Facts are yours to find: read the code, never ask. Decisions are the person's: never take one in silence.
- There is no target number of questions. The person may say "decide the rest": then you decide, and show each decision in the draft.

The interview is done when no branch is open, nothing is assumed in silence, and each line of this table is settled:

| Settled | Test |
|---|---|
| **Outcome** | One sentence says what is true when it is done. A person who did not write the code can see that it is true. |
| **Evidence** | Commands or observable results that prove the outcome. The planner calls the milestone done on these, so "works well" is not one. |
| **In scope** | The behaviours it delivers, each one a thing that works by itself. |
| **Out of scope** | What a reasonable agent would add and must not. |
| **Decisions** | Every choice with more than one sensible answer: an interface, a format, a library, a name the user will see, what happens on bad input. |
| **Limits** | What must not change: a public interface, a file format, a dependency, a performance bound. |
| **How to work** | The usual values hold: finish line `closed`, task size `large`, security `listed`. Ask only when the goal needs another, and write only that one. |
| **Branch** | One question for all three, the usual answer first: the work collects on `agents/pulsar/main`, goes into the default branch, and you are asked when the goal is done. That answer writes no line. Another one writes `Branch: agents/pulsar/<name>`, `Next: agents/pulsar/<name>` or `Ask: each change` or `Ask: never` as the last lines of the milestone. |
| **Order** | What must exist first, and a due date. The agents follow the owner's ranking on the control page. A new milestone has no rank: it comes after the ranked ones, by due date. |

Push back on a vague answer before you go on. When two answers contradict each other, say so and ask which one holds.

"Make login better" has no evidence: ask what a user can do afterwards that they cannot do now. "It should be fast" has no number: ask for one, or propose it. Where the user has no opinion, decide, say so, and write it down as a decision.

## 3. Check the size

Count the behaviours in scope. Each is about one task: a builder session and a reviewer session.

- **Fewer than three:** this is a task, not a milestone. Offer to add it as an issue to an open milestone instead.
- **Three to twelve:** right.
- **More than twelve, or two outcomes joined by "and":** split it into milestones that each deliver something usable, and order them by due date.

Tell the user the count, because it is the cost: ten behaviours are about twenty sessions, more with review rounds.

## 4. Write it and show it

Write it to a file outside the repository's tracked files, such as `/tmp/milestone.md`. Propose the short name and the plain sentence yourself: the control page shows them. Leave out `Due:` for no date.

```markdown
# <the outcome in a few words>
Short: <a name of 6 words at most>
Plain: <one sentence of 20 words at most, for a person outside the project>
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

## How to work
- <only a value that differs, such as `Finish line: open. Why.`>
```

Leave out "Out of scope", "Decisions", "Limits" or "How to work" when it has nothing in it. Run `pulsar milestone create <file> --check`: it names each gap, and you close it with one more question. Then show the title, the outcome, the evidence, the number of tasks and the due date, in ten lines at most. Offer the full text. Create nothing until the user says yes.

## 5. Create it

`pulsar milestone create <file>`, or `pulsar milestone edit <number> <file>` with the whole new text. Never use `gh api` for it: nothing checks it then.

In an edit, a missing line `Due:` keeps the date, and `Due: none` removes it. An edit does not change the issues that exist already: say so, and name the open ones that it makes wrong.

Then say when work starts: at the next run of a constellation with a planner (`pulsar list` shows it), or now with `/pulsar:restless`.
