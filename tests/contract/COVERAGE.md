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
| `resume` | `commands::pause_holds_one_repository_until_resume`. The pause that only a terminal ends: `locks::a_default_branch_that_the_app_changed_stops_everything` |
| `verify` | #15 |
| `publish` | `page::the_state_has_the_keys_of_the_contract`, `page::the_state_goes_to_a_private_repository_of_its_own_only`, `page::github_that_does_not_answer_leaves_the_last_state` |
| `account` | #14 |
| `available` | #15 |
| `app` | #15 |
| `set` | `commands::status_shows_the_settings_that_the_agents_run_with` sets one model. The rest in #14 |
| `agent` | #14 |
| `constellation` | #14 |
| `team` | #15 |
| `status` | `commands::status_shows_the_settings_that_the_agents_run_with` |
| `waiting` | `desk::waiting_names_what_only_a_person_can_move` |
| `doctor` | #15 |
| `review` | #14 |
| `accept` | #14 |
| `approve` | `desk::an_owners_approval_is_for_the_commit_that_they_name`. `guards::each_role_has_acts_that_are_not_its_own` refuses it to a session |
| `issue` | `trust::a_strangers_words_are_not_shown`, `trust::an_organization_is_no_person` |
| `issues` | `trust::a_strangers_words_are_not_shown` |
| `pulls` | `trust::a_forks_pull_request_is_not_touched` |
| `push` | `desk_path::an_issue_goes_from_its_claim_to_its_merge`, `desk::a_push_goes_to_a_branch_of_this_agent_only`, `desk::a_push_changes_no_protected_file`, `desk::a_push_names_nobody_else`, `desk::a_role_that_writes_no_code_pushes_nothing`, `desk::a_push_claims_no_issue_of_a_stranger`, `desk::a_push_drops_no_commit_that_is_on_github`, `desk::nothing_goes_to_github_in_a_pause`, `locks::one_computer_wins_each_race_for_an_issue`, `locks::a_dead_computers_lock_is_taken_over_and_a_living_ones_is_not`, `locks::a_line_that_is_cut_leaves_no_issue_taken_twice` |
| `pull` | `desk_path::an_issue_goes_from_its_claim_to_its_merge`, `desk::a_pull_request_goes_into_the_target_with_its_issue_and_its_effect`, `desk::nothing_goes_to_github_in_a_pause` |
| `verdict` | `desk_path::an_issue_goes_from_its_claim_to_its_merge`, `desk::an_approval_is_for_an_agents_work_that_passed_and_was_read`, `desk::a_decision_is_typed_by_the_reviewer`, `desk::nothing_goes_to_github_in_a_pause` |
| `notebook` | `desk::a_question_is_answered_after_its_plan_and_one_challenge` |
| `challenge` | `desk::a_question_is_answered_after_its_plan_and_one_challenge` |
| `runs` | `desk::runs_show_no_title_and_nothing_of_a_fork` |
| `merge` | `desk::a_merge_is_typed_by_the_reviewer`, `desk::an_approval_holds_for_one_commit_and_one_target`, `desk::an_approval_by_somebody_else_merges_nothing`, `desk::nothing_goes_to_github_in_a_pause` |
| `drop` | `desk::a_branch_with_unmerged_work_is_not_dropped`, `desk::nothing_goes_to_github_in_a_pause` |
| `ask` | `page::a_question_goes_to_the_page_and_its_answer_comes_back` |
| `show` | `page::a_picture_and_a_chart_go_to_the_page_and_a_forged_file_does_not` |
| `reply` | `page::the_report_has_each_task_and_a_question_about_one_gets_its_reply` |
| `stop` | #14 |
| `page` | `page::a_phone_is_signed_in_with_a_token_for_the_page_alone`, `page::a_page_that_a_session_can_reach_is_not_set_up_and_holds_the_sessions`. None for `--site` and for the comparison with the live page: both speak with a public site, and `tests/test_steady.py` covers them until step 4 |
| `page-look` | `page::each_request_of_the_owner_is_done`, `page::a_run_is_stopped_from_the_page_and_the_stop_is_taken_back`, `page::two_computers_write_and_answer_only_their_own`, `requests::a_request_with_a_fault_in_its_form_or_from_somebody_else_is_refused`, `requests::a_value_outside_its_limits_is_refused`, `requests::a_request_runs_once`, `requests::a_request_waits_until_github_names_its_sender`, `requests::a_state_that_somebody_forged_goes_and_the_person_hears_of_it` |
| `talk-guard` | `page::a_talk_goes_from_the_wish_to_the_milestone`, `page::only_the_persons_own_words_stop_a_job` |
| `unblock` | `desk::an_issue_is_released_on_a_trusted_word_only` |
| `record` | `desk::a_record_calls_nobody_and_is_a_sessions` |
| `milestone` | `page::a_milestone_is_written_from_a_whole_file_only`, `page::a_talk_goes_from_the_wish_to_the_milestone` |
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
| The two roles of research | `desk::a_question_is_answered_after_its_plan_and_one_challenge`, `desk::a_role_that_writes_no_code_pushes_nothing` |
| The runner | `desk_path::an_issue_goes_from_its_claim_to_its_merge`, and each case in `attacks/desk.rs` and `attacks/locks.rs` |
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
| Your own words | `page::only_the_persons_own_words_stop_a_job` |
| Time | #15 |
