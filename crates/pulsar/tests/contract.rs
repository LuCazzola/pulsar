//! The outside cases that this program passes already, run on it. `PULSAR_BIN` can name another program, as in the CI, which
//! tests the one in Python. So this starts Cargo once more, with the program that Cargo just built.
//!
//! Each step of the move adds its cases here. When the program is whole, `PULSAR_BIN` names it in the CI, and this goes away.
use std::process::Command;

/// The cases, as `<file>::<case>`.
const CASES: &[&str] = &[
    "commands::list_shows_each_routine_with_its_time_and_its_last_result",
    "commands::logs_show_the_last_runs_and_their_reports",
    "commands::pause_holds_one_repository_until_resume",
    "commands::status_shows_the_settings_that_the_agents_run_with",
    "commands::sync_makes_the_timers_that_the_team_asks_for",
    "desk::a_question_is_answered_after_its_plan_and_one_challenge",
    "desk::a_record_calls_nobody_and_is_a_sessions",
    "desk::an_issue_is_released_on_a_trusted_word_only",
    "desk::an_owners_approval_is_for_the_commit_that_they_name",
    "desk::runs_show_no_title_and_nothing_of_a_fork",
    "desk::waiting_names_what_only_a_person_can_move",
    "file_name::a_file_name_looks_like_no_comment",
    "guards::a_disguised_command_is_read",
    "guards::a_guard_refuses_broken_input",
    "guards::a_link_leads_to_no_protected_file",
    "guards::a_protected_file_is_not_edited",
    "guards::a_session_does_not_shorten_the_list_of_protected_files",
    "guards::a_session_has_a_fixed_list_of_tools",
    "guards::a_session_reaches_github_only_as_itself",
    "guards::a_session_stays_within_its_task",
    "guards::each_role_has_acts_that_are_not_its_own",
    "guards::no_command_runs_in_a_repository_that_the_session_made",
    "guards::the_login_guard_hides_the_secrets_from_each_file_tool",
    "guards::the_settings_of_a_session_hide_the_secrets_from_the_file_tools",
    "jobs::a_cluster_gets_fixed_options_and_starts_the_pinned_image_alone",
    "jobs::a_hostile_job_gets_nothing_in_a_box_of_bwrap",
    "jobs::a_hostile_job_gets_nothing_in_a_box_of_docker",
    "jobs::a_place_is_reached_in_one_fixed_way_and_its_box_is_locked",
    "jobs::a_place_is_the_persons_alone",
    "jobs::a_place_takes_no_job_before_its_box_held",
    "page::a_milestone_is_written_from_a_whole_file_only",
    "page::a_question_goes_to_the_page_and_its_answer_comes_back",
    "repository::a_hook_with_broken_input_is_silent",
    "repository::compare_names_the_state_of_each_file_and_replaces_only_what_is_named",
    "repository::compare_writes_through_no_link",
    "repository::setup_clean_takes_old_files_out_in_one_pull_request_with_a_yes",
    "repository::the_age_hook_names_an_old_runner_where_pulsar_is_used",
    "repository::the_writing_hook_asks_for_one_rewrite",
    "role_guard::the_role_guard_passes_broken_input",
    "setup::a_team_moves_to_a_colleague_as_data_with_a_yes",
    "setup::available_names_the_agents_and_the_timers",
    "setup::install_moves_to_a_new_version_in_one_step",
    "setup::update_brings_the_plugin_and_then_the_program",
    "setup::verify_checks_with_the_sandbox_of_a_session_and_runs_nothing_that_was_not_accepted",
    "stops::a_merge_before_the_yes_is_not_accepted_with_it",
    "stops::a_session_changes_no_setting_of_this_computer",
    "stops::accept_takes_a_yes_at_a_terminal_only",
    "stops::agent_names_the_fault_in_a_wrong_file",
    "stops::another_default_branch_is_taken_with_a_yes_only",
    "stops::settings_of_this_computer_hold_from_the_next_session",
    "stops::settings_that_somebody_else_merged_start_nothing",
    "team_save::a_team_that_nobody_can_take_is_not_saved",
    "trust::a_forks_pull_request_is_not_touched",
    "trust::a_strangers_issue_is_no_work",
    "trust::a_strangers_words_are_not_shown",
    "trust::an_organization_is_no_person",
    "two_programs::a_file_with_a_wrong_form_is_named",
    "two_programs::a_place_that_one_program_tested_is_ready_for_the_other",
    "two_programs::both_programs_read_a_state_folder_of_0_3_22",
    "two_programs::each_program_reads_what_the_other_wrote",
    "two_programs::sync_refuses_settings_that_somebody_else_merged",
    "two_programs::the_rust_program_knows_no_old_name_of_a_constellation",
    "verify::a_refused_folder_and_the_error_of_a_failed_check_are_shown",
];

#[test]
fn the_program_passes_its_outside_cases() {
    let mut cargo = Command::new(env!("CARGO"));
    cargo.args(["test", "--locked", "-p", "contract", "--test", "all"]).env("PULSAR_BIN", env!("CARGO_BIN_EXE_pulsar"));
    cargo.args(["--", "--exact"]).args(CASES);
    let done = cargo.output().expect("Cargo starts");
    let (out, err) = (String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(done.status.success(), "{out}\n{err}");
    for case in CASES {
        assert!(out.lines().any(|line| line == format!("test {case} ... ok")), "{case} did not run: {out}");
    }
}
