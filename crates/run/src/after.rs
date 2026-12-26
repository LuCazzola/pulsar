//! What the runner does by itself after a pass. The approved work goes into its target, what ended goes away, and one pull request
//! brings the collected work to the owner. No model takes part, and nothing happens in a pause.
use base::lines::labels;
use base::repository::Clone;
use base::text::cut;
use base::{Computer, Result, Routine, consent, pause, routines};
use desk::watch::NoAlarm;
use desk::{Hands, Project, after};
use github::Gh;
use github::collection::{self, Carried, Collected};
use github::data::Milestone;
use github::labels::Labels;
use github::way::{self, Collection};
use guard::role::PROTECTED;
use session::reach;

use crate::preflight;

/// The most of a fault that the record of the run has, in signs.
const WHY: usize = 160;

/// One line for each thing that was done or that failed. A fault here fails no pass, because the next pass does it again.
pub fn a_pass(computer: &Computer, clone: &Clone, routine: &Routine, _: NoAlarm) -> Vec<String> {
    let (repo, url) = (routine.repo(), routine.text("url"));
    if routines::github_name(url).is_none() || pause::on(computer, repo) {
        return Vec::new();
    }
    let failed = |what: &str, why: &str| format!("{what}: {}", cut(why, WHY));
    let mut lines = bring_in(computer, clone, routine)
        .unwrap_or_else(|fault| vec![failed("approved work and ended branches were not looked at", fault.first_line())]);
    lines.extend(
        carry_goals(computer, clone, routine).unwrap_or_else(|fault| vec![failed("the goals were not looked at", fault.first_line())]),
    );
    match collection::keep_open(computer, repo) {
        Ok(kept) => lines.extend(kept.into_iter().filter_map(|(target, word)| {
            Some(failed(&format!("the pull request of `{target}` for the owner is not up to date"), word.err()?.first_line()))
        })),
        Err(fault) => lines.push(failed("the pull request for the owner was not looked at", fault.first_line())),
    }
    lines
}

/// The branch of each goal with no open task left goes into the next one. One line for each that did, or that is held.
fn carry_goals(computer: &Computer, clone: &Clone, routine: &Routine) -> Result<Vec<String>> {
    let usual = routine.text("target");
    if usual.is_empty() {
        return Ok(Vec::new());
    }
    let open: Vec<Milestone> = Gh::at(&clone.folder).all("/milestones?state=open")?;
    let mut lines = Vec::new();
    let mut work = None;
    for one in open.iter().filter(|one| one.open_issues == 0 && one.closed_issues > 0) {
        // A choice that cannot be read holds its goal, and the start of each session says so.
        let Ok(way) = way::trusted(computer, routine.repo(), one, &clone.default) else { continue };
        let Some(goal) = way.collect.filter(|goal| goal.branch() != usual) else { continue };
        let next = match way.next {
            Some(next) => next,
            None => Collection::of(usual, &clone.default)?,
        };
        if work.is_none() {
            work = Some(Collected::of(computer, clone)?);
        }
        let Some(work) = &work else { continue };
        let (from, into) = (goal.branch(), next.branch());
        let waits = way::still_collecting(computer, routine.repo(), &open, &clone.default, &goal);
        match work.carry(&goal, &next, waits) {
            Ok(Carried::Nothing) => {}
            Ok(Carried::Merged) => lines.push(format!("the goal of `{from}` is reached: the branch is in `{into}`")),
            Ok(Carried::Conflict) => {
                let azimuth = clone.text(".skills/azimuth/azimuth.toml")?;
                let label = Labels::noted(&labels(azimuth.as_deref())).name("ready-for-agent").to_string();
                if let Some(task) = work.ask_for_merge(&goal, &next, one.number, &label)? {
                    lines.push(format!("`{from}` and `{into}` changed the same lines: #{task} asks a builder to merge them"));
                }
            }
            Ok(Carried::Held(why)) => lines.push(format!("`{from}` does not go into `{into}` yet: {}", cut(&why, WHY))),
            Err(fault) => lines.push(format!("`{from}` did not go into `{into}`: {}", cut(fault.first_line(), WHY))),
        }
    }
    Ok(lines)
}

fn bring_in(computer: &Computer, clone: &Clone, routine: &Routine) -> Result<Vec<String>> {
    let (repo, url) = (routine.repo(), routine.text("url"));
    let settings = consent::accepted_config(computer, clone)?;
    let (_, bot) = preflight::app(computer, repo, url)?;
    let project = Project {
        computer,
        routine,
        settings: &settings,
        protected: &reach::protected(&settings, &PROTECTED)?,
        bot,
        me: base::github::me(&clone.folder),
        hands: Box::new(|| Hands::open(computer, repo, url)),
    };
    Ok([after::merge_approved, after::close_merged, after::delete_ended, after::delete_old_locks]
        .iter()
        .flat_map(|act| act(&project))
        .collect())
}
