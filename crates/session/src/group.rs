//! A program that ends with all that it started.
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use base::{Fault, Result};
use rustix::process::{Pid, PidfdFlags, Signal, kill_process_group, pidfd_open, pidfd_send_signal};

/// How long the program may take to end after it was asked to.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long the search for what is left may take, against a program that starts others as fast as they are stopped.
const SWEEP: Duration = Duration::from_secs(5);
/// What the guard of a group does. It reads the number of the group, and then waits for a line that never comes: the read
/// ends when the runner is gone, which held the other end of the pipe. Then it ends the group as the runner would.
const GUARD: &str =
    r#"trap '' HUP INT TERM; read -r group || exit 0; read -r _; kill -s TERM -- "-$group"; sleep 5; kill -s KILL -- "-$group""#;
/// What stands before the program of a session: it starts only when the guard has the number of its group.
const GATE: &str = r#"read -r _ || exit 1; exec "$@" </dev/null"#;

/// Run `command` to its end, `limit` at most, with its words in two files. None when it reached the limit.
///
/// The program ends with the runner too, however the runner ends: a program of its own waits for that (`guard`).
///
/// Then each program that it started ends too: those of its group, and those with `mark` in their environment, which finds one
/// that made a group of its own. `mark` is a text that no other program has, such as the name of a new folder. One that also
/// took the mark away is not found: the sandbox of the coding agent ends what a command starts there.
pub fn run(command: &Command, mark: &str, limit: Duration, out: File, err: File) -> Result<Option<ExitStatus>> {
    let mut guard = guard()?; // before the program: a session without its guard does not start
    let mut child =
        gated(command).stdout(out).stderr(err).spawn().map_err(|error| {
            Fault::new(format!("`setsid` of the package util-linux starts each session, and it did not start: {error}"))
        })?;
    let group = Pid::from_child(&child);
    if let Err(error) = tell(&mut guard, group) {
        let _ = child.kill(); // it still waits at its gate
        let _ = child.wait();
        end_guard(guard);
        return Err(Fault::new(format!("the guard that ends a session with its runner is gone: {error}")));
    }
    if let Some(mut gate) = child.stdin.take() {
        let _ = gate.write_all(b"\n"); // a program that has ended already is seen below
    }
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

/// `command` behind its gate. In a session of its own it has no terminal, and a terminal that closes does not end it. It ends
/// when the runner is killed.
fn gated(command: &Command) -> Command {
    let mut tied = Command::new("setsid");
    tied.args(["setpriv", "--pdeathsig", "TERM", "--", "/bin/sh", "-c", GATE, "sh"]);
    tied.arg(command.get_program()).args(command.get_args()).env_clear();
    tied.envs(command.get_envs().filter_map(|(name, value)| Some((name, value?))));
    if let Some(folder) = command.get_current_dir() {
        tied.current_dir(folder);
    }
    tied.stdin(Stdio::piped());
    tied
}

/// Start the guard of a group. It has a process group of its own from its first moment, so that no signal to the runner's
/// terminal reaches it.
fn guard() -> Result<Child> {
    Command::new("/bin/sh")
        .args(["-c", GUARD])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| Fault::new(format!("the guard that ends a session with its runner did not start: {error}")))
}

/// Give the guard the group that it ends. The number stays in the pipe until the guard reads it, however late that is.
fn tell(guard: &mut Child, group: Pid) -> std::io::Result<()> {
    let pipe = guard.stdin.as_mut().ok_or(std::io::ErrorKind::BrokenPipe)?;
    writeln!(pipe, "{}", group.as_raw_nonzero())
}

/// The session is over, so its guard has nothing left to wait for. It goes before its pipe closes.
fn end_guard(mut guard: Child) {
    let _ = guard.kill();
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
    fn a_guard_that_is_not_at_its_wait_yet_is_ended_at_once() {
        // As a guard that the system has not run yet.
        let late = Command::new("sleep").arg("60").stdin(Stdio::piped()).spawn().expect("it starts");
        let start = Instant::now();
        end_guard(late);
        assert!(start.elapsed() < Duration::from_secs(30), "the runner waited for its guard");
    }

    #[test]
    fn a_runner_that_is_gone_before_its_guard_is_ready_still_ends_the_group() {
        let mut left = Command::new("sleep").arg("60").process_group(0).spawn().expect("it starts");
        let mut guard = guard().expect("a guard");
        tell(&mut guard, Pid::from_child(&left)).expect("the pipe takes it");
        drop(guard.stdin.take()); // the runner is gone, at once
        let status = left.wait().expect("it ends");
        assert!(status.signal().is_some(), "{status:?}");
        let _ = guard.wait();
    }

    #[test]
    fn a_program_whose_guard_never_got_its_group_does_not_start() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut program = Command::new("touch");
        program.arg(folder.path().join("ran")).env("PATH", "/usr/bin:/bin");
        let mut child = gated(&program).spawn().expect("it starts");
        drop(child.stdin.take()); // the runner is gone before it opened the gate
        assert!(!child.wait().expect("it ends").success() && !folder.path().join("ran").exists());
    }
}
