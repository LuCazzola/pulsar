//! Every outside case, run on this program. `PULSAR_BIN` names the program in Python in the CI, so this starts Cargo once
//! more, with the program that Cargo just built.
//!
//! When `PULSAR_BIN` in the workflow names this program, this goes away.
use std::io::Write;
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

/// Below this many MB free, the report also names what holds the disk.
const LOW: u64 = 2_000;

/// The big folders, and the big files that a program holds open, also the ones with no name.
const HOLDERS: &str = r#"du -xsm "${TMPDIR:-/tmp}"/* 2>/dev/null | sort -rn | head -5
for f in /proc/[0-9]*/fd/*; do
  s=$(stat -Lc %s "$f" 2>/dev/null) && [ -f "$f" ] && [ "$s" -gt 100000000 ] &&
    echo "$s $(readlink "$f") <- $(tr '\0' ' ' < "${f%/fd/*}/cmdline" | cut -c1-200)"
done | sort -rn | head -5"#;

fn said(program: &str, args: &[&str]) -> String {
    Command::new(program).args(args).output().map(|done| String::from_utf8_lossy(&done.stdout).into_owned()).unwrap_or_default()
}

/// The free MB where the cases have their folders, as `df` tells it.
fn free() -> Option<u64> {
    let folder = std::env::temp_dir();
    let table = said("df", &["-Pk", folder.to_str()?]);
    table.lines().nth(1)?.split_whitespace().nth(3)?.parse::<u64>().ok().map(|kb| kb / 1024)
}

/// Look at the disk until `over` says so. A full disk fails cases at random, and its cause is gone when they are read.
fn watch_the_disk(over: &Receiver<()>) -> String {
    let (start, mut lowest, mut holders) = (free(), u64::MAX, String::new());
    while over.recv_timeout(Duration::from_millis(200)) == Err(RecvTimeoutError::Timeout) {
        let Some(now) = free() else { continue };
        // A new look only when it got much worse: the look itself takes a while.
        if now < LOW && now < lowest.saturating_sub(200) {
            holders = format!("\nheld at {now} MB free:\n{}", said("sh", &["-c", HOLDERS]));
        }
        lowest = lowest.min(now);
    }
    format!("disk: {start:?} MB free at the start, {lowest} MB at the lowest{holders}")
}

/// The last line of each test program in the output of Cargo, when nothing was left out.
const ALL_RAN: &str = "; 0 ignored; 0 measured; 0 filtered out";

#[test]
fn the_program_passes_every_outside_case() {
    let mut cargo = Command::new(env!("CARGO"));
    cargo.args(["test", "--locked", "-p", "contract", "--test", "all"]).env("PULSAR_BIN", env!("CARGO_BIN_EXE_pulsar"));
    let (stop, over) = channel();
    let watch = std::thread::spawn(move || watch_the_disk(&over));
    let done = cargo.output().expect("Cargo starts");
    drop(stop);
    // Past the capture of Cargo, so that the CI's log has it also when all pass.
    let _ = writeln!(std::io::stderr(), "{}", watch.join().unwrap_or_default());
    let (out, err) = (String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(done.status.success(), "{out}\n{err}");
    assert!(out.contains(ALL_RAN), "a case was left out:\n{out}");
}
