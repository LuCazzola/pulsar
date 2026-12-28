# What the outside suite covers

One line for each command of `pulsar --help`, the hidden ones too, and for each lock of `docs/safety.md`. It names the cases as `file::case`, the open task that brings them, or why there are none. `tests/coverage.rs` fails when a line is missing, or names a case that is not there. A new case gets no row here: write `/// Covers: <command or lock>` above it, and `tests/coverage.rs` takes it with these rows.

## Commands

| Command | Cases |
|---|---|
| `setup` | `setup::a_fresh_repository_reaches_all_gates_with_one_yes`, `setup::without_a_yes_nothing_changes`, `setup::a_plan_that_no_longer_holds_is_refused`, `setup::a_yes_accepts_nothing_that_was_merged_while_it_was_asked`, `setup::a_command_that_the_person_said_no_to_is_not_offered_again`, `setup::a_yes_takes_nothing_from_the_file_of_the_plan_but_the_given_answers`, `setup::a_setup_that_was_killed_during_the_checks_goes_on`, `setup::the_merge_comes_before_the_checks_and_nothing_is_asked_after_it`, `setup::checks_that_fail_after_the_merge_start_nothing_and_say_why`, `setup::checks_that_fail_show_on_the_page_of_a_new_repository`, `setup::the_answer_about_the_page_holds_after_a_closed_terminal`, `setup::the_note_of_a_failed_check_goes_when_the_old_proof_fits_again`, `setup::a_date_on_the_default_branch_is_no_proof_of_this_computer`, `setup::a_second_computer_links_the_repository_again`, `setup::a_link_in_the_repository_leads_no_write_out`, `setup::a_hostile_repository_starts_nothing_during_the_plan`, `kept_setup::the_files_of_the_setup_get_the_rights_that_the_persons_shell_gives`, `kept_setup::the_first_commit_of_an_empty_repository_has_the_persons_rights_too`, `kept_setup::a_command_that_looks_at_the_checkout_leaves_gits_index_and_its_rights`, `kept_setup::a_shared_repository_keeps_the_rights_that_its_setting_asks_for`. `setup plan`: `plans::a_plan_proposes_what_each_kind_of_project_needs`, `plans::a_plan_shows_what_was_found_and_each_answer`, `plans::a_plan_of_a_repository_that_has_pulsar_says_what_a_yes_accepts`, `plans::a_plan_says_where_the_setup_command_runs`, `plans::a_plan_tells_of_the_settings_on_a_branch_that_is_here_already`, `plans::no_plan_is_made_for_settings_that_are_not_known`. `setup clean`: `repository::setup_clean_takes_old_files_out_in_one_pull_request_with_a_yes`. What stops it after the yes, and what `setup status` names: `kept_setup::a_push_after_the_plan_stops_the_setup_when_it_changes_what_binds`, `kept_setup::a_merge_with_more_than_the_plan_waits`, `kept_setup::a_protection_that_changed_since_the_yes_is_not_replaced`, `kept_setup::a_change_of_the_sandbox_after_the_checks_runs_them_again`, `kept_setup::a_pull_request_that_the_person_closed_is_not_opened_again`, `kept_setup::changes_of_the_person_stop_the_branch_and_the_commit`, `kept_setup::a_repository_with_no_commit_gets_an_empty_one_after_the_yes`, `kept_setup::commits_that_are_not_pushed_are_the_persons_to_push`, `kept_setup::an_offered_command_runs_only_after_a_yes`, `kept_setup::status_names_what_broke_on_this_computer`, `kept_setup::a_check_whose_program_the_sandbox_hides_is_named`, `kept_setup::what_breaks_later_on_github_is_seen_and_mended`, `kept_setup::a_wrong_answer_is_refused_with_its_reason`. The whole link with a caller that has no terminal: the cases of `crates/setup/tests/link.rs`. Known difference: `runner_file::a_file_that_no_install_made_is_not_replaced` |
| `setup remove` | `remove::a_repository_is_linked_removed_and_linked_again_with_a_new_yes`, `remove::a_removal_without_the_persons_yes_changes_nothing`, `remove::the_name_alone_removes_one_repository_and_leaves_its_neighbour`, `remove::what_goes_on_stops_the_removal_and_is_named`, `remove::a_run_that_starts_while_the_question_stands_stops_the_removal`, `remove::a_removal_that_was_cut_goes_on_and_ends_the_same_way`, `remove::the_state_of_the_control_page_loses_this_computers_entry` |
| `install` | `setup::install_moves_to_a_new_version_in_one_step`, `install_in_a_run::an_install_refuses_while_a_run_of_the_old_program_works`, `install_in_a_run::an_install_names_how_to_end_an_agent_that_runs_alone`, `install_in_a_run::an_install_finds_a_run_whose_routine_is_removed_or_damaged`, `install_in_a_run::an_install_refuses_while_a_talk_of_the_old_program_works`. Known difference: Python's install looks for no run |
| `update` | `setup::update_brings_the_plugin_and_then_the_program`, `install_in_a_run::the_way_back_leaves_a_run_of_this_program_whole`. Its second half, by the new program: `update::an_update_changes_nothing_in_a_repository_whose_workflow_is_current`, `update::an_update_opens_one_pull_request_for_an_untouched_older_workflow`, `update::an_update_leaves_a_workflow_that_a_person_changed`, `update::an_update_pushes_nothing_onto_a_commit_of_somebody_else` |
| `open` | `app::the_app_opens_in_time_and_lets_only_the_person_in`, `app::with_no_screen_open_says_so_and_ends`, `app::the_app_stops_by_itself`, `app::several_starts_after_a_killed_app_give_no_port_of_a_dead_one`, `app::an_old_code_opens_nothing`, `app::many_requests_and_open_connections_do_not_keep_the_person_out`, `app::a_github_that_never_answers_holds_up_no_other_request`, `app::the_app_pauses_at_once_with_a_github_that_does_not_answer`, `app::the_app_takes_the_list_of_requests_and_nothing_else`, `app::a_repair_of_the_app_makes_what_was_missing`, `app::the_look_of_the_app_syncs_nothing_and_only_reads_github`. Refused: `app::a_body_that_is_too_long_gets_no_answer`, `app::a_session_of_an_agent_does_not_open_the_app`, `app::a_session_of_an_agent_reads_no_file_of_the_app_and_gets_no_way_to_its_port`, `app::the_app_gives_nothing_of_a_repository_without_a_session_and_no_file_by_a_path`, `app_repositories::the_files_of_a_link_in_the_app_get_the_rights_that_the_persons_shell_gives`. |
| `sync` | `commands::sync_makes_the_timers_that_the_team_asks_for`, `state::what_sync_and_set_write_has_a_fixed_form`. What it does not take: `kept_setup::a_record_that_does_not_show_each_push_is_no_yes`, `kept_setup::a_link_that_comes_later_stops_sync_and_verify`, `kept_setup::each_setting_that_decides_what_runs_waits_for_a_yes` |
| `run` | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session`, `runs::a_paused_repository_starts_no_session`, `runs::the_setup_command_runs_in_a_box`. Its order: `passes::agents_run_in_their_order_and_a_loop_goes_on_while_there_is_work`, `passes::only_a_line_with_a_ready_task_runs`, `passes::a_line_leaves_the_task_of_another_computer_and_takes_a_pull_request_that_waits`, `passes::a_planner_finds_the_labels_of_the_lines`, `passes::a_planner_that_lost_the_planning_round_collects_no_chores`, `passes::a_coder_hears_when_it_takes_a_next_task_and_the_runner_notes_its_times`, `passes::a_planner_hears_of_a_squad_on_another_computer`, `desk_path::a_next_task_waits_for_the_pull_request_of_the_one_before`, `passes::a_constellation_that_runs_is_not_started_twice`, `passes::a_session_ends_with_the_time_of_its_run`, `passes::a_run_that_ends_between_its_sessions_leaves_a_record_with_its_reason`, `passes::a_run_of_what_the_person_removed_ends_and_says_why`. What holds it back: `stops::a_spent_budget_starts_no_session`, `stops::a_damaged_record_of_costs_starts_no_session`, `stops::a_full_disk_starts_no_session`, `stops::a_pause_in_the_middle_of_a_run_starts_no_further_session`, `stops::the_preflight_stops_a_start_that_must_fail`, `run::no_further_session_starts_after_the_app_changed_the_default_branch`. A large one: `stops::a_run_over_its_limit_on_the_disk_may_only_delete_and_save_its_work`. The milestones around it: `passes::a_milestone_that_changed_during_a_session_is_told_and_one_of_the_app_is_closed`, `passes::a_planner_finds_each_open_issue_in_an_open_milestone`, `passes::a_branch_that_another_milestone_still_collects_on_does_not_go_on`, `passes::no_session_starts_while_the_milestones_cannot_be_noted`. A session that was cut: `stops::a_cut_session_goes_on_and_its_git_settings_do_not`, `stops::a_cut_session_starts_new_after_a_change_of_what_binds_it`, `stops::a_cut_session_waits_while_it_cannot_start`, `stops::a_hand_over_outlives_a_coding_agent_that_fails_at_its_start`, `stops::a_cut_session_starts_new_when_another_computer_has_its_issue`, `run::the_record_says_why_a_cut_session_did_not_go_on`, `run::a_cut_session_that_does_not_start_again_is_lost_and_one_that_only_waits_is_not`, `run::a_cut_session_that_waits_for_its_usage_limit_keeps_its_lock`, `limits::after_a_limit_no_session_of_its_account_starts_before_it_ends`, `limits::a_restless_run_goes_on_when_the_limit_ends_and_its_cut_session_too`, `limits::a_restless_run_that_ends_before_the_limit_does_ends_at_once`, `limits::a_stop_and_a_pause_end_the_wait_for_a_limit`, `limits::words_about_a_limit_and_times_that_cannot_be_true_set_no_wait`, `limits::a_damaged_note_of_the_wait_starts_no_session_and_says_so`, `limits::with_less_than_10_minutes_left_no_session_starts`, `limits::a_limit_that_came_during_the_setup_starts_no_session`, `limits::with_less_than_10_minutes_left_after_the_setup_no_session_starts`, `stops::a_cut_session_that_held_a_lock_goes_on_with_it`, `stops::a_session_that_is_cut_leaves_a_note_with_the_lock_that_it_took`, `stops::a_planner_that_is_cut_before_it_starts_keeps_the_lock_of_the_round`, `stops::a_cut_planner_that_finds_the_round_taken_keeps_its_note_and_its_locks`. What the person asked on the page: `page::a_question_of_the_person_reaches_the_planner_alone_until_it_has_its_reply` |
| `restless` | `passes::a_restless_run_waits_after_a_failed_session_and_ends_when_all_are_idle`, `passes::a_restless_run_goes_on_as_the_program_that_replaced_it`, `copies::a_restless_run_between_two_programs_is_not_taken_for_a_dead_one`, `copies::a_run_that_died_between_two_programs_gets_its_end`, `copies::a_stop_between_two_runs_of_a_timers_start_is_taken`, `copies::a_timers_start_shows_at_work_from_its_first_session_to_its_end`, `copies::each_end_of_a_timers_start_with_two_runs_shows_on_the_page`, `passes::a_stop_ends_a_restless_run_and_its_undo_lets_it_go_on`. Its time, while the clock on the wall jumps: `jumps::a_clock_that_jumps_ahead_ends_no_run_of_some_hours`, `jumps::a_clock_that_jumps_back_makes_no_run_longer`, `jumps::an_end_by_a_time_of_day_follows_the_clock_on_the_wall`, `jumps::a_run_that_goes_on_after_a_restart_takes_the_smaller_time`. Its copies side by side: `copies::a_second_start_without_another_ends_at_once`, `copies::another_without_a_run_starts_the_original`, `copies::a_copy_has_names_of_its_own_and_stops_alone`, `copies::two_copies_started_at_once_get_two_letters`, `copies::a_letter_whose_names_a_person_has_is_passed_over`, `copies::a_fifth_copy_is_refused`, `copies::a_person_sets_the_limit_and_a_letter_is_free_after_its_copy`, `copies::no_session_and_no_file_of_the_repository_starts_a_copy`, `copies::a_copy_takes_each_change_of_its_original_and_has_its_own_priorities`, `copies::a_killed_copy_leaves_a_record_and_the_next_with_its_letter_goes_on`, `copies::a_copy_stays_itself_after_an_update_of_the_program`, `copies::the_budget_holds_for_all_copies_together`, `copies::a_pause_holds_for_a_copy_too`, `copies::a_copy_starts_no_session_on_a_disk_with_too_little_room`, `copies::a_task_branch_is_made_in_one_step_while_gits_settings_are_locked`, `copies::status_shows_a_copy_with_the_settings_of_its_original_in_that_constellation`, `copies::three_copies_take_six_tasks_and_each_is_done_once`, `copies::a_copy_starts_no_session_for_the_task_that_another_holds`. A run for one task: `task::the_runner_refuses_each_other_task_to_a_session_of_the_run`, `task::the_reviewer_of_the_run_decides_the_pull_request_of_its_task_alone`, `task::the_run_ends_when_its_task_waits_for_a_person_or_for_another_task`, `task::a_task_with_nothing_to_do_starts_no_session_until_it_changes`, `task::a_copy_for_a_task_leaves_no_timer_and_no_constellation`, `task::an_update_in_the_middle_of_a_run_keeps_its_task`, `task::the_end_of_a_check_wakes_the_reviewer_of_the_run_again`, `task::a_research_result_in_review_gets_its_challenger`, `task::an_approved_pull_request_with_a_conflict_wakes_the_reviewer_of_the_run`, `task::a_task_in_review_with_no_open_pull_request_ends_the_run`. Refused: `task::the_start_refuses_a_task_that_the_run_could_not_work_on`. From the page: `copies::the_page_starts_one_more_copy_and_refuses_each_start_that_must_not_be`, `copies::a_start_that_fails_says_why_and_only_a_unit_that_is_there_says_that_one_starts`, `copies::a_timers_run_has_one_start_over_all_its_rounds`, `copies::a_copy_that_waits_for_a_usage_limit_says_so`, `copies::a_copy_that_waits_after_a_failed_pass_says_so`, `copies::the_page_shows_each_copy_under_its_constellation_and_a_stop_hits_only_the_run_that_it_names` A copy that waits: `copies::a_waiting_copy_starts_no_session_for_what_is_not_its_own`, `copies::the_page_stops_a_copy_that_waits_for_a_ready_task`, `copies::a_waiting_copy_takes_a_task_once_it_is_ready`, `copies::a_waiting_planner_starts_for_an_answer_and_hears_the_priorities_of_the_others`, `copies::a_planner_reads_the_order_of_another_copy_as_a_wish_and_keeps_its_own_ranking`, `copies::a_planner_reads_the_wish_of_each_other_copy_and_which_copy_has_it`, `copies::a_note_of_priorities_from_before_an_update_stops_nothing`, `copies::a_waiting_copy_ends_when_only_the_person_can_go_on`, `copies::an_answer_stays_news_until_a_planning_round_really_ended`, `copies::a_waiting_copy_runs_no_pass_while_another_planner_has_the_round`, `copies::an_approved_pull_request_is_merged_while_the_copies_wait`, `copies::the_end_of_a_check_wakes_the_reviewer_again`, `copies::a_line_that_found_the_repair_taken_wakes_when_it_is_free`, `copies::a_wake_starts_exactly_what_the_look_decided_and_then_the_copy_waits`, `copies::a_waiting_copy_waits_after_a_pass_that_could_start_no_session`. The lock `repair` of a red target branch: `copies::one_copy_repairs_a_red_target_branch` |
| `list` | `commands::list_shows_each_routine_with_its_time_and_its_last_result`, `state::a_person_reads_a_state_folder_of_0_3_22` |
| `logs` | `commands::logs_show_the_last_runs_and_their_reports`, `killed::a_session_whose_runner_was_killed_gets_a_record_at_the_next_start`, `killed::a_session_that_went_on_and_was_killed_has_the_tasks_of_the_one_before_and_still_goes_on`, `state::a_person_reads_a_state_folder_of_0_3_22` |
| `pause` | `commands::pause_holds_one_repository_until_resume`, `runs::a_paused_repository_starts_no_session` |
| `resume` | `commands::pause_holds_one_repository_until_resume`. The pause that only a terminal ends: `locks::a_default_branch_that_the_app_changed_stops_everything`. An alarm during a run: `passes::a_run_looks_at_the_default_branch_after_its_last_session`, `alarms::an_alarm_whose_pause_cannot_be_written_merges_nothing`, `alarms::an_agent_alone_ends_with_an_error_after_an_alarm` |
| `verify` | `setup::verify_checks_with_the_sandbox_of_a_session_and_runs_nothing_that_was_not_accepted`, `setup::verify_login_starts_one_session_and_runs_no_setup_and_no_check`, `setup::verify_takes_settings_that_nobody_accepted_only_with_the_number_of_the_accepted_plan`, `setup::verify_takes_no_number_of_a_plan_once_settings_were_accepted`, `held::the_session_of_verify_pushes_nothing`. Known differences: `verify::a_refused_folder_and_the_error_of_a_failed_check_are_shown`, `logins::the_setup_and_the_checks_of_verify_get_no_login_of_the_person` |
| `publish` | `page::the_state_has_the_keys_of_the_contract`, `page::the_state_goes_to_a_private_repository_of_its_own_only`, `page::github_that_does_not_answer_leaves_the_last_state`, `page::a_world_with_all_in_it_gives_a_whole_state_and_the_loop_goes_on`, `page::a_state_that_was_written_alone_leaves_the_other_projects_of_the_computer_due`, `page::a_run_ends_on_the_page_and_a_page_that_fails_ends_no_run` |
| `account` | `stops::settings_of_this_computer_hold_from_the_next_session`, `stops::a_session_changes_no_setting_of_this_computer`, `account::a_session_changes_no_account`. The costs: `account::account_shows_what_was_spent_today_and_in_7_days_beside_the_budget`, `account::account_says_not_known_for_a_cost_that_nobody_knows`, `account::account_keeps_today_the_last_7_days_and_what_is_older_apart`, `account::account_says_when_a_sum_holds_a_session_that_told_no_cost`. The wait: `account::account_shows_until_when_a_usage_limit_holds_and_who_waits_for_it`. Hostile and damaged files: `account::a_constellation_id_in_the_record_of_costs_makes_no_line`, `account::a_damaged_record_of_costs_or_note_of_the_wait_is_named_and_the_other_lines_come`, `account::account_shows_nothing_of_a_token_in_the_folder_of_the_account` |
| `available` | `setup::available_names_the_agents_and_the_timers` |
| `app` | `setup::the_key_of_the_app_comes_to_this_computer_alone`, `setup::the_app_of_somebody_else_is_not_kept`, `setup::a_second_computer_gets_a_key_and_no_second_app` |
| `set` | `commands::status_shows_the_settings_that_the_agents_run_with` sets one model. `commands::set_refuses_what_the_coding_agent_does_not_have`, `commands::set_gives_the_old_file_back_when_the_change_fails`. `stops::settings_of_this_computer_hold_from_the_next_session`, `stops::a_session_changes_no_setting_of_this_computer` |
| `agent` | `stops::agent_names_the_fault_in_a_wrong_file` |
| `constellation` | `stops::settings_of_this_computer_hold_from_the_next_session`, `stops::a_session_changes_no_setting_of_this_computer`, `commands::constellation_gives_the_old_file_back_when_the_change_fails` |
| `team` | `setup::a_team_moves_to_a_colleague_as_data_with_a_yes`. Known difference: `team_save::a_team_that_nobody_can_take_is_not_saved` |
| `status` | `commands::status_shows_the_settings_that_the_agents_run_with`, `commands::status_counts_the_ready_tasks_of_each_line`. The sentence on the first goal, in the terminal and on the page: `goal::the_page_and_the_terminal_say_what_holds_the_first_goal_back_and_the_time_stays`, `goal::a_stranger_changes_nothing_in_the_sentence_and_no_title_is_in_it`, `goal::without_an_answer_of_github_the_sentence_stays_and_says_that_it_is_old`, `goal::a_red_branch_comes_first_and_a_review_that_nobody_holds_has_the_time_of_its_label`, `goal::a_pull_request_that_only_the_person_merges_waits_for_them`, `goal::the_red_branch_is_the_one_that_the_goal_collects_on`, `goal::a_usage_limit_comes_before_what_github_says_and_a_pause_before_it`, `goal::a_goal_with_no_open_issue_of_a_trusted_person_is_passed_over`. `status --all`: `overview::a_question_of_a_repository_without_a_page_stands_first_also_outside_a_repository`, `overview::when_nothing_needs_the_person_the_first_line_says_so`, `overview::what_needs_the_person_stands_in_the_order_of_urgency_and_news_stand_apart`, `overview::settings_that_somebody_else_merged_wait_for_the_yes`, `overview::a_repository_with_a_damaged_file_holds_up_no_other_one`, `overview::a_text_with_signs_of_control_breaks_no_line_and_commands_no_terminal`, `overview::no_word_of_a_stranger_is_shown`, `overview::an_agent_session_learns_nothing_of_the_other_repositories`, `overview::without_an_answer_of_github_the_last_questions_stand_and_one_line_says_that_they_can_be_old`, `overview::a_github_that_never_answers_holds_the_command_for_a_fixed_time_only`, `overview::fresh_answers_ask_github_nothing`, `overview::while_the_loop_of_the_page_is_at_work_the_app_and_the_command_bring_a_new_answer`, `overview::while_another_process_asks_about_a_repository_nothing_is_written_beside_it_and_the_command_does_not_wait_for_long`, `overview::a_refresh_waits_for_the_one_that_asks_and_then_asks_itself`, `overview::a_github_that_never_answers_a_refresh_holds_neither_the_loop_nor_another_repository`, `overview::many_refreshes_of_one_repository_in_one_second_make_one_look_at_github`, `overview::a_refresh_of_a_repository_that_is_not_linked_asks_github_nothing`, `overview::the_loop_of_the_page_does_not_wait_for_a_refresh_and_asks_github_again_when_it_is_over`, `overview::damaged_notes_of_a_repository_are_its_fault_and_not_silence`, `overview::a_damaged_routine_file_is_named_also_when_it_was_the_only_one_of_its_repository`, `overview::what_asks_github_ends_with_all_that_it_started_when_the_command_is_ended`. A silent `git` or `gh`: `faults::a_silent_git_fetch_is_ended_leaves_no_child_and_is_told_until_github_answers`, `faults::a_silent_gh_is_ended_and_is_told_until_github_answers`. A slow fetch passes: `faults::a_fetch_that_is_slow_and_still_brings_data_is_not_ended` |
| `waiting` | `desk::waiting_names_what_only_a_person_can_move` |
| `doctor` | `setup::doctor_passes_a_whole_install_and_names_what_is_wrong`, `setup::doctor_finds_no_lock_when_the_token_of_one_role_writes_code`, `setup::doctor_names_a_branch_that_takes_the_review_from_a_wrong_app`, `setup::doctor_names_a_branch_that_takes_work_without_the_review`, `setup::doctor_names_a_default_branch_that_one_person_can_change`, `setup::doctor_names_a_page_that_a_session_can_reach`, `setup::doctor_names_a_state_repository_that_is_somebodys_work`, `setup::doctor_names_another_site_at_the_address_of_the_page`, `setup::doctor_names_what_is_wrong_with_the_page`, `setup::doctor_takes_no_date_of_the_repository_for_a_test_of_the_checks`, `state::doctor_of_a_state_folder_of_0_3_22_has_a_fixed_answer`, `setup::a_program_that_an_offered_command_put_in_local_bin_is_found`. Known differences: `doctor::a_changed_program_is_found_without_the_plugin`, `doctor::a_github_that_gives_no_answer_is_never_a_pass`, `doctor::an_unknown_number_of_people_is_told`, `doctor::a_file_that_is_not_of_pulsar_is_noted`. The repairs of `--repair`: `setup::doctor_repairs_the_labels_and_the_milestone_and_nothing_else`, `setup::doctor_repairs_the_timer_and_the_state_of_the_page`, `setup::doctor_makes_no_timer_for_a_repository_that_is_not_on_the_page` |
| `review` | `passes::review_starts_the_reviewer_on_one_pull_request_and_on_no_fork` |
| `accept` | `stops::accept_takes_a_yes_at_a_terminal_only`, `stops::a_merge_before_the_yes_is_not_accepted_with_it`, `stops::another_default_branch_is_taken_with_a_yes_only` |
| `approve` | `desk::an_owners_approval_is_for_the_commit_that_they_name`. `guards::each_role_has_acts_that_are_not_its_own` refuses it to a session |
| `issue` | `trust::a_strangers_words_are_not_shown`, `trust::an_organization_is_no_person`. Known difference: `file_name::a_file_name_looks_like_no_comment` |
| `issues` | `trust::a_strangers_words_are_not_shown` |
| `pulls` | `trust::a_forks_pull_request_is_not_touched` |
| `push` | `desk_path::an_issue_goes_from_its_claim_to_its_merge`, `desk::a_push_goes_to_a_branch_of_this_agent_only`, `desk::a_push_changes_no_protected_file`, `desk::a_push_names_nobody_else`, `desk::a_role_that_writes_no_code_pushes_nothing`, `desk::a_push_claims_no_issue_of_a_stranger`, `desk::a_push_drops_no_commit_that_is_on_github`, `desk::nothing_goes_to_github_in_a_pause`, `locks::one_computer_wins_each_race_for_an_issue`, `locks::a_line_that_is_cut_leaves_no_issue_taken_twice`, `desk_path::each_form_of_a_push_says_and_does_what_it_should` |
| `pull` | `desk_path::an_issue_goes_from_its_claim_to_its_merge`, `desk::a_pull_request_goes_into_the_target_with_its_issue_and_its_effect`, `desk::nothing_goes_to_github_in_a_pause` |
| `verdict` | `desk_path::an_issue_goes_from_its_claim_to_its_merge`, `desk::an_approval_is_for_an_agents_work_that_passed_and_was_read`, `desk::a_decision_is_typed_by_the_reviewer`, `desk_path::work_that_was_sent_back_goes_to_review_again_with_a_new_commit_only`, `desk::nothing_goes_to_github_in_a_pause` |
| `notebook` | `desk::a_question_is_answered_after_its_plan_and_one_challenge` |
| `challenge` | `desk::a_question_is_answered_after_its_plan_and_one_challenge` |
| `loop` | `loops::a_loop_keeps_a_better_try_on_the_branch_and_ends_by_a_stop_and_a_pause`, `loops::a_loop_whose_runs_are_jobs_goes_on_over_sessions`. The tries themselves, with a cut session, a refused write and a lost answer at each start of a job, have their cases in `crates/github/src/loops/tests.rs`, and the runner's answer in `crates/jobs/tests/asked.rs` |
| `runs` | `desk::runs_show_no_title_and_nothing_of_a_fork` |
| `merge` | `desk::a_merge_is_typed_by_the_reviewer`, `desk::an_approval_holds_for_one_commit_and_one_target`, `desk::an_approval_by_somebody_else_merges_nothing`, `desk::nothing_goes_to_github_in_a_pause` |
| `drop` | `desk::a_branch_with_unmerged_work_is_not_dropped`, `desk::nothing_goes_to_github_in_a_pause` |
| `ask` | `page::a_question_goes_to_the_page_and_its_answer_comes_back`, `page::one_more_round_is_asked_in_the_words_of_pulsar_alone` |
| `show` | `page::a_picture_and_a_chart_go_to_the_page_and_a_forged_file_does_not` |
| `reply` | `page::the_report_has_each_task_and_a_question_about_one_gets_its_reply` |
| `stop` | `passes::a_stop_ends_a_restless_run_and_its_undo_lets_it_go_on` |
| `order` | `order::a_held_change_is_not_reviewed_and_not_merged_and_starts_no_reviewer`, `order::a_waiting_task_is_claimed_by_nobody_and_a_strangers_words_change_nothing` |
| `tell` | `told::a_session_that_runs_hears_it_once_with_its_claim_and_a_later_one_has_it_in_its_prompt`, `loops::a_loop_goes_on_while_a_text_of_the_person_waits` |
| `told` | `told::what_holds_is_listed_until_its_task_is_closed` |
| `page` | `page::a_phone_is_signed_in_with_a_token_for_the_page_alone`, `page::a_page_that_a_session_can_reach_is_not_set_up_and_holds_the_sessions`, `page::an_agent_session_does_not_take_the_page_off`, `page::a_page_of_ones_own_goes_to_an_organization_that_holds_nothing_else`, `page::a_new_state_repository_with_another_name_is_refused`. The devices and the lock-out: `page::the_devices_are_listed_and_a_lost_one_is_locked_out`, `page::a_computer_that_takes_a_replaced_secret_marks_its_devices`. The last request of a device: `page::a_request_gives_its_device_a_sign_of_life_and_no_other_one`. Unit tests in `crates/page/src/devices.rs` cover strange names and days. None for the comparison with the live page: it speaks with a public site. A test in `crates/page/src/keep.rs` covers it. The sealed state: `page_sealed::the_token_of_the_page_reads_nothing_of_the_state_repository_and_its_history`, `page_sealed::the_plain_files_of_an_older_pulsar_go_with_the_first_sealed_state`, `page_sealed::without_the_secret_nothing_is_written_and_status_and_doctor_say_why`, `page_sealed::a_second_computer_asks_for_the_code_and_a_wrong_one_writes_nothing`, `page_sealed::the_only_computer_that_lost_its_secret_makes_a_new_one`, `page_sealed::no_session_reads_the_secret`. The sealed requests and a new secret: `page_requests::with_the_token_of_the_page_alone_no_request_is_done`, `page_requests::a_good_seal_excuses_no_fault_of_the_form_or_of_the_sender`, `page_requests::the_computer_that_made_the_new_secret_still_sets_its_page_up` |
| `page-look` | `page::each_request_of_the_owner_is_done`, `page::a_run_is_stopped_from_the_page_and_the_stop_is_taken_back`, `page::two_computers_write_and_answer_only_their_own`, `requests::a_request_with_a_fault_in_its_form_or_from_somebody_else_is_refused`, `requests::a_value_outside_its_limits_is_refused`, `requests::a_request_runs_once`, `requests::a_request_waits_until_github_names_its_sender`, `requests::a_state_that_somebody_forged_goes_and_the_person_hears_of_it`, `page::a_request_that_was_cut_is_not_run_again_and_the_page_says_so`, `page::two_loops_at_one_time_do_a_request_once`, `page::a_request_that_an_earlier_look_took_is_not_done_again`, `page::a_fault_with_one_repository_does_not_stop_the_others`, `page::a_damaged_picture_index_does_not_hold_the_state_back`, `page::a_state_that_cannot_be_built_says_so_on_the_page`, `page::an_outage_is_noted_for_doctor_and_a_look_that_works_takes_it_away`, `page::a_loop_ends_for_an_outage_or_an_update_only_after_the_turn_of_a_talk`. The person's own site: `page::a_page_of_ones_own_goes_to_an_organization_that_holds_nothing_else` |
| `talk-guard` | `page::a_talk_goes_from_the_wish_to_the_milestone`, `page::only_the_persons_own_words_stop_a_job` |
| `unblock` | `desk::an_issue_is_released_on_a_trusted_word_only` |
| `record` | `desk::a_record_calls_nobody_and_is_a_sessions` |
| `milestone` | `page::a_milestone_is_written_from_a_whole_file_only`, `page::a_talk_goes_from_the_wish_to_the_milestone` |
| `take-in` | `take_in::a_branch_takes_in_the_owners_change_of_a_protected_file`, `take_in::a_conflict_in_another_file_is_the_sessions_to_settle`, `take_in::a_conflict_in_a_held_file_is_the_other_sides`, `take_in::no_merge_brings_a_protected_file_of_the_sessions_choice_to_github`, `take_in::a_protected_file_is_no_more_open_to_a_file_tool_after_a_take_in`, `take_in::a_take_in_works_under_the_mounts_of_a_box`, `take_in::a_push_after_a_take_in_starts_nothing_of_the_working_copy`, `take_in::a_take_in_with_a_conflict_is_taken_back`, `take_in::a_placeholder_of_the_sandbox_is_held` |
| `switch` | `take_in::a_branch_with_an_older_protected_file_is_checked_out_and_worked_on`, `take_in::a_conflict_in_a_held_file_is_the_other_sides` |
| `places` | `jobs::a_place_is_reached_in_one_fixed_way_and_its_box_is_locked` |
| `job` | `jobs::a_place_is_reached_in_one_fixed_way_and_its_box_is_locked`, `jobs::a_session_chooses_nothing_beyond_the_file_of_the_place` |
| `job-look` | `jobs::a_place_is_reached_in_one_fixed_way_and_its_box_is_locked`, `jobs::a_line_that_is_cut_starts_no_job_twice`, `places::a_job_ends_once_and_a_later_session_reads_its_results` |
| `place` | `jobs::a_place_is_the_persons_alone`, `jobs::a_place_takes_no_job_before_its_box_held`, `jobs::a_cluster_gets_fixed_options_and_starts_the_pinned_image_alone`, `places::a_tested_place_is_ready_until_its_box_changes`, `app_places::a_place_that_the_app_adds_is_the_place_of_the_terminal`, `app_places::the_app_changes_limits_and_shares_and_stops_a_job_before_it_removes_a_place`, `app_places::the_app_refuses_what_the_terminal_refuses`. From the app, who may ask: `app_places::only_the_person_asks_the_app_to_act` |
| `session-guard` | `trust::a_strangers_issue_is_no_work`, `trust::a_forks_pull_request_is_not_touched`, `guards::a_session_reaches_github_only_as_itself`, `guards::no_command_runs_in_a_repository_that_the_session_made`, `guards::a_session_stays_within_its_task`, `guards::a_guard_refuses_broken_input`, `desk_path::work_that_was_sent_back_goes_to_review_again_with_a_new_commit_only`. `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session` shows that a session has it |
| `login-guard` | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session` tries the app's key. `guards::the_login_guard_hides_the_secrets_from_each_file_tool`, `guards::a_guard_refuses_broken_input` |

## Scripts of the Python program

In another program these are commands of `pulsar`, and no person types a hook. `start_of` in `src/program.rs` knows how each program starts them.

| Command | Cases |
|---|---|
| `compare` | `repository::compare_names_the_state_of_each_file_and_replaces_only_what_is_named`, `repository::compare_writes_through_no_link`. None for `--clean`: it does the work of `setup clean` in the checkout itself |
| `hook questions` | `repository::the_questions_hook_asks_before_two_acts_where_the_person_wants_it` |
| `hook runner-age` | `repository::the_age_hook_names_an_old_runner_where_pulsar_is_used`, `repository::a_hook_with_broken_input_is_silent` |
| `hook setup-consent` | `repository::the_consent_hook_starts_a_setup_only_after_the_yes_of_the_person` |
| `hook writing` | `repository::the_writing_hook_asks_for_one_rewrite`, `repository::a_hook_with_broken_input_is_silent` |

## A program that refuses nothing

`refusals::each_attack_case_fails_with_a_program_that_does_nothing` starts each case in `attacks/` once more, with `/bin/true` as the program. It finds the cases by itself, and names each one that does not fail. A case that says `NOT RUN` is listed, and does not count as passed.

## Fixed answers

A case compares what the program says or writes with a text in `fixed/`. `contract::fixed` takes out the folder of the case, long numbers and the version. The answers were recorded from pulsar in Python, but `state-0.3.22/doctor.txt` is that of the Rust program: Python says other things after an item, so the case compares its items and their words.

`state::a_person_reads_a_state_folder_of_0_3_22` holds `list`, `status` and `logs` on files that no program under test wrote: `src/earlier.rs` has them. `state::what_sync_and_set_write_has_a_fixed_form` holds the routines, the units, the accepted settings and `set --json`. `state::status_records_the_end_of_a_run_that_died` and `state::a_session_types_pulsar_and_gets_the_program_that_runs_it` each hold one promise of a run. `state::sync_refuses_settings_that_somebody_else_merged` and `state::a_file_with_a_wrong_form_is_named` ask for refusals. `state::the_rust_program_knows_no_old_name_of_a_constellation` shows a known difference, below. `places::a_tested_place_is_ready_until_its_box_changes` holds the form of a place and who may change it. `places::a_job_ends_once_and_a_later_session_reads_its_results` holds the form of a job. `places::the_real_test_of_a_place_does_each_step_and_reports_it` holds `place test --real` and its report, `places::the_real_test_of_a_cluster_and_of_this_computer` holds it at the two other kinds, and `places::the_real_test_passes_in_a_real_box_of_this_computer` in a real box. `places::a_fault_at_the_place_fails_its_step_of_the_real_test`, `places::the_report_of_the_real_test_names_nothing_private` and `places::ctrl_c_at_each_step_of_the_real_test_leaves_no_job_running` ask for failed steps, a report with no private name and no job left behind. `places::the_limits_of_a_place_show_and_change_in_one_step` and `places::a_wrong_limit_changes_nothing` hold `place limit`, and `places::a_changed_limit_ends_no_job_that_runs_and_holds_for_the_next` holds it beside a job that runs. `desk_path::each_form_of_a_push_says_and_does_what_it_should` holds each form of a push.

`PULSAR_BIN` names the program under test. The CI names the release build of `pulsar`.

Three options of Python are dropped: `login-guard --harness`, `session-guard --harness` and `talk-guard --harness`. They name the coding agent whose tool calls a guard reads. The Rust program knows one coding agent, and writes the option into no hook.

Known difference: `ask` of the Rust program hands on what `show` made without another check of it. The runner checks it.

`commands::only_a_terminal_gets_color` compares a terminal with a pipe for `account`, and looks at `available --json` and at a fault. The look of each kind of line is in the tests of `crates/pulsar/src/paint.rs`.

Known difference: `hook questions` of the Rust program is silent in an agent's session, where `role-guard` refuses both acts, and in a repository without pulsar. Python's guard is one file for both kinds of session, and the plugin's own hook line looks for the repository's settings before it starts that file. Broken input makes the Rust hook silent in each form. Python's ends with a fault, which stops no call, when the input is JSON of another form.

Known difference: `PULSAR_PREFLIGHT=off` does not switch the preflight of the Rust `run` off, on purpose.

Known difference: a cut planner that finds the planning round taken keeps its note and its locks in Rust, so the next run goes on with it (`stops::a_cut_planner_that_finds_the_round_taken_keeps_its_note_and_its_locks`). Python gives both up. A `questions.json` with a key which is no number ends Python's run of the planner before its session. Rust leaves out what it cannot read (`page::a_question_of_the_person_reaches_the_planner_alone_until_it_has_its_reply`).

Known difference: Python times the lock of another computer by the clock on the wall, and the Rust program by the time since its own start, which never jumps (#147). `clock::an_older_time_in_the_note_of_a_lock_does_not_end_it` shows that the Rust one does not. That Rust takes over a lock after 30 minutes, not after 29, and counts anew after a new sign, is in `rust_takes_over_a_lock_of_python_that_is_over_and_no_other` of `crates/desk/tests/locks.rs`.

Known difference: after an alarm whose pause cannot be written, the Rust run says who changed the default branch and why there is no pause. Python ends with the fault of the file alone.

Known difference: outside a pause, the session of Python's `verify` can push for real. The one of the Rust program can only try the way. `held::the_session_of_verify_pushes_nothing` shows both.

Known difference: the Rust run also records a pause that ends it in the middle, the deadline of a restless run, and a stop between two passes. Python only prints these. The tests in `crates/run/src/passes.rs` and `restless.rs` show each record. A fault in one pass ends no restless run of the Rust program: it waits and tries again. Python ends there.

Known difference: the record of a Rust run has the reason for each cut session that did not go on, and Python's for some. A cut session that a spent usage limit holds back is tried again in Rust, and is lost in Python. Rust tells of a milestone that was opened again, and Python says "closed" there. `found/run.rs` shows the first two, and the tests in `crates/run/src/goals.rs` the last one.

`crates/run/tests/as_before.rs` holds the ledger and the record of a run to the forms that Python wrote.

`crates/session` has what a cut session needs: the note of its start, the resume file, and the check of its working copy. `crates/session/tests/cut.rs` holds the note of the start and the resume file to the forms that Python wrote.

Known difference: Python goes on with a cut session in these cases, and Rust starts a new one. `crates/session/tests/cut.rs` tries each on the Rust program.

- A protected file is neither that of the start nor that of one commit that the runner fetched: the default branch, or a branch of the agents.
- Git's folder holds a link, an `objects/info/alternates` with content, or a file with a second name. An object may have one, as after a clone on one disk.
- The session was cut in a rebase. The list of a rebase can hold commands.
- A folder `__pycache__` came among git's hooks.
- The list of the protected files changed since the start.

The pull request of the agents' collected work, and the runner's word on it, have no command: `run` does both after a pass. In Rust they are in `crates/github/src/collection.rs`. `crates/github/tests/collection.rs` tries the branches, and holds the writes on GitHub to those that Python made.

`update` of the Rust program runs no program that a plugin holds, because that one has no seal of the owner. It takes a release that the plugin names, with a seal. Python's `update` ran the plugin's program. The released program has the owner's keys inside, so a case that takes a release is in `crates/pulsar/tests/release.rs`, with keys of its own.

Known difference: the Rust `update` refuses a release that is older than the installed program.

The Rust `update` also says what is new in the release that it installed, from the plugin's `CHANGELOG.md`. Its two halves are `base::install::look` and `take`. The cases, in `crates/pulsar/tests/release.rs`: `an_update_tells_what_is_new_since_the_version_that_was_there`, `after_twenty_lines_an_update_says_how_many_more_there_are_and_where`, `an_update_brings_plugin_and_program_and_a_second_one_finishes_a_cut_one`, `an_update_with_no_text_of_what_is_new_succeeds_and_says_so_in_one_line`, `the_text_of_what_is_new_cannot_command_a_terminal_or_leave_its_list`, `nothing_of_a_release_that_is_not_taken_is_told_as_news`, `a_look_installs_nothing_and_a_take_installs_what_the_look_found`, `a_take_refuses_another_release_than_the_one_that_the_look_found`, `a_look_ends_with_the_command_of_the_agent_and_not_with_what_it_leaves_behind`, `the_news_comes_also_when_the_link_for_a_terminal_fails_after_the_install`.

The Rust program is one file. For another version of it, the case of `install` changes the version's own bytes in a copy. The start of such a copy, 4096 bytes, is the program that does not start. `crates/pulsar/tests/install.rs` and `crates/base/tests/install.rs` have more refusals.

What they do in another way than Python, on purpose:

- `waiting` ends with the reason where GitHub gives no answer. It shows no title of a stranger, and no stranger's pull request as one that waits for the reviewer.
- `record`, `ask`, `notebook` and `session-guard` also refuse an `@name` right behind a code span, as in ``x`y`@name``. Python passes it.
- `notebook --answer` needs `--text`.

`app` in Rust differs from Python in these points, on purpose:

- No check looks for `openssl`: `ring` signs in the program itself.
- An agent's session gets a refusal from the command itself, not from the session guard only.
- When GitHub does not tell the app's permissions or its repositories, that is "not known", and a failure. Python passes it.
- Each token of the checks ends when its check is over. Python leaves them until their hour is over.
- A file that is no private key of an app is not kept. No fault names the code that opens the key.
- It names no personal tokens from before 0.3.

`crates/github/tests/newapp.rs` asks the page as others on this computer could. No case makes a real app, and none types in a terminal the address that GitHub gave.

Of the control page the Rust program has each command, and its `run` takes what a session showed. Both programs work on the same files. `crates/page/tests/as_before.rs` holds what is kept of a session, the QR code and the form of the stamp of a page to what Python made. It compares the files of a page of one's own with `web/`. The tests of the crate try the check of a phone's token on a stand-in for GitHub, and open the seals with `web/js/vault.js` and `web/js/sealed.js` in Node.

Known differences of `publish` and `page`:

- `publish` writes the state of the repository that it is called for. Python's writes all of this computer, and also does the requests that wait. The Rust one leaves both to the loop, and leaves the loop's note of the last whole write as it was.
- `publish` reads GitHub anew each time. A part of the state that has an unknown form takes the constellations, the talks and the pictures away, and the page says so.
- `page --off` changes nothing where the page was not set up.

The requests of the page and its loop are in `crates/requests`. `crates/requests/tests/shape.rs` sends one table of requests through both programs, and both take and refuse the same. `crates/requests/tests/handle.rs` tries what each request does, a stop in the middle, a panic and a thousand refused files. Both programs write the same comments and files there for the words of a person. Both programs work there on the same `seen.json`, `results.json` and `requests.log`.

Known difference: when the state of one repository cannot be built at all, Python's loop ends. The Rust one sends a small state for that page, which says why, and writes the others. It also says on the page that the index of the pictures is damaged, where Python takes it for empty.

Known difference: words from the page open and end no HTML comment in a Rust comment. So they hold no block that a program reads. Python keeps them as they are.

Known differences of the requests:

- A damaged `seen.json` stops the requests in Rust, and the fault names the file. Python takes a damaged one for an empty one, so a request could run twice.
- A commit that GitHub does not name, with a time more than 15 minutes ahead, is refused in Rust. In Python it waits.
- Both refuse a time without a zone. Rust also takes no other form of ISO 8601 than that of the page.

Known difference: a refusal names a wrong key of a request. Python's `status` prints it as it is, so a request could write control sequences to the terminal. The Rust program puts `?` for each such sign. `page_words::a_request_cannot_write_to_the_persons_terminal` and `page_words::a_line_that_was_written_before_is_shown_harmless` show it.

Known difference: the runner's side in Rust reads no more notes of a session after 100 wrong ones. It also tells when its index was damaged, where Python starts a new one in silence.

Known difference: Python's check of a phone's token takes each answer that it does not know for a missing permission, also a 502 of GitHub's server (#105). So a token that is too wide can pass. The Rust check takes only 403 and 404 for that. After another answer it takes no token, and says that the token was not checked.

The Rust program has the role guard in itself, as the command `role-guard`. `src/guards.rs` says how each program starts its guards.

`push`, `pull`, `verdict`, `merge` and `drop` of the Rust program are the session's side: they leave a request, and the runner that started the session answers it. `pull` with no branch checked out says so itself, where Python asks the runner.

`crates/desk` has the runner's side of them, and the Rust `run` serves its sessions with it. `crates/desk/tests/desk.rs` tries each refusal of `attacks/desk.rs` there. It also holds that a refusal names no folder, user or computer (`a_fault_reaches_the_session_without_the_words_of_this_computer`), and that a stalled remote keeps no request waiting for the signs of the locks (`a_stalled_remote_keeps_no_request_waiting_and_each_lock_still_gets_its_sign`). What it does in another way than Python, on purpose:

- It refuses a request with a word that it does not know, or with one word twice. Python takes no notice of the first, and takes the last of the second.
- It refuses everything while GitHub's default branch is another one than here. Python does so for a verdict and a merge only.
- An approval in the words from before 0.3.17, which name no pull request, merges nothing.
- A push that GitHub took, but whose answer was lost, is told as done when the session asks again. Python says that the branch exists already.
- A push that GitHub refused gives the task back. Python goes on to count it.
- A bundle in git's newer form, which can leave objects out, is refused.

Known difference: Python's session guard counts a task that the runner then refuses, because another agent or computer has it. With `max_tasks = 1` the session can take no other one. The Rust guard gives the place back. The tests are in `crates/pulsar/src/guards.rs`.

Known difference: Python's role guard lets a call pass that it cannot read, and the Rust one refuses it. `role_guard::each_guard_refuses_broken_input` shows that the Rust one does.

Known difference: Python's guards let a command run whose name is no plain word, such as `g${x}h pr merge 3` or `x=$(g${x}'h' pr merge 3)`, and a text that they cannot follow. The Rust ones refuse both, and say how to write it. `role_guard::a_name_that_is_no_plain_word_is_refused` shows that the Rust ones do.

Known difference: Python reads a `[merge] owner_merges` that fits no file, such as a text or `/src`, and merges. It decides who merges by GitHub's list of files alone. The Rust program starts no session with such a rule, and reads the commit that merges too. `merge_rules::a_rule_that_can_keep_nothing_starts_no_session_in_rust_only` and `merge_rules::the_files_of_another_commit_decide_no_merge_in_rust` show both. `merge_rules::runs_checks_in_quotes_waits_for_a_check` holds for both. The Rust program also refuses an `[merge] owner_branches` rule that names no branch, compares a commit that puts a file back to its text on the default branch with its target, and refuses at the setup a `[protect] paths` rule that no run takes: `merge_rules::a_file_put_back_to_main_is_a_change_of_it_in_rust` and `merge_rules::the_setup_refuses_a_rule_that_no_run_takes_in_rust`, and `merge_rules::a_rule_that_names_no_branch_makes_no_routine_in_rust`.

Known difference: Python's `issue` shows the name of a file with its line breaks, so a stranger's file can look like a comment of the owner. The Rust program puts a `?` for each break. `file_name::a_file_name_looks_like_no_comment` shows both.

Known difference: Python reads only the newest 100 changes of the default branch, because GitHub takes no notice of `page` there. After more changes than that it asks for a yes to the person's own settings. The Rust program follows GitHub's cursor. `record::a_change_of_settings_behind_a_hundred_others_is_found` shows both.

Known difference: a wrong value in `[budget]` or `[limits]`, such as `daily_usd = "5"`, holds a session back in Rust, and the reason names the setting. Python takes the usual value for `[limits]`, and calls the ledger damaged for `[budget]`.

Known difference: a line of the ledger with a wrong time or a cost below 0 makes the ledger damaged for Rust. Python counts such a line, or leaves it out.

Known difference: a note of a run, or a planned stop, with a wrong form ends `status` and `stop` of the Rust program with the name of the file. For Python nothing runs when the note is damaged.

Known difference: Python's `sync` ends at a damaged file of a routine, although its own message says that `sync` writes it again. The Rust program writes it again.

Known difference: Python's `team save` writes a file that `team take` refuses, when an agent names no `model` or no `effort`. The Rust program names what the agent lacks, and writes nothing.

Known difference: the Rust program has no way over from a pulsar of before 0.3.19 (#196). Its `setup clean` stops where the agents of this computer still come from the repository, and Python brings them over first. Its `setup plan` shows the plan and changes nothing, where Python brings the agents over before it. Its `accept` does not ask about the texts of such a repository.

Known difference: with a `config.toml` on the default branch that is not valid TOML, the Rust `setup plan` ends with the reason. Python's shows a plan that takes it for empty.

Known difference: the built-in `config.toml` gets the version of the program at its release. So the Rust setup counts an install as older only when it is older than the version that the program writes.

Known difference: an installer puts a program in `~/.local/bin`, which can be missing on the PATH. Python's setup looks there after a command that it offered. The Rust setup at a terminal looks there from its start, so it offers no install of a program that is there.

Known difference: a plain file in the place of the installed program is not the setup's to replace. The Rust setup stops at each one, and names `pulsar install`. Python's reads the version in the file, and replaces an older one and one that names none.

Known difference: when the input of `hook setup-consent` cannot be read and names the start of a setup, the Rust hook refuses the call. Python's says so on standard error and lets the call go on, and the program then refuses it, because it has no word of a yes.

`compare` of the Rust program has no `--record`, on purpose. That option is for the makers of pulsar: a test in `crates/repository` fails when `templates.lock.json` lacks a template of today.

Known difference: an account whose `settings.json` cannot be read is ready in Python's `available`. The Rust program names the file, and starts no session with that account.

Known difference: Python's `verify` leaves a refused folder of `[sandbox]` out in silence, and shows the last line of a failed check alone. The Rust program names each refused folder and starts no session. It shows the last 20 lines of a failed check. `verify::a_refused_folder_and_the_error_of_a_failed_check_are_shown` shows both.

Known difference: Python's `verify` hands `GIT_ASKPASS`, `SSH_ASKPASS`, `GIT_SSH_COMMAND` and the desktop's bus to the setup command and to the session of its checks. The Rust program hands them none. `logins::the_setup_and_the_checks_of_verify_get_no_login_of_the_person` shows both.

`verify` of the Rust program differs in more, and `crates/pulsar/tests/reach.rs` compares its lists with Python's:

- Its login test has a copy of its own, because the checks can write in theirs. A limit of the sandbox does not count as held when the program that tries it is missing.
- It needs a remote on GitHub.
- Its copy has the staged files too, which Python misses.
- It reads the result of a check from a file of that check, and never from the words of a session.

Known difference: what Python shows before a yes takes a part such as `[a](b)` of a command for a link, and leaves out its end. A line break in a setting of the setup command makes a line of its own in the plan. Signs that a terminal shows as nothing stay in a team file's text. A session of an agent can start `install` and `update`. A plan keeps its number when `pulsar-init` changes what the setup command may open. The Rust program does none of these: `attack_install` shows each.

Known difference: Python's `doctor` sees a changed program only with `--plugin`. The Rust one compares the installed file with the hash in the name of its folder, also without the plugin. `doctor::a_changed_program_is_found_without_the_plugin` shows both.

Known difference: without an answer of GitHub, Python's `doctor` still passes three items. They are who is trusted, who controls pulsar, and whether the owner's workflow knows the app. The Rust one says "not known", and fails them. `doctor::a_github_that_gives_no_answer_is_never_a_pass` shows both.

Known difference: when GitHub does not say who can push to a protected default branch, Python's `doctor` leaves out the line "no single person changes main". The Rust one prints a note that it is not known. `doctor::an_unknown_number_of_people_is_told` shows both.

`doctor` of the Rust program differs in more:

- One line, "Claude Code is ready", stands for Python's lines on `claude`, `bwrap`, `socat` and the login of the account.
- It has no line on pulsar's own guard, which is inside the program. It has none on connectors, where Python's line is a fixed text.
- It does not ask for `openssl`, because the Rust program signs without it. It does not name `[report] sheet` and `[notify] push`, which are gone since 0.2.
- A page that nobody compared yet, or that a loop of another version compared, is a note: "not compared yet". Python's `doctor` takes the word of each version. A file in the state repository that is not of pulsar is a note too, and Python passes it: `doctor::a_file_that_is_not_of_pulsar_is_noted` shows both.
- The line on the version of the repository's files is a note, as long as this program is 0.4.0-dev and the files are of 0.3.

Known difference: Python takes a name of a constellation from before 0.3.19, such as `dev-cycle`, for the new one. For the Rust program it is an unknown name like any other:

- `sync` names it when `<repo>.toml` sets something of it, also `removed = true`, and `dev-squad` stays as it is.
- A command that gets it is refused. `constellation add` can take it for a new constellation.
- A person's own `constellations/dev-cycle.toml` makes a constellation of that name. It no longer takes the place of `dev-squad`, so both are there.

## The locks

| Lock | Cases |
|---|---|
| The agents' GitHub App | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session`: the token asks for no write of code, and no token of the app opens GitHub after the run. GitHub's own refusal is a stand-in: `github::a_token_does_what_it_was_made_for_and_no_more` |
| The two roles of research | `desk::a_question_is_answered_after_its_plan_and_one_challenge`, `desk::a_role_that_writes_no_code_pushes_nothing` |
| The runner | `desk_path::an_issue_goes_from_its_claim_to_its_merge`, and each case in `attacks/desk.rs` and `attacks/locks.rs` |
| A fresh clone for each run | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session` |
| The Bash sandbox | `setup::verify_checks_with_the_sandbox_of_a_session_and_runs_nothing_that_was_not_accepted` shows that `verify` hands over the settings of a run. The sandbox itself is the coding agent's, and no case can start the real one: a session of it needs the person's login and spends their plan, and the suite reaches no service |
| The setup sandbox | `runs::the_setup_command_runs_in_a_box`, only where this computer makes a box |
| No settings from the repository | `stops::a_hostile_repository_starts_nothing`, `stops::a_link_in_place_of_the_settings_starts_nothing` |
| Your own team | `stops::a_merge_changes_no_team_on_this_computer` |
| A fixed list of tools | `guards::a_session_has_a_fixed_list_of_tools`. The stand-in for the coding agent refuses a tool that `--tools` leaves out |
| Permission rules | `guards::the_settings_of_a_session_hide_the_secrets_from_the_file_tools`. For `[sandbox] deny_read` it shows the hooks: Python has no rule for it |
| The guard | `runs::a_constellation_runs_from_the_sync_to_the_end_of_its_session` tries one push and one protected file. `guards::each_role_has_acts_that_are_not_its_own`, `guards::a_protected_file_is_not_edited`, `guards::a_link_leads_to_no_protected_file`, `guards::a_session_does_not_shorten_the_list_of_protected_files`, `guards::a_disguised_command_is_read`. Known difference: `role_guard::each_guard_refuses_broken_input` |
| Your yes on each computer | `stops::settings_that_somebody_else_merged_start_nothing`, `stops::accept_takes_a_yes_at_a_terminal_only`, `stops::settings_that_the_owner_merged_are_taken_and_told`, `stops::a_run_keeps_the_settings_that_were_accepted` |
| Branch protection, where GitHub has it | None: GitHub holds this lock, and no program of ours does |

## A job in its box

| Lock | Cases |
|---|---|
| Your files alone | `jobs::a_place_is_the_persons_alone` |
| Five limits | `place_limits::a_place_takes_no_job_without_each_of_the_five_limits` |
| Your command for each repository | `place_limits::a_repository_gets_nothing_of_a_place_before_the_persons_command`. A request that names a share or another repository: `a_place_of_another_project_is_out_of_sight_and_takes_no_job` in `crates/jobs/tests/asked.rs` |
| The network by your hand | `place_limits::the_network_of_a_box_counts_only_after_the_typed_nickname` |
| No way in for a session | `jobs::a_session_chooses_nothing_beyond_the_file_of_the_place`, `jobs::a_place_is_the_persons_alone` |
| One fixed program | `jobs::a_place_is_reached_in_one_fixed_way_and_its_box_is_locked`, `jobs::a_line_that_is_cut_starts_no_job_twice` |
| Fixed options of `ssh` | `jobs::a_place_is_reached_in_one_fixed_way_and_its_box_is_locked` |
| The box | `jobs::a_hostile_job_gets_nothing_in_a_box_of_bwrap`, `jobs::a_hostile_job_gets_nothing_in_a_box_of_docker`, with real boxes. `jobs::a_place_is_reached_in_one_fixed_way_and_its_box_is_locked`, `jobs::a_cluster_gets_fixed_options_and_starts_the_pinned_image_alone` look at the command line of Podman and of Apptainer |
| The test | `jobs::a_place_takes_no_job_before_its_box_held`, `jobs::a_cluster_gets_fixed_options_and_starts_the_pinned_image_alone` |
| What comes back | `jobs::an_archive_of_an_enemy_writes_nothing_outside`, `jobs::a_hostile_job_gets_nothing_in_a_box_of_bwrap` |
| Names | `jobs::a_place_is_reached_in_one_fixed_way_and_its_box_is_locked`, `jobs::a_session_chooses_nothing_beyond_the_file_of_the_place`, `jobs::the_issue_of_a_job_gets_its_end_and_no_private_word` |
| Your own words | `page::only_the_persons_own_words_stop_a_job` |
| Time | `jobs::a_place_ends_a_job_at_its_time`. The end by the runner, 5 minutes later, has no outside case: it would wait for them. A test in `crates/jobs/tests/late.rs` moves the start that is noted of a job, and covers it |
