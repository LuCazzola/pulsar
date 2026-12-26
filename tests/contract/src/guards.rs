//! How the program under test starts the guards of a session.
//!
//! A guard reads one tool call as JSON on standard input. Exit code 2 refuses the call.
use std::path::Path;

/// One guard of a session, and the command that starts it.
pub struct Guard {
    pub name: &'static str,
    /// One tool that this guard must see.
    pub sees: &'static str,
    command: &'static str,
}

pub const GUARDS: &[Guard] = &[
    Guard { name: "role", sees: "Edit", command: "role-guard" },
    Guard { name: "login", sees: "Read", command: "login-guard" },
    Guard { name: "session", sees: "Agent", command: "session-guard" },
];

impl Guard {
    /// The words that start it: the program `bin`, its command, and `work`, the working copy of the session.
    pub fn command(&self, bin: &Path, work: &Path) -> Vec<String> {
        vec![bin.display().to_string(), self.command.to_string(), work.display().to_string()]
    }
}
