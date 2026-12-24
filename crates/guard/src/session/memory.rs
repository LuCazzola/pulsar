//! What the session guard remembers of a session, in `guard.json` beside its working copy. The runner reads some of it.
use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::note::beside;
use crate::trust::Account;
use crate::{Refused, Result};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<Account>,
    /// Who opened each issue that the session named, by its number.
    pub authors: BTreeMap<String, Author>,
    /// A decision that the model typed, for the desk to take once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<Decision>,
    /// The commits that a reviewer checked out.
    pub read: Vec<String>,
    /// The issues that the session took.
    pub tasks: Vec<String>,
    /// The issues that have a record of it.
    pub recorded: Vec<String>,
    /// The questions of the human that it answered.
    pub replied: Vec<u64>,
    /// The pull requests that it opened, and the issue of each. The desk writes them.
    pub pulls: BTreeMap<String, String>,
    /// How often it was sent back for each reason. None holds a session for good.
    pub reminded: u32,
    pub unrecorded: u32,
    pub writing: BTreeMap<String, u32>,
    /// What only the runner knows.
    #[serde(flatten)]
    rest: Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Author {
    #[serde(flatten)]
    pub account: Account,
    /// The person to whom the issue is assigned, "" for nobody.
    #[serde(default)]
    pub person: String,
    /// When GitHub said so.
    #[serde(default)]
    pub at: f64,
    /// The label of the line of agents that takes it, "" without one.
    #[serde(default)]
    pub mark: String,
    /// An agent wrote what is there now, and the issue is not the agents'.
    #[serde(default)]
    pub proposal: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Decision {
    pub act: String,
    pub number: u64,
    pub approve: bool,
    pub at: f64,
}

/// The memory, held against the other guards of this session until it is dropped.
pub struct Held {
    pub memory: Memory,
    path: PathBuf,
    _lock: File,
}

fn fault(path: &Path, error: impl Display) -> Refused {
    Refused::unchecked(format!("{}: {error}", path.display()))
}

impl Held {
    /// A damaged memory is no empty one: that would forget the tasks which the session took.
    pub fn of(work: &Path) -> Result<Held> {
        let (path, lock) = (beside(work, "guard.json"), beside(work, "guard.lock"));
        let file = OpenOptions::new().write(true).create(true).truncate(false).open(&lock).map_err(|error| fault(&lock, error))?;
        file.lock().map_err(|error| fault(&lock, error))?;
        let memory = match fs::read(&path) {
            Ok(text) => serde_json::from_slice(&text).map_err(|error| fault(&path, error))?,
            Err(error) if error.kind() == ErrorKind::NotFound => Memory::default(),
            Err(error) => return Err(fault(&path, error)),
        };
        Ok(Held { memory, path, _lock: file })
    }

    /// Write it in one step: a stop in the middle leaves the old one.
    pub fn save(&self) -> Result {
        let part = self.path.with_extension("part"); // the lock is held, so nobody else writes it
        let write = || -> std::io::Result<()> {
            let mut file = File::create(&part)?;
            file.write_all(&serde_json::to_vec(&self.memory)?)?;
            fs::rename(&part, &self.path)
        };
        write().map_err(|error| fault(&self.path, error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_runner_wrote_stays_and_a_damaged_memory_is_refused() {
        let made = tempfile::tempdir().expect("a folder");
        let (work, file) = (made.path().join("work"), made.path().join("guard.json"));
        assert!(Held::of(&work).expect("a new one").memory.tasks.is_empty());
        let nobody = r#"{"login": null, "id": null, "type": null, "person": "", "at": 1.5, "mark": "", "proposal": false}"#;
        let text = format!(r#"{{"tasks": ["5"], "of_the_runner": [1], "decision": null, "authors": {{"6": {nobody}}}}}"#);
        fs::write(&file, text).expect("a memory");
        Held::of(&work).expect("it is read").save().expect("it is written");
        let again: Value = serde_json::from_slice(&fs::read(&file).expect("a memory")).expect("JSON");
        assert_eq!((&again["tasks"][0], &again["of_the_runner"][0], &again["authors"]["6"]["at"]), (&"5".into(), &1.into(), &1.5.into()));
        for damaged in ["", "[]", r#"{"tasks": 5}"#] {
            fs::write(&file, damaged).expect("a memory");
            assert!(Held::of(&work).is_err(), "{damaged}");
        }
    }
}
