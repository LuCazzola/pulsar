//! What ran, and what runs now: the records under `runs/`, the note of the agent at work, and a planned end.
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use crate::{Computer, Fault, Result, Routine, Table, files, tables};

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

/// A run that died tells nothing itself. This writes its record.
fn record_death(computer: &Computer, id: &str) -> Result<()> {
    #[derive(Serialize)]
    struct Death<'a> {
        id: &'a str,
        started: String,
        ended: String,
        outcome: &'a str,
        summary: &'a str,
        sessions: [(); 0],
        cost_usd: u8,
    }
    let now = jiff::Zoned::now();
    let mut at = folder(computer, id).join(now.strftime("%Y%m%d-%H%M%S").to_string());
    while at.exists() {
        at.as_mut_os_string().push("x"); // two runs can start within the same second
    }
    let time = now.strftime("%Y-%m-%dT%H:%M:%S").to_string();
    let record = Death { id, started: time.clone(), ended: time, outcome: "error", summary: ENDED_OUTSIDE, sessions: [], cost_usd: 0 };
    let text = serde_json::to_string_pretty(&record).map_err(|error| Fault::new(error.to_string()))?;
    files::write_whole(&at.join("meta.json"), &format!("{text}\n"))
}

/// What a constellation is doing at this moment, or None. The note of a run that died is told by its free lock.
pub fn active(computer: &Computer, routine: &Routine) -> Result<Option<Table>> {
    let id = routine.id();
    let note = computer.state.join("active").join(format!("{id}.json"));
    if !note.exists() {
        return Ok(None);
    }
    let lock = computer.state.join("locks").join(format!("{id}.lock"));
    let Ok(file) = OpenOptions::new().append(true).create(true).open(&lock) else { return Ok(None) };
    match file.try_lock() {
        Err(fs::TryLockError::WouldBlock) => Ok(files::object(&note).ok().flatten()),
        Err(fs::TryLockError::Error(_)) => Ok(None),
        Ok(()) => {
            // Nobody holds the constellation. When the note is gone, another reader was here first and told it.
            if fs::remove_file(&note).is_ok() {
                record_death(computer, id)?;
            }
            Ok(None)
        }
    }
}

/// What ends the present run by the person's wish, in words after the name of the constellation, or "".
pub fn planned_end(computer: &Computer, id: &str, active: &Table) -> String {
    let stop = |ending: &str| computer.state.join("stop").join(format!("{id}.{ending}"));
    let wish = files::object(&stop("json")).ok().flatten();
    let after = wish.map(|wish| wish.get("after").and_then(Value::as_str).unwrap_or("session").to_string());
    match after.as_deref() {
        _ if stop("taken").exists() => "ends now".into(),
        Some("session") if tables::says(active.get("waits")) => "ends now".into(),
        Some("session") => match tables::text(active, "agent") {
            "" => "stops after this session".into(),
            agent => format!("stops after the {agent}'s session"),
        },
        Some("round") => "ends after this round".into(),
        _ => String::new(),
    }
}
