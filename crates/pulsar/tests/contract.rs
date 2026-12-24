//! The outside cases that this program passes already, run on it. `PULSAR_BIN` can name another program, as in the CI, which
//! tests the one in Python. So this starts Cargo once more, with the program that Cargo just built.
//!
//! Each step of the move adds its cases here. When the program is whole, `PULSAR_BIN` names it in the CI, and this goes away.
use std::process::Command;

/// The test programs, and the cases in them.
const PROGRAMS: &[&str] = &["commands", "guards", "role_guard", "stops", "trust", "two_programs"];
const CASES: &[&str] = &[
    "list_shows_each_routine_with_its_time_and_its_last_result",
    "logs_show_the_last_runs_and_their_reports",
    "pause_holds_one_repository_until_resume",
    "status_shows_the_settings_that_the_agents_run_with",
    "sync_makes_the_timers_that_the_team_asks_for",
    "agent_names_the_fault_in_a_wrong_file",
    "a_command_finds_a_constellation_under_its_other_name",
    "a_file_with_a_wrong_form_is_named",
    "both_programs_know_the_old_names_of_the_constellations",
    "each_program_reads_what_the_other_wrote",
    "sync_refuses_settings_that_somebody_else_merged",
    "a_disguised_command_is_read",
    "a_guard_refuses_broken_input",
    "a_link_leads_to_no_protected_file",
    "a_protected_file_is_not_edited",
    "a_session_does_not_shorten_the_list_of_protected_files",
    "a_session_has_a_fixed_list_of_tools",
    "a_session_reaches_github_only_as_itself",
    "a_session_stays_within_its_task",
    "each_role_has_acts_that_are_not_its_own",
    "no_command_runs_in_a_repository_that_the_session_made",
    "the_login_guard_hides_the_secrets_from_each_file_tool",
    "the_settings_of_a_session_hide_the_secrets_from_the_file_tools",
    "the_role_guard_passes_broken_input",
    "a_forks_pull_request_is_not_touched",
    "a_strangers_issue_is_no_work",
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
