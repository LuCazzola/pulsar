//! Made-up input that a guard cannot read ends with exit code 2, which refuses the call. The case in `crates/generate` asks the
//! guards' functions, which have no exit code, so this one starts the program.
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use contract::guards::GUARDS;
use contract::program::under_test;
use generate::{Seeded, shell};
use serde_json::json;

#[test]
fn a_guard_refuses_made_up_input_that_it_cannot_read() {
    let folder = tempfile::tempdir().expect("a folder");
    let work = folder.path().join("work");
    fs::create_dir(&work).expect("a folder");
    fs::write(folder.path().join("session.json"), r#"{"can": "code", "repository": "o/r", "protect": []}"#).expect("the note");

    for seed in 1..=8 {
        let mut seeded = Seeded::new(seed);
        let command = shell::command(&mut seeded).pieces.concat();
        let call = json!({ "tool_name": "Bash", "tool_input": { "command": command }, "cwd": work }).to_string();
        // A call that is cut off anywhere is no call. The commands are ASCII, and so is all the rest but the folder.
        let mut cut = call.into_bytes();
        cut.truncate(1 + seeded.below(cut.len() - 1));
        for guard in GUARDS {
            let words = guard.command(&under_test(), &work);
            let mut run = Command::new(&words[0]);
            run.args(&words[1..]).env("HOME", folder.path()).env("PULSAR_HOME", folder.path().join("state"));
            run.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
            let started = Instant::now();
            let mut child = run.spawn().expect("the guard starts");
            let _ = child.stdin.take().expect("a pipe").write_all(&cut); // a guard need not read it
            let code = child.wait().expect("the guard ends").code();
            let what = format!("the {} guard, seed {seed}: {}", guard.name, String::from_utf8_lossy(&cut));
            assert_eq!(code, Some(2), "{what}");
            assert!(started.elapsed() < Duration::from_secs(5), "{what}");
        }
    }
}
