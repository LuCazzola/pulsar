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
- `.skills/pulsar/RULES.md`, and `.skills/meridian/` and `docs/parallax/` when they exist

The milestone `Issueless` is pulsar's own: it holds the open issues no other milestone claims. Never edit, close or date it here, and never write a second one.

A fact you can look up is never a question. With a number as the request, read that milestone and interview only for what it lacks.

## 2. Interview

Ask in rounds. A round holds every question you can ask now without guessing an answer you have not heard. Number the questions, give each your recommended answer, and word it so that "yes" accepts the recommendation. Then wait. The answers open the next round.

The interview is done when each line of this table is settled:

| Settled | Test |
|---|---|
| **Outcome** | One sentence says what is true when it is done. A person who did not write the code can see that it is true. |
| **Evidence** | Commands or observable results that prove the outcome. The planner closes the milestone on these, so "works well" is not one. |
| **In scope** | The behaviours it delivers, each one a thing that works by itself. |
| **Out of scope** | What a reasonable agent would add and must not. |
| **Decisions** | Every choice with more than one sensible answer: an interface, a format, a library, a name the user will see, what happens on bad input. |
| **Limits** | What must not change: a public interface, a file format, a dependency, a performance bound. |
| **Order** | What must exist first, and a due date. The agents work the milestones by due date, earliest first. |

Push on a vague answer. "Make login better" has no evidence; ask what a user can do afterwards that they cannot do now. Where the user has no opinion, decide, say what you decided, and write it down as a decision: a recorded choice costs nothing, an open one costs a night.

## 3. Check the size

Count the behaviours in scope. Each becomes about one task: one builder session, one reviewer session, one pull request.

- **Fewer than three:** this is a task, not a milestone. Offer to add it as an issue to an open milestone instead.
- **Three to twelve:** right.
- **More than twelve, or two outcomes joined by "and":** split it into milestones that each deliver something usable, and order them by due date.

Tell the user the count. It is the cost: a milestone of ten behaviours is about twenty sessions, more with review rounds.

## 4. Write it and show it

The title is the outcome in a few words. The description follows this shape:

```markdown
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

Leave out a section that has nothing in it. Show the user the title, the description and the due date, and create nothing until they say yes.

## 5. Create it

```bash
gh api "repos/{owner}/{repo}/milestones" -f title="<title>" -f description="<description>" -f due_on="<YYYY-MM-DD>T12:00:00Z"
```

Send noon, never midnight: GitHub stores `T00:00:00Z` as the day before.

To edit, send the same fields with `-X PATCH` to `repos/{owner}/{repo}/milestones/<number>`. An edit to a milestone the agents already work on does not change its existing issues: say so, and name the open issues that the edit makes wrong.

Then say when work starts: the next run of a constellation with a planner (`pulsar list` shows it), or now with `/pulsar:restless`.
