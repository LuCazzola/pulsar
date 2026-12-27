//! `pulsar review`: the reviewer alone, for one pull request that the person names. It comes also in their own pause.
use base::repository::Clone;
use base::runs::How;
use base::{Computer, Fault, Result, fail, pause, routines};
use github::data::Pull;
use github::milestones::Preference;
use github::{Gh, Policy};

use crate::one::{Start, usual_target};
use crate::passes::{alone, fresh};
use crate::preflight;

/// Returns whether the session went well.
pub fn review(computer: &Computer, repo: &str, number: u64) -> Result<bool> {
    let reviewer =
        routines::of(computer, repo).into_iter().find(|one| one.agent().is_some() && one.text("can") == "review" && one.copy().is_none());
    let Some(reviewer) = reviewer else { return fail(format!("'{repo}' has no agent that can review")) };
    let Some(mut routine) = fresh(computer, &reviewer)? else { return fail("the reviewer is gone from the default branch") };

    // The reviewer runs the code of the change, so a stranger's never reaches it.
    let clone = Clone::open(computer, repo, routine.text("url"))?;
    let gh = Gh::at(&clone.folder);
    let unknown = |fault: Fault| fault.after(format!("could not read whose pull request #{number} is, so nothing ran"));
    let pull: Pull = gh.get(&format!("/pulls/{number}")).map_err(unknown)?;
    if let Some(why) = Policy::accepted(computer, &gh, &clone).map_err(unknown)?.whose(&pull).strange() {
        return fail(format!(
            "pull request #{number} {why}: the reviewer would run a stranger's code on this machine. Read it on GitHub. To take it, push \
             its commits to a branch of this repository yourself"
        ));
    }
    let broken = pause::why(computer, repo)?;
    if !broken.is_empty() {
        return fail(format!("pulsar itself stopped {repo}, so nothing starts: {broken}"));
    }

    let target = usual_target(computer, &routine, &pull.base.branch);
    routine.0.insert("target".into(), target.into());
    let words = format!("Review pull request #{number} and no other. Take no other work in this session.");
    let preference = Preference { words, ..Preference::default() };
    let start = Start { routine: &routine, of: None, preference: &preference, deadline: None, asked_for: Some(number) };
    let (how, summary) = alone(computer, &start)?;
    preflight::show_on_the_page(computer, repo);
    computer.tell(format!("{}: {how}", routine.id()));
    if !summary.is_empty() {
        computer.tell(summary);
    }
    Ok(how == How::Success)
}
