//! An agent's session, as a command that it typed sees it: the note of the runner, and requests that the runner answers.
//!
//! The note `session.json` lies beside the working copy, where the session cannot write.
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use base::computer::variable;
use base::{Fault, Result, Table, files};
use jiff::Zoned;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::Gh;
use crate::asking::{self, Bundle};

/// The longest that the runner may take for an answer.
const WAIT: Duration = Duration::from_secs(240);

pub struct Session {
    /// The folder around the working copy.
    folder: PathBuf,
    note: Value,
}

/// Which tasks a session may take, when its constellation has lines.
pub struct Mark {
    known: Vec<String>,
    own: String,
}

impl Mark {
    /// Whether an issue with these labels is for this session's line.
    pub fn takes(&self, labels: &[&str]) -> bool {
        labels.iter().find(|label| self.known.iter().any(|mark| mark == *label)).copied().unwrap_or("") == self.own
    }
}

impl Session {
    /// The session that this command belongs to, None for a person's.
    pub fn here() -> Result<Option<Session>> {
        variable("PULSAR_SESSION").map(|note| Session::of(PathBuf::from(note))).transpose()
    }

    /// The one that this note of the runner is about.
    pub fn of(note: PathBuf) -> Result<Session> {
        let said = files::object(&note)?.ok_or_else(|| Fault::at(&note, "the note of this session is not there"))?;
        let folder = note.parent().ok_or_else(|| Fault::at(&note, "is no file"))?.to_path_buf();
        Ok(Session { folder, note: said.into() })
    }

    /// The same for a command that only a session has.
    pub fn needed(command: &str) -> Result<Session> {
        Session::here()?.ok_or_else(|| {
            Fault::new(format!("`pulsar {command}` is for an agent session. In your own session, use GitHub as you always do"))
        })
    }

    /// The part of the runner's note that a command needs.
    pub fn read<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_value(self.note.clone())
            .map_err(|error| Fault::new(format!("the runner's note about this session is damaged: {error}")))
    }

    /// The first line of each comment that the session writes. The agent, the session and the time are the runner's words.
    pub fn header(&self) -> Result<String> {
        #[derive(Deserialize)]
        struct Named {
            agent: String,
            tag: String,
        }
        let Named { agent, tag } = self.read()?;
        Ok(format!("**{agent}** · {tag} · {}", Zoned::now().strftime("%Y-%m-%d %H:%M")))
    }

    /// The milestones that this run prefers, by title. Their tasks stand first in `pulsar issues`.
    pub fn first_milestones(&self) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct First {
            #[serde(default)]
            first_milestones: Vec<String>,
        }
        Ok(self.read::<First>()?.first_milestones)
    }

    /// Which tasks are this session's. None for one that reads all, such as a planner or a reviewer.
    pub fn mark(&self) -> Result<Option<Mark>> {
        #[derive(Deserialize)]
        struct Lines {
            can: String,
            #[serde(default)]
            marks: Vec<String>,
            mark: Option<String>,
        }
        let lines: Lines = self.read()?;
        let takes = matches!(&*lines.can, "code" | "research" | "challenge");
        Ok(lines.mark.filter(|_| takes).map(|own| Mark { known: lines.marks, own }))
    }

    /// The folder around the working copy, where the runner answers.
    pub(crate) fn folder(&self) -> &std::path::Path {
        &self.folder
    }

    pub fn work(&self) -> PathBuf {
        self.folder.join("work")
    }

    /// What other agents work on, here or on another computer, such as `issue-5`. Nobody answers where no runner is.
    pub fn held(&self) -> Result<BTreeSet<String>> {
        if !asking::is_served(&self.folder) {
            return Ok(BTreeSet::new());
        }
        let said = self.ask("held", json!({}))?;
        let held: Table = serde_json::from_str(&said).map_err(|_| Fault::new("the runner did not say what other agents work on"))?;
        Ok(held.into_iter().map(|(name, _)| name).collect())
    }

    /// Post a comment. GitHub may ask for more on a pull request than a session's token has: then the runner posts it.
    pub fn comment(&self, gh: &Gh, number: u64, text: &str) -> Result<()> {
        match gh.post(&format!("/issues/{number}/comments"), &json!({"body": text})) {
            Err(fault) if ["HTTP 403", "not accessible"].iter().any(|sign| fault.to_string().contains(sign)) => {
                self.ask("comment", json!({"number": number, "body": text})).map(drop)
            }
            done => done.map(drop),
        }
    }

    /// Leave a request for the runner and wait for its answer: its sentence, or its refusal as a fault.
    pub fn ask(&self, what: &str, given: Value) -> Result<String> {
        Ok(self.request(what, given)?)
    }

    /// The same, for a caller that acts on whether the runner heard of the request.
    pub(crate) fn request(&self, what: &str, given: Value) -> std::result::Result<String, asking::No> {
        asking::ask(&self.folder, what, given, None, WAIT)
    }

    /// The same for a request that brings commits.
    pub fn ask_with(&self, what: &str, given: Value, commits: Bundle) -> Result<String> {
        Ok(asking::ask(&self.folder, what, given, Some(commits), WAIT)?)
    }
}

/// The session of a test, in a folder of its own.
#[cfg(test)]
pub(crate) fn sample(folder: &std::path::Path) -> Session {
    let note = json!({"agent": "builder", "tag": "night 1", "can": "code", "marks": ["explore"], "mark": ""});
    Session { folder: folder.into(), note }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_task_belongs_to_one_line() {
        let mark = sample(Path::new("/x")).mark().expect("the note").expect("a line");
        assert!(mark.takes(&["bug"]) && mark.takes(&[]) && !mark.takes(&["bug", "explore"]));
    }
}
