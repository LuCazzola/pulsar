//! All cases in one program: cargo runs one test program after the other, and the cases of one at the same time.
//!
//! The cases of one subject alone: `cargo test -p contract desk::`. A name is `<file>::<case>`, as in `COVERAGE.md`.
#![recursion_limit = "256"] // the contract of `state.json` in `page.rs` is one large `json!`

mod alarms;
mod commands;
mod compare;
mod coverage;
mod desk_path;
mod github;
mod held;
mod isolation;
mod page;
mod passes;
mod refusals;
mod repository;
mod runs;
mod setup;
mod stops;
mod two_programs;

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
#[path = "../attacks/jobs.rs"]
mod jobs;
#[path = "../attacks/locks.rs"]
mod locks;
#[path = "../found/merge_rules.rs"]
mod merge_rules;
#[path = "../found/page_forged.rs"]
mod page_forged;
#[path = "../found/page_words.rs"]
mod page_words;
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
#[path = "../found/runner_killed.rs"]
mod runner_killed;
#[path = "../found/scheduler.rs"]
mod scheduler;
#[path = "../found/settings_wait.rs"]
mod settings_wait;
#[path = "../found/team_save.rs"]
mod team_save;
#[path = "../attacks/trust.rs"]
mod trust;
#[path = "../found/unasked.rs"]
mod unasked;
#[path = "../found/verify.rs"]
mod verify;
