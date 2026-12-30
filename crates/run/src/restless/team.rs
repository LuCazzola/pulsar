//! What a run of a team looks at before it starts: see [`base::copies`] for what a team is.
use base::repository::Clone;
use base::{Computer, Result, Routine, fail, routines};

use crate::passes;
use crate::spend::{Budget, Ledger};

/// Refuse a run that would start no session: the day's money is spent, or a usage limit holds.
pub(super) fn limits(computer: &Computer, routine: &Routine, none: &str) -> Result<()> {
    let repo = routine.repo();
    let config = Clone::open(computer, repo, routine.text("url"))?.config()?.unwrap_or_default();
    if let Err(why) = Budget::of(&config)?.allows(&Ledger::of(computer, repo), None) {
        return fail(format!("{none} starts: {why}"));
    }
    if let Some(until) = passes::held(computer, routine)? {
        return fail(format!("{none} starts: {}", passes::Over::Limited(until)));
    }
    Ok(())
}

pub(super) fn has_a_reviewer(computer: &Computer, routine: &Routine) -> Result<bool> {
    Ok(routines::members(computer, routine)?.iter().any(|member| member.text("can") == "review"))
}
