//! `pulsar accept`: the person looks at settings that somebody else merged, and lets this computer use them.
use base::consent;
use base::{Computer, Fault, Result, fail};

use crate::terminal::says_yes;

/// The yes counts for the commit and the settings on the screen. What is merged meanwhile waits for its own.
pub fn accept(computer: &Computer, named: &str) -> Result<()> {
    if base::computer::in_session_of_an_agent() || !crate::at_terminal() {
        return fail("`pulsar accept` asks you, so run it yourself in a terminal. No agent session and no script can say yes");
    }
    let nothing = |fault: Fault| Fault::new(format!("nothing was accepted: {fault}"));
    let look = consent::look(computer, named).map_err(nothing)?;
    if let Some(now) = &look.new_default
        && !says_yes(&format!("GitHub's default branch is `{now}` now, and it was `{}`. Is that your change?", look.old_default()))
    {
        return fail("nothing was accepted, and nothing starts here");
    }
    if look.shown.lines.is_empty() {
        look.accept(computer)?;
        computer.tell("no setting waits: this computer uses the repository's settings as they are");
        return Ok(());
    }
    computer.tell(format!(
        "These settings of {} decide what runs on this computer, outside the sandbox too (`environment.setup`).\n\
         They are on the default branch, commit {}, and this computer did not accept them:\n\n{}\n",
        look.repo,
        look.shown.commit(),
        look.shown.told().join("\n")
    ));
    if !says_yes("Use them on this computer?") {
        return fail("nothing was accepted, and nothing starts here on these settings");
    }
    look.accept(computer)?;
    computer.tell("accepted on this computer");
    Ok(())
}
