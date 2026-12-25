//! `pulsar accept`: the person looks at settings that somebody else merged, and lets this computer use them.
use base::consent::Shown;
use base::repository::Clone;
use base::{Computer, Fault, Result, fail, files, routines, sync};

use crate::terminal::says_yes;

/// The yes counts for the commit and the settings on the screen. What is merged meanwhile waits for its own.
pub fn accept(computer: &Computer, named: &str) -> Result<()> {
    if base::computer::in_session_of_an_agent() || !crate::at_terminal() {
        return fail("`pulsar accept` asks you, so run it yourself in a terminal. No agent session and no script can say yes");
    }
    let repo = routines::named_or_here(computer, named)?;
    let url = routines::address_of(computer, &repo)?;
    let mut clone = Clone::open(computer, &repo, &url)?;
    if let Some(now) = clone.moved_default() {
        if !says_yes(&format!("GitHub's default branch is `{now}` now, and it was `{}`. Is that your change?", clone.default)) {
            return fail("nothing was accepted, and nothing starts here");
        }
        clone.take_default(now)?;
        // The record of who changed the other branch says nothing about this one.
        files::remove(&computer.state.join("watch").join(format!("{repo}.json")))?;
    }
    let nothing = |fault: Fault| Fault::new(format!("nothing was accepted: {fault}"));
    let shown = Shown::of(computer, &clone).map_err(nothing)?;
    if shown.lines.is_empty() {
        shown.accept(computer, &clone)?;
        computer.tell("no setting waits: this computer uses the repository's settings as they are");
        return Ok(());
    }
    computer.tell(format!(
        "These settings of {repo} decide what runs on this computer, outside the sandbox too (`environment.setup`).\n\
         They are on the default branch, commit {}, and this computer did not accept them:\n\n{}\n",
        shown.commit(),
        shown.lines.join("\n")
    ));
    if !says_yes("Use them on this computer?") {
        return fail("nothing was accepted, and nothing starts here on these settings");
    }
    shown.accept(computer, &clone)?;
    if !sync::setup_unfinished(computer, &repo) {
        sync::repository(computer, &repo, &url)?;
    }
    computer.tell("accepted on this computer");
    Ok(())
}
