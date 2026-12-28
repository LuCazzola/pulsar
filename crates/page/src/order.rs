//! Which of two tasks goes first, as a person says it: `pulsar order`, and the page's "Take it back" of such an order.
use base::lines;
use base::repository::Clone;
use base::supervisor::Acted;
use base::{Computer, Result, fail, routines};
use desk::Hands;
use desk::desk::handover::at_work;
use github::labels::Labels;
use github::order::{lift_supervised, order as put, take_back};
use github::{Gh, Policy};

/// Give the order, or with `undo` take it back. The answer is one line that says what happens. Nothing changes while a session
/// works on the task that would wait, or reviews its change.
pub fn order(computer: &Computer, repo: &str, task: u64, first: u64, undo: bool) -> Result<String> {
    let all = routines::of(computer, repo);
    let Some(url) = all.first().map(|one| one.text("url")) else { return fail(format!("no routines for '{repo}'")) };
    let clone = Clone::open(computer, repo, url)?;
    let gh = Gh::at(&clone.folder);
    let policy = Policy::accepted(computer, &gh, &clone)?;
    let labels = Labels::noted(&lines::labels(clone.text(".skills/azimuth/azimuth.toml")?.as_deref()));

    let hands = Hands::open(computer, repo, url)?;
    if let Some(held) = at_work(computer, repo, &hands, &gh, task)? {
        return fail(format!("a session works on #{task} now, so nothing changed: {held}. Try again after it, or stop it"));
    }
    // The person's word holds: a supervisor's order the other way round goes before theirs comes.
    if !undo && Acted::of(computer, repo)?.before(first).contains(&task) {
        supervised_back(computer, repo, &gh, &policy, &labels, first, task)?;
    }
    if undo { take_back(&gh, &policy, &labels, task, first) } else { put(&gh, &policy, &labels, task, first) }
}

/// Take the supervisor's order back, with its wait. The record says so first, so that it does not give it again.
pub(crate) fn supervised_back(
    computer: &Computer,
    repo: &str,
    gh: &Gh,
    policy: &Policy,
    labels: &Labels,
    task: u64,
    first: u64,
) -> Result<String> {
    let order = Acted::change(computer, repo, |acted| {
        let held = acted.orders.iter_mut().rfind(|one| one.task == task && one.first == first && one.holds());
        let Some(one) = held else { return fail(format!("the supervisor did not put #{first} before #{task}. Nothing changed")) };
        one.back = Some(jiff::Timestamp::now().as_second());
        Ok(one.clone())
    })?;
    lift_supervised(gh, policy, labels, &order)
}
