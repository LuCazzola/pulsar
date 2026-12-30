//! The other programs that pulsar starts: git, gh and the tools of systemd.
use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, kill_process, pidfd_open};

use crate::computer::{PersonsUmask, in_session_of_an_agent, variable};
use crate::{Computer, Result, fail, files, text, trouble};

/// The longest that a question to GitHub, a fetch and a clone may take, in seconds. A call that hangs would hold up all that waits.
pub const ASK: u64 = 120;
pub const FETCH: u64 = 1800;
pub const CLONE: u64 = 3 * 3600;
/// The longest that a `git` or a `gh` that asks GitHub may bring nothing, in seconds. One that still brings data goes on, up to the
/// limits above. It is read from no repository, and `PULSAR_SILENCE` can only shorten it.
const SILENCE: u64 = 30;
/// How long a program that was asked to end has, before it is made to.
const LEAVE: Duration = Duration::from_secs(1);
/// Below this much processor time between two looks, in ticks of 10 ms, a program only woke up.
const AWAKE: u64 = 10;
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

/// What a shell runs to set its own umask and then become the program.
const UNDER_UMASK: &str = r#"umask "$1" && shift && exec "$0" "$@""#;

/// The same as [`command`] for a program that writes the person's files and may run long. It gets their umask, and this
/// process keeps its own, so what another thread writes meanwhile stays closed.
pub fn command_with_umask(umask: PersonsUmask, program: &str, args: &[&str], folder: Option<&Path>) -> Command {
    let mask = format!("{:03o}", umask.bits());
    let mut words = vec!["-c", UNDER_UMASK, program, &mask];
    words.extend(args);
    command("sh", &words, folder)
}

/// The program that a command is for, and its arguments, also behind [`command_with_umask`].
fn asked(command: &Command) -> (&OsStr, Vec<&OsStr>) {
    let args: Vec<&OsStr> = command.get_args().collect();
    match args[..] {
        [c, script, program, _mask, ref rest @ ..] if command.get_program() == "sh" && c == "-c" && script == UNDER_UMASK => {
            (program, rest.to_vec())
        }
        _ => (command.get_program(), args),
    }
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
    let asks = seconds.and_then(|_| Asks::of(&command));
    let silence = asks.as_ref().map(|_| silence(variable("PULSAR_SILENCE").as_deref(), in_session_of_an_agent()));
    let (said, silent) = watched(command, stdin, input, seconds, silence);
    // A session may not write there, and its own calls say their faults to the session.
    if let Some(asks) = asks
        && !in_session_of_an_agent()
        && (silent || said.ok && asks.answer_counts)
        && let Ok(computer) = Computer::here()
    {
        // A note that cannot be written takes nothing from the answer: its words say the same.
        let _ = note_silence(&computer.state, asks.program, silent.then_some(silence).flatten());
    }
    said
}

/// The second answer: the program was ended for its silence.
fn watched(mut command: Command, stdin: Stdio, input: &[u8], seconds: Option<u64>, silence: Option<Duration>) -> (Said, bool) {
    let mut child = match command.stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(child) => child,
        Err(error) => return (Said { err: format!("{}: {error}", command.get_program().display()), ..Said::default() }, false),
    };
    if let Some(mut to) = child.stdin.take() {
        let input = input.to_vec();
        std::thread::spawn(move || to.write_all(&input)); // a program that ends early reads no more of it, and says why
    }
    fn reader(from: Option<impl Read + Send + 'static>, heard: Arc<AtomicU64>) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let mut part = [0; 8192];
            let Some(mut from) = from else { return bytes };
            loop {
                match from.read(&mut part) {
                    Ok(0) => break,
                    Ok(read) => {
                        bytes.extend_from_slice(&part[..read]);
                        heard.fetch_add(read as u64, Ordering::Relaxed);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break, // what came before a fault is kept
                }
            }
            bytes
        })
    }
    let heard = Arc::new(AtomicU64::new(0));
    let (out, err) = (reader(child.stdout.take(), heard.clone()), reader(child.stderr.take(), heard.clone()));
    let status = match seconds {
        None => child.wait().ok(),
        Some(seconds) => {
            let end = Instant::now() + Duration::from_secs(seconds);
            let waited = match silence {
                None => ends_by(&mut child, end).map(|done| done.ok_or(Stopped::Late)),
                Some(silence) => ends_or_silent(&mut child, end, silence, &heard),
            };
            match waited {
                Ok(Err(stopped)) => {
                    end_all(&mut child);
                    // What left the tree can still hold the pipes, so nobody waits for them.
                    let (why, silent) = match stopped {
                        Stopped::Late => (format!("no end after {} minutes, so it was stopped", seconds / 60), false),
                        Stopped::Silent => (why_silent(&command, silence.unwrap_or_default()), true),
                    };
                    return (Said { err: why, ..Said::default() }, silent);
                }
                Ok(Ok(done)) => Some(done),
                Err(_) => None,
            }
        }
    };
    let err = String::from_utf8_lossy(&err.join().unwrap_or_default()).trim().to_string();
    (Said { ok: status.is_some_and(|status| status.success()), out: out.join().unwrap_or_default(), err }, false)
}

/// Why pulsar ended a program that had not ended by itself.
#[derive(Debug, PartialEq)]
enum Stopped {
    Late,
    Silent,
}

/// What a call asks GitHub for.
struct Asks {
    program: &'static str,
    /// Whether its success says that GitHub answered. A clone can be one from a folder of this computer.
    answer_counts: bool,
}

impl Asks {
    fn of(command: &Command) -> Option<Asks> {
        let (program, args) = asked(command);
        let has = |words: &[&str]| args.iter().any(|arg| words.iter().any(|word| *arg == *word));
        match Path::new(program).file_name()?.to_str()? {
            "gh" => Some(Asks { program: "gh", answer_counts: args.first().is_some_and(|arg| *arg == "api") }),
            "git" => {
                let answer_counts = has(&["fetch", "push", "ls-remote"]);
                (answer_counts || has(&["clone", "set-head"])).then_some(Asks { program: "git", answer_counts })
            }
            _ => None,
        }
    }
}

/// The time of silence. A test sets a shorter one with `value`. A session of an agent sets none.
fn silence(value: Option<&str>, of_an_agent: bool) -> Duration {
    let set = value.filter(|_| !of_an_agent).and_then(|value| value.parse::<u64>().ok());
    Duration::from_secs(set.map_or(SILENCE, |seconds| seconds.clamp(1, SILENCE)))
}

fn why_silent(command: &Command, silence: Duration) -> String {
    let (program, args) = asked(command);
    let program = Path::new(program).file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut args = args.into_iter();
    // `gh api` writes with every method but GET.
    let writes = match program.as_str() {
        "gh" => args.any(|arg| arg == "-X" || arg == "--method") && args.next().is_some_and(|method| method != "GET"),
        _ => args.any(|arg| arg == "push"),
    };
    let look = if writes { ". What it was to write may have arrived: look before you send it again" } else { "" };
    format!("GitHub does not answer: `{program}` brought nothing for {} seconds, so it was stopped{look}", silence.as_secs())
}

/// Wait until `child` ends, until `end`, or until it and all that it started bring nothing for `silence`: no word, no byte to or
/// from a file or a pipe, and no work of the processor.
fn ends_or_silent(
    child: &mut Child,
    end: Instant,
    silence: Duration,
    heard: &AtomicU64,
) -> std::io::Result<std::result::Result<ExitStatus, Stopped>> {
    let look = (silence / 8).clamp(Duration::from_millis(50), Duration::from_secs(2));
    let mut quiet_since = Instant::now();
    let mut last: Option<Signs> = None; // the first is taken after a look, so a call that is soon over costs nothing
    loop {
        if let Some(status) = ends_by(child, end.min(Instant::now() + look))? {
            return Ok(Ok(status));
        }
        if Instant::now() >= end {
            return Ok(Err(Stopped::Late));
        }
        let now = Signs::of(child.id(), heard);
        if last.as_ref().is_none_or(|last| now.moved_since(last)) {
            if last.is_some() {
                quiet_since = Instant::now();
            }
            last = Some(now);
        } else if quiet_since.elapsed() >= silence {
            return Ok(Err(Stopped::Silent));
        }
    }
}

/// What a program and all that it started did until now.
struct Signs {
    heard: u64,
    /// None: Linux does not say it of one of them, so nobody can call them silent.
    bytes: Option<u64>,
    ticks: u64,
}

impl Signs {
    fn of(root: u32, heard: &AtomicU64) -> Signs {
        let mut signs = Signs { heard: heard.load(Ordering::Relaxed), bytes: Some(0), ticks: 0 };
        for one in tree(root) {
            signs.ticks += one.ticks;
            match std::fs::read_to_string(format!("/proc/{}/io", one.pid)) {
                Ok(io) => {
                    let count = |line: &str| line.strip_prefix("rchar: ").or_else(|| line.strip_prefix("wchar: "))?.parse::<u64>().ok();
                    signs.bytes = signs.bytes.map(|bytes| bytes + io.lines().filter_map(count).sum::<u64>());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {} // it just ended
                Err(_) => signs.bytes = None,
            }
        }
        signs
    }

    fn moved_since(&self, last: &Signs) -> bool {
        self.bytes.is_none() || self.heard != last.heard || self.bytes != last.bytes || self.ticks.abs_diff(last.ticks) >= AWAKE
    }
}

/// A process that runs, as `/proc/<pid>/stat` names it.
struct Process {
    pid: u32,
    parent: u32,
    ticks: u64,
    /// With the number, it names one process: Linux gives a number again.
    began: u64,
}

/// None for one that is gone, or that ended and waits to be taken up.
fn process(pid: u32) -> Option<Process> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name of the program stands in brackets, and can hold any sign.
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let number = |at: usize| fields.get(at)?.parse::<u64>().ok();
    if *fields.first()? == "Z" {
        return None;
    }
    let parent = u32::try_from(number(1)?).ok()?;
    Some(Process { pid, parent, ticks: number(11)? + number(12)?, began: number(19)? })
}

/// The process `root` and all that it and they started.
fn tree(root: u32) -> Vec<Process> {
    let entries = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    let mut all: Vec<Process> = entries.filter_map(|entry| process(entry.file_name().to_str()?.parse().ok()?)).collect();
    let mut found: Vec<Process> = all.extract_if(.., |one| one.pid == root).collect();
    let mut at = 0;
    while let Some(parent) = found.get(at).map(|one| one.pid) {
        found.extend(all.extract_if(.., |one| one.parent == parent));
        at += 1;
    }
    found
}

/// End the child and all that it started. Each is asked first, so that git takes away what it half made.
fn end_all(child: &mut Child) {
    let all = tree(child.id());
    let runs = |one: &&Process| process(one.pid).is_some_and(|now| now.began == one.began);
    let send = |signal: Signal| {
        for one in all.iter().filter(runs) {
            if let Some(pid) = i32::try_from(one.pid).ok().and_then(Pid::from_raw) {
                let _ = kill_process(pid, signal); // it can have ended just now
            }
        }
    };
    let wait = |until: Instant| {
        while all.iter().any(|one| runs(&one)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    send(Signal::TERM);
    wait(Instant::now() + LEAVE);
    send(Signal::KILL);
    let _ = child.kill();
    let _ = child.wait();
    wait(Instant::now() + LEAVE);
}

fn silent_file(state: &Path) -> PathBuf {
    state.join("silent.json")
}

/// Keep since when `program` brings nothing from GitHub, or with no `silence` take that away: it answered.
fn note_silence(state: &Path, program: &str, silence: Option<Duration>) -> Result<()> {
    let file = silent_file(state);
    let before = files::note(&file);
    let mut kept = before.clone();
    match silence {
        None => {
            kept.remove(program);
        }
        Some(silence) => {
            let began = Timestamp::now() - SignedDuration::try_from(silence).unwrap_or_default();
            kept.entry(program).or_insert_with(|| Value::from(trouble::time(began)));
        }
    }
    if kept == before { Ok(()) } else { files::write_whole(&file, &text::json(&kept)) }
}

/// Each program that got no answer from GitHub and none since, with the time from which it got none.
pub fn silent(computer: &Computer) -> Vec<(String, Timestamp)> {
    let kept = files::note(&silent_file(&computer.state));
    kept.iter().filter_map(|(program, since)| Some((text::plain_line(program), since.as_str()?.parse().ok()?))).collect()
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

    /// Run a shell script as a program that asks GitHub would run, with this time of silence.
    fn quiet(script: &str, silence: Duration) -> (Said, bool) {
        watched(command("sh", &["-c", script], None), Stdio::null(), &[], Some(60), Some(silence))
    }

    #[test]
    fn a_silent_program_is_ended_with_all_that_it_started() {
        let folder = tempfile::tempdir().expect("a folder");
        let left = folder.path().join("left");
        // The child of the child ignores the request to end.
        let script = format!("sh -c 'trap \"\" TERM; echo $$ > {}; exec sleep 30' & wait", left.display());
        let begin = Instant::now();
        let (said, silent) = quiet(&script, Duration::from_secs(1));
        assert!(!said.ok && silent && said.err.contains("brought nothing for 1 seconds"), "{said:?}");
        assert!(begin.elapsed() < Duration::from_secs(10), "{:?}", begin.elapsed());
        let pid: u32 = std::fs::read_to_string(left).expect("it started").trim().parse().expect("its number");
        assert!(process(pid).is_none(), "{pid} stays behind");
    }

    #[test]
    fn a_program_that_brings_something_or_works_goes_on() {
        let second = Duration::from_secs(1);
        // Words, bytes into a file that nobody here reads, and work of the processor alone.
        for script in [
            "for n in 1 2 3 4 5 6 7 8; do sleep 0.3; echo $n; done",
            "for n in 1 2 3 4 5 6 7 8; do sleep 0.3; echo $n >/dev/null; done",
            "end=$(($(date +%s) + 3)); while [ $(date +%s) -lt $end ]; do :; done",
        ] {
            let (said, silent) = quiet(script, second);
            assert!(said.ok && !silent, "{script}: {said:?}");
        }
    }

    #[test]
    fn a_real_git_goes_on_over_a_slow_line_and_ends_on_a_silent_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let git = |args: &[&str]| assert!(git(at, args).ok, "{args:?}");
        git(&["init", "-q", "there"]);
        std::fs::write(at.join("there/file"), "words\n".repeat(100)).expect("a file");
        git(&["-C", "there", "add", "file"]);
        git(&["-C", "there", "-c", "user.name=a", "-c", "user.email=a@b", "commit", "-qm", "one"]);
        // What stands in for ssh: the other side of the line. It takes longer than the time of silence, and says something on the way.
        let slow = "for n in 1 2 3 4 5 6 7 8; do echo . >&2; sleep 0.3; done; exec git-upload-pack there";
        let clone = |line: &str, into: &str| {
            let mut clone = command("git", &["clone", "--quiet", "--", "ssh://there/there", into], Some(at));
            std::fs::write(at.join("line"), line).expect("a script");
            clone.env("GIT_SSH_COMMAND", "sh line;:").env("GIT_SSH_VARIANT", "simple");
            let begin = Instant::now();
            let (said, silent) = watched(clone, Stdio::null(), &[], Some(60), Some(Duration::from_secs(1)));
            (said, silent, begin.elapsed())
        };
        let (said, silent, took) = clone(slow, "slow");
        assert!(said.ok && !silent && took > Duration::from_secs(1), "{took:?}: {said:?}");
        let (said, silent, took) = clone("sleep 30", "silent");
        assert!(!said.ok && silent && took < Duration::from_secs(10), "{took:?}: {said:?}");
        assert!(!at.join("silent").exists(), "half a clone stays behind");
    }

    #[test]
    fn the_time_of_silence_can_only_be_shortened_and_not_by_an_agent() {
        let seconds = |value, agent| silence(value, agent).as_secs();
        assert_eq!([seconds(None, false), seconds(Some("2"), false), seconds(Some("0"), false)], [SILENCE, 2, 1]);
        assert_eq!([seconds(Some("9999"), false), seconds(Some("-1"), false), seconds(Some("2"), true)], [SILENCE; 3]);
    }

    #[test]
    fn a_call_that_was_to_write_says_to_look_first() {
        let why = |program, args: &[&str]| why_silent(&command(program, args, None), Duration::from_secs(30));
        for (program, args) in
            [("gh", &["api", "-X", "POST", "x"][..]), ("gh", &["api", "--method", "POST", "x"]), ("git", &["push", "origin"])]
        {
            assert!(why(program, args).contains("look before you send it again"), "{args:?}");
        }
        for (program, args) in [("gh", &["api", "-X", "GET", "x"][..]), ("git", &["fetch", "origin"])] {
            assert!(!why(program, args).contains("look before"), "{args:?}");
        }
        assert!(Asks::of(&command("git", &["merge-tree", "a", "b"], None)).is_none(), "a git that asks nobody is not watched");
        // A program behind the shell that sets its umask is watched as itself.
        let umask = PersonsUmask::of_this_start();
        let behind = command_with_umask(umask, "gh", &["repo", "clone", "ada/x", "into"], None);
        assert!(Asks::of(&behind).is_some_and(|asks| asks.program == "gh" && !asks.answer_counts));
        assert!(why_silent(&behind, Duration::from_secs(30)).contains("`gh` brought nothing"));
    }

    #[test]
    fn a_silence_is_noted_from_its_first_sign_until_an_answer() {
        let folder = tempfile::tempdir().expect("a folder");
        let state = folder.path();
        let read = || files::note(&silent_file(state));
        note_silence(state, "git", Some(Duration::from_secs(30))).expect("noted");
        let first = read()["git"].clone();
        note_silence(state, "git", Some(Duration::from_secs(1))).expect("noted");
        note_silence(state, "gh", None).expect("noted");
        assert_eq!((read().len(), &read()["git"]), (1, &first));
        note_silence(state, "git", None).expect("noted");
        assert!(read().is_empty());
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
