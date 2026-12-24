//! The outside cases that this program passes already, run on it. `PULSAR_BIN` can name another program, as in the CI, which
//! tests the one in Python. So this starts Cargo once more, with the program that Cargo just built.
//!
//! Each step of the move adds its cases here. When the program is whole, `PULSAR_BIN` names it in the CI, and this goes away.
use std::process::Command;

/// The test programs, and the cases in them.
const PROGRAMS: &[&str] = &["commands", "stops", "two_programs", "trust", "desk", "page"];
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
    "a_forks_pull_request_is_not_touched",
    "a_strangers_words_are_not_shown",
    "an_organization_is_no_person",
    "a_question_is_answered_after_its_plan_and_one_challenge",
    "a_record_calls_nobody_and_is_a_sessions",
    "an_issue_is_released_on_a_trusted_word_only",
    "an_owners_approval_is_for_the_commit_that_they_name",
    "runs_show_no_title_and_nothing_of_a_fork",
    "waiting_names_what_only_a_person_can_move",
    "a_milestone_is_written_from_a_whole_file_only",
    "a_question_goes_to_the_page_and_its_answer_comes_back",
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
