//! The acts of a supervisor: `look`, `wait`, `note`, `report` and `file`, and `send`, `call-back` and `start`, which the
//! runner does through [`Teams`]. The runner takes these from it and nothing else, so a request that is new to pulsar is
//! refused by itself. Its token writes nothing on GitHub: what `file` opens, the runner opens with its own hands.
use std::collections::BTreeMap;

use base::supervisor::{self, PART, Report, Watch};
use base::{Result, fail, pause, routines, runs};
use github::board::{self, Board};
use github::labels::Labels;
use github::struggles::timeless;
use jiff::Timestamp;
use serde_json::{Value, json};

use super::{Desk, no};
use crate::request::Request;

/// What a supervisor asks for: a team for one task.
pub struct Order {
    pub task: u64,
    /// The squad, or empty for a team of `agents`.
    pub squad: String,
    pub agents: Vec<String>,
    pub why: String,
    pub done: String,
    pub hours: u32,
    /// The start of its own time.
    pub watch: i64,
}

/// What starts and ends runs for a supervisor. It is the runner's part that runs constellations: it has the pause, the
/// budget and the usage limit, which each of these passes. Each answer is one line for the session.
pub trait Teams: std::marker::Send {
    fn send(&self, order: &Order) -> Result<String>;
    fn call_back(&self, id: u64) -> Result<String>;
    fn start(&self, squad: &str) -> Result<String>;
}

/// The most hours of a team.
const HOURS: u32 = 24;

/// A name of a squad or an agent: no path, no option and one line.
fn name(name: &str) -> Result<&str> {
    let fits = |sign: char| sign.is_alphanumeric() || [' ', '-', '_'].contains(&sign);
    if name.is_empty() || name.starts_with(['-', ' ']) || name.chars().count() > 60 || !name.chars().all(fits) {
        return fail("a name of a squad or an agent has letters, digits, `-` and `_`, and begins with a letter or a digit");
    }
    Ok(name)
}

fn line(text: &str) -> Result<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let fits = !text.is_empty() && text.chars().count() <= PART;
    if fits { Ok(text) } else { fail(format!("--why and --done have 1 to {PART} signs each")) }
}

impl Desk<'_> {
    pub(super) fn supervises(&mut self, request: &Request) -> Result<String> {
        let is_an_act = matches!(
            request,
            Request::Look {}
                | Request::Wait {}
                | Request::Note { .. }
                | Request::Report { .. }
                | Request::File { .. }
                | Request::Send { .. }
                | Request::CallBack { .. }
                | Request::Start { .. }
        );
        if !is_an_act {
            return fail("a supervisor session does not do this");
        }
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let Some(mut watch) = Watch::of(computer, repo)? else { return fail("no supervisor is switched on here") };
        let ended = if let Some(why) = &watch.stopped {
            Some(why.as_str())
        } else if supervisor::is_off(computer, repo) {
            Some("the person switched the supervisor off")
        } else if Timestamp::now().as_second() >= watch.ends {
            Some("the time of the supervisor is over")
        } else {
            None
        };
        if let Some(why) = ended.map(str::to_string) {
            // The one report is still owed to the person, so it passes. A wait is what a supervisor does all day, so it
            // hears the end as news and not as a fault.
            match request {
                Request::Report { .. } => {}
                Request::Wait {} => return Ok(format!("{why}: send your report if you have not, and end")),
                _ => return fail(format!("{why}: only `report` is left, then end")),
            }
        }
        match request {
            Request::Look {} => {
                let (local, board) = self.overview()?;
                watch.seen = sum(&local, &json!(board));
                watch.keep(computer, repo)?;
                let mut seen = local;
                seen["board"] = json!(board);
                serde_json::to_string_pretty(&seen).map_err(|error| base::Fault::new(format!("the overview: {error}")))
            }
            Request::Wait {} => {
                let before = watch.seen_board();
                let before = &before;
                let had = |part: &str| before["missing"].as_array().is_some_and(|parts| parts.iter().any(|one| one == part));
                // A part that GitHub gave then and does not give now is a fault, and no news: else each short one gave
                // the model two turns. What this computer knows is compared all the same.
                let now = match self.overview() {
                    Ok((local, board)) if board.unanswered().all(had) => sum(&local, &json!(board)),
                    Ok((local, _)) => sum(&local, before),
                    Err(_) => sum(&self.local()?, before),
                };
                if now == watch.seen {
                    return Ok(String::new());
                }
                watch.seen = now;
                watch.keep(computer, repo)?;
                Ok("something is new: look with `pulsar supervise look`".into())
            }
            Request::Send { task, squad, agents, why, done, hours } => {
                guard::session::runner::decided(self.work, "supervise", 4, false).map_err(no)?;
                match (squad.is_empty(), agents.is_empty()) {
                    (false, true) => drop(name(squad)?),
                    (true, false) => drop(agents.iter().map(|one| name(one)).collect::<Result<Vec<_>>>()?),
                    _ => return fail("name a squad with `--squad`, or agents with `--team`, and not both"),
                }
                if !(1..=HOURS).contains(hours) {
                    return fail(format!("--hours is 1 to {HOURS}"));
                }
                let order = Order {
                    task: *task,
                    squad: squad.clone(),
                    agents: agents.clone(),
                    why: line(why)?,
                    done: line(done)?,
                    hours: *hours,
                    watch: watch.started,
                };
                self.changes(&mut watch, |teams| teams.send(&order))
            }
            Request::CallBack { id } => {
                guard::session::runner::decided(self.work, "supervise", 5, false).map_err(no)?;
                self.changes(&mut watch, |teams| teams.call_back(*id))
            }
            Request::Start { squad } => {
                guard::session::runner::decided(self.work, "supervise", 6, false).map_err(no)?;
                name(squad)?;
                self.changes(&mut watch, |teams| teams.start(squad))
            }
            Request::Note { text } => {
                guard::session::runner::decided(self.work, "supervise", 1, false).map_err(no)?;
                watch.note(text)?;
                watch.keep(computer, repo)?;
                Ok("noted".into())
            }
            Request::Report { decided, waiting, wrong } => {
                guard::session::runner::decided(self.work, "supervise", 2, false).map_err(no)?;
                if watch.report.is_some() {
                    return fail("this time has its report already: there is one for each time that it is switched on");
                }
                let part = |text: &str| {
                    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    let fits = !text.is_empty() && text.chars().count() <= PART;
                    if fits { Ok(text) } else { fail(format!("each part of the report has 1 to {PART} signs: write `nothing` for none")) }
                };
                watch.report = Some(Report { decided: part(decided)?, waiting: part(waiting)?, wrong: part(wrong)? });
                watch.keep(computer, repo)?;
                Ok("the person reads it on the control page and with `pulsar status`".into())
            }
            Request::File { goal, title, text, cause } => {
                guard::session::runner::decided(self.work, "supervise", 3, false).map_err(no)?;
                self.file(&mut watch, *goal, title, text, cause)
            }
            _ => fail("a supervisor session does not do this"),
        }
    }

    /// An act that starts or ends a run. It counts with `file` in one count of the hour, and one too many ends the time.
    fn changes(&mut self, watch: &mut Watch, act: impl FnOnce(&dyn Teams) -> Result<String>) -> Result<String> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        if !watch.act(Timestamp::now().as_second()) {
            return self.too_many(watch);
        }
        watch.keep(computer, repo)?;
        let Some(teams) = self.teams.as_deref() else { return fail("this runner starts no team") };
        act(teams)
    }

    /// The board of the repository, and what this computer knows of its squads. No word of a stranger is in it.
    fn overview(&mut self) -> Result<(Value, Board)> {
        let local = self.local()?;
        let of_agent = self.squads_of_agents();
        let now = self.project.open()?;
        // No record of runs goes with it: `local` tells the pause and the last run of each squad.
        let (labels, when) = (Labels::of(self.work)?, Timestamp::now());
        let mut board = board::read(now.hands.github(), &now.policy, &labels, &of_agent, None, when)?;
        board.unseen = vec!["Why runs failed, and the usage limit of this computer, are not in this overview.".into()];
        Ok((local, board))
    }

    fn squads_of_agents(&self) -> BTreeMap<String, Vec<String>> {
        let mut of_agent: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for routine in routines::of(self.project.computer, self.project.routine.repo()) {
            let Some(name) = routine.constellation() else { continue };
            for member in routine.names("agents") {
                of_agent.entry(routines::agent_in(&member).into()).or_default().push(name.into());
            }
        }
        of_agent
    }

    /// The part of the overview that GitHub has no say in.
    fn local(&self) -> Result<Value> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let all = routines::of(computer, repo);
        let mut squads = Vec::new();
        for routine in &all {
            let Some(name) = routine.constellation() else { continue };
            let last = runs::last(computer, routine.id())?;
            squads.push(json!({
                "name": name,
                "works": runs::active(computer, routine)?.is_some(),
                "stop_planned": runs::wish_path(computer, routine.id()).exists(),
                "last_run": last.map(|run| json!({"outcome": run.text("outcome"), "ended": run.text("ended")})),
            }));
        }
        Ok(json!({"paused": pause::on(computer, repo), "squads": squads}))
    }
}

/// One text for one state of the overview, to tell whether it changed. A wait that grew longer by an hour is no change.
fn sum(local: &Value, board: &Value) -> String {
    let mut board = board.clone();
    for one in board["struggles"].as_array_mut().into_iter().flatten() {
        if let Some(says) = one["says"].as_str().map(timeless) {
            one["says"] = says.into();
        }
    }
    json!({"local": local, "board": board}).to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::sum;

    #[test]
    fn the_passing_of_time_is_no_news() {
        let at = |says: &str| sum(&json!({}), &json!({"struggles": [{"task": 5, "says": says}]}));
        assert_eq!(at("its question waits for you for 13 hours: May I?"), at("its question waits for you for 14 hours: May I?"));
        assert_eq!(at("it is ready for 7 hours, and no squad took it"), at("it is ready for 30 hours, and no squad took it"));
        assert_ne!(at("its change #9 was sent back 3 times"), at("its change #9 was sent back 4 times"));
    }
}
