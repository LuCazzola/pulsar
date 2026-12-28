//! Which of two tasks goes first, as a person says it: `pulsar order`, and the page's "Take it back" of such an order.
use base::lines;
use base::repository::Clone;
use base::{Computer, Result, fail, routines};
use desk::{Hands, Locks, Name};
use github::data::Pull;
use github::labels::Labels;
use github::order::{order as put, take_back, tasks_of};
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

    let pulls: Vec<Pull> = gh.all("/pulls?state=open")?;
    let of_the_task = |number: u64| {
        let of = |pull: &&Pull| tasks_of(pull).contains(&task);
        pulls.iter().filter(of).any(|pull| pull.number == number)
    };
    let hands = Hands::open(computer, repo, url)?;
    for held in Locks::of(computer, repo, "")?.held(&hands)? {
        let at_work = match held.name {
            Some(Name::Issue(number)) => number == task,
            Some(Name::Pull(number)) => of_the_task(number),
            _ => false,
        };
        if at_work {
            return fail(format!("a session works on #{task} now, so nothing changed: {}. Try again after it, or stop it", held.said));
        }
    }
    if undo { take_back(&gh, &policy, &labels, task, first) } else { put(&gh, &policy, &labels, task, first) }
}
