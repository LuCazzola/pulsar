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
    "repository::a_hook_with_broken_input_is_silent",
    "repository::compare_names_the_state_of_each_file_and_replaces_only_what_is_named",
    "repository::compare_writes_through_no_link",
    "repository::setup_clean_takes_old_files_out_in_one_pull_request_with_a_yes",
    "repository::the_age_hook_names_an_old_runner_where_pulsar_is_used",
    "repository::the_writing_hook_asks_for_one_rewrite",
    "setup::a_team_moves_to_a_colleague_as_data_with_a_yes",
    "stops::agent_names_the_fault_in_a_wrong_file",
    "team_save::a_team_that_nobody_can_take_is_not_saved",
    "two_programs::a_command_finds_a_constellation_under_its_other_name",
    "two_programs::a_file_with_a_wrong_form_is_named",
    "two_programs::both_programs_know_the_old_names_of_the_constellations",
    "two_programs::each_program_reads_what_the_other_wrote",
    "two_programs::sync_refuses_settings_that_somebody_else_merged",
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
