//! The acts of a supervisor: `look`, `wait`, `note` and `report`. The runner takes these from it and nothing else, so a
//! request that is new to pulsar is refused by itself. Its token writes nothing on GitHub, and no act here does either.
use std::collections::BTreeMap;

use base::supervisor::{self, PART, Report, Watch};
use base::{Result, fail, pause, routines, runs};
use github::board::{self, Board};
use github::labels::Labels;
use jiff::Timestamp;
use serde_json::{Value, json};

use super::{Desk, no};
use crate::request::Request;

/// What a session hears when its time as a supervisor is over.
const OVER: &str = "write your last words and end";

impl Desk<'_> {
    pub(super) fn supervises(&mut self, request: &Request) -> Result<String> {
        if !matches!(request, Request::Look {} | Request::Wait {} | Request::Note { .. } | Request::Report { .. }) {
            return fail("a supervisor session does not do this");
        }
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let Some(mut watch) = Watch::of(computer, repo)? else { return fail("no supervisor is switched on here") };
        let ended = if supervisor::is_off(computer, repo) {
            Some("the person switched the supervisor off")
        } else if Timestamp::now().as_second() >= watch.ends {
            Some("the time of the supervisor is over")
        } else {
            None
        };
        if let Some(why) = ended {
            // A wait is what a supervisor does all day, so it hears the end as news and not as a fault.
            return match request {
                Request::Wait {} => Ok(format!("{why}: {OVER}")),
                _ => fail(format!("{why}: {OVER}")),
            };
        }
        match request {
            Request::Look {} => {
                let seen = self.overview()?;
                watch.seen = sum(&seen);
                watch.keep(computer, repo)?;
                serde_json::to_string_pretty(&seen).map_err(|error| base::Fault::new(format!("the overview: {error}")))
            }
            Request::Wait {} => {
                let now = sum(&self.overview()?);
                if now == watch.seen {
                    return Ok(String::new());
                }
                watch.seen = now;
                watch.keep(computer, repo)?;
                Ok("something is new: look with `pulsar supervise look`".into())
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
            _ => fail("a supervisor session does not do this"),
        }
    }

    /// The board of the repository, and what this computer knows of its squads. No word of a stranger is in it.
    fn overview(&mut self) -> Result<Value> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let all = routines::of(computer, repo);
        let mut squads = Vec::new();
        let mut of_agent: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for routine in &all {
            let Some(name) = routine.constellation() else { continue };
            for member in routine.names("agents") {
                of_agent.entry(routines::agent_in(&member).into()).or_default().push(name.into());
            }
            let last = runs::last(computer, routine.id())?;
            squads.push(json!({
                "name": name,
                "works": runs::active(computer, routine)?.is_some(),
                "stop_planned": runs::wish_path(computer, routine.id()).exists(),
                "last_run": last.map(|run| json!({"outcome": run.text("outcome"), "ended": run.text("ended")})),
            }));
        }
        let now = self.project.open()?;
        let board: Board = board::read(now.hands.github(), &now.policy, &Labels::of(self.work)?, &of_agent)?;
        Ok(json!({"paused": pause::on(computer, repo), "squads": squads, "board": board}))
    }
}

/// One text for one state of the overview, to tell whether it changed.
fn sum(overview: &Value) -> String {
    overview.to_string()
}
