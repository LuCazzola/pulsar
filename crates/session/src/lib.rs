//! One session of a coding agent, from its account to its end: the environment that it gets, the texts that it reads, the
//! setup command in a box of its own, and the locked start.
//!
//! What a session may reach is a [`Policy`], and [`reach`] makes it from the settings. The login on GitHub and the order of a
//! run are not here.
//!
//! ## Decisions
//!
//! - **A check's result is a file.** `session::checks` gives each check a file for its output and one for its exit code. No
//!   word of an output is read as a result. A check that writes the file of another check on purpose is not stopped: both
//!   run in one sandbox.
pub mod agent;
pub mod briefing;
mod bwrap;
pub mod checks;
pub mod claude_code;
pub mod copy;
pub mod cut;
pub mod environment;
mod folder;
mod group;
mod held;
pub mod offers;
pub mod reach;
pub mod scratch;
pub mod setup;
pub mod take_in;

pub use agent::{CodingAgent, End, Fit, Policy, Session};
pub use copy::WorkingCopy;
pub use environment::Environment;
