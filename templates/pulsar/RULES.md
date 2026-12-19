# Rules

These rules bind every agent session: they are what an unattended agent may not do. Each one names what enforces it. How code is developed is not here; it is in `.meridian/RULES.md` when the repository uses meridian.

| # | Rule | Enforced by |
|---|---|---|
| 1 | All changes reach the default branch through a pull request. | Branch protection; `guard.py` blocks direct pushes |
| 2 | A pull request merges only with a successful `pulsar/review` status on its head commit. | Branch protection requires the status; `guard.py` lets only `review` sessions post it and merge |
| 3 | The author of a change never reviews it. | Roles: `code` sessions cannot post statuses or merge, `review` sessions cannot push |
| 4 | Agents leave the protected files unchanged: `.pulsar/RULES.md`, `.pulsar/PROTOCOL.md`, `.pulsar/hooks/`, `.pulsar/agents/`, `.claude/settings.json`. | `guard.py` blocks the edit and blocks pushing a branch that changes them |
| 5 | Milestones belong to the human. The planner may close a finished one and nothing else. | `guard.py` blocks other milestone writes |
| 6 | Branch protection is changed by the human only. | `guard.py` blocks the API calls |

## Project rules

<!-- Added by /pulsar:init from the interview. Same table format. -->

## For the human

To change a protected file, edit it outside Claude Code, or start Claude Code with `PULSAR_HUMAN=1` in the environment. Then run `/pulsar:sync`.
