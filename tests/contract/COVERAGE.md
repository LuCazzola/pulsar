# What the outside suite covers

One line for each command of `pulsar --help`, and for each lock of `docs/safety.md`. It names the cases as `file::case`, the open task that brings them, or why there are none. `tests/coverage.rs` fails when a line is missing, or names a case that is not there.

"No task yet" means that no open issue names the command. The planner of the milestone decides on it.

## Commands

| Command | Cases |
|---|---|
| `setup` | #15 |
| `install` | #15 |
| `update` | None: it asks the coding agent for a newer plugin, and no task names it yet |
| `sync` | `commands::sync_makes_the_timers_that_the_team_asks_for` |
| `run` | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session`, `runs::a_paused_repository_starts_no_session`, `runs::the_setup_command_runs_in_a_box`. More in #14 |
| `restless` | #14 |
| `list` | `commands::list_shows_each_routine_with_its_time_and_its_last_result` |
| `logs` | `commands::logs_show_the_last_runs_and_their_reports` |
| `pause` | `commands::pause_holds_one_repository_until_resume`, `runs::a_paused_repository_starts_no_session` |
| `resume` | `commands::pause_holds_one_repository_until_resume`. The pause that only a terminal ends is in #13 |
| `verify` | #15 |
| `publish` | None: no task yet, it belongs to the computer's side of the control page |
| `account` | None: no task yet |
| `available` | None: no task yet |
| `app` | #15 |
| `set` | `commands::status_shows_the_settings_that_the_agents_run_with` sets one model. No task yet for the rest |
| `agent` | None: no task yet |
| `constellation` | None: no task yet |
| `team` | None: no task yet |
| `status` | `commands::status_shows_the_settings_that_the_agents_run_with` |
| `waiting` | None: no task yet |
| `doctor` | #15 |
| `review` | None: no task yet |
| `accept` | #14 |
| `approve` | None: no task yet. #12 has the guard that refuses it to a session |
| `issue` | #12, as the text of strangers |
| `issues` | #12, as the issues of strangers |
| `pulls` | #12, as the pull requests of forks |
| `push` | #13 |
| `pull` | #13 |
| `verdict` | #13 |
| `notebook` | #13 |
| `challenge` | #13 |
| `runs` | None: no task yet |
| `merge` | #13 |
| `drop` | #13 |
| `ask` | None: no task yet, it belongs to the computer's side of the control page |
| `show` | None: no task yet, it belongs to the computer's side of the control page |
| `reply` | None: no task yet, it belongs to the computer's side of the control page |
| `stop` | #14 |
| `page` | None: no task yet, it belongs to the computer's side of the control page |
| `page-look` | None: no task yet, it belongs to the computer's side of the control page |
| `talk-guard` | None: no task yet, it belongs to the computer's side of the control page |
| `unblock` | None: no task yet |
| `record` | None: no task yet |
| `milestone` | None: no task yet |
| `places` | #15 |
| `job` | #15 |
| `job-look` | #15 |
| `place` | #15 |
| `session-guard` | #12. `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session` shows that a session has it |
| `login-guard` | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session` tries the app's key. The rest in #12 |

## The locks

| Lock | Cases |
|---|---|
| The agents' GitHub App | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session`: the token asks for no write of code, and ends with the session. GitHub's own refusal is a stand-in: `github::a_token_does_what_it_was_made_for_and_no_more` |
| The two roles of research | #13 |
| The runner | #13 |
| A fresh clone for each run | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session` |
| The Bash sandbox | #15 checks the settings that `verify` hands over. The sandbox itself is the coding agent's, and no case starts the real one |
| The setup sandbox | `runs::the_setup_command_runs_in_a_box`, only where this computer makes a box |
| No settings from the repository | #14 |
| Your own team | None: no task yet for a merge that changes the team. #14 has the settings |
| A fixed list of tools | #12. The stand-in for the coding agent refuses a tool that `--tools` leaves out |
| Permission rules | None: no task yet for the rules in `--settings`. #12 has the guard for the same files |
| The guard | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session` tries one push and one protected file. The rest in #12 |
| Your yes on each computer | #14 |
| Branch protection, where GitHub has it | None: GitHub holds this lock, and no program of ours does |

## A job in its box

| Lock | Cases |
|---|---|
| Your files alone | #15 |
| No way in for a session | #15 |
| One fixed program | #15 |
| Fixed options of `ssh` | #15 |
| The box | #15 |
| The test | #15 |
| What comes back | #15 |
| Names | #15 |
| Your own words | None: no task yet, it belongs to the computer's side of the control page |
| Time | #15 |
