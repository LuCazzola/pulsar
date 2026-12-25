//! A program that ends with all that it started.
use std::fs::{self, File};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use base::{Fault, Result};
use rustix::process::{Pid, PidfdFlags, Signal, kill_process_group, pidfd_open, pidfd_send_signal};

/// How long the program may take to end after it was asked to.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long the search for what is left may take, against a program that starts others as fast as they are stopped.
const SWEEP: Duration = Duration::from_secs(5);
/// What the guard of a group does: nothing while the runner lives. When the runner is gone, it ends the group, whose number is
/// `$1`, as the runner would: asked first, and then stopped.
const GUARD: &str = r#"trap 'kill -s TERM -- "-$1"; sleep 5; kill -s KILL -- "-$1"; kill "$!"; exit' TERM; sleep 2147483647 & wait"#;

/// Run `command` to its end, `limit` at most, with its words in two files. None when it reached the limit.
///
/// The program ends with the runner too, however the runner ends: a program of its own waits for that (`guard`).
///
/// Then each program that it started ends too: those of its group, and those with `mark` in their environment, which finds one
/// that made a group of its own. `mark` is a text that no other program has, such as the name of a new folder. One that also
/// took the mark away is not found: the sandbox of the coding agent ends what a command starts there.
pub fn run(command: &Command, mark: &str, limit: Duration, out: File, err: File) -> Result<Option<ExitStatus>> {
    // In a session of its own it has no terminal, and a terminal that closes does not end it. It ends when the runner is killed.
    let mut tied = Command::new("setsid");
    tied.args(["setpriv", "--pdeathsig", "TERM", "--"]).arg(command.get_program()).args(command.get_args()).env_clear();
    tied.envs(command.get_envs().filter_map(|(name, value)| Some((name, value?))));
    if let Some(folder) = command.get_current_dir() {
        tied.current_dir(folder);
    }
    let mut child =
        tied.stdin(Stdio::null()).stdout(out).stderr(err).spawn().map_err(|error| {
            Fault::new(format!("`setsid` of the package util-linux starts each session, and it did not start: {error}"))
        })?;
    let group = Pid::from_child(&child);
    let guard = guard(group).inspect_err(|_| {
        let _ = kill_process_group(group, Signal::KILL); // a session without its guard does not go on
        let _ = child.wait();
    })?;
    let end = Instant::now() + limit;
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(50).min(limit)),
            _ => break None,
        }
    };
    let _ = kill_process_group(group, Signal::TERM); // that nobody is left in it is no fault
    let patience = Instant::now() + PATIENCE;
    while ended.is_none() && Instant::now() < patience && matches!(child.try_wait(), Ok(None)) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = kill_process_group(group, Signal::KILL);
    let _ = child.kill();
    let _ = child.wait();
    let sweep = Instant::now() + SWEEP;
    while stop_marked(mark) && Instant::now() < sweep {
        std::thread::sleep(Duration::from_millis(10));
    }
    end_guard(guard);
    Ok(ended)
}

/// Start the guard of a group. It has a session of its own, so that no signal to the runner's terminal and no program of the
/// group reaches it by accident. The system sends it TERM when the runner is gone.
fn guard(group: Pid) -> Result<Child> {
    Command::new("setsid")
        .args(["setpriv", "--pdeathsig", "TERM", "--", "sh", "-c", GUARD, "sh"])
        .arg(group.as_raw_nonzero().to_string())
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| Fault::new(format!("the guard that ends a session with its runner did not start: {error}")))
}

/// The session is over, so its guard has nothing left to wait for.
fn end_guard(mut guard: Child) {
    // A session can end before `setsid` gave its guard the group, so the guard is ended by itself first. Then it can start
    // nothing more, and the group takes what it had started.
    let _ = guard.kill();
    let _ = kill_process_group(Pid::from_child(&guard), Signal::KILL);
    let _ = guard.wait();
}

/// Stop each program that has `mark` in its environment. Whether there was one.
fn stop_marked(mark: &str) -> bool {
    let mut found = false;
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse().ok()).and_then(Pid::from_raw) else { continue };
        // The handle comes before the look: afterwards the number could belong to another program.
        let Ok(handle) = pidfd_open(pid, PidfdFlags::empty()) else { continue };
        let has = |env: Vec<u8>| env.windows(mark.len()).any(|part| part == mark.as_bytes());
        if pid != rustix::process::getpid() && fs::read(entry.path().join("environ")).is_ok_and(has) {
            found |= pidfd_send_signal(handle, Signal::KILL).is_ok();
        }
    }
    found
}

/// The exit code as a shell says it: 128 and the number of the signal that ended the program.
pub fn code(status: ExitStatus) -> Option<i32> {
    status.code().or_else(|| status.signal().map(|signal| 128 + signal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guard_that_has_no_group_yet_is_ended_too() {
        // As a guard whose `setsid` has not run yet: its number names no group.
        let late = Command::new("sleep").arg("60").spawn().expect("it starts");
        let start = Instant::now();
        end_guard(late);
        assert!(start.elapsed() < Duration::from_secs(30), "the runner waited for its guard");
    }
}
