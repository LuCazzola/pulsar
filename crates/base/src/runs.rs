//! What ran, and what runs now: the records under `runs/`, the note of the agent at work, and a planned end. This file alone
//! knows where they are and what form they have.
use std::fmt;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Zoned;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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

/// The link that names the folder of the run that was made last. It is beside `runs/`, where each entry is a run.
fn newest(computer: &Computer, id: &str) -> PathBuf {
    computer.state.join("newest").join(id)
}

/// Keep which folder was made last. A link has no content, so a full disk or a limit on the size of files still takes it. When
/// it cannot be made, the names alone give the order.
fn note_newest(computer: &Computer, id: &str, folder: &Path) {
    let link = newest(computer, id);
    let (Some(all), Some(name)) = (link.parent(), folder.file_name()) else { return };
    let _ = fs::create_dir_all(all);
    let _ = fs::remove_file(&link);
    let _ = symlink(name, &link);
}

/// The folder of each run of a routine, the oldest first, with its record when it has ended. The names are times of the clock of
/// this computer, which can have been ahead. So the one that was made last comes last, whatever its name says.
pub fn of(computer: &Computer, id: &str) -> Vec<PathBuf> {
    let there = fs::read_dir(folder(computer, id)).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut found: Vec<PathBuf> = there.filter(|path| path.is_dir()).collect();
    found.sort();
    if let Ok(name) = fs::read_link(newest(computer, id))
        && let Some(at) = found.iter().position(|run| run.file_name() == Some(name.as_os_str()))
    {
        found[at..].rotate_left(1);
    }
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
    Start {
        run: u32,
        of: u32,
        /// The [`time`] when the first of these runs started. It names them all as one run, as with `Restless`.
        #[serde(skip)]
        since: String,
    },
    /// One of a restless run, which goes on until this [`time`].
    Restless {
        run: u32,
        until: String,
        goal: String,
        /// The [`time`] when the first of its passes started. It names this run among those under one name. Only the note
        /// of a run that goes on has it and `prefer`: a record keeps its form.
        #[serde(skip)]
        since: String,
        /// What the person asked it to do first. Empty: the ranking.
        #[serde(skip)]
        prefer: Vec<String>,
    },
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

/// The names of the folders of runs: when each started.
const STARTED: &str = "%Y%m%d-%H%M%S";

/// A record with one of these ends and no cost is of a start that the coding agent never saw, so it spent nothing.
pub const NEVER_BEGAN: [&str; 5] = ["preflight-failed", "setup-failed", "budget", "busy", "paused"];

/// When the run of the folder `name` started, by the clock of this computer. None for a name that no run has.
pub fn start_of(name: &str) -> Option<Zoned> {
    let moment = DateTime::strptime(STARTED, name.trim_end_matches('x')).ok()?;
    moment.to_zoned(TimeZone::system()).ok()
}

/// Make the folder of one run. Two runs can start within the same second, and each gets its own.
pub fn new_folder(computer: &Computer, id: &str, started: &Zoned) -> Result<PathBuf> {
    let all = folder(computer, id);
    fs::create_dir_all(&all).map_err(|error| Fault::at(&all, error))?;
    let mut at = all.join(started.strftime(STARTED).to_string());
    loop {
        match fs::create_dir(&at) {
            Ok(()) => {
                note_newest(computer, id, &at);
                return Ok(at);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => at.as_mut_os_string().push("x"),
            Err(error) => return Err(Fault::at(&at, error)),
        }
    }
}

/// Write the record of a run that ends now. Returns its folder.
pub fn write(computer: &Computer, id: &str, ended: &Ended) -> Result<PathBuf> {
    write_for(computer, id, ended, None)
}

/// The same for a run for one task, whose record names it. The report of the page finds by it what a team did, also once the
/// team is gone.
pub fn write_for(computer: &Computer, id: &str, ended: &Ended, task: Option<u64>) -> Result<PathBuf> {
    #[derive(Serialize)]
    struct Meta<'a> {
        id: &'a str,
        started: String,
        ended: String,
        outcome: Outcome,
        summary: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        run: Option<&'a Way>,
        #[serde(skip_serializing_if = "Option::is_none")]
        task: Option<u64>,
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
        task,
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
    /// Why no agent starts now, in the runner's words: the run waits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<String>,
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

/// The caller is the run, and holds the lock of its constellation. So a note of another process is that of a run that
/// died: its record comes first, because this note takes its place.
pub fn write_note(computer: &Computer, id: &str, note: &Note) -> Result<()> {
    if let Some(left) = read_note(&note_path(computer, id)).ok().flatten() {
        let process = serde_json::from_value::<Process>(Value::Object(left));
        if process.is_ok_and(|process| !process.lives()) {
            write_stop(computer, id, &[ENDED_OUTSIDE.into()], Outcome::Error)?;
        }
    }
    let mut written = serde_json::to_value(note).unwrap_or_default();
    if let Value::Object(written) = &mut written {
        let (Way::Start { since, .. } | Way::Restless { since, .. }) = &note.way;
        written.insert("since".into(), since.as_str().into());
        if let Way::Restless { prefer, .. } = &note.way {
            written.insert("prefer".into(), prefer.clone().into());
        }
        // The run writes its own note, so this is its process.
        if let Some(Ok(Value::Object(process))) = Process::this().map(serde_json::to_value) {
            written.extend(process);
        }
    }
    files::write_whole(&note_path(computer, id), &text::json(&written))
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

/// Which process a run is, through each `exec` of it: its number, and when the system started it, in the system's ticks.
/// A run holds no lock while it takes up a new program, and another program can have the number of a dead run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Process {
    pid: u32,
    born: u64,
}

impl Process {
    /// None when the system does not tell when it started.
    pub(crate) fn this() -> Option<Process> {
        Process::at(std::process::id())
    }

    /// The process that has the number `pid` now, unless it ended and only waits to be collected.
    fn at(pid: u32) -> Option<Process> {
        let stat = fs::read(format!("/proc/{pid}/stat")).ok()?;
        // The name of the program is in brackets and can hold any byte, so the fields are read after the last one.
        let after = stat.get(stat.iter().rposition(|byte| *byte == b')')? + 1..)?;
        let mut fields = std::str::from_utf8(after).ok()?.split_whitespace();
        let state = fields.next()?; // field 3 of `stat`
        let born = fields.nth(18)?.parse().ok()?; // field 22
        (!matches!(state, "Z" | "X")).then_some(Process { pid, born })
    }

    fn lives(self) -> bool {
        Process::at(self.pid) == Some(self)
    }
}

/// The lock of the run `id` when that run is over: nobody holds it, and its process is gone. No new run starts while the
/// caller has it. `process` is asked for only once the lock is taken.
pub(crate) fn over(computer: &Computer, id: &str, process: impl FnOnce() -> Option<Process>) -> Result<Option<File>> {
    let lock = files::lock(computer, &format!("{id}.lock"), false)?;
    Ok(lock.filter(|_| !process().is_some_and(Process::lives)))
}

/// When the run of this note began, in the form of the page's times: it keeps that over all its passes and rounds.
pub fn began(note: &Table) -> Option<String> {
    Some(crate::trouble::time(began_at(note)?.timestamp()))
}

/// The same moment on this computer's clock. A note of an older program has no `since`: then it is the start of its pass.
pub fn began_at(note: &Table) -> Option<Zoned> {
    let since = Some(tables::text(note, "since")).filter(|since| !since.is_empty()).unwrap_or(tables::text(note, "started"));
    moment(since)
}

/// A [`time`] read back.
pub fn moment(time: &str) -> Option<Zoned> {
    time.parse::<jiff::civil::DateTime>().ok()?.to_zoned(jiff::tz::TimeZone::system()).ok()
}

/// What the note of this run says of its start, also between two processes of one run, when nobody holds its lock.
pub fn noted_since(computer: &Computer, id: &str) -> Option<String> {
    let note = files::object(&note_path(computer, id)).ok()??;
    Some(tables::text(&note, "since").to_string()).filter(|since| !since.is_empty())
}

/// What a constellation is doing at this moment, or None. A run that died is told by its free lock and its gone process.
pub fn active(computer: &Computer, routine: &Routine) -> Result<Option<Table>> {
    let id = routine.id();
    let note = note_path(computer, id);
    if !note.exists() {
        return Ok(None);
    }
    let process = || {
        let written = read_note(&note).ok().flatten()?;
        serde_json::from_value(Value::Object(written)).ok()
    };
    match over(computer, id, process) {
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

/// Plan the end of a run after its session, as the call-back of a supervisor. A stop by the person writes the same file
/// with no name, so it is theirs again.
pub fn call_back(computer: &Computer, id: &str) -> Result<()> {
    files::write_whole(&wish_path(computer, id), &text::json(&json!({"after": "session", "by": "supervisor"})))
}

/// Plan the same end as the person's own stop: it takes the place of a call-back, and a stop that they planned already
/// stays as it is.
pub fn stop_for_person(computer: &Computer, id: &str) -> Result<()> {
    if (wish(computer, id)?.is_none() && !taken_path(computer, id).exists()) || called_back(computer, id) {
        files::write_whole(&wish_path(computer, id), &text::json(&json!({"after": "session"})))?;
    }
    Ok(())
}

/// Whether the end that this run takes is such a call-back. A wish of the person that came later counts.
pub fn called_back(computer: &Computer, id: &str) -> bool {
    let wish = files::object(&wish_path(computer, id)).and_then(|wish| match wish {
        Some(wish) => Ok(Some(wish)),
        None => files::object(&taken_path(computer, id)),
    });
    wish.ok().flatten().is_some_and(|wish| wish.get("by").and_then(Value::as_str) == Some("supervisor"))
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
    use std::process::Command;

    use super::*;

    /// A note of an older program has no `since`, and its run still has a start.
    #[test]
    fn a_run_began_at_its_since_and_else_at_the_start_of_its_pass() {
        let began = |note: Value| began_at(note.as_object().expect("a table")).map(|moment| time(&moment));
        let (since, started) = ("2026-12-24T22:00:00", "2026-12-25T03:00:00");
        assert_eq!(began(serde_json::json!({"since": since, "started": started})).as_deref(), Some(since));
        assert_eq!(began(serde_json::json!({"started": started})).as_deref(), Some(started));
        assert_eq!(began(serde_json::json!({"since": "", "started": started})).as_deref(), Some(started));
        assert_eq!(began(serde_json::json!({})), None);
    }

    #[test]
    fn a_process_is_the_run_only_with_its_own_start_and_until_it_ends() {
        let mut child = Command::new("sleep").arg("60").spawn().expect("it starts");
        let run = Process::at(child.id()).expect("it runs");
        assert!(run.lives());
        assert!(!Process { born: run.born + 1, ..run }.lives(), "another program that has its number now");
        child.kill().expect("it is stopped");
        // Its parent has not collected it yet: it is in the system's list, and has ended.
        for _ in 0..500 {
            if !run.lives() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!run.lives(), "a killed process that waits to be collected");
        child.wait().expect("it ends");
        assert!(!run.lives(), "a process that is gone");
    }
}
