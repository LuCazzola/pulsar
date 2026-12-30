//! What each part of pulsar stands on: the files of this computer, the settings, the team, the routines and their timers.
//!
//! It reads and writes every file as pulsar 0.3.22 does, so the two programs can take turns on one computer. A file with
//! a wrong form is a [`Fault`] that names the file, and never a panic.
//!
//! ## Decisions
//!
//! - **A `Team` in a file passed each check.** `teamfile.rs` in `base` makes one only from data that it checked, for `save`
//!   and for `take`. So no computer writes a team that another one refuses.
//! - **A person's own JSON keeps its order.** `ordered.rs` reads it so, and a clean-up of `.claude/settings.json` moves
//!   none of its lines.
pub mod claude_code;
pub mod computer;
pub mod consent;
pub mod constellations;
pub mod copies;
pub mod door;
pub mod fault;
pub mod files;
pub mod github;
pub mod install;
pub mod limit;
pub mod lines;
pub mod local;
pub mod meaning;
pub mod messages;
mod news;
mod old_runs;
pub mod ordered;
pub mod pause;
pub mod places;
pub mod programs;
pub mod release;
pub mod repository;
pub mod routines;
pub mod runs;
pub mod set;
pub mod state;
pub mod supervisor;
pub mod sync;
pub mod systemd;
pub mod tables;
pub mod team;
pub mod teamfile;
pub mod text;
pub mod told;
pub mod trouble;
pub mod version;

pub use computer::Computer;
pub use fault::{Fault, Result, fail};
pub use old_runs::hold_off_repo;
pub use routines::Routine;
pub use state::State;
pub use tables::Table;
