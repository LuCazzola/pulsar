//! Each call that the tests of the Python guards read a command in, and the answer that they expect. Each test here has the
//! name of the one in the former Python tests. `from_python.json` has what GitHub answered there.
use super::*;
use crate::role;

include!("from_python_world.rs");

#[test]
fn a_forks_code_is_never_fetched_by_any_name() {
    expects("test_a_forks_code_is_never_fetched_by_any_name");
}

#[test]
fn a_number_the_hook_cannot_read_is_refused_with_the_way_to_do_it() {
    expects("test_a_number_the_hook_cannot_read_is_refused_with_the_way_to_do_it");
}

#[test]
fn a_person_who_can_push_and_is_not_trusted_is_a_stranger() {
    expects("test_a_person_who_can_push_and_is_not_trusted_is_a_stranger");
}

#[test]
fn a_pull_request_that_a_stranger_changed_is_read_as_code_only() {
    expects("test_a_pull_request_that_a_stranger_changed_is_read_as_code_only");
}

#[test]
fn a_raw_list_of_issues_is_refused_with_the_way_to_read_one() {
    expects("test_a_raw_list_of_issues_is_refused_with_the_way_to_read_one");
}

#[test]
fn a_state_moves_by_the_script_alone() {
    expects("test_a_state_moves_by_the_script_alone");
}

#[test]
fn a_strangers_comment_releases_no_blocked_issue() {
    expects("test_a_strangers_comment_releases_no_blocked_issue");
}

#[test]
fn a_strangers_issue_is_refused_every_way() {
    expects("test_a_strangers_issue_is_refused_every_way");
}

#[test]
fn an_author_that_cannot_be_read_is_refused() {
    expects("test_an_author_that_cannot_be_read_is_refused");
}

#[test]
fn an_issue_assigned_to_a_person_is_theirs() {
    expects("test_an_issue_assigned_to_a_person_is_theirs");
}

#[test]
fn an_issue_is_read_in_every_form_of_the_command() {
    expects("test_an_issue_is_read_in_every_form_of_the_command");
}

#[test]
fn no_agent_session_reaches_the_switch_of_the_questions() {
    expects("test_no_agent_session_reaches_the_switch_of_the_questions");
}

#[test]
fn no_other_plain_command_shows_a_strangers_text() {
    expects("test_no_other_plain_command_shows_a_strangers_text");
}

#[test]
fn no_text_calls_a_person() {
    expects("test_no_text_calls_a_person");
}

#[test]
fn only_the_parts_that_no_stranger_writes_are_shown() {
    expects("test_only_the_parts_that_no_stranger_writes_are_shown");
}

#[test]
fn raw_comments_are_refused_with_the_way_to_read_them() {
    expects("test_raw_comments_are_refused_with_the_way_to_read_them");
}

#[test]
fn runs_of_the_ci_show_no_strangers_words() {
    expects("test_runs_of_the_ci_show_no_strangers_words");
}

#[test]
fn the_owners_commands_are_refused() {
    expects("test_the_owners_commands_are_refused");
}

#[test]
fn what_the_planner_queues_says_all() {
    expects("test_what_the_planner_queues_says_all");
}

#[test]
fn who_wrote_the_present_text_of_an_issue() {
    expects("test_who_wrote_the_present_text_of_an_issue");
}
