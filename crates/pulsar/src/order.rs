//! `pulsar order`: a person says which of two tasks goes first.
use base::lines;
use base::repository::Clone;
use base::{Computer, Result, fail, routines};
use desk::{Hands, Locks, Name};
use github::data::Pull;
use github::labels::Labels;
use github::order::{order as put, take_back};
use github::{Gh, Policy};

/// Nothing changes while a session works on the task that would wait, or reviews its change.
pub fn order(computer: &Computer, repo: &str, task: u64, first: u64, undo: bool) -> Result<()> {
    let repo = routines::named_or_here(computer, repo)?;
    let all = routines::of(computer, &repo);
    let Some(url) = all.first().map(|one| one.text("url")) else { return fail(format!("no routines for '{repo}'")) };
    let clone = Clone::open(computer, &repo, url)?;
    let gh = Gh::at(&clone.folder);
    let policy = Policy::accepted(computer, &gh, &clone)?;
    let labels = Labels::noted(&lines::labels(clone.text(".skills/azimuth/azimuth.toml")?.as_deref()));

    let pulls: Vec<Pull> = gh.all("/pulls?state=open")?;
    let of_the_task = |number: u64| {
        let branch = |pull: &&Pull| pull.head.branch.ends_with(&format!("/issue-{task}"));
        pulls.iter().filter(branch).any(|pull| pull.number == number)
    };
    let hands = Hands::open(computer, &repo, url)?;
    for held in Locks::of(computer, &repo, "")?.held(&hands)? {
        let at_work = match held.name {
            Some(Name::Issue(number)) => number == task,
            Some(Name::Pull(number)) => of_the_task(number),
            _ => false,
        };
        if at_work {
            return fail(format!("a session works on #{task} now, so nothing changed: {}. Try again after it, or stop it", held.said));
        }
    }
    let said = if undo { take_back(&gh, &policy, &labels, task, first)? } else { put(&gh, &policy, &labels, task, first)? };
    computer.tell(said);
    Ok(())
}
