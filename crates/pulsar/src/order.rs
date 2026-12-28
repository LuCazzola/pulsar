//! `pulsar order`: a person says which of two tasks goes first.
use base::{Computer, Result, routines};

pub fn order(computer: &Computer, repo: &str, task: u64, first: u64, undo: bool) -> Result<()> {
    let repo = routines::named_or_here(computer, repo)?;
    computer.tell(page::order(computer, &repo, task, first, undo)?);
    Ok(())
}
