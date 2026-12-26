//! The other programs that pulsar starts: git, gh and the tools of systemd.
use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, pidfd_open};

use crate::{Result, fail};

/// The longest that a question to GitHub, a fetch and a clone may take, in seconds. A call that hangs would hold up all that waits.
pub const ASK: u64 = 120;
pub const FETCH: u64 = 1800;
pub const CLONE: u64 = 3 * 3600;
/// Git itself ends a transfer in which nothing comes.
const STALLED: [(&str, &str); 2] = [("GIT_HTTP_LOW_SPEED_LIMIT", "1"), ("GIT_HTTP_LOW_SPEED_TIME", "300")];

/// How a program ended. One that did not start, or had no end in its time, failed too.
#[derive(Debug, Default)]
pub struct Said {
    pub ok: bool,
    pub out: Vec<u8>,
    pub err: String,
}

impl Said {
    /// What it said, without the empty lines around it.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.out).trim().to_string()
    }
}

pub fn command(program: &str, args: &[&str], folder: Option<&Path>) -> Command {
    let mut command = Command::new(program);
    command.args(args);
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    command
}

/// Where a program is on this PATH.
pub fn find(program: &str, path: &OsStr) -> Option<PathBuf> {
    let starts = |file: &PathBuf| file.metadata().is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0);
    std::env::split_paths(path).filter(|folder| folder.is_absolute()).map(|folder| folder.join(program)).find(starts)
}

/// Start it with no input, and wait for its end, `seconds` at most.
pub fn end_of(command: Command, seconds: Option<u64>) -> Said {
    answer_to(command, "", seconds)
}

/// The same with an input.
pub fn answer_to(command: Command, input: impl AsRef<[u8]>, seconds: Option<u64>) -> Said {
    let input = input.as_ref();
    let stdin = if input.is_empty() { Stdio::null() } else { Stdio::piped() };
    run(command, stdin, input, seconds)
}

/// The same with what is left of an open file as its input.
pub fn answer_to_file(command: Command, input: File, seconds: Option<u64>) -> Said {
    run(command, input.into(), &[], seconds)
}

fn run(mut command: Command, stdin: Stdio, input: &[u8], seconds: Option<u64>) -> Said {
    if seconds.is_some() {
        command.envs(STALLED.into_iter().filter(|(name, _)| std::env::var_os(name).is_none()));
    }
    let mut child = match command.stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(child) => child,
        Err(error) => return Said { err: format!("{}: {error}", command.get_program().display()), ..Said::default() },
    };
    if let Some(mut to) = child.stdin.take() {
        let input = input.to_vec();
        std::thread::spawn(move || to.write_all(&input)); // a program that ends early reads no more of it, and says why
    }
    fn reader(from: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = from.map(|mut from| from.read_to_end(&mut bytes)); // what came before a fault is kept
            bytes
        })
    }
    let (out, err) = (reader(child.stdout.take()), reader(child.stderr.take()));
    let status = match seconds {
        None => child.wait().ok(),
        Some(seconds) => {
            match ends_by(&mut child, Instant::now() + Duration::from_secs(seconds)) {
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    // What it started can still hold the pipes, so nobody waits for them.
                    return Said { err: format!("no end after {} minutes, so it was stopped", seconds / 60), ..Said::default() };
                }
                Ok(done) => done,
                Err(_) => None,
            }
        }
    };
    let err = String::from_utf8_lossy(&err.join().unwrap_or_default()).trim().to_string();
    Said { ok: status.is_some_and(|status| status.success()), out: out.join().unwrap_or_default(), err }
}

/// Wait until `child` ends, and until `end` at the latest. None when it still runs then.
///
/// The caller wakes when the child ends. A look every few milliseconds would add up: pulsar starts many short programs.
pub fn ends_by(child: &mut Child, end: Instant) -> std::io::Result<Option<ExitStatus>> {
    // A handle of the process, which is ready to read when it ends. Linux before 5.3 has none, and a box can refuse it.
    let mut handle = pidfd_open(Pid::from_child(child), PidfdFlags::empty()).ok();
    let mut pause = Duration::from_millis(1);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        let waited = handle.as_ref().map(|handle| {
            let timeout = Timespec::try_from(left).ok(); // none only for a time that no clock reaches
            poll(&mut [PollFd::new(handle, PollFlags::IN)], timeout.as_ref())
        });
        match waited {
            Some(Ok(_) | Err(Errno::INTR)) => {}
            // No handle, or one that nothing can wait on: look now and then.
            Some(Err(_)) | None => {
                handle = None;
                std::thread::sleep(pause.min(left));
                pause = (pause * 2).min(Duration::from_millis(20));
            }
        }
    }
}

/// What git answers in a folder, also when it fails.
pub fn git(folder: &Path, args: &[&str]) -> Said {
    end_of(command("git", args, Some(folder)), None)
}

/// The same for a call that asks GitHub.
pub fn git_far(folder: &Path, args: &[&str], seconds: u64) -> Said {
    end_of(command("git", args, Some(folder)), Some(seconds))
}

/// The answer, or the fault with git's own words.
pub fn must(said: Said, what: &str) -> Result<String> {
    if said.ok { Ok(said.text()) } else { fail(format!("`{what}` failed: {}", said.err)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_without_an_end_is_stopped() {
        let begin = Instant::now();
        let said = end_of(command("sleep", &["30"], None), Some(0));
        assert!(!said.ok && said.err.contains("no end") && begin.elapsed() < Duration::from_secs(10), "{said:?}");
        let said = end_of(command("sh", &["-c", "echo out; echo err >&2; exit 3"], None), Some(30));
        assert_eq!((said.ok, said.text().as_str(), said.err.as_str()), (false, "out", "err"));
        let long = "words ".repeat(100_000);
        assert_eq!(answer_to(command("cat", &[], None), &long, Some(30)).out, long.as_bytes());
        assert!(!end_of(command("no-such-program", &[], None), None).ok);
    }

    #[test]
    fn a_wait_ends_with_the_child_or_at_its_time() {
        let mut child = command("sleep", &["30"], None).spawn().expect("sleep starts");
        let begin = Instant::now();
        let waited = ends_by(&mut child, begin + Duration::from_millis(200)).expect("a child of this test");
        assert!(waited.is_none() && begin.elapsed() >= Duration::from_millis(200), "{waited:?}");
        child.kill().expect("it still runs");
        let waited = ends_by(&mut child, Instant::now() + Duration::from_secs(30)).expect("a child of this test");
        assert!(waited.is_some_and(|status| !status.success()), "{waited:?}");
        // Also for one that has ended already, and at a time that has passed.
        assert!(ends_by(&mut child, begin).expect("a child of this test").is_some());
    }
}
