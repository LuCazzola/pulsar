//! The note that the runner keeps about a session beside its working copy, where the session cannot write.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{Refused, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Plan,
    Code,
    Review,
    Research,
    Challenge,
    /// It watches the other sessions, and changes no file and nothing on GitHub.
    Supervise,
}

impl Role {
    /// Whether its branches go to GitHub, and so whether its tasks are counted.
    pub fn writes(self) -> bool {
        matches!(self, Role::Code | Role::Research)
    }
}

/// What binds every session has to be there. Of the rest, what is not there gives a session nothing more.
#[derive(Debug, Deserialize)]
pub struct Note {
    pub can: Role,
    /// `owner/name` on GitHub.
    pub repository: String,
    /// `[protect] paths`: the files that only the human changes, on top of pulsar's own.
    pub protect: Vec<String>,
    /// `login`, or `login:id`, of each person that `[trust]` names.
    #[serde(default)]
    pub people: Vec<String>,
    #[serde(default)]
    pub control: Vec<String>,
    /// The login that the agents act as.
    #[serde(default)]
    pub app: String,
    /// The account of this computer's own `gh` login, 0 when GitHub did not say.
    #[serde(default)]
    pub me: u64,
    /// The label of each work state that has another name here.
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub azimuth: bool,
    /// The branch into which the pull requests of the session go.
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub max_tasks: Option<usize>,
    #[serde(default)]
    pub max_tries: Option<usize>,
    /// When the session started and when it is stopped, in seconds since 1970, by the runner's clock.
    #[serde(default)]
    pub started: Option<f64>,
    #[serde(default)]
    pub ends: Option<f64>,
    #[serde(default)]
    pub effort: String,
    /// The issues about which the human asked something.
    #[serde(default)]
    pub questions: Vec<u64>,
    /// What the constellation sets of [`crate::strict::RULES`].
    #[serde(default)]
    pub strict: crate::strict::Chosen,
    /// The label of the tasks that the session takes, "" for those with none, and every such label.
    #[serde(default)]
    pub mark: Option<String>,
    #[serde(default)]
    pub marks: Vec<String>,
    /// `[limits]`, in GB.
    #[serde(default)]
    pub free_gb: f64,
    #[serde(default)]
    pub run_gb: f64,
}

/// The name of a label. GitHub does not tell `AFK` from `afk`, so this has no `==` with a text, and none that tells them apart.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Label(String);

impl Label {
    pub fn of(name: &str) -> Label {
        Label(name.trim().to_lowercase())
    }

    /// Whether this name holds the other one: a value of a call can have more than the name.
    pub fn holds(&self, other: &Label) -> bool {
        self.0.contains(&other.0)
    }

    /// Whether this JSON text has the name as a string.
    pub fn is_quoted_in(&self, json: &str) -> bool {
        json.to_lowercase().contains(&format!("\"{}\"", self.0))
    }
}

pub const WORK_STATES: [&str; 6] = ["ready-for-agent", "in-progress", "in-review", "changes-requested", "blocked", "ready-for-human"];

impl Note {
    /// Of the session in this working copy. Without it a guard knows nothing, and lets nothing pass.
    pub fn of(work: &Path) -> Result<Note> {
        let path = beside(work, "session.json");
        let text = std::fs::read_to_string(&path).map_err(|error| Refused::unchecked(format!("{}: {error}", path.display())))?;
        let note: Note = serde_json::from_str(&text).map_err(|error| Refused::unchecked(format!("{}: {error}", path.display())))?;
        if note.repository.split('/').filter(|part| !part.is_empty()).count() != 2 {
            return Err(Refused::unchecked(format!("{} names no repository of GitHub", path.display())));
        }
        Ok(note)
    }

    /// The labels of these states, and the names of the states themselves.
    pub fn labels_of(&self, states: &[&str]) -> BTreeSet<Label> {
        states.iter().flat_map(|state| [*state, self.labels.get(*state).map_or(*state, String::as_str)]).map(Label::of).collect()
    }
}

/// A file of the runner beside the working copy.
pub fn beside(work: &Path, name: &str) -> PathBuf {
    work.parent().unwrap_or(work).join(name)
}
