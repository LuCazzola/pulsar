//! `pulsar run`: the agents of a constellation in their order, one after the other, or one agent alone.
use std::fmt;
use std::time::Duration;

use base::runs::{self, Alone, AtWork, Ended, How, Note, Outcome, Way};
use base::text::plain_line;
use base::{Computer, Fault, Result, Routine, files, pause, routines, sync, trouble};
use github::milestones::Preference;
use jiff::Zoned;

use crate::one::{self, Start};
use crate::preflight;

/// Between two looks whether an agent is free.
const TURN: Duration = Duration::from_secs(5);
/// How many signs of a report's first line a person sees.
const LINE: usize = 80;
/// How many days the control page shows that an agent did not start.
const NOTE_DAYS: i64 = 3;

/// What a timer starts, with the id of a constellation or of an agent. Returns whether it went well.
pub fn run(computer: &Computer, id: &str) -> Result<bool> {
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
        let how = alone(computer, &routine)?;
        computer.tell(format!("{id}: {how}"));
        return Ok(matches!(how, How::Success | How::Paused | How::Blocked));
    }
    let Some(_held) = files::lock(computer, &format!("{id}.lock"), false)? else {
        computer.tell(format!("{id}: skipped, this constellation is already running"));
        return Ok(true);
    };
    let problems = preflight::problems(computer, &routine);
    if !problems.is_empty() {
        preflight::refuse(computer, &routine, &problems)?;
        return Ok(false);
    }
    let repo = routine.repo().to_string();
    let well = in_a_row(computer, routine).or_else(|fault| {
        // Not silent, also when the disk is full: the fault itself ends the program then.
        runs::remove_note(computer, id)?;
        runs::write_stop(computer, id, &[fault.first_line().to_string()], Outcome::Error)?;
        preflight::show_on_the_page(computer, &repo);
        computer.warn(format!("stopped: {fault}"));
        Ok::<bool, Fault>(false)
    })?;
    computer.tell(format!("{id}: {}", if well { "success" } else { "error" }));
    Ok(well)
}

/// The routine as it is after a sync. None when the sync removed it. A sync that fails stops the run: an agent must not start
/// from old files.
fn fresh(computer: &Computer, routine: &Routine) -> Result<Option<Routine>> {
    let synced = computer.hushed(|| sync::repository(computer, routine.repo(), routine.text("url")));
    synced.map_err(|fault| Fault::new(format!("sync failed, nothing ran: {fault}")))?;
    if routines::path_of(computer, routine.id()).exists() { routines::load(computer, routine.id()).map(Some) } else { Ok(None) }
}

/// One agent that no constellation started.
fn alone(computer: &Computer, routine: &Routine) -> Result<How> {
    if pause::on(computer, routine.repo()) {
        return Ok(How::Paused);
    }
    let (problems, key) = (preflight::problems(computer, routine), format!("start-{}", routine.id()));
    if !problems.is_empty() {
        let said = format!("The {} did not start: {}", routine.agent().unwrap_or(routine.id()), problems.join("; "));
        trouble::note(computer, routine.repo(), &key, &said, Some(NOTE_DAYS))?;
        preflight::refuse(computer, routine, &problems)?;
        return Ok(How::PreflightFailed);
    }
    trouble::note(computer, routine.repo(), &key, "", None)?;
    one::session(computer, &Start { routine, of: None, preference: &Preference::default() }).map(|session| session.how)
}

/// `runs` in the constellation's file: that many runs follow one another at each start. One that fails, or finds nothing to do,
/// ends the row.
fn in_a_row(computer: &Computer, mut routine: Routine) -> Result<bool> {
    let count = |key: &str| routine.0.get(key).and_then(serde_json::Value::as_u64).and_then(|count| u32::try_from(count).ok());
    let of = count("runs").unwrap_or(1).max(1);
    for run in 1..=of {
        if run > 1 {
            match fresh(computer, &routine)? {
                Some(now) => routine = now,
                None => break,
            }
        }
        let label = if of > 1 { format!("run {run} of {of} ") } else { String::new() };
        match (Pass { computer, routine: &routine, started: Zoned::now(), way: Way::Start { run, of }, label }).run()? {
            Passed::Worked => {}
            Passed::Idle => break,
            Passed::Failed => return Ok(false),
        }
    }
    Ok(true)
}

/// What came of one run of a constellation.
enum Passed {
    Worked,
    /// Nothing was left to do, or the run could not go on for a reason that is no fault of it.
    Idle,
    Failed,
}

struct Pass<'a> {
    computer: &'a Computer,
    routine: &'a Routine,
    started: Zoned,
    way: Way,
    /// Before each line of the output.
    label: String,
}

impl Pass<'_> {
    /// Each agent once, in order. Then those of its `loop` again, while one of them finds work, up to `max_rounds`.
    fn run(&self) -> Result<Passed> {
        let (computer, routine) = (self.computer, self.routine);
        self.note(None)?;
        let everybody = routines::members(computer, routine)?;
        let again = routine.names("loop");
        let most = routine.0.get("max_rounds").and_then(serde_json::Value::as_u64).unwrap_or(1);
        let preference = Preference::of(&routine.names("prefer"));
        let (mut lines, mut sessions) = (Vec::new(), Vec::new());
        let (mut worked, mut failed, mut blocked) = (false, false, false);
        for round in 1.. {
            let mut found = false;
            let goes_again = |step: &&Routine| round == 1 || again.iter().any(|name| Some(name.as_str()) == step.agent());
            for step in everybody.iter().filter(goes_again) {
                self.wait_turn(step)?;
                let step = routines::in_constellation(computer, step, routine.constellation().unwrap_or_default());
                self.note(Some((&step, false)))?;
                let of = Some((routine.id(), self.tag(round)));
                let session = one::session(computer, &Start { routine: &step, of, preference: &preference })?;
                let line = first_line(&session.summary);
                self.tell(step.agent().unwrap_or_default(), session.how, &line);
                lines.push(format!("{}: {}{}", step.agent().unwrap_or_default(), session.how, in_brackets(&line)));
                match session.how {
                    How::Paused => {
                        runs::remove_note(computer, routine.id())?;
                        return Ok(if failed { Passed::Failed } else { Passed::Idle });
                    }
                    How::Busy => continue, // another start was faster, which is no fault
                    How::Success if line.to_lowercase().starts_with("nothing to do") => {}
                    How::Success => found = true,
                    How::Blocked => blocked = true,
                    How::Error | How::Cut | How::Timeout | How::SetupFailed | How::PreflightFailed => failed = true,
                }
                sessions.push(in_the_run(&step, session, line));
            }
            worked |= found;
            if !found || failed || round >= most || again.is_empty() {
                break;
            }
        }
        let outcome = match (failed, blocked) {
            (true, _) => Outcome::Error,
            (false, true) => Outcome::Blocked,
            (false, false) => Outcome::Success,
        };
        let ended = Ended { started: &self.started, outcome, lines: &lines, way: Some(&self.way), sessions: &sessions };
        runs::write(computer, routine.id(), &ended)?;
        runs::remove_note(computer, routine.id())?;
        preflight::show_on_the_page(computer, routine.repo());
        Ok(match (failed, worked) {
            (true, _) => Passed::Failed,
            (false, true) => Passed::Worked,
            (false, false) => Passed::Idle,
        })
    }

    /// Tell the page who works now, and whether the run only waits for that agent.
    fn note(&self, at_work: Option<(&Routine, bool)>) -> Result<()> {
        let at_work =
            at_work.map(|(step, waits)| AtWork { agent: step.agent().unwrap_or_default().into(), since: runs::time(&Zoned::now()), waits });
        let note = Note { way: self.way.clone(), started: runs::time(&self.started), at_work };
        runs::write_note(self.computer, self.routine.id(), &note)
    }

    /// An agent runs in one place at a time: wait while another constellation runs it. A pause ends the wait, and the session
    /// sees it.
    fn wait_turn(&self, step: &Routine) -> Result<()> {
        let mut told = false;
        while files::lock(self.computer, &format!("{}.lock", step.id()), false)?.is_none() {
            if pause::on(self.computer, step.repo()) {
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

    fn tell(&self, agent: &str, what: impl fmt::Display, line: &str) {
        self.computer.tell(format!("{}{agent:10} {what:8} {line}", self.label));
    }

    /// Which session this is, in words. It leads from a change on GitHub back to the run that made it.
    fn tag(&self, round: u64) -> String {
        let run = match &self.way {
            Way::Start { run, of } => format!("run {run} of {of}"),
            Way::Restless { run, .. } => format!("restless run {run}"),
        };
        format!("{} {}, {run}, round {round}", self.routine.constellation().unwrap_or_default(), self.started.strftime("%Y-%m-%d %H:%M"))
    }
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
