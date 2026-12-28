//! What the runner keeps of the supervisor of a repository, in the state folder, where no session writes.
//!
//! A supervisor is on for some hours. The note has its end, what it noted and what it reported. The wish to end it early
//! is a file of its own: the command that writes it is another process than the one that serves the session.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Computer, Fault, Result, fail, files};

/// The hours for which a person can switch it on.
pub const HOURS: [u32; 4] = [4, 8, 12, 24];
/// The most signs of one note, and how many are kept: the last ones.
pub const NOTE: usize = 2000;
pub const NOTES: usize = 40;
/// The most signs of each part of a report: what one line of the page shows.
pub const PART: usize = 200;
/// The most acts that change something in one hour. One more ends the supervisor.
pub const ACTS_AN_HOUR: usize = 10;

/// What it reports to the person, once for each time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub decided: String,
    pub waiting: String,
    pub wrong: String,
}

impl Report {
    /// Each part with its name, as the person reads it.
    pub fn parts(&self) -> [String; 3] {
        [("Decided", &self.decided), ("Waiting", &self.waiting), ("Went wrong", &self.wrong)].map(|(name, part)| format!("{name}: {part}"))
    }
}

/// One time for which it was switched on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Watch {
    /// In seconds since 1970, as `ends`.
    pub started: i64,
    /// Set when it is switched on. No act, note or restart writes it again.
    pub ends: i64,
    /// When the program that ran it ended. None while it runs, and when it was killed or the computer restarted.
    #[serde(default)]
    pub ended: Option<i64>,
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub report: Option<Report>,
    /// The sum of what it saw last, and whether that was a pause.
    #[serde(default)]
    pub seen: String,
    /// When each act that changed something was done, in the last hour.
    #[serde(default)]
    pub acts: Vec<i64>,
    /// Why the runner ended this time, when it did.
    #[serde(default)]
    pub stopped: Option<String>,
}

/// A task that the supervisor filed, as the runner noted it. It stays over all times: a cause is filed once while its
/// issue is open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filed {
    /// The cause in the form in which two are compared.
    pub cause: String,
    /// A random word that the issue holds too, noted before the issue is opened: a cut finds the issue by it.
    pub id: String,
    /// None until the runner heard the number.
    pub number: Option<u64>,
    pub title: String,
    pub at: i64,
}

impl Filed {
    /// All that was filed on this computer for the repository.
    pub fn all(computer: &Computer, repo: &str) -> Result<Vec<Filed>> {
        let file = path(computer, repo, "filed.json");
        let Some(text) = files::text(&file)? else { return Ok(Vec::new()) };
        serde_json::from_str(&text).map_err(|error| Fault::at(&file, format!("is damaged: {error}")))
    }

    pub fn keep(computer: &Computer, repo: &str, all: &[Filed]) -> Result<()> {
        let text = serde_json::to_string(all).map_err(|error| Fault::new(format!("what the supervisor filed: {error}")))?;
        files::write_whole(&path(computer, repo, "filed.json"), &format!("{text}\n"))
    }
}

/// How long a team that was sent has to say that it runs, in seconds. One that never does counts no more.
pub const STARTS_WITHIN: i64 = 120;
/// How many sent teams are kept: the last ones.
const KEPT: usize = 40;

/// A team that a supervisor sent to a task.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Team {
    pub id: u64,
    pub task: u64,
    /// The squad, or the names of the agents.
    pub who: String,
    /// One line each: why, and what is done at the end.
    pub why: String,
    pub done: String,
    pub hours: u32,
    /// The start of the time of the supervisor that sent it.
    pub watch: i64,
    pub sent: i64,
    /// The id of its run, and when that began. Empty until it says that it runs.
    #[serde(default)]
    pub run: String,
    #[serde(default)]
    pub since: String,
    #[serde(default)]
    pub called_back: bool,
    /// The one line of its end, with what it cost.
    #[serde(default)]
    pub ended: Option<String>,
}

impl Team {
    /// Its one line in the report: its task, why it was sent, and its end with the cost.
    pub fn line(&self) -> String {
        let end = self.ended.as_deref().unwrap_or("it goes on");
        format!("team {} for #{}: {} (done when: {}). {end}", self.id, self.task, self.why, self.done)
    }
}

/// What the runner keeps of the acts of supervisors. It outlasts each time: a team goes on when its supervisor ends.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Sent {
    #[serde(default)]
    pub teams: Vec<Team>,
    /// Each start of a squad that was done, so that none is done twice.
    #[serde(default)]
    pub started: Vec<String>,
}

impl Sent {
    pub fn of(computer: &Computer, repo: &str) -> Result<Sent> {
        let file = path(computer, repo, "teams.json");
        let Some(text) = files::text(&file)? else { return Ok(Sent::default()) };
        serde_json::from_str(&text).map_err(|error| Fault::at(&file, format!("is damaged: {error}")))
    }

    /// Read, change and write it, while no other process does.
    pub fn change<T>(computer: &Computer, repo: &str, with: impl FnOnce(&mut Sent) -> Result<T>) -> Result<T> {
        let _alone = files::lock(computer, &format!("supervisor-teams-{repo}.lock"), true)?;
        let mut sent = Sent::of(computer, repo)?;
        let out = with(&mut sent)?;
        sent.keep(computer, repo)?;
        Ok(out)
    }

    /// Write it now. Only what [`Sent::change`] gave may call this: it holds the lock.
    pub fn keep(&mut self, computer: &Computer, repo: &str) -> Result<()> {
        let sent = self;
        let over = sent.teams.len().saturating_sub(KEPT);
        sent.teams.drain(..over);
        let over = sent.started.len().saturating_sub(KEPT);
        sent.started.drain(..over);
        let text = serde_json::to_string(sent).map_err(|error| Fault::new(format!("the teams of the supervisor: {error}")))?;
        files::write_whole(&path(computer, repo, "teams.json"), &format!("{text}\n"))
    }

    pub fn team(&mut self, id: u64) -> Option<&mut Team> {
        self.teams.iter_mut().find(|team| team.id == id)
    }
}

fn path(computer: &Computer, repo: &str, ending: &str) -> PathBuf {
    computer.state.join("supervisor").join(format!("{repo}.{ending}"))
}

impl Watch {
    /// The present one, or the last one. None when it never was on.
    pub fn of(computer: &Computer, repo: &str) -> Result<Option<Watch>> {
        Watch::read(&Watch::file(computer, repo))
    }

    /// Where it is kept.
    pub fn file(computer: &Computer, repo: &str) -> PathBuf {
        path(computer, repo, "json")
    }

    fn read(file: &Path) -> Result<Option<Watch>> {
        let Some(text) = files::text(file)? else { return Ok(None) };
        serde_json::from_str(&text).map(Some).map_err(|error| Fault::at(file, format!("is damaged: {error}")))
    }

    pub fn keep(&self, computer: &Computer, repo: &str) -> Result<()> {
        self.write(&Watch::file(computer, repo))
    }

    fn write(&self, file: &Path) -> Result<()> {
        let text = serde_json::to_string(self).map_err(|error| Fault::new(format!("the note of the supervisor: {error}")))?;
        files::write_whole(file, &format!("{text}\n"))
    }

    /// Switch it on until `ends`. What the time before noted is over.
    pub fn begin(computer: &Computer, repo: &str, started: i64, ends: i64) -> Result<Watch> {
        files::remove(&path(computer, repo, "off"))?;
        let watch =
            Watch { started, ends, ended: None, notes: Vec::new(), report: None, seen: String::new(), acts: Vec::new(), stopped: None };
        watch.keep(computer, repo)?;
        Ok(watch)
    }

    /// Note that the present time is over, as of `now`.
    pub fn over(file: &Path, now: i64) -> Result<()> {
        let Some(mut watch) = Watch::read(file)? else { return Ok(()) };
        watch.ended.get_or_insert(now);
        watch.write(file)
    }

    /// What GitHub had a say in, when it looked last. Null before the first look.
    pub fn seen_board(&self) -> serde_json::Value {
        let mut seen: serde_json::Value = serde_json::from_str(&self.seen).unwrap_or_default();
        seen.get_mut("board").map(serde_json::Value::take).unwrap_or_default()
    }

    /// Count one act at `now`. False when the hour before it had all that it may: nothing is counted then.
    pub fn act(&mut self, now: i64) -> bool {
        self.acts.retain(|at| now - at < 3600);
        let fits = self.acts.len() < ACTS_AN_HOUR;
        if fits {
            self.acts.push(now);
        }
        fits
    }

    pub fn note(&mut self, text: &str) -> Result<()> {
        if text.trim().is_empty() || text.chars().count() > NOTE {
            return fail(format!("a note has 1 to {NOTE} signs"));
        }
        self.notes.push(text.trim().into());
        let over = self.notes.len().saturating_sub(NOTES);
        self.notes.drain(..over);
        Ok(())
    }
}

/// The lock of this computer that the program holds while it runs the supervisor.
pub fn lock_name(repo: &str) -> String {
    format!("supervisor-{repo}.lock")
}

/// Whether its program runs. It can go on for a short while after `off`. A computer that was restarted has none.
pub fn is_running(computer: &Computer, repo: &str) -> bool {
    matches!(files::lock(computer, &lock_name(repo), false), Ok(None))
}

/// Whether it is on: the program runs, and nobody switched it off.
pub fn is_on(computer: &Computer, repo: &str) -> bool {
    !is_off(computer, repo) && is_running(computer, repo)
}

/// The wish to end it, while it is there.
pub fn off_file(computer: &Computer, repo: &str) -> PathBuf {
    path(computer, repo, "off")
}

/// Whether the person switched it off.
pub fn is_off(computer: &Computer, repo: &str) -> bool {
    off_file(computer, repo).exists()
}

pub fn switch_off(computer: &Computer, repo: &str) -> Result<()> {
    files::write_whole(&path(computer, repo, "off"), "off\n")
}

/// The id under which its runs are kept.
pub fn id(repo: &str) -> String {
    format!("{repo}-supervisor")
}
