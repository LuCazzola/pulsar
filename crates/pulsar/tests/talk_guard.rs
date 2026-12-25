//! `pulsar talk-guard`, as the coding agent starts it. Only the exit code 2 refuses a call.
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::json;

fn guard(work: &Path, input: &str) -> Option<i32> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pulsar"));
    command.arg("talk-guard").arg(work).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = command.spawn().expect("the guard starts");
    let _ = child.stdin.take().expect("a pipe").write_all(input.as_bytes()); // a guard need not read it
    child.wait().expect("the guard ends").code()
}

#[test]
fn each_fault_of_a_call_refuses_it() {
    let made = tempfile::tempdir().expect("a folder");
    let work = made.path().join("work");
    std::fs::create_dir(&work).expect("a folder");
    let call = |tool: &str, path: &str| json!({"tool_name": tool, "tool_input": {"file_path": path}, "cwd": work}).to_string();
    let good = call("Read", "README.md");
    assert_eq!(guard(&work, &good), Some(0));
    for broken in ["", "{", "[]", "null", &good[..good.len() - 9]] {
        assert_eq!(guard(&work, broken), Some(2), "{broken}");
    }
    for refused in [call("Read", "../x"), call("Unknown", "README.md"), call("Write", "README.md"), call("Read", "")] {
        assert_eq!(guard(&work, &refused), Some(2), "{refused}");
    }
}
