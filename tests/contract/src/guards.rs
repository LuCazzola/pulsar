//! How each program starts its guards: one row for each program that this suite can test.
//!
//! A guard reads one tool call as JSON on standard input. Exit code 2 refuses the call.
use std::path::{Path, PathBuf};

/// One guard of a session, and the command that starts it. In a word of the command, `{bin}` is the program,
/// `{guard}` the file of the role guard, and `{work}` the working copy of the session.
pub struct Guard {
    pub name: &'static str,
    /// One tool that this guard must see.
    pub sees: &'static str,
    command: &'static [&'static str],
}

pub struct Program {
    pub name: &'static str,
    /// How its file begins.
    begins: &'static [u8],
    /// The role guard, from the top of the program's folder, for a program that keeps it in a file.
    guard: &'static str,
    pub guards: &'static [Guard],
}

const PROGRAMS: &[Program] = &[
    Program {
        name: "Python",
        begins: b"#!/usr/bin/env python3",
        guard: "templates/pulsar/hooks/guard.py",
        guards: &[
            Guard { name: "role", sees: "Edit", command: &["python3", "-I", "{guard}"] },
            Guard { name: "login", sees: "Read", command: &["python3", "-I", "{bin}", "login-guard", "{work}"] },
            Guard { name: "session", sees: "Agent", command: &["python3", "-I", "{bin}", "session-guard", "{work}"] },
        ],
    },
    Program {
        name: "Rust",
        begins: b"\x7fELF",
        guard: "", // it has the role guard in itself
        guards: &[
            Guard { name: "role", sees: "Edit", command: &["{bin}", "role-guard", "{work}"] },
            Guard { name: "login", sees: "Read", command: &["{bin}", "login-guard", "{work}"] },
            Guard { name: "session", sees: "Agent", command: &["{bin}", "session-guard", "{work}"] },
        ],
    },
];

/// The row of the program `bin`.
pub fn of(bin: &Path) -> &'static Program {
    let text = std::fs::read(bin).expect("the program can be read");
    PROGRAMS
        .iter()
        .find(|program| text.starts_with(program.begins))
        .unwrap_or_else(|| panic!("src/guards.rs has no row for {}", bin.display()))
}

impl Program {
    /// The file of the role guard that belongs to the program `bin`.
    pub fn guard_file(&self, bin: &Path) -> PathBuf {
        bin.ancestors().nth(2).expect("the program is in bin/").join(self.guard)
    }
}

impl Guard {
    /// The words that start it. `guard` is the file of the role guard: the program's own, or a session's copy of it.
    pub fn command(&self, bin: &Path, guard: &Path, work: &Path) -> Vec<String> {
        let put = |word: &&str| {
            [("{bin}", bin), ("{guard}", guard), ("{work}", work)]
                .iter()
                .find(|(name, _)| name == word)
                .map_or_else(|| word.to_string(), |(_, path)| path.display().to_string())
        };
        self.command.iter().map(put).collect()
    }
}
