//! What the tests of several crates need, in one place. A test takes it with `#[path = "../../base/tests/shared/mod.rs"]`.
//! What runs the outside suite is in `tests/contract/`, and no helper of a crate goes there.
#![allow(dead_code)] // each test program takes some of these

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use base::Computer;
use base::systemd::Systemd;
use serde_json::{Value, json};

/// A file with this text, and the folders that it needs.
pub fn write(path: &Path, text: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    fs::write(path, text).expect("a file");
}

/// A file that can start. `cp` writes it: a program that another test starts at this moment would hold a file of ours open.
pub fn program(path: &Path, bytes: impl AsRef<[u8]>) {
    let mut text = path.as_os_str().to_owned();
    text.push(".text");
    let text = Path::new(&text);
    write(text, bytes);
    fs::set_permissions(text, fs::Permissions::from_mode(0o755)).expect("a program can start");
    assert!(Command::new("cp").arg(text).arg(path).status().expect("cp starts").success(), "cp {}", path.display());
    fs::remove_file(text).expect("the text");
}

/// A shell script with these lines, which can start.
pub fn script(path: &Path, lines: &str) {
    program(path, format!("#!/bin/sh\n{lines}\n"));
}

/// A call of git that must succeed, without the settings of the system, and what it says.
pub fn git(folder: &Path, args: &[&str]) -> String {
    let ran = Command::new("git")
        .args(["-c", "user.name=acme", "-c", "user.email=acme@example.com", "-c", "init.defaultBranch=main", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(folder)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git starts");
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
    String::from_utf8_lossy(&ran.stdout).trim().to_string()
}

/// The script of a stand-in that Cargo builds with the tests as the example `name`, for a test in `home`.
pub fn stand_in(name: &str, home: &Path) -> String {
    let tests = std::env::current_exe().expect("this program");
    let program = tests.ancestors().map(|folder| folder.join("examples").join(name)).find(|program| program.is_file());
    let program = program.expect("the stand-in: `cargo test` builds it, and `--test` alone does not");
    format!("#!/bin/sh\nSTAND_IN_HOME='{}' exec '{}' \"$@\"\n", home.display(), program.display())
}

/// The PATH of this test, with `folder` before it.
pub fn path_with(folder: &Path) -> String {
    format!("{}:{}", folder.display(), std::env::var("PATH").expect("a PATH"))
}

/// Run the test `name` once more, alone in a process of its own, and it must pass there. Programs and variables come from a
/// process, so `set` gives that one its own.
pub fn once_more(name: &str, set: impl FnOnce(&mut Command)) {
    let mut again = Command::new(std::env::current_exe().expect("this program"));
    set(again.args([name, "--exact", "--nocapture"]));
    let done = again.output().expect("it starts");
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&done.stderr));
}

/// The computer of a test: the person's home, and its state, config and units in `at`. No timer of it is real.
pub fn computer(home: &Path, at: &Path) -> Computer {
    let timer = Systemd { units: at.join("units"), live: false };
    Computer::at(home, at.join("state"), at.join("config"), timer, Vec::new())
}

/// An account as GitHub gives it.
pub fn account(login: &str, id: u32, kind: &str) -> Value {
    json!({"login": login, "id": id, "type": kind})
}

/// The person who owns the repository of a test.
pub fn owner() -> Value {
    account("acme", 1, "User")
}

/// A stranger.
pub fn mallory() -> Value {
    account("mallory", 66, "User")
}
