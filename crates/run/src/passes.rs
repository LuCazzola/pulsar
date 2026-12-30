//! `pulsar run`: the agents of a constellation in their order, one after the other, or one agent alone.
use std::collections::{BTreeSet, VecDeque};
use std::fmt;
use std::fs::File;
use std::time::Duration;

use base::lines::Line;
use base::repository::Clone;
use base::runs::{self, After, Alone, AtWork, Ended, How, Note, Outcome, Way};
use base::supervisor::Acted;
use base::text::plain_line;
use base::{Computer, Fault, Result, Routine, consent, copies, files, limit, pause, routines, sync, tables, trouble};
use desk::watch::{self, Look, NoAlarm};
use desk::{Hands, Locks, Moment, Name};
use github::data::Pull;
use github::milestones::{Only, Preference};
use github::order;
use github::reviews::{Checks, review_of};
use github::unblock::Frees;
use github::{Gh, Policy};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, Zoned};
use serde_json::json;
use session::agent;

use crate::look::Wake;
use crate::one::{self, Looked, Start};
use crate::restless::teams;
use crate::spend::{Budget, Ledger};
use crate::{after, look, preflight, stop, waiting};

/// Between two looks whether an agent is free.
const TURN: Duration = Duration::from_secs(5);
/// How many signs of a report's first line a person sees.
const LINE: usize = 80;
/// How many days the control page shows that an agent did not start.
const NOTE_DAYS: i64 = 3;
/// A session that starts with less time left than this has no time to do anything.
pub(crate) const LEAST: SignedDuration = SignedDuration::from_mins(10);

/// Until when no session of the repository's account starts, after one of them reached the usage limit.
pub(crate) fn held(computer: &Computer, step: &Routine) -> Result<Option<Timestamp>> {
    limit::until(computer, &agent::named(step.text("harness"))?.account(computer, step.repo())?)
}

/// An end by a time of day lasts no longer than this after its start, also when the clock on the wall goes back. One that
/// was farther ahead lasts no longer than it was.
const A_DAY: SignedDuration = SignedDuration::from_hours(24);

/// When a run ends. It is counted on the clock since the start of the computer: its sleep counts there, and nobody can move
/// it. A length, such as `--hours 8`, is that count alone. A time of day, such as "until 8:00", is over as soon as the clock
/// on the wall says so, and at the latest when the count is.
#[derive(Debug, Clone)]
pub(crate) struct Deadline {
    /// What the clock on the wall was to show at the end, when the run was given its time.
    end: Timestamp,
    by_the_wall: bool,
    /// Which start of the computer [`Deadline::until`] counts from.
    start: String,
    /// The end of the count, in seconds since that start.
    until: f64,
}

impl Deadline {
    /// `time` from now. None when this computer cannot count so far.
    pub(crate) fn length(time: SignedDuration, now: &Moment, wall: Timestamp) -> Option<Deadline> {
        let end = wall.checked_add(time).ok()?;
        Some(Deadline { end, by_the_wall: false, start: now.start.clone(), until: now.running + time.as_secs_f64() })
    }

    /// Until the clock on the wall shows `end`.
    pub(crate) fn at(end: Timestamp, now: &Moment, wall: Timestamp) -> Deadline {
        let most = end.duration_since(wall).max(A_DAY);
        Deadline { end, by_the_wall: true, start: now.start.clone(), until: now.running + most.as_secs_f64() }
    }

    /// What the program before an update noted for the run that goes on. After a restart of the computer the count of the old
    /// start says nothing, so it takes the smaller of what was left then and what the clock on the wall says.
    pub(crate) fn noted(note: &base::Table, now: &Moment, wall: Timestamp) -> Option<Deadline> {
        let number = |key: &str| note.get(key).and_then(serde_json::Value::as_f64);
        let end = Timestamp::from_second(note.get("end")?.as_i64()?).ok()?;
        let start = tables::text(note, "start");
        let until = if start == now.start {
            number("until")?
        } else {
            now.running + number("left")?.min(end.duration_since(wall).as_secs_f64()).max(0.0)
        };
        let by_the_wall = note.get("by_the_wall")?.as_bool()?;
        Some(Deadline { end, by_the_wall, start: now.start.clone(), until })
    }

    /// Its form for [`Deadline::noted`].
    pub(crate) fn note(&self, now: &Moment, wall: Timestamp) -> serde_json::Value {
        json!({"end": self.end.as_second(), "by_the_wall": self.by_the_wall, "start": self.start, "until": self.until,
               "left": self.left_at(now, wall).as_secs_f64()})
    }

    fn left_at(&self, now: &Moment, wall: Timestamp) -> SignedDuration {
        let counted = SignedDuration::try_from_secs_f64(self.until - now.running).unwrap_or_default();
        let left = if self.by_the_wall { counted.min(self.end.duration_since(wall)) } else { counted };
        left.max(SignedDuration::ZERO)
    }

    /// How much time is left, at least none.
    pub(crate) fn left(&self) -> Result<SignedDuration> {
        Ok(self.left_at(&Moment::now()?, Timestamp::now()))
    }

    /// The time of day at which it ends, as the clock on the wall shows it now. A person reads this.
    pub(crate) fn shown(&self) -> Result<Zoned> {
        Ok(self.shown_at(&Moment::now()?, Timestamp::now()).to_zoned(TimeZone::system()))
    }

    fn shown_at(&self, now: &Moment, wall: Timestamp) -> Timestamp {
        let left = self.left_at(now, wall);
        let by_now = wall.checked_add(left).unwrap_or(self.end);
        // The two clocks are never read at the very same time, so a small difference is no jump.
        if left.is_zero() || by_now.duration_since(self.end).abs() < SignedDuration::from_secs(2) { self.end } else { by_now }
    }

    /// The time that it was set to, as a time of day. The program that goes on with the run is told this.
    pub(crate) fn set_to(&self) -> Zoned {
        self.end.to_zoned(TimeZone::system())
    }
}

/// Why no session may start at this moment: too little time is left until the deadline, or its account waits. It is asked before
/// the working copy is made, and again right before the session, because the setup command in between can take minutes.
pub(crate) fn held_back(computer: &Computer, step: &Routine, deadline: Option<&Deadline>) -> Result<Option<Over>> {
    if let Some(deadline) = deadline
        && deadline.left()? < LEAST
    {
        return Ok(Some(Over::Short));
    }
    Ok(held(computer, step)?.map(Over::Limited))
}

/// The one run of a constellation on this computer, as long as this is there. With it goes the note of who works, and what the
/// person wished for the run.
pub(crate) struct Running<'a> {
    computer: &'a Computer,
    id: String,
    _lock: File,
}

impl Running<'_> {
    /// None when the constellation runs already, and `wait` is off.
    pub(crate) fn begin<'a>(computer: &'a Computer, id: &str, wait: bool) -> Result<Option<Running<'a>>> {
        let lock = files::lock(computer, &format!("{id}.lock"), wait)?;
        Ok(lock.map(|lock| Running::holding(computer, id, lock)))
    }

    /// The run of the constellation whose lock the caller holds.
    pub(crate) fn holding<'a>(computer: &'a Computer, id: &str, lock: File) -> Running<'a> {
        Running { computer, id: id.into(), _lock: lock }
    }

    /// The end of a run, with its reason when no pass recorded one. The page shows it once the constellation is free, so that it
    /// does not show it at work.
    pub(crate) fn end(self, repo: &str, stop: Option<(String, Outcome)>) -> Result<()> {
        let computer = self.computer;
        if let Some((why, outcome)) = stop {
            runs::write_stop(computer, &self.id, &[why], outcome)?; // not silent, also when the disk is full
        }
        drop(self);
        preflight::show_on_the_page(computer, repo);
        Ok(())
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let _ = stop::forget(self.computer, &self.id); // the next start does it again
        if !std::thread::panicking() {
            let _ = runs::remove_note(self.computer, &self.id); // one that stays is told as a run that died
        }
    }
}

/// What a timer starts, with the id of a constellation or of an agent. Returns whether it went well.
pub fn run(computer: &Computer, id: &str, again: Option<u64>) -> Result<bool> {
    let routine = routines::load(computer, id)?;
    let routine = match fresh(computer, &routine) {
        Ok(Some(routine)) => routine,
        Ok(None) => {
            computer.tell(format!("{id}: removed, its file is gone from the default branch"));
            return Ok(true);
        }
        Err(fault) => {
            preflight::refuse(computer, &routine, &[fault.to_string()])?;
            return Ok(false);
        }
    };
    if routine.constellation().is_none() {
        // A session decides one pull request. With a timer, the next one starts at once while others wait: else they would wait
        // for the next time of the timer. By hand it is the one session that the person asked for.
        let timer = !routine.text("schedule").is_empty();
        let mut reviews = Reviews::default();
        let how = loop {
            let preference = reviews.told(&Preference::default());
            let start = Start { routine: &routine, of: None, preference: &preference, deadline: None, asked_for: None };
            let (how, _, looked) = alone_that_decides(computer, &start)?;
            if !timer || !goes_to_another(computer, &routine, how, looked, &mut reviews) {
                break how;
            }
        };
        computer.tell(format!("{id}: {how}"));
        return Ok(matches!(how, How::Success | How::Paused | How::Blocked));
    }
    let Some(running) = Running::begin(computer, id, false)? else {
        computer.tell(format!("{id}: skipped, this constellation is already running"));
        if let Some(number) = again {
            teams::again(computer, routine.repo(), number, None)?;
        }
        return Ok(true);
    };
    stop::forget(computer, id)?;
    // It names this run, also for the take-back of a start of the supervisor. After `forget`: a stop that comes now stays.
    let since = runs::time(&Zoned::now());
    let repo = routine.repo().to_string();
    if let Some(number) = again {
        // The note first: once the record has `since`, a take-back finds this run by its note.
        between(computer, &routine, 1, runs_of(&routine), &since)?;
        if !teams::again(computer, &repo, number, Some(&since))? {
            computer.tell(format!("{id}: nothing ran, because you took this start of the supervisor back"));
            running.end(&repo, None)?;
            return Ok(true);
        }
    }
    if !preflight::may_start(computer, &routine)? {
        running.end(&repo, None)?;
        return Ok(false);
    }
    let ran = in_a_row(computer, routine, &since);
    // The start is over while the lock is still held: a run that begins in the same second has the same `since`.
    if let Some(number) = again {
        teams::again(computer, &repo, number, None)?;
    }
    let well = match ran {
        Ok(well) => {
            running.end(&repo, None)?;
            well
        }
        Err(fault) => {
            running.end(&repo, Some((fault.first_line().to_string(), Outcome::Error)))?;
            computer.warn(format!("stopped: {fault}"));
            false
        }
    };
    computer.tell(format!("{id}: {}", if well { "success" } else { "error" }));
    Ok(well)
}

/// The routine as it is after a sync. None when the sync removed it. A sync that fails stops the run: an agent must not start
/// from old files.
pub(crate) fn fresh(computer: &Computer, routine: &Routine) -> Result<Option<Routine>> {
    let synced = computer.hushed(|| sync::repository(computer, routine.repo(), routine.text("url")));
    synced.map_err(|fault| Fault::new(format!("sync failed, nothing ran: {fault}")))?;
    if routines::path_of(computer, routine.id()).exists() { routines::load(computer, routine.id()).map(Some) } else { Ok(None) }
}

/// One agent that no constellation started: how its session ended, and the start of its report or why there was none.
pub(crate) fn alone(computer: &Computer, start: &Start) -> Result<(How, String)> {
    alone_that_decides(computer, start).map(|(how, summary, _)| (how, summary))
}

/// The same, with what a review session looked at.
fn alone_that_decides(computer: &Computer, start: &Start) -> Result<(How, String, Looked)> {
    let routine = start.routine;
    if start.is_paused(computer) {
        return Ok((How::Paused, String::new(), Looked::default()));
    }
    let (mut problems, key) = (preflight::problems(computer, routine), format!("start-{}", routine.id()));
    let (mut spent, mut waits) = (None, None);
    if problems.is_empty() {
        match held(computer, routine) {
            Ok(until) => waits = until,
            Err(fault) => problems.push(fault.to_string()),
        }
        let budget = Clone::open(computer, routine.repo(), routine.text("url")).and_then(|clone| budget(computer, &clone));
        match budget {
            Ok(budget) => spent = budget.allows(&Ledger::of(computer, routine.repo()), None).err(),
            Err(fault) => problems.push(fault.to_string()),
        }
    }
    if !problems.is_empty() {
        let why = problems.join("; ");
        let said = format!("The {} did not start: {why}", routine.agent().unwrap_or(routine.id()));
        trouble::note(computer, routine.repo(), &key, &said, Some(NOTE_DAYS))?;
        preflight::refuse(computer, routine, &problems)?;
        return Ok((How::PreflightFailed, why, Looked::default()));
    }
    trouble::note(computer, routine.repo(), &key, "", None)?;
    if let Some(spent) = spent {
        preflight::refuse_as(computer, routine, &[spent.to_string()], Outcome::Budget)?;
        return Ok((How::Budget, spent.to_string(), Looked::default()));
    }
    if let Some(until) = waits {
        let why = Over::Limited(until).to_string();
        preflight::refuse(computer, routine, std::slice::from_ref(&why))?;
        return Ok((How::PreflightFailed, why, Looked::default()));
    }
    let (session, _, looked) = one::session(computer, start)?;
    if let Look::Broken(why) = watch::look(computer, routine.repo(), routine.text("url"))? {
        return Ok((How::Error, why, Looked::default()));
    }
    Ok((session.how, session.summary, looked))
}

/// `[budget]` of the settings that this computer accepted.
fn budget(computer: &Computer, clone: &Clone) -> Result<Budget> {
    Budget::of(&consent::accepted_config(computer, clone)?)
}

fn runs_of(routine: &Routine) -> u32 {
    let runs = routine.0.get("runs").and_then(serde_json::Value::as_u64).and_then(|runs| u32::try_from(runs).ok());
    runs.unwrap_or(1).max(1)
}

/// `runs` in the constellation's file: that many runs follow one another at each start. One that fails, or finds nothing to do,
/// ends the row. The note of the run stays over all of them: the caller takes it away, and shows the end on the page.
fn in_a_row(computer: &Computer, mut routine: Routine, since: &str) -> Result<bool> {
    let of = runs_of(&routine);
    for run in 1..=of {
        if run > 1 {
            between(computer, &routine, run, of, since)?;
            match fresh(computer, &routine)? {
                Some(now) => routine = now,
                None => break,
            }
            // A stop can come while the sync runs.
            if stopped_after(computer, &routine, run - 1, of)? {
                break;
            }
        }
        let label = if of > 1 { format!("run {run} of {of} ") } else { String::new() };
        let preference = Preference::of(&routine.names("prefer"));
        let way = Way::Start { run, of, since: since.into() };
        let started = Zoned::now();
        let passed = Pass { computer, routine: &routine, started, way, label, preference, deadline: None, only: None }.run()?;
        if passed.failed {
            return Ok(false);
        }
        if !passed.worked || passed.over.is_some() || run == of {
            break;
        }
        if stopped_after(computer, &routine, run, of)? {
            break;
        }
    }
    Ok(true)
}

/// Whether a person's stop ends the row here, after `run`. It is recorded.
fn stopped_after(computer: &Computer, routine: &Routine, run: u32, of: u32) -> Result<bool> {
    let ends = stop::ends(computer, routine.id(), After::Round)?;
    if ends {
        let why = format!("{} after run {run} of {of}", Over::Stopped);
        runs::write_stop(computer, routine.id(), &[why], Outcome::Success)?;
    }
    Ok(ends)
}

/// Show that the run waits for its run number `run`: the constellation stays at work, so that a person can stop it.
fn between(computer: &Computer, routine: &Routine, run: u32, of: u32, since: &str) -> Result<()> {
    let held = Some(format!("run {run} of {of} starts in a moment"));
    let way = Way::Start { run, of, since: since.into() };
    let note = Note { started: runs::time(&Zoned::now()), way, held, at_work: None, waiting: None };
    runs::write_note(computer, routine.id(), &note)?;
    preflight::show_on_the_page(computer, routine.repo());
    Ok(())
}

/// Why no further session of a run may start, though nothing failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Over {
    Paused,
    Stopped,
    /// The supervisor that sent this team called it back.
    CalledBack,
    /// Its deadline came.
    Late,
    /// Less than [`LEAST`] is left until its deadline.
    Short,
    /// A session of the account reached the usage limit, which ends then.
    Limited(Timestamp),
    Budget(String),
}

impl Over {
    /// Who ends a run that takes a planned end.
    pub(crate) fn stopped(computer: &Computer, id: &str) -> Over {
        if runs::called_back(computer, id) { Over::CalledBack } else { Over::Stopped }
    }
}

/// As the record of the run says it.
impl fmt::Display for Over {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Over::Paused => to.write_str("the repository is paused"),
            Over::Stopped => to.write_str("stopped by the person"),
            Over::CalledBack => to.write_str("the supervisor called it back"),
            Over::Late => to.write_str("its time is over"),
            Over::Short => write!(to, "less than {} minutes of its time are left, so no session starts", LEAST.as_mins()),
            Over::Limited(until) => write!(to, "the usage limit of its account holds until {}", limit::words(*until)),
            Over::Budget(why) => write!(to, "budget: {why}"),
        }
    }
}

/// What came of one pass through a constellation.
#[derive(Debug, Default)]
pub(crate) struct Passed {
    /// A session did some work.
    pub worked: bool,
    pub failed: bool,
    /// The agents that could not work, each with its reason. Another try would not help them.
    pub blocked: Vec<String>,
    /// The lines of which a coder or reviewer found its work taken. Nobody looked at that work.
    pub unlooked: BTreeSet<String>,
    /// The changes that the person's order held when a reviewer was last due, as [`look::named`]. No reviewer looked at them.
    pub held: BTreeSet<String>,
    /// The changes that the person ordered while a reviewer worked, as [`look::named`], also when the order has ended since.
    /// The session may have been refused them, so a later reviewer of this pass does not make them seen.
    pub set_aside: BTreeSet<String>,
    /// A session of a coding agent started.
    pub started: bool,
    /// A planner's round ended well.
    pub planned: bool,
    /// An agent, also a planner, found its work taken.
    pub taken: bool,
    /// Set when the run ends with this pass. The record of the pass has it.
    pub over: Option<Over>,
}

/// What a pass did so far.
#[derive(Default)]
struct Log {
    passed: Passed,
    lines: Vec<String>,
    sessions: Vec<runs::Session>,
    reviews: Reviews,
}

/// What the review sessions of a pass, or of one start of a reviewer alone, have looked at.
#[derive(Default)]
struct Reviews {
    /// Their decisions.
    decided: BTreeSet<(u64, String)>,
    /// The pull requests that one of them read and did not decide, such as while its checks still run. Those that follow get the
    /// others. A new round looks at them again.
    left: BTreeSet<u64>,
}

impl Reviews {
    /// What the next session hears: what the person prefers, and what it leaves.
    fn told(&self, preference: &Preference) -> Preference {
        let mut told = preference.clone();
        if !self.left.is_empty() {
            let left: Vec<String> = self.left.iter().map(|number| format!("#{number}")).collect();
            let words = format!(
                "An earlier session of this run could not decide {}: leave it, and take the oldest of the others.",
                left.join(", ")
            );
            told.words = format!("{}\n\n{words}", told.words).trim().to_string();
        }
        told
    }
}

/// Agents that run after one another, and again in further rounds.
#[derive(Debug, Clone)]
pub(crate) struct Part {
    /// None for those before the lines, and for all agents of a constellation without lines.
    pub line: Option<Line>,
    pub steps: Vec<Routine>,
    again: Vec<Routine>,
}

/// The parts of a constellation, with all their agents.
pub(crate) fn parts(computer: &Computer, routine: &Routine) -> Result<Vec<Part>> {
    let steps = routines::members(computer, routine)?;
    let lines = routine.lines();
    if lines.is_empty() {
        let again = routine.names("loop");
        let again = steps.iter().filter(|step| again.iter().any(|name| Some(name.as_str()) == step.agent())).cloned().collect();
        return Ok(vec![Part { line: None, steps, again }]);
    }
    let members = routine.names("agents");
    let named = |names: &[String]| -> Result<Vec<Routine>> {
        let step = |name: &String| members.iter().position(|member| member == name).and_then(|at| steps.get(at)).cloned();
        let missing = |name: &String| Fault::new(format!("{name} is in a line, and not among the agents: `pulsar sync` writes them again"));
        names.iter().map(|name| step(name).ok_or_else(|| missing(name))).collect()
    };
    let mut parts = vec![Part { line: None, steps: named(&routine.names("first"))?, again: Vec::new() }];
    for line in lines {
        let mut steps = named(&line.agents)?;
        for step in &mut steps {
            step.0.insert("mark".into(), line.mark.clone().into());
        }
        let again = if steps.len() > 1 { steps.clone() } else { Vec::new() };
        parts.push(Part { line: Some(line), steps, again });
    }
    parts.retain(|part| !part.steps.is_empty());
    Ok(parts)
}

/// The parts with only the agents that `starts`, which also hears the line. A line without one stays, so that the record says so.
pub(crate) fn only(mut parts: Vec<Part>, starts: impl Fn(&Routine, Option<&Line>) -> bool) -> Vec<Part> {
    for part in &mut parts {
        let line = part.line.as_ref();
        part.steps.retain(|step| starts(step, line));
        part.again.retain(|step| starts(step, line));
    }
    parts
}

/// One pass through a constellation: each agent once, in order. Then those that go round again, while one of them finds work, up
/// to `max_rounds`. With lines, the `first` agents run once, and after them each line with a ready task in rounds of its own.
pub(crate) struct Pass<'a> {
    pub computer: &'a Computer,
    pub routine: &'a Routine,
    pub started: Zoned,
    pub way: Way,
    /// Before each line of the output.
    pub label: String,
    pub preference: Preference,
    pub deadline: Option<&'a Deadline>,
    /// For a waiting copy: the pass starts what its look found, and nothing else.
    pub only: Option<&'a Wake>,
}

impl Pass<'_> {
    pub fn run(&self) -> Result<Passed> {
        let (computer, routine) = (self.computer, self.routine);
        self.note(None)?;
        let clone = Clone::open(computer, routine.repo(), routine.text("url"))?;
        let budget = budget(computer, &clone)?;
        let (mut log, mut after_the_first) = (Log::default(), false);
        for part in self.parts()? {
            let waits = |line: &Line| self.only.is_none() && !waiting::has_work(computer, &clone, routine, line);
            if part.steps.is_empty() || part.line.as_ref().is_some_and(waits) {
                if let Some(line) = &part.line {
                    log.lines.push(format!("{}: nothing waits", line.name));
                    self.tell(&line.name, "nothing waits, so none of its agents starts", "");
                }
                continue;
            }
            // A round is all agents once: a stop after the round lets the line run that follows the `first` agents.
            let border = if after_the_first { After::Session } else { After::Round };
            if !self.rounds(&part, border, &budget, &mut log)? {
                break;
            }
            after_the_first = part.line.is_none();
        }
        // A pause that came before any session is no pass, so nothing follows it.
        if (log.passed.over != Some(Over::Paused) || !log.sessions.is_empty())
            && let Some(no_alarm) = self.look_back(&mut log)
        {
            for line in after::a_pass(computer, &clone, routine, no_alarm) {
                self.tell("merge", &line, "");
                log.lines.push(format!("merge: {line}"));
            }
        }
        self.record(&log)?;
        self.note(None)?;
        Ok(log.passed)
    }

    /// Who changed the default branch during the last session. The answer comes after the sessions, so a fault of the look is
    /// recorded with them. None after an alarm: then nothing follows the sessions.
    fn look_back(&self, log: &mut Log) -> Option<NoAlarm> {
        let (computer, routine) = (self.computer, self.routine);
        let (looked, no_alarm) = watch::look_after(computer, routine.repo(), routine.text("url"));
        match looked {
            Look::Clean => {}
            Look::Unknown(why) | Look::Blind(why) => log.lines.push(format!("watch: {why}")),
            Look::Broken(why) => {
                self.tell("watch", &why, "");
                log.lines.insert(0, format!("watch: {why}"));
                log.passed.failed = true;
            }
        }
        no_alarm
    }

    /// What a waiting copy starts is what its look decided. Else it is all agents, but that a copy skips its planner when this
    /// computer planned a short time ago.
    fn parts(&self) -> Result<Vec<Part>> {
        if let Some(wake) = self.only {
            return Ok(wake.parts.clone());
        }
        let lately = self.routine.copy().is_some() && look::planned_lately(self.computer, self.routine.repo());
        Ok(only(parts(self.computer, self.routine)?, |step, _| !(lately && step.text("can") == "plan")))
    }

    /// The rounds of one part. `border` is what ends before its first agent. Returns whether the pass goes on after it.
    fn rounds(&self, part: &Part, mut border: After, budget: &Budget, log: &mut Log) -> Result<bool> {
        let (computer, routine) = (self.computer, self.routine);
        let most = routine.0.get("max_rounds").and_then(serde_json::Value::as_u64).unwrap_or(1);
        let mut steps = &part.steps;
        for round in 1.. {
            log.reviews.left.clear();
            let (mut found, mut bad) = (false, false);
            let mut queue: VecDeque<&Routine> = steps.iter().collect();
            while let Some(step) = queue.pop_front() {
                let listed = step;
                self.wait_turn(step, border)?;
                if let Some(over) = self.over(step, border, budget)? {
                    self.end(over, log);
                    return Ok(false);
                }
                // A change that the person holds starts no reviewer: each look would start one that may decide nothing.
                let mut before = None;
                if step.text("can") == "review" {
                    let waiting = waiting_changes(computer, step).unwrap_or_default(); // in doubt the session looks for itself
                    let no_other = !waiting.is_empty() && waiting.iter().all(|one| one.held);
                    log.passed.held = waiting.iter().filter(|one| one.held).map(|one| one.name.clone()).collect();
                    before = Some(waiting);
                    if no_other {
                        let agent = step.agent().unwrap_or_default();
                        log.lines.push(format!("{agent}: each change that waits is held by the person's order"));
                        continue;
                    }
                }
                border = After::Session;
                // As before the first start: a restless run is one start for many hours.
                if let Some(why) = watch::look(computer, routine.repo(), routine.text("url"))?.refuses() {
                    log.lines.push(format!("watch: {why}"));
                    self.tell("watch", why, "");
                    log.passed.failed = true;
                    return Ok(false);
                }
                let step = routines::in_constellation(computer, step, routine.constellation().unwrap_or_default());
                let agent = step.agent().unwrap_or_default();
                self.note(Some((&step, false)))?;
                let of = Some((routine.id(), self.tag(round)));
                let preference = if step.text("can") == "review" { log.reviews.told(&self.preference) } else { self.preference.clone() };
                let start = Start { routine: &step, of, preference: &preference, deadline: self.deadline, asked_for: None };
                let (session, over, looked) = one::session(computer, &start)?;
                if let Some(over) = over {
                    self.end(over, log);
                    return Ok(false);
                }
                // Only a round that really ended has seen its news. After a failed one they wake a waiting copy again.
                if step.text("can") == "plan" && matches!(session.how, How::Success | How::Blocked) {
                    let alone = matches!(self.preference.only, Some(Only::Goal(_))).then(|| routine.id());
                    look::planned(computer, routine.repo(), self.only.map(|only| &only.news), alone)?;
                    log.passed.planned = true;
                }
                if let Some(before) = before
                    && session.how == How::Success
                {
                    match waiting_changes(computer, &step) {
                        Ok(now) => log.passed.set_aside.extend(ordered_since(&before, now)),
                        Err(fault) => {
                            computer.warn(format!("it is not known whether an order came meanwhile: {}", fault.first_line()));
                        }
                    }
                }
                let line = first_line(&session.summary);
                self.tell(agent, session.how, &line);
                if session.how != How::Paused {
                    log.lines.push(format!("{agent}: {}{}", session.how, in_brackets(&line)));
                }
                for told in &session.around.watch {
                    log.lines.push(format!("watch: {told}"));
                    self.tell("watch", told, "");
                }
                match session.how {
                    How::Paused => {
                        self.end(Over::Paused, log);
                        return Ok(false);
                    }
                    // Another start was faster, which is no fault.
                    How::Busy => {
                        log.passed.taken = true;
                        if step.text("can") != "plan" {
                            log.passed.unlooked.insert(part.line.as_ref().map_or_else(String::new, |line| line.name.clone()));
                        }
                        continue;
                    }
                    How::Success if line.to_lowercase().starts_with("nothing to do") => {}
                    How::Success => found = true,
                    How::Blocked => log.passed.blocked.push(format!("{agent}: {line}")),
                    How::Error | How::Cut | How::Timeout | How::SetupFailed | How::PreflightFailed | How::Budget => bad = true,
                }
                log.passed.started |= !matches!(session.how, How::SetupFailed | How::PreflightFailed | How::Budget);
                let how = session.how;
                log.sessions.push(in_the_run(&step, session, line));
                // A session decides one pull request. The next one starts at once for those that wait, and uses up no round.
                if self.preference.only.is_none() && goes_to_another(computer, &step, how, looked, &mut log.reviews) {
                    queue.push_front(listed);
                }
            }
            log.passed.worked |= found;
            log.passed.failed |= bad;
            // A run for one task or goal looks at it again before each further session.
            if !found || bad || round >= most || part.again.is_empty() || self.preference.only.is_some() {
                break;
            }
            (steps, border) = (&part.again, After::Round);
        }
        Ok(true)
    }

    /// What ends the run before its next session.
    fn over(&self, step: &Routine, border: After, budget: &Budget) -> Result<Option<Over>> {
        if self.is_late()? {
            return Ok(Some(Over::Late));
        }
        if stop::ends(self.computer, self.routine.id(), border)? {
            return Ok(Some(Over::stopped(self.computer, self.routine.id())));
        }
        let ledger = Ledger::of(self.computer, self.routine.repo());
        let family = copies::family(self.computer, self.routine.id());
        let allowed = budget.allows(&ledger, Some((&family, &self.family_started()?)));
        if let Err(why) = allowed {
            return Ok(Some(Over::Budget(why.to_string())));
        }
        // After what ends the run for good: a wait for the limit would only put that off.
        // A pause ends a run, and a wait for the limit would hide it.
        let paused = pause::on(self.computer, step.repo());
        let over = held_back(self.computer, step, self.deadline)?;
        Ok(over.map(|over| if paused && matches!(over, Over::Limited(_)) { Over::Paused } else { over }))
    }

    /// When the oldest run of this constellation that goes on now started: `[budget] run_usd` holds for all copies together.
    /// A run is all its passes, so this one counts from its `since` and not from the present pass.
    fn family_started(&self) -> Result<Zoned> {
        let (Way::Start { since, .. } | Way::Restless { since, .. }) = &self.way;
        let mut oldest = runs::moment(since).map_or_else(|| self.started.clone(), |since| since.min(self.started.clone()));
        // Its own start is known. A look at its own note would take a run without the lock for one that died.
        for id in copies::running(self.computer, self.routine).into_iter().filter(|id| id != self.routine.id()) {
            let Ok(routine) = routines::load(self.computer, &id) else { continue };
            let note = runs::active(self.computer, &routine)?;
            if let Some(since) = note.and_then(|note| runs::began_at(&note)) {
                oldest = oldest.min(since);
            }
        }
        Ok(oldest)
    }

    fn is_late(&self) -> Result<bool> {
        self.deadline.map_or(Ok(false), |deadline| Ok(deadline.left()?.is_zero()))
    }

    fn end(&self, over: Over, log: &mut Log) {
        if over != Over::Paused {
            self.tell(self.routine.constellation().unwrap_or_default(), "ends", &over.to_string()); // the paused agent has its line
        }
        log.lines.push(over.to_string());
        log.passed.over = Some(over);
    }

    fn record(&self, log: &Log) -> Result<()> {
        let Passed { failed, blocked, over, .. } = &log.passed;
        if *over == Some(Over::Paused) && log.sessions.is_empty() && matches!(self.way, Way::Start { run: 1, .. }) {
            return Ok(()); // no run began: a timer that comes in a pause stops nothing
        }
        let outcome = match over {
            _ if *failed => Outcome::Error,
            Some(Over::Budget(_)) => Outcome::Budget,
            _ if !blocked.is_empty() => Outcome::Blocked,
            _ => Outcome::Success,
        };
        let ended = Ended { started: &self.started, outcome, lines: &log.lines, way: Some(&self.way), sessions: &log.sessions };
        runs::write_for(self.computer, self.routine.id(), &ended, self.preference.only.and_then(Only::task))?;
        // A timer's run shows on the page between its runs and at its end: `in_a_row` and its caller see to that.
        if matches!(self.way, Way::Restless { .. }) {
            preflight::show_on_the_page(self.computer, self.routine.repo());
        }
        Ok(())
    }

    /// Tell the page who works now, and whether the run only waits for that agent.
    fn note(&self, at_work: Option<(&Routine, bool)>) -> Result<()> {
        let at_work =
            at_work.map(|(step, waits)| AtWork { agent: step.agent().unwrap_or_default().into(), since: runs::time(&Zoned::now()), waits });
        let note = Note { way: self.way.clone(), started: runs::time(&self.started), held: None, at_work, waiting: None };
        runs::write_note(self.computer, self.routine.id(), &note)
    }

    /// An agent runs in one place at a time: wait while another constellation runs it. A pause, a stop and the deadline end the
    /// wait, and what follows sees them.
    fn wait_turn(&self, step: &Routine, border: After) -> Result<()> {
        let mut told = false;
        while files::lock(self.computer, &format!("{}.lock", step.id()), false)?.is_none() {
            if pause::on(self.computer, step.repo()) || self.is_late()? || stop::ends(self.computer, self.routine.id(), border)? {
                return Ok(());
            }
            if !told {
                self.note(Some((step, true)))?;
                self.tell(step.agent().unwrap_or_default(), "waits", "another constellation runs it now");
                told = true;
            }
            std::thread::sleep(TURN);
        }
        Ok(())
    }

    fn tell(&self, who: &str, what: impl fmt::Display, line: &str) {
        self.computer.tell(format!("{}{who:10} {what:8} {line}", self.label).trim_end());
    }

    /// Which session this is, in words. It leads from a change on GitHub back to the run that made it.
    fn tag(&self, round: u64) -> String {
        let run = match &self.way {
            Way::Start { run, of, .. } => format!("run {run} of {of}"),
            Way::Restless { run, .. } => format!("restless run {run}"),
        };
        format!("{} {}, {run}, round {round}", self.routine.constellation().unwrap_or_default(), self.started.strftime("%Y-%m-%d %H:%M"))
    }
}

/// Whether another review session starts now. This one ended well, and one more pull request waits that no session was told to
/// leave. It either decided one that no session of this pass had decided, or it decided none: then what it read, or else the
/// oldest one, is left to a later round, so that it holds up no other. Without an answer of GitHub none starts: the next round or
/// run looks again.
fn goes_to_another(computer: &Computer, step: &Routine, how: How, looked: Looked, reviews: &mut Reviews) -> bool {
    let Looked { decided, read } = looked;
    if how != How::Success || step.text("can") != "review" {
        return false;
    }
    // Each decision counts once, and each pull request is left once, so the sessions end, whatever GitHub says and a session types.
    if decided.as_ref().is_some_and(|decided| !reviews.decided.insert(decided.clone())) {
        return false;
    }
    let mut waits = || -> Result<bool> {
        let clone = Clone::open(computer, step.repo(), step.text("url"))?;
        let gh = Gh::at(&clone.folder);
        let policy = Policy::accepted(computer, &gh, &clone)?;
        let hands = Hands::open(computer, step.repo(), step.text("url"))?;
        // Those that another computer or another copy reviews now.
        let held = Locks::of(computer, step.repo(), step.id())?.held(&hands)?;
        let mut open = BTreeSet::new();
        for pull in gh.all::<Pull>("/pulls?state=open")? {
            let free = !held.iter().any(|lock| lock.name == Some(Name::Pull(pull.number)));
            if free
                && policy.is_reviewed(policy.whose(&pull))
                && review_of(&gh, &pull.head.sha, &policy)?.0.is_empty()
                && order::held_change(&gh, &policy, &pull, &Acted::of(computer, step.repo())?)?.is_empty()
            {
                open.insert((pull.number, pull.head.sha));
            }
        }
        let newly = match &decided {
            // The one that it decided waits no more. Else its status did not arrive, and another session could fail in the same way.
            Some(decided) => !open.contains(decided),
            None => {
                let before = reviews.left.len();
                reviews.left.extend(open.iter().filter(|(_, sha)| read.contains(sha)).map(|(number, _)| *number));
                // It can see in the list alone that the oldest cannot be decided yet, and check nothing out.
                if reviews.left.len() == before {
                    reviews.left.extend(open.iter().map(|(number, _)| *number).find(|number| !reviews.left.contains(number)));
                }
                reviews.left.len() > before
            }
        };
        Ok(newly && open.iter().any(|(number, _)| !reviews.left.contains(number)))
    };
    waits().unwrap_or_else(|fault| {
        computer.warn(format!("it is not known whether another pull request waits: {}", fault.first_line()));
        false
    })
}

/// A change that waits for a reviewer, and what the person's order says of it.
struct Change {
    /// As [`look::named`].
    name: String,
    number: u64,
    held: bool,
    /// The person's comments that order one of its tasks, whether that wait holds still or not.
    orders: BTreeSet<String>,
}

fn waiting_changes(computer: &Computer, step: &Routine) -> Result<Vec<Change>> {
    let clone = Clone::open(computer, step.repo(), step.text("url"))?;
    let gh = Gh::at(&clone.folder);
    let policy = Policy::accepted(computer, &gh, &clone)?;
    let mut changes = Vec::new();
    for pull in gh.all::<Pull>("/pulls?state=open")?.iter().filter(|pull| policy.is_reviewed(policy.whose(pull))) {
        let (review, checks) = review_of(&gh, &pull.head.sha, &policy)?;
        if review == "success" && checks != Checks::Failure || review == "failure" {
            continue;
        }
        let mut orders = BTreeSet::new();
        let held = order::held_change_by(&gh, &policy, pull, &Acted::of(computer, step.repo())?, |task| {
            let said = gh.comments_to_believe(&policy, task)?;
            let ordered = said.iter().filter(|comment| order::is_ordered_wait(comment, &policy));
            orders.extend(ordered.map(|comment| comment.node_id.clone()));
            Ok(said)
        })?;
        changes.push(Change { name: look::named(pull), number: pull.number, held: !held.is_empty(), orders });
    }
    Ok(changes)
}

/// The changes that a session may not have been free to decide: held when it ended, or ordered while it worked. It can be
/// refused one and the order end before the session does, so what holds now is not enough. No clock is compared.
fn ordered_since(before: &[Change], now: Vec<Change>) -> impl Iterator<Item = String> + '_ {
    let new = |one: &Change| {
        let known = before.iter().find(|known| known.number == one.number);
        one.orders.iter().any(|order| known.is_none_or(|known| !known.orders.contains(order)))
    };
    now.into_iter().filter(move |one| one.held || new(one)).map(|one| one.name)
}

fn first_line(report: &str) -> String {
    plain_line(&report.trim().lines().next().unwrap_or_default().chars().take(LINE).collect::<String>())
}

fn in_brackets(line: &str) -> String {
    if line.is_empty() { String::new() } else { format!(" ({line})") }
}

fn in_the_run(step: &Routine, session: Alone, line: String) -> runs::Session {
    runs::Session {
        agent: step.agent().unwrap_or_default().into(),
        outcome: session.how.to_string(),
        line,
        started: Some(session.started),
        ended: Some(session.ended),
        cost_usd: session.told.and_then(|told| told.cost_usd),
    }
}

#[cfg(test)]
mod tests {
    use base::programs::git;
    use base::systemd::Systemd;
    use jiff::SignedDuration;
    use serde_json::{Value, json};
    use tempfile::TempDir;

    use super::*;

    const ID: &str = "demo-squad";

    /// A computer with the agents `zoe` and `max`, whose repository is a folder here. No session can start on it.
    fn place(squad: Value) -> (TempDir, Computer, Routine) {
        let folder = tempfile::tempdir().expect("a folder");
        let at = |name: &str| folder.path().join(name);
        let computer = Computer::at(&at("home"), at("state"), at("config"), Systemd { units: at("units"), live: false }, vec![]);
        let hub = at("hub");
        files::write_whole(&hub.join(".skills/pulsar/config.toml"), "[budget]\nrun_usd = 1\n").expect("the settings");
        let who = ["-c", "user.name=x", "-c", "user.email=x@example.com"];
        for args in [&["init", "-q", "-b", "main"][..], &["add", "."], &[&who[..], &["commit", "-q", "-m", "x"]].concat()] {
            let said = git(&hub, args);
            assert!(said.ok, "git {args:?}: {}", said.err);
        }
        let save = |id: &str, more: Value| {
            let mut routine = json!({"id": id, "repo": "demo", "url": hub.display().to_string()});
            routine.as_object_mut().expect("a table").extend(more.as_object().expect("a table").clone());
            files::write_whole(&routines::path_of(&computer, id), &routine.to_string()).expect("a routine");
        };
        ["zoe", "max"].iter().for_each(|name| save(&format!("demo-{name}"), json!({"agent": name})));
        save(ID, squad);
        let routine = routines::load(&computer, ID).expect("the constellation");
        (folder, computer, routine)
    }

    fn pass(computer: &Computer, routine: &Routine, way: Way, deadline: Option<&Deadline>) -> Passed {
        let pass = Pass {
            computer,
            routine,
            started: Zoned::now(),
            way,
            label: String::new(),
            preference: Preference::default(),
            deadline,
            only: None,
        };
        pass.run().expect("a pass")
    }

    fn restless() -> Way {
        Way::Restless { run: 2, until: "2026-12-25T07:30:00".into(), goal: String::new(), since: String::new(), prefer: vec![] }
    }

    #[test]
    fn each_end_of_a_run_leaves_a_record_with_its_reason() {
        let (_folder, computer, routine) = place(json!({"constellation": "squad", "agents": ["zoe", "max"]}));
        let last = || {
            let record = runs::last(&computer, ID).expect("whole").expect("a record");
            (record.text("outcome").to_string(), record.text("summary").to_string())
        };
        let of = |outcome: &str, summary: &str| (outcome.to_string(), summary.to_string());

        let now = Timestamp::now();
        let before = Deadline::at(now - SignedDuration::from_secs(1), &Moment::now().expect("the clocks"), now);
        assert_eq!(pass(&computer, &routine, restless(), Some(&before)).over, Some(Over::Late));
        assert_eq!(last(), of("success", "its time is over"));

        let wish = runs::wish_path(&computer, ID);
        files::write_whole(&wish, r#"{"after": "round"}"#).expect("a wish");
        assert_eq!(pass(&computer, &routine, restless(), None).over, Some(Over::Stopped));
        assert_eq!(last(), of("success", "stopped by the person"));
        stop::forget(&computer, ID).expect("the run is over");

        // Another run of today spent the cost of this one: it started in the same second or later.
        let spent = json!({"x": {"agent": "zoe", "by": ID, "at": "2999-01-01T00:00:00", "usd": 2, "ended": true}});
        let ledger = computer.state.join("spent/demo.json");
        files::write_whole(&ledger, &spent.to_string()).expect("a ledger");
        assert!(matches!(pass(&computer, &routine, restless(), None).over, Some(Over::Budget(_))));
        assert_eq!(last(), of("budget", "budget: this run reached its budget ($2.00 of $1)"));
        files::remove(&ledger).expect("it was there");

        pause::put(&computer, "demo").expect("a pause");
        let runs = runs::of(&computer, ID).len();
        assert_eq!(pass(&computer, &routine, Way::Start { run: 1, of: 2, since: String::new() }, None).over, Some(Over::Paused));
        assert_eq!(runs::of(&computer, ID).len(), runs, "a timer that comes in a pause stops nothing");
        assert_eq!(pass(&computer, &routine, restless(), None).over, Some(Over::Paused));
        assert_eq!(last(), of("success", "the repository is paused"));
    }

    /// No case from outside can make the computer sleep or restart, so the two clocks are given here.
    #[test]
    fn a_run_counts_the_sleep_and_takes_the_smaller_time_after_a_restart() {
        let hours = SignedDuration::from_hours;
        let at = |running: SignedDuration, start: &str| Moment { wall: 0.0, running: running.as_secs_f64(), start: start.into() };
        let wall = |after: i64| Timestamp::from_second(1_800_000_000).expect("a time") + hours(after);
        let began = at(hours(100), "first");
        let run = Deadline::length(hours(8), &began, wall(0)).expect("a run");
        // The clock on the wall says nothing to a length. The clock since the start goes on while the computer sleeps.
        for jump in [-24, 0, 24] {
            assert_eq!(run.left_at(&at(hours(103), "first"), wall(3 + jump)), hours(5), "{jump}");
            assert_eq!(run.shown_at(&at(hours(103), "first"), wall(3 + jump)), wall(8 + jump), "{jump}");
        }
        assert_eq!(run.left_at(&at(hours(108), "first"), wall(0)), SignedDuration::ZERO);

        // A time of day ends by the wall clock, and at the latest a day after its start, or as far ahead as it was.
        for (ahead, most) in [(8, 24), (72, 72)] {
            let until = Deadline::at(wall(ahead), &began, wall(0));
            assert_eq!(until.left_at(&at(hours(101), "first"), wall(1)), hours(ahead - 1));
            assert_eq!(until.left_at(&at(hours(101), "first"), wall(ahead)), SignedDuration::ZERO);
            assert_eq!(until.left_at(&at(hours(101), "first"), wall(-1000)), hours(most - 1), "the clock went back");
        }

        // Five hours were left. The computer was off for some time, which only the wall clock can tell.
        let note = run.note(&at(hours(103), "first"), wall(3));
        let note = note.as_object().expect("a table").clone().into_iter().collect();
        for (now_is, left) in [(4, 4), (7, 1), (9, 0), (-20, 5)] {
            let back = Deadline::noted(&note, &at(hours(1), "second"), wall(now_is)).expect("a note");
            assert_eq!(back.left_at(&at(hours(1), "second"), wall(now_is)), hours(left), "the wall says {now_is}");
        }
        assert!(Deadline::noted(&base::Table::default(), &began, wall(0)).is_none());
    }

    /// No case from outside can cause a panic. Its note stays, so that the next look records the run as one that died.
    #[test]
    fn a_run_that_crashed_is_told_as_one_that_died() {
        let (_folder, computer, routine) = place(json!({"constellation": "squad", "agents": ["zoe", "max"]}));
        let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _running = Running::begin(&computer, ID, false).expect("no fault").expect("it was free");
            files::write_whole(&computer.state.join("active").join(format!("{ID}.json")), "{}").expect("a note of who works");
            panic!("a fault of the program");
        }));
        assert!(crash.is_err());
        // Another test of this program can be starting git, which holds the file of the lock open for a moment.
        let freed = (0..100).any(|_| {
            let free = runs::active(&computer, &routine) == Ok(None);
            if !free {
                std::thread::sleep(Duration::from_millis(20));
            }
            free
        });
        assert!(freed, "it works no more");
        let record = runs::last(&computer, ID).expect("whole").expect("the crash left no record");
        assert_eq!(record.text("outcome"), "error");
    }

    #[test]
    fn a_line_runs_after_the_first_agents_with_its_own_label() {
        let lines =
            json!([{"name": "build", "mark": "", "agents": ["max:lion", "zoe"]}, {"name": "ask", "mark": "explore", "agents": ["zoe"]}]);
        let squad = json!({"constellation": "squad", "agents": ["zoe", "max:lion"], "first": ["zoe"], "lines": lines});
        let (_folder, computer, routine) = place(squad);
        let parts = |routine: &Routine| super::parts(&computer, routine);
        let named = |steps: &[Routine]| -> Vec<String> {
            steps.iter().map(|step| format!("{}:{}:{}", step.agent().unwrap_or(""), step.text("method"), step.text("mark"))).collect()
        };
        let found = parts(&routine).expect("three parts");
        let all: Vec<_> =
            found.iter().map(|part| (part.line.as_ref().map(|line| line.name.as_str()), named(&part.steps), named(&part.again))).collect();
        let texts = |all: &[&str]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(all[0], (None, texts(&["zoe::"]), vec![]));
        assert_eq!(all[1], (Some("build"), texts(&["max:lion:", "zoe::"]), texts(&["max:lion:", "zoe::"])), "two agents answer each other");
        assert_eq!(all[2], (Some("ask"), texts(&["zoe::explore"]), vec![]));
        let mut damaged = routine.clone();
        damaged.0.insert("agents".into(), json!(["zoe"]));
        assert!(parts(&damaged).is_err_and(|fault| fault.to_string().contains("max:lion is in a line")));
    }
}
