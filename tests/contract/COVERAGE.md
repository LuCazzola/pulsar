# What the outside suite covers

One line for each command of `pulsar --help`, and for each lock of `docs/safety.md`. It names the cases as `file::case`, the open task that brings them, or why there are none. `tests/coverage.rs` fails when a line is missing, or names a case that is not there.

## Commands

| Command | Cases |
|---|---|
| `setup` | #15 |
| `install` | #15 |
| `update` | #15 |
| `sync` | `commands::sync_makes_the_timers_that_the_team_asks_for` |
| `run` | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session`, `runs::a_paused_repository_starts_no_session`, `runs::the_setup_command_runs_in_a_box`. More in #14 |
| `restless` | #14 |
| `list` | `commands::list_shows_each_routine_with_its_time_and_its_last_result` |
| `logs` | `commands::logs_show_the_last_runs_and_their_reports` |
| `pause` | `commands::pause_holds_one_repository_until_resume`, `runs::a_paused_repository_starts_no_session` |
| `resume` | `commands::pause_holds_one_repository_until_resume`. The pause that only a terminal ends is in #13 |
| `verify` | #15 |
| `publish` | #17 |
| `account` | #14 |
| `available` | #15 |
| `app` | #15 |
| `set` | `commands::status_shows_the_settings_that_the_agents_run_with` sets one model. The rest in #14 |
| `agent` | #14 |
| `constellation` | #14 |
| `team` | #15 |
| `status` | `commands::status_shows_the_settings_that_the_agents_run_with` |
| `waiting` | #13 |
| `doctor` | #15 |
| `review` | #14 |
| `accept` | #14 |
| `approve` | #13. `guards::each_role_has_acts_that_are_not_its_own` refuses it to a session |
| `issue` | `trust::a_strangers_words_are_not_shown`, `trust::an_organization_is_no_person` |
| `issues` | `trust::a_strangers_words_are_not_shown` |
| `pulls` | `trust::a_forks_pull_request_is_not_touched` |
| `push` | #13 |
| `pull` | #13 |
| `verdict` | #13 |
| `notebook` | #13 |
| `challenge` | #13 |
| `runs` | #13 |
| `merge` | #13 |
| `drop` | #13 |
| `ask` | #17 |
| `show` | #17 |
| `reply` | #17 |
| `stop` | #14 |
| `page` | #17 |
| `page-look` | #17 |
| `talk-guard` | #17 |
| `unblock` | #13 |
| `record` | #13 |
| `milestone` | #17 |
| `places` | #15 |
| `job` | #15 |
| `job-look` | #15 |
| `place` | #15 |
| `session-guard` | `trust::a_strangers_issue_is_no_work`, `trust::a_forks_pull_request_is_not_touched`, `guards::a_session_reaches_github_only_as_itself`, `guards::no_command_runs_in_a_repository_that_the_session_made`, `guards::a_session_stays_within_its_task`, `guards::a_guard_refuses_broken_input`. `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session` shows that a session has it |
| `login-guard` | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session` tries the app's key. `guards::the_login_guard_hides_the_secrets_from_each_file_tool`, `guards::a_guard_refuses_broken_input` |

## The locks

| Lock | Cases |
|---|---|
| The agents' GitHub App | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session`: the token asks for no write of code, and no token of the app opens GitHub after the run. GitHub's own refusal is a stand-in: `github::a_token_does_what_it_was_made_for_and_no_more` |
| The two roles of research | #13 |
| The runner | #13 |
| A fresh clone for each run | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session` |
| The Bash sandbox | #15 checks the settings that `verify` hands over. The sandbox itself is the coding agent's, and no case starts the real one |
| The setup sandbox | `runs::the_setup_command_runs_in_a_box`, only where this computer makes a box |
| No settings from the repository | #14 |
| Your own team | #14 |
| A fixed list of tools | `guards::a_session_has_a_fixed_list_of_tools`. The stand-in for the coding agent refuses a tool that `--tools` leaves out |
| Permission rules | `guards::the_settings_of_a_session_hide_the_secrets_from_the_file_tools`. For `[sandbox] deny_read` it shows the hooks: Python has no rule for it |
| The guard | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session` tries one push and one protected file. `guards::each_role_has_acts_that_are_not_its_own`, `guards::a_protected_file_is_not_edited`, `guards::a_link_leads_to_no_protected_file`, `guards::a_session_does_not_shorten_the_list_of_protected_files`, `guards::a_disguised_command_is_read`. Known difference: `role_guard::the_role_guard_passes_broken_input` |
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
| Your own words | #17 |
| Time | #15 |
