//! What the runner does by itself after a pass. The approved work goes into its target, what ended goes away, and one pull request
//! brings the collected work to the owner. No model takes part, and nothing happens in a pause.
use base::repository::Clone;
use base::text::cut;
use base::{Computer, Result, Routine, consent, pause, routines};
use desk::watch::NoAlarm;
use desk::{Hands, Project, after};
use github::collection;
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
    match collection::keep_open(computer, repo) {
        Ok(kept) => lines.extend(kept.into_iter().filter_map(|(target, word)| {
            Some(failed(&format!("the pull request of `{target}` for the owner is not up to date"), word.err()?.first_line()))
        })),
        Err(fault) => lines.push(failed("the pull request for the owner was not looked at", fault.first_line())),
    }
    lines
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
