//! What ran, and what runs now: the records under `runs/`, the note of the agent at work, and a planned end. This file alone
//! knows where they are and what form they have.
use std::fmt;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Zoned;
use serde::Serialize;
use serde_json::Value;

use crate::{Computer, Fault, Result, Routine, Table, files, tables, text};

/// One run that ended, from its `meta.json`.
pub struct Record(Table);

impl Record {
    fn read(folder: &Path) -> Result<Option<Record>> {
        let file = folder.join("meta.json");
        let Some(table) = files::object(&file)? else { return Ok(None) };
        let text = |key: &str| table.get(key).is_some_and(Value::is_string);
        if !text("outcome") || !text("started") {
            return Err(Fault::at(&file, "is damaged: it does not say when the run started and how it ended"));
        }
        Ok(Some(Record(table)))
    }

    pub fn text(&self, key: &str) -> &str {
        tables::text(&self.0, key)
    }

    /// All that it says.
    pub fn table(&self) -> &Table {
        &self.0
    }
}

pub fn folder(computer: &Computer, id: &str) -> PathBuf {
    computer.state.join("runs").join(id)
}

/// The folder of each run of a routine, the oldest first, with its record when it has ended.
pub fn of(computer: &Computer, id: &str) -> Vec<PathBuf> {
    let there = fs::read_dir(folder(computer, id)).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut found: Vec<PathBuf> = there.filter(|path| path.is_dir()).collect();
    found.sort();
    found
}

pub fn record(folder: &Path) -> Result<Option<Record>> {
    Record::read(folder)
}

pub fn last(computer: &Computer, id: &str) -> Result<Option<Record>> {
    of(computer, id).iter().rev().find_map(|run| Record::read(run).transpose()).transpose()
}

const ENDED_OUTSIDE: &str =
    "the run ended in the middle: the computer or the system stopped it. What was pushed is safe, and the next start goes on";

/// How a run of a constellation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Success,
    Error,
    /// A session could not work, and another try would not help.
    Blocked,
    /// `[budget]` held it back.
    Budget,
    /// It did not start.
    PreflightFailed,
}

/// Which run of a constellation this is.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum Way {
    /// One of the runs that follow one another at a start.
    Start { run: u32, of: u32 },
    /// One of a restless run, which goes on until this [`time`].
    Restless { run: u32, until: String, goal: String },
}

/// One session, as the record of its run tells it.
#[derive(Debug, Clone, Serialize)]
pub struct Session {
    pub agent: String,
    pub outcome: String,
    /// The first line of its report.
    pub line: String,
    pub started: Option<String>,
    pub ended: Option<String>,
    /// None when it told no cost.
    pub cost_usd: Option<f64>,
}

/// What `pulsar logs` and the page say of one run of a constellation.
pub struct Ended<'a> {
    pub started: &'a Zoned,
    pub outcome: Outcome,
    pub lines: &'a [String],
    /// None when no run began.
    pub way: Option<&'a Way>,
    pub sessions: &'a [Session],
}

/// A time in the form of all these files: that of this computer's clock, without its zone.
pub fn time(moment: &Zoned) -> String {
    moment.strftime("%Y-%m-%dT%H:%M:%S").to_string()
}

/// Dollars as they are shown and compared: in whole cents.
pub fn cents(usd: f64) -> f64 {
    format!("{usd:.2}").parse().unwrap_or(usd)
}

/// How one session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum How {
    Success,
    Error,
    /// It could not work, and says so in the first line of its report.
    Blocked,
    /// It reports no fault, and its work is not done.
    Cut,
    Timeout,
    SetupFailed,
    PreflightFailed,
    Paused,
    /// This agent runs already. Such a start has no record.
    Busy,
    /// `[budget]` held it back.
    Budget,
}

/// The word for a person, the same as in the records.
impl fmt::Display for How {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        to.pad(match self {
            How::Success => "success",
            How::Error => "error",
            How::Blocked => "blocked",
            How::Cut => "cut",
            How::Timeout => "timeout",
            How::SetupFailed => "setup-failed",
            How::PreflightFailed => "preflight-failed",
            How::Paused => "paused",
            How::Busy => "busy",
            How::Budget => "budget",
        })
    }
}

/// What the coding agent told of a session that it ran.
#[derive(Debug, Clone, Serialize)]
pub struct Told {
    pub exit_code: Option<i32>,
    pub session_id: String,
    /// None when it does not tell it.
    pub cost_usd: Option<f64>,
}

/// What the runner did around one session.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Around {
    /// It went on with a session that was cut.
    pub resumed: bool,
    /// Why it did not go on with the one that was cut. None when there was none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_resumed: Option<String>,
    /// The issues that it worked on.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<u64>,
    /// Each milestone that changed meanwhile, in a line for the person.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub watch: Vec<String>,
    /// The large folders of the working copy that went after it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<String>,
}

/// One session of an agent, as its own record has it.
#[derive(Debug, Clone, Serialize)]
pub struct Alone {
    pub id: String,
    pub started: String,
    pub ended: String,
    #[serde(rename = "outcome")]
    pub how: How,
    /// Which session this is, in words. They stand on each commit and each record of it.
    #[serde(rename = "session")]
    pub tag: String,
    /// The constellation whose run started it. None by hand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// The start of its report, or why there is none.
    pub summary: String,
    #[serde(flatten)]
    pub told: Option<Told>,
    #[serde(flatten)]
    pub around: Around,
    /// The usage limit of the subscription ended it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub limit: bool,
}

/// Write the record of one session into the folder of its run.
pub fn write_alone(folder: &Path, record: &Alone) -> Result<()> {
    let text = serde_json::to_string_pretty(record).map_err(|error| Fault::new(error.to_string()))?;
    files::write_whole(&folder.join("meta.json"), &format!("{text}\n"))
}

/// Make the folder of one run. Two runs can start within the same second, and each gets its own.
pub fn new_folder(computer: &Computer, id: &str, started: &Zoned) -> Result<PathBuf> {
    let all = folder(computer, id);
    fs::create_dir_all(&all).map_err(|error| Fault::at(&all, error))?;
    let mut at = all.join(started.strftime("%Y%m%d-%H%M%S").to_string());
    loop {
        match fs::create_dir(&at) {
            Ok(()) => return Ok(at),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => at.as_mut_os_string().push("x"),
            Err(error) => return Err(Fault::at(&at, error)),
        }
    }
}

/// Write the record of a run that ends now. Returns its folder.
pub fn write(computer: &Computer, id: &str, ended: &Ended) -> Result<PathBuf> {
    #[derive(Serialize)]
    struct Meta<'a> {
        id: &'a str,
        started: String,
        ended: String,
        outcome: Outcome,
        summary: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        run: Option<&'a Way>,
        sessions: &'a [Session],
        cost_usd: f64,
    }
    // From 0, because the sum of no costs is -0 in Rust.
    let cost = ended.sessions.iter().filter_map(|session| session.cost_usd).fold(0.0, |sum, usd| sum + usd);
    let record = Meta {
        id,
        started: time(ended.started),
        ended: time(&Zoned::now()),
        outcome: ended.outcome,
        summary: ended.lines.join("\n"),
        run: ended.way,
        sessions: ended.sessions,
        cost_usd: cents(cost),
    };
    let text = serde_json::to_string_pretty(&record).map_err(|error| Fault::new(error.to_string()))?;
    let at = new_folder(computer, id, ended.started)?;
    files::write_whole(&at.join("meta.json"), &format!("{text}\n"))?;
    Ok(at)
}

/// The record of a run that did not start, or stopped in the middle, with the reasons. No stop is silent.
pub fn write_stop(computer: &Computer, id: &str, reasons: &[String], outcome: Outcome) -> Result<PathBuf> {
    write(computer, id, &Ended { started: &Zoned::now(), outcome, lines: reasons, way: None, sessions: &[] })
}

/// The agent at work.
#[derive(Debug, Clone, Serialize)]
pub struct AtWork {
    pub agent: String,
    /// The [`time`] when it started.
    #[serde(rename = "agent_since")]
    pub since: String,
    /// Another constellation runs this agent now, and the run waits for its turn.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
}

/// What a constellation does now, for the page. The run that writes it holds the lock of its constellation.
#[derive(Debug, Clone, Serialize)]
pub struct Note {
    #[serde(flatten)]
    pub way: Way,
    /// The [`time`] when the run started.
    pub started: String,
    /// None before the first agent.
    #[serde(flatten)]
    pub at_work: Option<AtWork>,
    /// Set while a copy waits for work.
    #[serde(flatten)]
    pub waiting: Option<Waiting>,
}

/// A copy that waits, without a session.
#[derive(Debug, Clone, Serialize)]
pub struct Waiting {
    /// The [`time`] since when.
    #[serde(rename = "waiting_since")]
    pub since: String,
    /// What it waits for, in words.
    #[serde(rename = "waiting_for")]
    pub what: String,
}

fn note_path(computer: &Computer, id: &str) -> PathBuf {
    computer.state.join("active").join(format!("{id}.json"))
}

pub fn write_note(computer: &Computer, id: &str, note: &Note) -> Result<()> {
    #[derive(Serialize)]
    struct Kept<'a> {
        #[serde(flatten)]
        note: &'a Note,
        /// The process of the run, which writes its own note.
        pid: u32,
    }
    files::write_whole(&note_path(computer, id), &text::json(&Kept { note, pid: std::process::id() }))
}

/// The run ended, so it does nothing any more.
pub fn remove_note(computer: &Computer, id: &str) -> Result<()> {
    files::remove(&note_path(computer, id))
}

/// Python writes the note in two steps, so one that is read between them looks damaged for a moment.
fn read_note(path: &Path) -> Result<Option<Table>> {
    for _ in 0..5 {
        if let Ok(note) = files::object(path) {
            return Ok(note);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    files::object(path)
}

/// Whether the process `pid` is the restless run of this constellation. It holds no lock while it takes up a new program,
/// and it is the same process after. Another program can have the number of a dead run, so its words count too.
fn is_the_run(pid: u64, constellation: &str, repo: &str) -> bool {
    let read = || fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let mut words = read();
    // In the middle of `exec` the system shows no words for an instant.
    for _ in 0..5 {
        if !words.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
        words = read();
    }
    let words: Vec<&[u8]> = words.split(|byte| *byte == 0).collect();
    let run = ["restless", constellation, "--repo", repo].map(str::as_bytes);
    words.windows(run.len()).any(|some| some == run)
}

/// The lock of the run `id` when that run is over: nobody holds it, and its process is gone. No new run starts while the
/// caller has it. `pid` is asked for the process only once the lock is taken.
pub(crate) fn over(
    computer: &Computer,
    id: &str,
    constellation: &str,
    repo: &str,
    pid: impl FnOnce() -> Option<u64>,
) -> Result<Option<File>> {
    let lock = files::lock(computer, &format!("{id}.lock"), false)?;
    Ok(lock.filter(|_| !pid().is_some_and(|pid| is_the_run(pid, constellation, repo))))
}

/// What a constellation is doing at this moment, or None. A run that died is told by its free lock and its gone process.
pub fn active(computer: &Computer, routine: &Routine) -> Result<Option<Table>> {
    let id = routine.id();
    let note = note_path(computer, id);
    if !note.exists() {
        return Ok(None);
    }
    let pid = || read_note(&note).ok().flatten().and_then(|note| note.get("pid").and_then(Value::as_u64));
    match over(computer, id, routine.constellation().unwrap_or_default(), routine.repo(), pid) {
        Ok(None) => read_note(&note),
        Err(_) => Ok(None),
        Ok(Some(_held)) => {
            // Nobody holds the constellation. When the note is gone, another reader was here first and told it.
            if fs::remove_file(&note).is_ok() {
                write_stop(computer, id, &[ENDED_OUTSIDE.into()], Outcome::Error)?;
            }
            Ok(None)
        }
    }
}

/// After what a person ends a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    Session,
    /// The agents of the present round finish first.
    Round,
}

/// The file with a person's wish to end a run.
pub fn wish_path(computer: &Computer, id: &str) -> PathBuf {
    computer.state.join("stop").join(format!("{id}.json"))
}

/// The same file once the run took the wish: it ends now, and nobody takes it back.
pub fn taken_path(computer: &Computer, id: &str) -> PathBuf {
    computer.state.join("stop").join(format!("{id}.taken"))
}

/// What a person wished for the present run. A file that names no end is from before 0.3.18, and means the session.
pub fn wish(computer: &Computer, id: &str) -> Result<Option<After>> {
    let path = wish_path(computer, id);
    let Some(wish) = files::object(&path)? else { return Ok(None) };
    match wish.get("after").map(Value::as_str) {
        None | Some(Some("session")) => Ok(Some(After::Session)),
        Some(Some("round")) => Ok(Some(After::Round)),
        Some(_) => Err(Fault::at(&path, "is damaged: it does not say after what the run ends. `pulsar stop` writes it again")),
    }
}

/// The end that a person planned for the present run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// It is too late to take it back.
    Now,
    After(After),
}

impl Plan {
    /// The word that the control page knows.
    pub fn word(self) -> &'static str {
        match self {
            Plan::Now => "now",
            Plan::After(After::Session) => "session",
            Plan::After(After::Round) => "round",
        }
    }
}

pub fn planned(computer: &Computer, id: &str, active: &Table) -> Result<Option<Plan>> {
    if taken_path(computer, id).exists() {
        return Ok(Some(Plan::Now));
    }
    Ok(wish(computer, id)?.map(|after| match after {
        After::Session if tables::says(active.get("waits")) => Plan::Now,
        after => Plan::After(after),
    }))
}

/// The same in words after the name of the constellation, or "".
pub fn planned_end(computer: &Computer, id: &str, active: &Table) -> Result<String> {
    Ok(match planned(computer, id, active)? {
        Some(Plan::Now) => "ends now".into(),
        Some(Plan::After(After::Session)) => match tables::text(active, "agent") {
            "" => "stops after this session".into(),
            agent => format!("stops after the {agent}'s session"),
        },
        Some(Plan::After(After::Round)) => "ends after this round".into(),
        None => String::new(),
    })
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::process::{Command, Stdio};

    use super::*;

    /// A shell that waits for the end of its input, started with `words` after its script. It runs when this returns: what it
    /// says comes from the shell itself, so its words are its own.
    fn process(words: &[&str]) -> std::process::Child {
        let mut shell = Command::new("sh");
        shell.args(["-c", "echo; read line"]).args(words).stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = shell.spawn().expect("a shell starts");
        child.stdout.as_mut().expect("a pipe").read_exact(&mut [0]).expect("the shell speaks");
        child
    }

    #[test]
    fn only_the_process_of_this_restless_run_keeps_it_alive() {
        let run = ["pulsar", "restless", "squad", "--repo", "demo"];
        let other: [&[&str]; 3] =
            [&["pulsar", "restless", "squad-b", "--repo", "demo"], &["pulsar", "restless", "squad", "--repo", "shop"], &["pulsar"]];
        let mut alive = process(&run);
        assert!(is_the_run(alive.id().into(), "squad", "demo"));
        for words in other {
            let mut reused = process(words);
            assert!(!is_the_run(reused.id().into(), "squad", "demo"), "{words:?}");
            reused.kill().and_then(|()| reused.wait()).expect("it ends");
        }
        let gone = alive.id().into();
        alive.kill().and_then(|()| alive.wait()).expect("it ends");
        assert!(!is_the_run(gone, "squad", "demo"));
    }
}
