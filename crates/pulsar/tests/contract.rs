//! The outside cases that this program passes already, run on it. `PULSAR_BIN` can name another program, as in the CI, which
//! tests the one in Python. So this starts Cargo once more, with the program that Cargo just built.
//!
//! Each step of the move adds its cases here. When the program is whole, `PULSAR_BIN` names it in the CI, and this goes away.
use std::process::Command;

/// The test programs, and the cases in them.
const PROGRAMS: &[&str] = &["commands", "setup", "stops", "two_programs"];
const CASES: &[&str] = &[
    "list_shows_each_routine_with_its_time_and_its_last_result",
    "logs_show_the_last_runs_and_their_reports",
    "pause_holds_one_repository_until_resume",
    "status_shows_the_settings_that_the_agents_run_with",
    "sync_makes_the_timers_that_the_team_asks_for",
    "another_default_branch_is_taken_with_a_yes_only",
    "available_names_the_agents_and_the_timers",
    "a_merge_before_the_yes_is_not_accepted_with_it",
    "a_session_changes_no_setting_of_this_computer",
    "accept_takes_a_yes_at_a_terminal_only",
    "agent_names_the_fault_in_a_wrong_file",
    "settings_of_this_computer_hold_from_the_next_session",
    "settings_that_somebody_else_merged_start_nothing",
    "a_command_finds_a_constellation_under_its_other_name",
    "a_file_with_a_wrong_form_is_named",
    "both_programs_know_the_old_names_of_the_constellations",
    "each_program_reads_what_the_other_wrote",
    "sync_refuses_settings_that_somebody_else_merged",
];

#[test]
fn the_program_passes_its_outside_cases() {
    let mut cargo = Command::new(env!("CARGO"));
    cargo.args(["test", "--locked", "-p", "contract"]).env("PULSAR_BIN", env!("CARGO_BIN_EXE_pulsar"));
    cargo.args(PROGRAMS.iter().flat_map(|name| ["--test", name])).args(["--", "--exact"]).args(CASES);
    let done = cargo.output().expect("Cargo starts");
    let (out, err) = (String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(done.status.success(), "{out}\n{err}");
    for case in CASES {
        assert!(out.lines().any(|line| line == format!("test {case} ... ok")), "{case} did not run: {out}");
    }
}
