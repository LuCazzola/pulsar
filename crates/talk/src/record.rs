//! The record of a talk: one file, in the form of pulsar 0.3.22, so that either program goes on with it.
use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use base::text::{self, pattern};
use base::{Computer, Fault, Result, fail, files};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::draft::Draft;
use crate::question::Question;

/// The name of a talk: a UUID, or the id of the job that it is about. It names a file, so it is checked first.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct Id(String);

impl Id {
    pub fn of(name: &str) -> Result<Id> {
        static FORM: LazyLock<Regex> = LazyLock::new(|| pattern("^(?:[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}|j[0-9a-f]{8})$"));
        if FORM.is_match(name) { Ok(Id(name.into())) } else { fail("this is no name of a talk") }
    }
}

impl TryFrom<String> for Id {
    type Error = Fault;

    fn try_from(name: String) -> Result<Id> {
        Id::of(&name)
    }
}

impl fmt::Display for Id {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        to.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// The coding agent has the word.
    Thinking,
    /// A question waits for the person.
    Asking,
    /// A whole draft waits for the person's yes.
    Draft,
    /// The milestone is written.
    Done,
    /// The question about a job has its answer.
    Answered,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Talk {
    pub id: Id,
    pub status: Status,
    /// The conversation of the coding agent, "" before its first message.
    pub session: String,
    /// How often a session started for the message that waits.
    pub tries: u32,
    /// Why it failed, "" when it did not.
    pub why: String,
    /// In seconds since 1970, as is the next one.
    pub made: f64,
    #[serde(default)]
    pub touched: f64,
    #[serde(flatten)]
    pub subject: Subject,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Subject {
    Job(AboutJob),
    Milestone(Box<Interview>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AboutJob {
    pub kind: JobKind,
    pub said: Vec<Entry>,
}

/// The one kind of talk that names itself in its record.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobKind {
    Job,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub who: Who,
    pub text: String,
    pub when: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Who {
    Person,
    Agent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Interview {
    pub about: About,
    pub wish: String,
    /// How many questions were asked.
    pub count: u32,
    pub ask: Option<Question>,
    pub draft: Option<Draft>,
    /// What the coding agent hears next.
    pub say: String,
}

/// The milestone that an interview is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum About {
    New,
    Milestone(u64),
}

impl TryFrom<String> for About {
    type Error = Fault;

    fn try_from(text: String) -> Result<About> {
        match text.parse() {
            _ if text == "new" => Ok(About::New),
            Ok(number) if number > 0 => Ok(About::Milestone(number)),
            _ => fail("a talk is about `new` or the number of a milestone"),
        }
    }
}

impl From<About> for String {
    fn from(about: About) -> String {
        match about {
            About::New => "new".into(),
            About::Milestone(number) => number.to_string(),
        }
    }
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |past| past.as_secs_f64())
}

impl Talk {
    /// A new one, whose first turn waits.
    pub fn new(id: &Id, subject: Subject) -> Talk {
        let (session, why) = (String::new(), String::new());
        Talk { id: id.clone(), status: Status::Thinking, session, tries: 0, why, made: now(), touched: 0.0, subject }
    }

    /// The coding agent gets the word.
    pub fn thinks(&mut self) {
        (self.status, self.tries, self.why) = (Status::Thinking, 0, String::new());
    }

    pub fn fails(&mut self, why: &str) {
        (self.status, self.why) = (Status::Failed, why.into());
        if let Subject::Milestone(interview) = &mut self.subject {
            interview.ask = None;
        }
    }

    pub fn interview(&mut self) -> Result<&mut Interview> {
        match &mut self.subject {
            Subject::Milestone(interview) => Ok(interview),
            Subject::Job(_) => fail("This talk is about a job, not about a milestone."),
        }
    }
}

/// The records of one repository, and beside each a folder for its sessions.
#[derive(Clone)]
pub struct Store {
    folder: PathBuf,
    lock: PathBuf,
}

impl Store {
    pub fn of(computer: &Computer, repo: &str) -> Store {
        let lock = computer.state.join("locks").join(format!("{repo}.talks.lock"));
        Store { folder: computer.state.join("page").join(repo).join("talks"), lock }
    }

    fn path(&self, id: &Id) -> PathBuf {
        self.folder.join(format!("{id}.json"))
    }

    /// The folder of a talk. Its session reads the folder `work` in it.
    pub fn around(&self, id: &Id) -> PathBuf {
        self.folder.join(&id.0)
    }

    pub fn find(&self, id: &Id) -> Result<Option<Talk>> {
        let path = self.path(id);
        let damaged = |error| Fault::at(&path, format!("is damaged: {error}"));
        files::text(&path)?.map(|text| serde_json::from_str(&text).map_err(damaged)).transpose()
    }

    pub fn load(&self, id: &Id) -> Result<Talk> {
        self.find(id)?.map_or_else(|| fail("There is no such talk here any more."), Ok)
    }

    fn save(&self, talk: &Talk) -> Result<()> {
        files::write_whole(&self.path(&talk.id), &text::json(&Talk { touched: now(), ..talk.clone() }))
    }

    /// Write the record that `make` makes of the one that is there.
    pub fn put(&self, id: &Id, make: impl FnOnce(Option<Talk>) -> Result<Talk>) -> Result<()> {
        let _alone = files::lock_at(&self.lock, true)?;
        self.save(&make(self.find(id)?)?)
    }

    /// Change a record while nobody else does. It is read here, so no change is made to an older one. A fault of `change`
    /// leaves it as it is.
    pub fn change<T>(&self, id: &Id, change: impl FnOnce(&mut Talk) -> Result<T>) -> Result<T> {
        let _alone = files::lock_at(&self.lock, true)?;
        let mut talk = self.load(id)?;
        let done = change(&mut talk)?;
        self.save(&talk)?;
        Ok(done)
    }

    pub fn drop(&self, id: &Id) -> Result<()> {
        let _alone = files::lock_at(&self.lock, true)?;
        files::remove(&self.path(id))?;
        self.clear(id);
        Ok(())
    }

    /// Take the folder of a talk away. What stays of it, such as after a full disk, holds nothing up.
    pub fn clear(&self, id: &Id) {
        let _ = fs::remove_dir_all(self.around(id));
    }

    /// Each talk, the oldest first, and what is wrong with the records that cannot be read.
    pub fn every(&self) -> (Vec<Talk>, Vec<Fault>) {
        let (mut talks, mut damaged) = (Vec::new(), Vec::new());
        for path in files::with_ending(&self.folder, "json") {
            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            match Id::of(&name).and_then(|id| self.find(&id)) {
                Ok(talk) => talks.extend(talk),
                Err(fault) => damaged.push(fault),
            }
        }
        talks.sort_by(|a, b| a.made.total_cmp(&b.made));
        (talks, damaged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_name_of_the_right_form_names_a_file() {
        assert!(Id::of("00000000-1111-4222-8333-444444444444").is_ok() && Id::of("j0123abcd").is_ok());
        for name in ["", "../../x", "j0123ABCD", "j0123abcd\n", "j0123abcd/..", "00000000-1111-4222-8333-44444444444"] {
            assert!(Id::of(name).is_err(), "{name:?}");
        }
    }
}
