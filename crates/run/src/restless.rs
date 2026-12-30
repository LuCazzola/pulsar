//! `pulsar restless`: a constellation pass after pass, with no idle time, until a moment.
//!
//! A failed pass does not end it, such as one with a spent usage limit or a cut line: it waits, longer each time, and goes on.
//! When the limit's message says when it ends, the run waits until then instead.
//! It ends at its deadline, by a person, by the budget, and after a pass that found nothing to do. The record says which.
//! A run that stays waits where another one would end for lack of work, and looks at GitHub as a waiting copy does.
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

use base::computer::variable;
use base::repository::Clone;
use base::runs::{self, After, Note, Outcome, Waiting, Way};
use base::text::slug;
use base::{Computer, Fault, Result, Routine, copies, fail, limit, pause, routines};
use desk::Moment;
use desk::watch::{self, Look};
use github::milestones::Preference;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, Zoned};
use serde_json::{Value, json};

use crate::look::{Sight, Wake};
use crate::passes::{Deadline, LEAST, Over, Pass, Passed, Running, fresh, held};
use crate::{after, look, preflight, stop};

mod goal;
pub mod supervisor;
mod task;
mod team;
pub(crate) mod teams;

/// How long it waits after a failed pass, in seconds, and after each further one. A usage limit comes back with time.
const WAITS: [u64; 3] = [300, 600, 900];
/// Between two looks for a person's stop.
const LOOK: Duration = Duration::from_secs(5);
/// Between two looks of a waiting copy at GitHub, in seconds.
const LOOK_EVERY: u64 = 300;

/// What a person asks for.
pub struct Asked {
    pub repo: String,
    pub constellation: String,
    pub hours: Option<f64>,
    /// An end by a time of day, in place of `hours`. Empty without one.
    pub ends: String,
    pub goal: String,
    /// Milestones for this run alone. Without them those of the constellation hold.
    pub prefer: Vec<String>,
    /// The one task of this run, by the number of its issue.
    pub task: Option<u64>,
    /// The one goal of this run, by the number or title of its milestone. An empty name is given, and names none.
    pub only_goal: Option<String>,
    pub going_on: Option<GoingOn>,
    /// Start one more copy beside a run of this constellation that goes on.
    pub another: bool,
    /// The agents of a team for this run alone, in place of a constellation. Empty for a constellation.
    pub team: Vec<String>,
    /// Where there is nothing to do, or all waits for the person, wait until the time is over.
    pub stay: bool,
    /// The number of a team that a supervisor sent, which this run is.
    pub sent: Option<u64>,
}

/// Where the program before an update stopped in the same run.
pub struct GoingOn {
    /// The deadline, as [`runs::time`] writes it.
    pub until: String,
    /// How many passes there were.
    pub passes: u32,
}

/// Why a run of this constellation, or of a team of these agents, would not start now. The control page asks it before it
/// starts one apart, where nobody would read the refusal. It starts and records nothing.
pub fn refusal(computer: &Computer, repo: &str, constellation: &str, team: &[String], task: Option<u64>) -> Result<()> {
    if let Some(number) = task {
        task::is_a_number(number)?;
    }
    // `members` are the agents as the run would name them, and `known` those that are on this computer now.
    let (members, known) = if team.is_empty() {
        let routine = routines::load(computer, &format!("{repo}-{}", slug(constellation)))?;
        (routine.clone(), routine)
    } else {
        let members = copies::team_as_asked(computer, repo, team)?;
        let mut known = members.clone();
        known.0.insert("agents".into(), team.into()); // those of the team have no routine yet
        (members, known)
    };
    let problems = preflight::problems(computer, &known);
    if !problems.is_empty() {
        return fail(problems.join("; "));
    }
    team::limits(computer, &known, if team.is_empty() { "nothing" } else { "no team" })?;
    task.map_or(Ok(()), |number| task::may_start(computer, &members, number))
}

/// Returns whether it ran.
pub fn restless(computer: &Computer, asked: &Asked) -> Result<bool> {
    let ran = run_it(computer, asked);
    // A team that was sent says how it ended, also when it never started.
    if let Some(number) = asked.sent {
        teams::never_began(computer, &asked.repo, number, ran.as_ref().err())?;
    }
    ran
}

fn run_it(computer: &Computer, asked: &Asked) -> Result<bool> {
    let given = Given::of(asked)?;
    if let Some(number) = asked.task {
        task::is_a_number(number)?;
    }
    // A program that goes on with a team's run finds it by its name, as each other run.
    let (routine, running) = if asked.team.is_empty() || asked.going_on.is_some() {
        match of_constellation(computer, asked)? {
            Some(found) => found,
            None => return Ok(false),
        }
    } else {
        match of_team(computer, asked)? {
            Some(found) => found,
            None => return Ok(false),
        }
    };
    // Once the copy has its letter, so that the branches of its own agents are known. What it refuses starts nothing.
    if let Some(number) = asked.task
        && asked.going_on.is_none()
        && let Err(fault) = task::may_start(computer, &routine, number)
    {
        drop(running);
        copies::end(computer, &routine)?;
        return Err(fault);
    }
    let goal = match asked.only_goal.as_deref() {
        None => None,
        Some(name) => match goal::named(computer, &routine, name) {
            Ok(goal) => Some(goal),
            Err(fault) => {
                drop(running);
                copies::end(computer, &routine)?;
                return Err(fault);
            }
        },
    };
    let id = routine.id().to_string();
    if asked.going_on.is_none() {
        stop::forget(computer, &id)?; // the updated program goes on with what the person wished for this run
    }
    // An updated program goes on with the same run.
    let since = asked.going_on.as_ref().and_then(|_| runs::noted_since(computer, &id));
    let since = since.unwrap_or_else(|| runs::time(&Zoned::now()));
    let run = Run { computer, asked, goal, deadline: given.deadline(computer, &id)?, since, waits: waits() };
    look::prefer(computer, &id, Some((&run.preference(&routine), &asked.goal)))?;
    let called_back = match asked.sent {
        Some(number) => {
            // The note first: once the record has `since`, a take-back or a call-back finds this run by its note.
            let passes = asked.going_on.as_ref().map_or(0, |before| before.passes);
            run.say_it_waits(&routine, passes, "it starts in a moment".into(), &Zoned::now())?;
            !teams::began(computer, &asked.repo, number, &id, &run.since)?
        }
        None => false,
    };
    let ended = if called_back {
        Ok(End { why: "the supervisor called it back".into(), recorded: false })
    } else {
        run.to_its_end(routine.clone())
    };
    look::prefer(computer, &id, None)?;
    // A run for one task or goal ends with one line that has it, the end and the cost.
    let closing = |why: &str| match &run.goal {
        Some(goal) => Some(goal::line(computer, &routine, goal, &run.since, why)),
        None => asked.task.map(|number| task::line(computer, &routine, number, &run.since, why)),
    };
    let why = match &ended {
        Ok(end) => end.why.as_str(),
        Err(fault) => fault.first_line(),
    };
    let last = closing(why);
    let stop = match &ended {
        // That line stands whatever the last pass recorded.
        Ok(_) if let Some(line) = &last => Some((line.clone(), Outcome::Success)),
        Ok(end) => (!end.recorded).then(|| (format!("the restless run ended: {}", end.why), Outcome::Success)),
        // A team is shown by its last line alone, so that one names it also after a fault.
        Err(_)
            if copies::is_team(&routine)
                && let Some(line) = &last =>
        {
            Some((line.clone(), Outcome::Error))
        }
        Err(fault) => Some((fault.first_line().to_string(), Outcome::Error)),
    };
    if let Some(number) = asked.sent {
        teams::ended(computer, &asked.repo, number, last.as_deref().unwrap_or(why))?;
    }
    running.end(&asked.repo, stop)?;
    copies::end(computer, &routine)?; // its letter is free again, and its history stays
    preflight::show_on_the_page(computer, &asked.repo);
    computer.tell(format!("restless stopped: {}", ended?.why));
    Ok(true)
}

/// The constellation that a person named, or one more copy of it, with its lock. None when something is against it, which
/// is then recorded.
fn of_constellation<'a>(computer: &'a Computer, asked: &Asked) -> Result<Option<(Routine, Running<'a>)>> {
    let mut routine = routines::load(computer, &format!("{}-{}", asked.repo, slug(&asked.constellation)))?;
    if routine.constellation().is_none() {
        return fail(format!("'{}' is not a constellation of '{}'", asked.constellation, asked.repo));
    }
    if asked.another && routine.copy().is_some() {
        let original = routine.original();
        return fail(format!(
            "{} is a copy itself: start one more of the original, `pulsar restless {original} --another`",
            asked.constellation
        ));
    }
    if asked.going_on.is_none() && !preflight::may_start(computer, &routine)? {
        return Ok(None);
    }
    // It holds the constellation to its end, so the timer's own pass is skipped meanwhile. An updated program takes over
    // the run that it was, so it waits for the lock.
    let running = match Running::begin(computer, routine.id(), asked.going_on.is_some())? {
        Some(running) => running,
        None if asked.another => {
            let begun = copies::begin(computer, &routine)?;
            routine = begun.routine;
            computer.tell(format!("{} starts beside {}", routine.constellation().unwrap_or_default(), asked.constellation));
            Running::holding(computer, routine.id(), begun.lock)
        }
        None => {
            let name = routine.original();
            return fail(format!("{name} runs already: `pulsar restless {name} --another` starts one more beside it"));
        }
    };
    Ok(Some((routine, running)))
}

/// A team of the agents that a person named, with its lock. A limit that holds each run holds it back before it starts.
fn of_team<'a>(computer: &'a Computer, asked: &Asked) -> Result<Option<(Routine, Running<'a>)>> {
    let begun = copies::begin_team(computer, &asked.repo, &asked.team)?;
    let routine = begun.routine;
    let running = Running::holding(computer, routine.id(), begun.lock);
    let may = team::limits(computer, &routine, "no team").and_then(|()| preflight::may_start(computer, &routine));
    if !matches!(may, Ok(true)) {
        drop(running);
        copies::end(computer, &routine)?;
        return may.map(|_| None);
    }
    computer.tell(format!("{} starts: {}", routine.constellation().unwrap_or_default(), asked.team.join(", ")));
    if !team::has_a_reviewer(computer, &routine)? {
        computer.tell("this team has no reviewer: its pull request waits for the reviewer of another squad");
    }
    Ok(Some((routine, running)))
}

/// The time that it was given: from the moment when it begins, to a time of day, or what the program before an update had.
enum Given {
    Hours(SignedDuration),
    Ends(Timestamp),
    GoingOn(Zoned),
}

impl Given {
    fn of(asked: &Asked) -> Result<Given> {
        if let Some(going_on) = &asked.going_on {
            let until = going_on.until.parse::<DateTime>().and_then(|until| until.to_zoned(TimeZone::system()));
            return until.map(Given::GoingOn).map_err(|error| Fault::new(format!("--until is no time: {error}")));
        }
        if !asked.ends.is_empty() {
            let ends = asked.ends.parse().map(Given::Ends);
            return ends.map_err(|error| Fault::new(format!("--ends is no time: {error}")));
        }
        let Some(hours) = asked.hours else { return fail("restless needs --hours") };
        let time = SignedDuration::try_from_secs_f64(hours * 3600.0).ok().filter(|time| time.is_positive());
        time.map(Given::Hours).ok_or_else(|| Fault::new(format!("--hours is a number above 0, not {hours}")))
    }

    fn deadline(self, computer: &Computer, id: &str) -> Result<Deadline> {
        let (now, wall) = (Moment::now()?, Timestamp::now());
        match self {
            Given::Hours(time) => {
                Deadline::length(time, &now, wall).ok_or_else(|| Fault::new("--hours is more than this computer can count"))
            }
            Given::Ends(end) => Ok(Deadline::at(end, &now, wall)),
            // A program from before this note gave a time of day alone.
            Given::GoingOn(until) => {
                let note = handed_over(computer, id);
                let noted = Deadline::noted(&base::files::note(&note), &now, wall);
                base::files::remove(&note)?;
                let same = |noted: &Deadline| runs::time(&noted.set_to()) == runs::time(&until);
                Ok(noted.filter(same).unwrap_or_else(|| Deadline::at(until.timestamp(), &now, wall)))
            }
        }
    }
}

/// Where a run leaves its count for the program that goes on with it. No session can write in the state folder.
fn handed_over(computer: &Computer, id: &str) -> std::path::PathBuf {
    computer.state.join("restless").join(format!("{id}.json"))
}

/// `PULSAR_BACKOFF` has other waits, for a test.
fn waits() -> Vec<u64> {
    let given =
        variable("PULSAR_BACKOFF").and_then(|text| text.split(',').map(|one| one.trim().parse().ok()).collect::<Option<Vec<u64>>>());
    given.unwrap_or_else(|| WAITS.to_vec())
}

/// Why it is over, and whether the record of its last pass says so.
struct End {
    why: String,
    recorded: bool,
}

/// What a run remembers between two passes about work that gave nothing.
#[derive(Default)]
struct Rest {
    /// The work by line for which its agents found nothing to do.
    idle: BTreeMap<String, String>,
    /// A run that stays came to where another one ends: its look decides what starts.
    resting: bool,
}

impl Rest {
    /// Where a run that stays leaves this for the program that goes on with it. No session can write in the state folder.
    fn path(computer: &Computer, id: &str) -> std::path::PathBuf {
        computer.state.join("restless").join(format!("{id}.rest.json"))
    }

    fn taken_over(computer: &Computer, id: &str) -> Result<Rest> {
        let path = Rest::path(computer, id);
        let note = base::files::note(&path);
        base::files::remove(&path)?;
        let resting = note.get("resting").and_then(Value::as_bool).unwrap_or_default();
        Ok(Rest { idle: base::tables::get(&note, "idle"), resting })
    }

    /// Notes the work for which the agents of a pass found nothing to do. Nobody looked at the work of a line of which a part
    /// was taken, nor at a change that the person held, also for a moment.
    fn note(&mut self, lines: BTreeMap<String, String>, passed: &Passed) {
        for (line, work) in lines.into_iter().filter(|(line, _)| !passed.unlooked.contains(line)) {
            let seen: Vec<&str> =
                work.split("; ").filter(|one| !passed.held.iter().chain(&passed.set_aside).any(|held| one.starts_with(held))).collect();
            if seen.is_empty() {
                self.idle.remove(&line);
            } else {
                self.idle.insert(line, seen.join("; "));
            }
        }
    }

    fn hand_over(&self, computer: &Computer, id: &str) -> Result<()> {
        let note = json!({"idle": self.idle, "resting": self.resting});
        base::files::write_whole(&Rest::path(computer, id), &note.to_string())
    }
}

/// The look starts no planner for 30 minutes after a round. A run that stays answers the person within one look, so it
/// forgets when the last round ended. What that round saw stays noted, so nothing wakes a planner a second time.
fn forget_the_last_round(computer: &Computer, repo: &str) -> Result<()> {
    let path = computer.state.join("planned").join(format!("{repo}.json"));
    let seen: Vec<String> = base::tables::get(&base::files::note(&path), "seen");
    base::files::write_whole(&path, &json!({"at": 0, "seen": seen}).to_string())
}

struct Run<'a> {
    computer: &'a Computer,
    asked: &'a Asked,
    goal: Option<goal::Of>,
    deadline: Deadline,
    since: String,
    waits: Vec<u64>,
}

impl Run<'_> {
    fn way(&self, pass: u32) -> Result<Way> {
        Ok(Way::Restless {
            run: pass,
            until: runs::time(&self.deadline.shown()?),
            goal: self.asked.goal.clone(),
            since: self.since.clone(),
            prefer: self.asked.prefer.clone(),
        })
    }

    fn to_its_end(&self, mut routine: Routine) -> Result<End> {
        let end = |why: &str| Ok(End { why: why.into(), recorded: false });
        let mut passes = self.asked.going_on.as_ref().map_or(0, |before| before.passes);
        // In a row. Only the first of them is recorded as a fault of its own: a night without a line is one, and not forty.
        let mut failures = 0;
        // A run for one task ends with its task, also when it was asked to stay.
        let stays = self.asked.stay && self.asked.task.is_none();
        let mut rest = match self.asked.going_on {
            Some(_) if stays => Rest::taken_over(self.computer, routine.id())?,
            _ => Rest::default(),
        };
        // Since when it waits.
        let mut since = None;
        // What the program's own work between two looks said last.
        let mut said = BTreeSet::new();
        // How the task stood when its agents found nothing to do on it, and how it stands at the last look.
        let (mut done_with, mut stands) = (String::new(), String::new());
        while !self.deadline.left()?.is_zero() {
            if let Some(why) = self.wait_for_the_limit(&routine, passes)? {
                return end(&why);
            }
            let synced = match fresh(self.computer, &routine) {
                Ok(None) => return end("the constellation is gone from the default branch"),
                Ok(Some(now)) => {
                    routine = now;
                    Ok(())
                }
                Err(fault) => Err(fault),
            };
            // What the look found to start, and what was there before a pass that starts each agent anyway.
            let (mut wake, mut there) = (None, None);
            // A run for one task looks at its task before each pass. Another one looks when it waits for work, and one
            // that stays looks always: it has to know what a pass that gave nothing had seen.
            let alone = self.asked.task.is_some() || self.goal.is_some();
            let looks = stays || alone || look::waits(self.computer, &routine);
            // A run for one task or goal never runs a pass without its look: that pass would start each agent, also the planner.
            if synced.is_ok() && looks && (alone || !pause::on(self.computer, routine.repo())) {
                let what = match self.asked.task {
                    _ if alone && pause::on(self.computer, routine.repo()) => return end("the repository is paused"),
                    Some(number) => match self.look_at_the_task(&routine, number, &mut said) {
                        Ok(task::Next::End(why)) => return end(&why),
                        Ok(task::Next::Wait(what)) => Some(what),
                        Ok(task::Next::Start(found, now)) => {
                            let what = (now == done_with).then(|| format!("a change of #{number}: its agents found nothing to do"));
                            (stands, wake) = (now, Some(found));
                            what
                        }
                        Err(fault) => Some(format!("an answer of GitHub, which did not come: {}", fault.first_line())),
                    },
                    None => {
                        // Else the pass starts each agent, as in a run that does not stay.
                        let decides = self.goal.is_some() || rest.resting || look::waits(self.computer, &routine);
                        if stays {
                            forget_the_last_round(self.computer, routine.repo())?;
                        }
                        match self.look(&routine, &mut rest.idle, &mut said) {
                            Ok(_) if self.is_goal_closed(&routine) => return end("its goal is closed"),
                            Ok(Sight::Done) if self.goal.is_some() && !stays => {
                                return end("each open task of the goal is done or waits for the person");
                            }
                            Ok(Sight::AsToday) if self.goal.is_some() && !stays => return end("the goal has nothing left to do"),
                            Ok(Sight::AsToday) if self.goal.is_some() => Some("a new task of the goal".into()),
                            Ok(Sight::Wake(found)) if decides => {
                                wake = Some(found);
                                None
                            }
                            Ok(Sight::Wake(found)) => {
                                there = Some(found);
                                None
                            }
                            Ok(Sight::Wait(_)) if rest.resting && !rest.idle.is_empty() => {
                                Some("a change of its work: its agents found nothing to do".into())
                            }
                            Ok(Sight::Wait(what)) if decides => Some(what),
                            Ok(Sight::Done) if stays && decides => Some("your answer: each open task is done or waits for you".into()),
                            Ok(Sight::Done) if decides => return end("each open task is done or waits for the person"),
                            Ok(Sight::AsToday) if rest.resting => Some("new work: nothing is open".into()),
                            Ok(Sight::AsToday | Sight::Wait(_) | Sight::Done) => None,
                            Err(fault) => Some(format!("an answer of GitHub, which did not come: {}", fault.first_line())),
                        }
                    }
                };
                if let Some(mut what) = what {
                    if stays {
                        let until = self.deadline.shown()?;
                        what = format!("{what}. It stays until {}", until.strftime("%d %B, %H:%M"));
                    }
                    let since = since.get_or_insert_with(|| runs::time(&Zoned::now())).clone();
                    if self.wait_for_work(&routine, passes, Waiting { since, what })? {
                        return end(&self.stopped(&routine));
                    }
                    self.go_on_as_the_new_program(&routine, passes, stays.then_some(&rest))?;
                    continue;
                }
            }
            since = None;
            passes = passes.saturating_add(1);
            let began = Zoned::now();
            let passed = match synced {
                Ok(()) => {
                    let done = self.pass(&routine, passes, wake.as_ref());
                    done.or_else(|fault| self.failed(&routine, &fault, Outcome::Error, failures))?
                }
                Err(fault) => self.failed(&routine, &fault, Outcome::PreflightFailed, failures)?,
            };
            let limited = matches!(passed.over, Some(Over::Limited(_)));
            if let Some(over) = &passed.over
                && !limited
            {
                return Ok(End { why: over.to_string(), recorded: true });
            }
            if stop::ends(self.computer, routine.id(), After::Round)? {
                return end(&self.stopped(&routine));
            }
            if passed.worked {
                failures = 0;
                rest = Rest::default();
            } else if limited || passed.failed && held(self.computer, &routine).is_ok_and(|until| until.is_some()) {
                // The next turn waits until the limit ends.
            } else if !passed.failed && passed.blocked.is_empty() && self.asked.task.is_some() {
                // Its task is not done, so the run goes on. The next look starts nothing before the task changed.
                if !passed.taken {
                    done_with.clone_from(&stands);
                }
            } else if passed.failed {
                let wait = Duration::from_secs(self.waits[failures.min(self.waits.len() - 1)]);
                failures += 1;
                let left = self.deadline.left()?.unsigned_abs();
                if left <= wait {
                    return end("its last pass failed, and its time is over before the next try");
                }
                self.computer.tell(format!("pass {passes} had only failures: waiting {} min before the next", wait.as_secs() / 60));
                let next = limit::words(Timestamp::now() + wait);
                let why = format!("its last pass had only failures, and the next starts at {next}");
                self.say_it_waits(&routine, passes, why, &began)?;
                if self.stopped_during(wait, &routine)? {
                    return end(&self.stopped(&routine));
                }
            } else if let Some(wake) = wake.filter(|_| passed.blocked.is_empty()) {
                // A waiting copy does not end here: what gave no work wakes it no more.
                rest.note(wake.lines, &passed);
            } else if stays && passed.blocked.is_empty() {
                // Here another run ends. This one notes what the pass saw, so that only a change starts a session again.
                rest.resting = true;
                if let Some(there) = there {
                    rest.note(there.lines, &passed);
                    if passed.planned {
                        look::planned(self.computer, routine.repo(), Some(&there.news), self.goal.as_ref().map(|_| routine.id()))?;
                    }
                }
            } else {
                let why = if passed.blocked.is_empty() { "every agent reports nothing to do".into() } else { passed.blocked.join("; ") };
                return Ok(End { why, recorded: true });
            }
            // The one floor of a waiting copy: after a pass that started no session, whatever the reason, comes a wait. So
            // passes never follow one another with nothing between them. The same holds after a pass in which an agent found
            // its work taken and none did any: that line is not noted as seen.
            let waits = stays || alone || look::waits(self.computer, &routine);
            if (!passed.started || passed.taken && !passed.worked) && waits {
                let what = "its next look: the last pass had nothing that it could start".into();
                if self.wait_for_work(&routine, passes, Waiting { since: runs::time(&Zoned::now()), what })? {
                    return end(&self.stopped(&routine));
                }
            }
            self.go_on_as_the_new_program(&routine, passes, stays.then_some(&rest))?;
        }
        // The last pass can have finished the task just as the time ran out.
        if let Some(number) = self.asked.task
            && let Ok(task::Next::End(why)) = self.look_at_the_task(&routine, number, &mut said)
        {
            return end(&why);
        }
        end("its time is over")
    }

    fn look_at_the_task(&self, routine: &Routine, number: u64, said: &mut BTreeSet<String>) -> Result<task::Next> {
        let clone = Clone::open(self.computer, routine.repo(), routine.text("url"))?;
        self.after_work(&clone, routine, said); // first, so that the look sees what it merged and closed
        task::look(self.computer, &clone, routine, number)
    }

    fn look(&self, routine: &Routine, idle: &mut BTreeMap<String, String>, said: &mut BTreeSet<String>) -> Result<Sight> {
        let clone = Clone::open(self.computer, routine.repo(), routine.text("url"))?;
        self.after_work(&clone, routine, said); // first, so that the look sees what it merged and freed
        let narrow = self.goal.as_ref().map(|goal| {
            // With the name of the run: another one can start in the same second.
            let begins = Some(format!("goal #{} begins {} for {}", goal.number, self.since, routine.id()));
            look::Goal { number: goal.number, begins }
        });
        look::look(self.computer, &clone, routine, idle, narrow.as_ref())
    }

    /// Whether the person closed the goal of the run. In doubt it goes on: the next look asks again.
    fn is_goal_closed(&self, routine: &Routine) -> bool {
        let Some(goal) = &self.goal else { return false };
        let clone = Clone::open(self.computer, routine.repo(), routine.text("url"));
        clone.is_ok_and(|clone| goal::is_closed(&clone, goal).unwrap_or(false))
    }

    /// A waiting copy runs no pass, so it does here what the program does after one: what was approved goes in. It needs no
    /// session. What was told at the last look is not told again.
    fn after_work(&self, clone: &Clone, routine: &Routine, said: &mut BTreeSet<String>) {
        let (looked, no_alarm) = watch::look_after(self.computer, routine.repo(), routine.text("url"));
        let mut lines = match looked {
            Look::Clean => Vec::new(),
            Look::Unknown(why) | Look::Blind(why) | Look::Broken(why) => vec![format!("watch: {why}")],
        };
        if let Some(no_alarm) = no_alarm {
            lines.extend(after::a_pass(self.computer, clone, routine, no_alarm).into_iter().map(|line| format!("merge: {line}")));
        }
        for line in lines.iter().filter(|line| !said.contains(*line)) {
            self.computer.tell(line.clone());
        }
        *said = lines.into_iter().collect();
    }

    /// Say that it waits, and wait until the next look. A stop returns true.
    fn wait_for_work(&self, routine: &Routine, passes: u32, waiting: Waiting) -> Result<bool> {
        let way = self.way(passes)?;
        let note = Note { way, started: runs::time(&Zoned::now()), held: None, at_work: None, waiting: Some(waiting.clone()) };
        let before = runs::active(self.computer, routine)?;
        runs::write_note(self.computer, routine.id(), &note)?;
        if before.is_none_or(|before| base::tables::text(&before, "waiting_for") != waiting.what) {
            self.computer.tell(format!("waits for {}", waiting.what));
            preflight::show_on_the_page(self.computer, routine.repo());
        }
        let every = variable("PULSAR_LOOK").and_then(|text| text.trim().parse().ok()).unwrap_or(LOOK_EVERY);
        let left = self.deadline.left()?.unsigned_abs();
        self.stopped_during(Duration::from_secs(every).min(left), routine)
    }

    fn pass(&self, routine: &Routine, number: u32, only: Option<&Wake>) -> Result<Passed> {
        let way = self.way(number)?;
        let preference = self.preference(routine);
        Pass {
            computer: self.computer,
            routine,
            started: Zoned::now(),
            way,
            label: format!("pass {number} "),
            preference,
            deadline: Some(&self.deadline),
            only,
        }
        .run()
    }

    fn preference(&self, routine: &Routine) -> Preference {
        if let Some(number) = self.asked.task {
            return task::preference(number);
        }
        if let Some(goal) = &self.goal {
            return goal::preference(goal);
        }
        let mut preference =
            Preference::of(&if self.asked.prefer.is_empty() { routine.names("prefer") } else { self.asked.prefer.clone() });
        if !self.asked.goal.is_empty() {
            let goal = format!("Goal of this run: {}. Prefer tasks that serve it. {}", self.asked.goal, preference.words);
            preference.words = goal.trim_end().into();
        }
        preference
    }

    /// A pass that a fault ended is told, and it is a failed one.
    fn failed(&self, routine: &Routine, fault: &Fault, outcome: Outcome, before: usize) -> Result<Passed> {
        self.computer.warn(fault.to_string());
        if before == 0 {
            preflight::stopped(self.computer, routine, &[fault.first_line().to_string()], outcome)?;
        }
        Ok(Passed { failed: true, ..Passed::default() })
    }

    /// Who ends it, when it takes a planned end.
    fn stopped(&self, routine: &Routine) -> String {
        Over::stopped(self.computer, routine.id()).to_string()
    }

    /// A usage limit holds each session of the account, so the next pass waits until it ends. A stop, a pause and `pulsar
    /// resume` end the wait within seconds. Returns why the run is over, when it is.
    fn wait_for_the_limit(&self, routine: &Routine, passes: u32) -> Result<Option<String>> {
        let mut told = None;
        // A note that cannot be read does not hold here: the pass tells what is wrong with it.
        while !pause::on(self.computer, routine.repo())
            && let Ok(Some(until)) = held(self.computer, routine)
        {
            // The end of the limit is a time on the wall, so what is left at that time is what counts.
            if self.deadline.left()? - until.duration_since(Timestamp::now()) < LEAST {
                let ends = limit::words(self.deadline.shown()?.timestamp());
                return Ok(Some(format!("{}, and its time is over at {ends}", Over::Limited(until))));
            }
            if told != Some(until) {
                told = Some(until);
                self.computer.tell(format!("{}: waiting until then", Over::Limited(until)));
                self.say_it_waits(routine, passes, Over::Limited(until).to_string(), &Zoned::now())?;
            }
            if stop::ends(self.computer, routine.id(), After::Round)? {
                return Ok(Some(self.stopped(routine)));
            }
            let left = Duration::try_from(until.duration_since(Timestamp::now())).unwrap_or_default();
            std::thread::sleep(left.min(LOOK));
        }
        Ok(None)
    }

    /// The note and the page say why no agent starts now, and until when.
    fn say_it_waits(&self, routine: &Routine, passes: u32, why: String, started: &Zoned) -> Result<()> {
        let note = Note { way: self.way(passes)?, started: runs::time(started), held: Some(why), at_work: None, waiting: None };
        runs::write_note(self.computer, routine.id(), &note)?;
        preflight::show_on_the_page(self.computer, routine.repo());
        Ok(())
    }

    /// Wait. A stop or a pause ends the wait. A stop returns true.
    fn stopped_during(&self, wait: Duration, routine: &Routine) -> Result<bool> {
        let end = Instant::now() + wait;
        loop {
            if stop::ends(self.computer, routine.id(), After::Round)? {
                return Ok(true);
            }
            let left = end.saturating_duration_since(Instant::now());
            // That clock stands while the computer sleeps, so the run's own end is looked at too.
            if left.is_zero() || self.deadline.left()?.is_zero() || pause::on(self.computer, routine.repo()) {
                return Ok(false);
            }
            std::thread::sleep(left.min(LOOK));
        }
    }

    /// A run of many hours does not keep the program that it started with. When an install moved the link away from this one,
    /// the program there takes the place of this process, with the same deadline. It does so after a pass, so also a link that
    /// always leads elsewhere holds up no work.
    ///
    /// Until the new one has the lock, nobody holds it. The note of the run stays there, and names this process, which the new
    /// one is too. When the process ends before that, the next look at the constellation records that its run died.
    fn go_on_as_the_new_program(&self, routine: &Routine, passes: u32, rest: Option<&Rest>) -> Result<()> {
        let installed = self.computer.installed();
        let is_installed = self.computer.program().is_ok_and(|program| program == installed);
        let same = || Some(installed.canonicalize().ok()? == std::env::current_exe().ok()?);
        if !is_installed || same() != Some(false) {
            return Ok(());
        }
        let note = self.deadline.note(&Moment::now()?, Timestamp::now());
        base::files::write_whole(&handed_over(self.computer, routine.id()), &note.to_string())?;
        if let Some(rest) = rest {
            rest.hand_over(self.computer, routine.id())?;
        }
        self.computer.tell("the program was updated: the restless run goes on with the new one");
        let mut new = Command::new(&installed);
        new.args(["restless", routine.constellation().unwrap_or_default(), "--repo", routine.repo()]);
        new.args(["--until", &runs::time(&self.deadline.set_to()), "--cycle", &passes.to_string()]);
        // A run for one task or goal takes no `--goal`, also an empty one.
        match (self.asked.task, &self.goal) {
            (Some(number), _) => new.arg(format!("--task={number}")),
            (None, Some(goal)) => new.arg(format!("--only-goal={}", goal.number)),
            (None, None) => new.arg(format!("--goal={}", self.asked.goal)),
        };
        new.args(self.asked.prefer.iter().map(|one| format!("--prefer={one}")));
        new.args(self.asked.stay.then_some("--stay"));
        new.args(self.asked.sent.map(|number| format!("--sent={number}")));
        let fault = new.exec(); // it returns only when the new one did not start
        self.computer.warn(format!("{} does not start, so this program goes on: {fault}", installed.display()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base::files;
    use base::systemd::Systemd;

    /// The ends that come between two passes, so no pass can record them. Going on after an update asks for no preflight.
    #[test]
    fn an_end_between_two_passes_leaves_a_record_with_its_reason() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = |name: &str| folder.path().join(name);
        let computer = Computer::at(&at("home"), at("state"), at("config"), Systemd { units: at("units"), live: false }, vec![]);
        let squad = json!({"id": "demo-squad", "repo": "demo", "url": at("no-repository"), "constellation": "squad", "agents": ["zoe"]});
        files::write_whole(&routines::path_of(&computer, "demo-squad"), &squad.to_string()).expect("a routine");
        let ends_with = |minutes: i64, records: &[(&str, &str)]| {
            let until = runs::time(&(&Zoned::now() + SignedDuration::from_mins(minutes)));
            let going_on = Some(GoingOn { until, passes: 4 });
            let asked = Asked {
                repo: "demo".into(),
                constellation: "squad".into(),
                hours: None,
                ends: String::new(),
                goal: String::new(),
                prefer: vec![],
                task: None,
                only_goal: None,
                going_on,
                another: false,
                team: vec![],
                stay: false,
                sent: None,
            };
            let before = runs::of(&computer, "demo-squad").len();
            assert_eq!(restless(&computer, &asked), Ok(true));
            let all: Vec<_> = runs::of(&computer, "demo-squad").iter().skip(before).map(|run| runs::record(run)).collect();
            assert_eq!(all.len(), records.len());
            for (record, (outcome, why)) in all.into_iter().zip(records) {
                let record = record.expect("whole").expect("a record");
                assert!(
                    record.text("outcome") == *outcome && record.text("summary").contains(why),
                    "{outcome}: {}",
                    record.text("summary")
                );
            }
        };
        ends_with(-1, &[("success", "the restless run ended: its time is over")]);
        ends_with(1, &[("preflight-failed", "sync failed"), ("success", "its last pass failed, and its time is over before the next try")]);
        // An update of the runner is no new run: the stop that a person planned still ends it.
        files::write_whole(&runs::wish_path(&computer, "demo-squad"), "{}").expect("a wish");
        ends_with(1, &[("preflight-failed", "sync failed"), ("success", "the restless run ended: stopped by the person")]);
    }

    #[test]
    fn a_time_that_is_none_starts_nothing() {
        let given = |hours: Option<f64>, until: Option<&str>| {
            let going_on = until.map(|until| GoingOn { until: until.into(), passes: 1 });
            let asked = Asked {
                repo: "demo".into(),
                constellation: "squad".into(),
                hours,
                ends: String::new(),
                goal: String::new(),
                prefer: vec![],
                task: None,
                only_goal: None,
                going_on,
                another: false,
                team: vec![],
                stay: false,
                sent: None,
            };
            let folder = tempfile::tempdir().expect("a folder");
            let at = |name: &str| folder.path().join(name);
            let computer = Computer::at(&at("home"), at("state"), at("config"), Systemd { units: at("units"), live: false }, vec![]);
            Given::of(&asked).and_then(|given| given.deadline(&computer, "demo-squad"))
        };
        for hours in [None, Some(0.0), Some(-1.0), Some(f64::NAN), Some(f64::INFINITY), Some(1e15)] {
            assert!(given(hours, None).is_err_and(|fault| fault.to_string().contains("--hours")), "{hours:?}");
        }
        assert!(given(Some(0.5), None).is_ok_and(|deadline| deadline.left().is_ok_and(|left| left.is_positive())));
        assert!(given(None, Some("tomorrow")).is_err());
        // The second form is that of the program in Python.
        for until in ["2026-12-25T07:30:00", "2026-12-25T07:30:00.524142"] {
            assert_eq!(given(None, Some(until)).map(|deadline| runs::time(&deadline.set_to())), Ok("2026-12-25T07:30:00".into()));
        }
    }
}
