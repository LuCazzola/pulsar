//! All cases in one program: cargo runs one test program after the other, and the cases of one at the same time.
//!
//! The cases of one subject alone: `cargo test -p contract desk::`. A name is `<file>::<case>`, as in `COVERAGE.md`.
#![recursion_limit = "256"] // the contract of `state.json` in `page.rs` is one large `json!`

mod account;
mod alarms;
mod app_accounts;
mod app_board;
mod app_phones;
mod app_places;
mod app_pulsar;
mod app_repositories;
mod app_supervisor;
mod client_pipe;
mod commands;
mod copies;
mod coverage;
mod desk_path;
mod faults;
mod github;
mod goal;
mod handover;
mod held;
mod isolation;
mod jumps;
mod kept_lines;
mod kept_runner;
mod kept_setup;
mod kept_steady;
mod kept_teams;
mod killed;
mod limits;
mod loops;
mod only_goal;
mod order;
mod overview;
mod page;
mod page_live;
mod page_run;
mod passes;
mod places;
mod plans;
mod refusals;
mod remove;
mod repository;
mod runs;
mod setup;
mod state;
mod stay;
mod stops;
mod supervisor;
mod supervisor_acts;
mod task;
mod teams;
mod told;
mod unreadable;
mod update;

#[path = "../found/app.rs"]
mod app;
#[path = "../found/attack_install.rs"]
mod attack_install;
#[path = "../found/boxes.rs"]
mod boxes;
#[path = "../found/claim.rs"]
mod claim;
#[path = "../found/clock.rs"]
mod clock;
#[path = "../attacks/desk.rs"]
mod desk;
#[path = "../found/doctor.rs"]
mod doctor;
#[path = "../found/file_name.rs"]
mod file_name;
#[path = "../found/guard_github.rs"]
mod guard_github;
#[path = "../found/guard_ways.rs"]
mod guard_ways;
#[path = "../attacks/guards.rs"]
mod guards;
#[path = "../found/install_in_a_run.rs"]
mod install_in_a_run;
#[path = "../found/job_answer.rs"]
mod job_answer;
#[path = "../attacks/jobs.rs"]
mod jobs;
#[path = "../attacks/locks.rs"]
mod locks;
#[path = "../found/logins.rs"]
mod logins;
#[path = "../found/merge_rules.rs"]
mod merge_rules;
#[path = "../found/messages.rs"]
mod messages;
#[path = "../found/names_leave.rs"]
mod names_leave;
#[path = "../found/page_forged.rs"]
mod page_forged;
#[path = "../found/page_requests.rs"]
mod page_requests;
#[path = "../found/page_sealed.rs"]
mod page_sealed;
#[path = "../found/page_words.rs"]
mod page_words;
#[path = "../found/place_limits.rs"]
mod place_limits;
#[path = "../found/printers.rs"]
mod printers;
#[path = "../found/reading.rs"]
mod reading;
#[path = "../found/record.rs"]
mod record;
#[path = "../attacks/requests.rs"]
mod requests;
#[path = "../found/role_guard.rs"]
mod role_guard;
#[path = "../found/run.rs"]
mod run;
#[path = "../found/runner_file.rs"]
mod runner_file;
#[path = "../found/runner_killed.rs"]
mod runner_killed;
#[path = "../found/scheduler.rs"]
mod scheduler;
#[path = "../found/settings_wait.rs"]
mod settings_wait;
#[path = "../found/take_in.rs"]
mod take_in;
#[path = "../found/team_save.rs"]
mod team_save;
#[path = "../attacks/trust.rs"]
mod trust;
#[path = "../found/unasked.rs"]
mod unasked;
#[path = "../found/unwritten.rs"]
mod unwritten;
#[path = "../found/verify.rs"]
mod verify;
