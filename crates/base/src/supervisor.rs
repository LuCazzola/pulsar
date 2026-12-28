//! What the runner keeps of the supervisor of a repository, in the state folder, where no session writes.
//!
//! A supervisor is on for some hours. The note has its end, what it noted and what it reported. The wish to end it early
//! is a file of its own: the command that writes it is another process than the one that serves the session.
use std::path::{Path, PathBuf};

use jiff::{Timestamp, Zoned};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Computer, Fault, Result, Routine, fail, files, routines, runs};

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

/// What one time cost, from the records of its sessions.
#[derive(Debug, Clone, PartialEq)]
pub struct Spent {
    /// How long it was on. None when nobody noted when it ended.
    pub hours: Option<f64>,
    /// The sum of what its sessions told. None when none told a cost, and one or more should have.
    pub usd: Option<f64>,
    /// When each session started that told no cost.
    pub silent: Vec<String>,
}

/// The most sessions with no cost that the sentence names.
const NAMED: usize = 3;

impl Spent {
    /// What the sum is, when it is all of it.
    pub fn whole(&self) -> Option<f64> {
        self.usd.filter(|_| self.silent.is_empty())
    }

    /// In words, as the message, `pulsar status` and the page give it. A cost that nobody told is never a 0.
    pub fn sentence(&self) -> String {
        let on = match self.hours {
            Some(hours) if hours < 1.0 => format!("On for {:.0} minutes.", hours * 60.0),
            Some(hours) => format!("On for {hours:.1} hours."),
            None => "How long it was on is not known.".into(),
        };
        let least = if self.silent.is_empty() { "" } else { "at least " };
        let cost = match (self.usd, self.hours.filter(|hours| *hours > 0.0)) {
            (Some(usd), Some(hours)) => format!("Cost: {least}${usd:.2}, {least}${:.2} for each hour.", usd / hours),
            (Some(usd), None) => format!("Cost: {least}${usd:.2}."),
            (None, _) => "Cost: not known.".into(),
        };
        if self.silent.is_empty() {
            return format!("{on} {cost}");
        }
        let count = self.silent.len();
        let which = if count == 1 { "session told no cost: the one" } else { "sessions told no cost: those" };
        let named = self.silent.iter().take(NAMED).map(String::as_str).collect::<Vec<_>>().join(", ");
        let more = if count > NAMED { format!(" and {} more", count - NAMED) } else { String::new() };
        format!("{on} {cost} {count} {which} of {named}{more}.")
    }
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
    /// When the person took it back, which closed the issue.
    #[serde(default)]
    pub back: Option<i64>,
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
const KEPT_TEAMS: usize = 40;

/// A team that a supervisor sent to a task.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Team {
    pub id: u64,
    /// 0 for a team that was sent to a goal.
    pub task: u64,
    /// The number of the milestone of a team that was sent to a goal, else 0.
    #[serde(default)]
    pub goal: u64,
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
    /// When the supervisor called it back, and when the person did.
    #[serde(default)]
    pub called: Option<i64>,
    #[serde(default)]
    pub back: Option<i64>,
    /// The one line of its end, with what it cost.
    #[serde(default)]
    pub ended: Option<String>,
}

impl Team {
    /// The routine of its run, while that goes on. Another run under the same id is none of the supervisor's. A run that
    /// died is noted here as ended from outside, as at each other look.
    pub fn running(&self, computer: &Computer) -> Result<Option<Routine>> {
        run_since(computer, &self.run, &self.since)
    }

    /// It has not said yet that it runs, and it still can.
    fn starting(&self) -> bool {
        self.ended.is_none() && self.run.is_empty() && Timestamp::now().as_second().saturating_sub(self.sent) < STARTS_WITHIN
    }

    /// No run of it ever began, and none will count any more.
    pub fn never_started(&self) -> bool {
        self.run.is_empty() && !self.starting()
    }

    /// What it was sent to, as a person reads it.
    pub fn target(&self) -> String {
        if self.goal > 0 { format!("goal #{}", self.goal) } else { format!("#{}", self.task) }
    }

    /// Whether it still counts: it starts, or its run goes on.
    pub fn goes(&self, computer: &Computer) -> Result<bool> {
        Ok(self.ended.is_none() && (self.starting() || self.running(computer)?.is_some()))
    }

    /// Its one line in the report: its task, why it was sent, and its end with the cost. A team that left no end says so.
    pub fn line(&self, computer: &Computer) -> Result<String> {
        let end = match &self.ended {
            Some(end) => end.as_str(),
            None if self.goes(computer)? => "it goes on",
            None if self.run.is_empty() => "it never started: `pulsar logs` says why",
            None => "it stopped with no report: `pulsar logs` says why",
        };
        Ok(format!("team {} for {}: {} (done when: {}). {end}", self.id, self.target(), self.why, self.done))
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
        let over = sent.teams.len().saturating_sub(KEPT_TEAMS);
        sent.teams.drain(..over);
        let over = sent.started.len().saturating_sub(KEPT_TEAMS);
        sent.started.drain(..over);
        let text = serde_json::to_string(sent).map_err(|error| Fault::new(format!("the teams of the supervisor: {error}")))?;
        files::write_whole(&path(computer, repo, "teams.json"), &format!("{text}\n"))
    }

    pub fn team(&mut self, id: u64) -> Option<&mut Team> {
        self.teams.iter_mut().find(|team| team.id == id)
    }
}

/// One task that the supervisor made wait for another. The wait on GitHub is a `Blocked by` line under the agents' login,
/// which any session could write. Only this record makes it the supervisor's order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ordered {
    /// The task that waits.
    pub task: u64,
    pub first: u64,
    pub why: String,
    pub at: i64,
    /// It waited for `first` before the order, so an undo leaves that wait.
    #[serde(default)]
    pub waited: bool,
    /// When the person took it back.
    #[serde(default)]
    pub back: Option<i64>,
    /// When one of the two tasks was closed, so that it ended by itself.
    #[serde(default)]
    pub closed: Option<i64>,
}

impl Ordered {
    pub fn holds(&self) -> bool {
        self.back.is_none() && self.closed.is_none()
    }
}

/// One squad that the supervisor started again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    pub id: u64,
    /// The id of the squad's routine.
    pub run: String,
    pub squad: String,
    /// The reason that was gone.
    pub why: String,
    pub at: i64,
    /// When the run that this start began says that it runs: the [`crate::runs::time`] in its note. Empty until then.
    #[serde(default)]
    pub since: String,
    #[serde(default)]
    pub back: Option<i64>,
}

/// How many of each are kept: the last ones. One that holds is never dropped.
const KEPT_ACTS: usize = 100;

/// What the runner keeps of the orders and the starts of supervisors, for the person's list. No session writes it.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Acted {
    #[serde(default)]
    pub orders: Vec<Ordered>,
    #[serde(default)]
    pub starts: Vec<Started>,
}

impl Started {
    /// The routine of its run, while that goes on. A run that somebody else starts has another beginning.
    pub fn running(&self, computer: &Computer) -> Result<Option<Routine>> {
        run_since(computer, &self.run, &self.since)
    }

    /// Its run has not said yet that it runs, and it still can.
    pub fn starting(&self) -> bool {
        self.since.is_empty() && self.back.is_none() && Timestamp::now().as_second().saturating_sub(self.at) < STARTS_WITHIN
    }
}

/// The routine `id`, while the run of it that began at `since` goes on.
fn run_since(computer: &Computer, id: &str, since: &str) -> Result<Option<Routine>> {
    let Ok(routine) = routines::load(computer, id) else { return Ok(None) };
    let began = runs::active(computer, &routine)?.and_then(|note| runs::began(&note));
    let same = runs::noted_since(computer, id).is_some_and(|noted| noted == since);
    Ok((began.is_some() && same).then_some(routine))
}

impl Acted {
    pub fn of(computer: &Computer, repo: &str) -> Result<Acted> {
        let file = path(computer, repo, "acts.json");
        let Some(text) = files::text(&file)? else { return Ok(Acted::default()) };
        serde_json::from_str(&text).map_err(|error| Fault::at(&file, format!("is damaged: {error}")))
    }

    /// Read, change and write it, while no other process does.
    pub fn change<T>(computer: &Computer, repo: &str, with: impl FnOnce(&mut Acted) -> Result<T>) -> Result<T> {
        let _alone = files::lock(computer, &format!("supervisor-acts-{repo}.lock"), true)?;
        let mut acted = Acted::of(computer, repo)?;
        let out = with(&mut acted)?;
        let mut over = acted.orders.len().saturating_sub(KEPT_ACTS);
        acted.orders.retain(|one| {
            let drop = over > 0 && !one.holds();
            over -= usize::from(drop);
            !drop
        });
        acted.starts.drain(..acted.starts.len().saturating_sub(KEPT_ACTS));
        let text = serde_json::to_string(&acted).map_err(|error| Fault::new(format!("the acts of the supervisor: {error}")))?;
        files::write_whole(&path(computer, repo, "acts.json"), &format!("{text}\n"))?;
        Ok(out)
    }

    /// The tasks that an order which holds puts before this one.
    pub fn before(&self, task: u64) -> Vec<u64> {
        self.orders.iter().filter(|one| one.task == task && one.holds()).map(|one| one.first).collect()
    }

    /// The tasks that an order put before this one and the person did not take back, also when it has ended: what it gave
    /// back when the wait ends.
    pub fn given(&self, task: u64) -> Vec<u64> {
        self.orders.iter().filter(|one| one.task == task && one.back.is_none()).map(|one| one.first).collect()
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

    /// The one before the present one, which a new time does not take away: its report may not have gone yet.
    pub fn before(computer: &Computer, repo: &str) -> Result<Option<Watch>> {
        Watch::read(&path(computer, repo, "before.json"))
    }

    /// The records of the sessions of this time: each folder with when it started. `next` is when the time after it began.
    pub fn sessions(&self, computer: &Computer, repo: &str, next: Option<i64>) -> Vec<(Zoned, PathBuf)> {
        let started = |folder: PathBuf| {
            let noted = runs::record(&folder).ok().flatten().and_then(|record| runs::moment(record.text("started")));
            let started = noted.or_else(|| runs::start_of(folder.file_name()?.to_str()?))?;
            let second = started.timestamp().as_second();
            (second >= self.started && next.is_none_or(|next| second < next)).then_some((started, folder))
        };
        runs::of(computer, &id(repo)).into_iter().filter_map(started).collect()
    }

    /// What it cost. `now` is given while it runs.
    pub fn spent(&self, computer: &Computer, repo: &str, next: Option<i64>, now: Option<i64>) -> Spent {
        let hours = now.or(self.ended).map(|end| (end - self.started).max(0) as f64 / 3600.0);
        let (mut usd, mut silent) = (None, Vec::new());
        for (started, folder) in self.sessions(computer, repo, next) {
            let record = runs::record(&folder).ok().flatten();
            match record.as_ref().and_then(|record| record.table().get("cost_usd").and_then(Value::as_f64)) {
                Some(cost) => usd = Some(usd.unwrap_or(0.0) + cost),
                None if record.as_ref().is_some_and(|record| runs::NEVER_BEGAN.contains(&record.text("outcome"))) => {}
                None => silent.push(started.strftime("%Y-%m-%d %H:%M").to_string()),
            }
        }
        let usd = usd.or_else(|| silent.is_empty().then_some(0.0));
        Spent { hours, usd, silent }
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
        if let Some(last) = files::text(&Watch::file(computer, repo))? {
            files::write_whole(&path(computer, repo, "before.json"), &last)?;
        }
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

/// The most signs of an advice, which can hold a change as a text.
pub const ADVICE: usize = 2000;
/// The most signs of a reply to a message of the person.
pub const REPLY: usize = 600;
/// How many advices and messages are kept: the last ones.
const KEPT: usize = 200;

/// What it advised under one question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advice {
    pub task: u64,
    /// The sum of the words of the question that it advised on. New words take new advice.
    pub sum: String,
    pub text: String,
    /// When, as GitHub writes a time.
    pub when: String,
    /// A random word that the comment holds too, noted before it is posted: a cut finds the comment by it.
    pub id: String,
    /// GitHub's id of the comment, to take the words away there. None until the runner heard it.
    pub comment: Option<u64>,
    /// The person took it back. It stays here, so that the question gets no second advice.
    #[serde(default)]
    pub back: bool,
}

/// What the person wrote to it, and what it replied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: u64,
    pub text: String,
    pub when: String,
    #[serde(default)]
    pub reply: Option<String>,
}

/// What it said to the person and heard from them. It stays over the times for which it is switched on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    #[serde(default)]
    pub advice: Vec<Advice>,
    #[serde(default)]
    pub messages: Vec<Message>,
}

impl Said {
    pub fn of(computer: &Computer, repo: &str) -> Result<Said> {
        let file = path(computer, repo, "said.json");
        let Some(text) = files::text(&file)? else { return Ok(Said::default()) };
        serde_json::from_str(&text).map_err(|error| Fault::at(&file, format!("is damaged: {error}")))
    }

    /// Read it, work on it and keep it, with nobody else at it: the runner of the supervisor and the page's requests are
    /// two programs.
    pub fn change<T>(computer: &Computer, repo: &str, work: impl FnOnce(&mut Said) -> Result<T>) -> Result<T> {
        let _alone = files::lock(computer, &format!("supervisor-said-{repo}.lock"), true)?;
        let mut said = Said::of(computer, repo)?;
        let done = work(&mut said)?;
        said.keep(computer, repo)?;
        Ok(done)
    }

    /// Write it now. Only for work inside `change`, which has to keep something before it goes on: it holds the lock.
    pub fn keep(&mut self, computer: &Computer, repo: &str) -> Result<()> {
        self.advice.drain(..self.advice.len().saturating_sub(KEPT));
        self.messages.drain(..self.messages.len().saturating_sub(KEPT));
        let text = serde_json::to_string(self).map_err(|error| Fault::new(format!("what the supervisor said: {error}")))?;
        files::write_whole(&path(computer, repo, "said.json"), &format!("{text}\n"))
    }

    /// The advice on these words of the question of a task, taken back or not.
    pub fn advice_on(&self, task: u64, sum: &str) -> Option<&Advice> {
        self.advice.iter().find(|one| one.task == task && one.sum == sum)
    }

    /// The messages of the person that have no reply yet.
    pub fn unanswered(&self) -> impl Iterator<Item = &Message> {
        self.messages.iter().filter(|one| one.reply.is_none())
    }

    /// Keep a message of the person, under the next number.
    pub fn tell(&mut self, text: &str, when: String) -> Result<u64> {
        if self.unanswered().count() >= 10 {
            return fail("10 messages wait for a reply already: wait for one");
        }
        let id = self.messages.last().map_or(0, |last| last.id) + 1;
        self.messages.push(Message { id, text: text.into(), when, reply: None });
        Ok(id)
    }

    /// Answer a message once.
    pub fn reply(&mut self, id: u64, text: &str) -> Result<()> {
        let Some(message) = self.messages.iter_mut().find(|one| one.id == id) else {
            return fail(format!("there is no message {id} of the person: `pulsar supervise look` lists those that wait"));
        };
        if message.reply.is_some() {
            return fail(format!("message {id} has its reply already"));
        }
        message.reply = Some(text.into());
        Ok(())
    }
}

/// Whether a text holds a sign that a person does not see, or that turns the direction of the words around it.
pub fn has_unseen_signs(text: &str) -> bool {
    text.chars().any(|sign| {
        (sign.is_control() && sign != '\n' && sign != '\t')
            || matches!(sign,
                '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
                | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
    })
}

/// The lock of this computer that the program holds while it runs the supervisor.
pub fn lock_name(repo: &str) -> String {
    format!("supervisor-{repo}.lock")
}

/// Why no new time starts while the last one, switched off, still ends.
pub fn still_ending(repo: &str) -> String {
    format!("the supervisor of {repo} still ends its last time, so nothing started: try again in 2 minutes at most")
}

/// Whether its program runs. It can go on for a short while after `off`. A computer that was restarted has none.
pub fn is_running(computer: &Computer, repo: &str) -> bool {
    matches!(files::lock(computer, &lock_name(repo), false), Ok(None))
}

/// Whether its program runs, together with what `read` finds in its notes. A program notes its end before it gives its
/// lock back. So it is asked before the notes are read: "no program" then means that they have the end, unless it was
/// killed. It is asked once more after that, so that a time which began meanwhile counts as running.
pub fn seen<T>(computer: &Computer, repo: &str, read: impl FnOnce() -> T) -> (bool, T) {
    let before = is_running(computer, repo);
    let read = read();
    (before || is_running(computer, repo), read)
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

/// Why the last start ran no session, until the next start.
pub fn failed(computer: &Computer, repo: &str) -> Option<String> {
    files::text(&path(computer, repo, "failed")).ok().flatten().map(|why| why.trim().to_string())
}

/// Keep why a start ran no session: one that was started apart has no terminal to tell it to. None clears it.
pub fn set_failed(computer: &Computer, repo: &str, why: Option<&str>) -> Result<()> {
    let file = path(computer, repo, "failed");
    match why {
        Some(why) => files::write_whole(&file, &format!("{why}\n")),
        None => files::remove(&file),
    }
}

/// The id under which its runs are kept.
pub fn id(repo: &str) -> String {
    format!("{repo}-supervisor")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_time_keeps_the_one_before_it() {
        let home = tempfile::tempdir().expect("a folder");
        let folder = home.path();
        let timer = crate::systemd::Systemd { units: folder.join("units"), live: false };
        let computer = Computer::at(folder, folder.join("state"), folder.join("config"), timer, Vec::new());
        assert_eq!(Watch::before(&computer, "demo").expect("none"), None);
        let first = Watch::begin(&computer, "demo", 100, 200).expect("on");
        let second = Watch::begin(&computer, "demo", 300, 400).expect("on");
        assert_eq!(Watch::before(&computer, "demo").expect("read"), Some(first));
        assert_eq!(Watch::of(&computer, "demo").expect("read"), Some(second));
    }

    #[test]
    fn a_cost_that_nobody_told_is_no_zero() {
        let spent = |usd, silent: &[&str]| Spent { hours: Some(2.0), usd, silent: silent.iter().map(|one| (*one).into()).collect() };
        assert_eq!(spent(Some(0.0), &[]).sentence(), "On for 2.0 hours. Cost: $0.00, $0.00 for each hour.");
        let none = spent(None, &["a", "b", "c", "d"]);
        assert_eq!(none.sentence(), "On for 2.0 hours. Cost: not known. 4 sessions told no cost: those of a, b, c and 1 more.");
        assert_eq!((none.whole(), spent(Some(1.0), &["a"]).whole()), (None, None));
    }
}
