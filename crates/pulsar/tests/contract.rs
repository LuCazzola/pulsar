//! Every outside case, run on this program. `PULSAR_BIN` names the program in Python in the CI, so this starts Cargo once
//! more, with the program that Cargo just built.
//!
//! When `PULSAR_BIN` in the workflow names this program, this goes away.
use std::process::Command;

/// The last line of each test program in the output of Cargo, when nothing was left out.
const ALL_RAN: &str = "; 0 ignored; 0 measured; 0 filtered out";

#[test]
fn the_program_passes_every_outside_case() {
    let mut cargo = Command::new(env!("CARGO"));
    cargo.args(["test", "--locked", "-p", "contract", "--test", "all"]).env("PULSAR_BIN", env!("CARGO_BIN_EXE_pulsar"));
    let done = cargo.output().expect("Cargo starts");
    let (out, err) = (String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(done.status.success(), "{out}\n{err}");
    assert!(out.contains(ALL_RAN), "a case was left out:\n{out}");
}
