//! `pulsar team save` and `take`: what a person reads and answers. The file itself is in `base::teamfile`.
use std::path::Path;

use base::teamfile::Team;
use base::{Computer, Result, fail, routines};

use crate::terminal::says_yes;

pub fn save(computer: &Computer, file: &str, repo: &str) -> Result<()> {
    refuse_a_session()?;
    let team = Team::here(computer, &routines::named_or_here(computer, repo)?)?;
    team.write(Path::new(file))?;
    let name = Path::new(file).file_name().unwrap_or_default().to_string_lossy();
    computer.tell(format!(
        "{file} holds {}. Give it to a colleague: pulsar team take {name}\n\
         It holds your own texts: read it before you share it. The words of a project for an agent stay in the project",
        team.size()
    ));
    Ok(())
}

/// The yes counts for what is on the screen: the file is read once.
pub fn take(computer: &Computer, file: &str) -> Result<()> {
    refuse_a_session()?;
    let team = Team::read(file)?;
    if !crate::at_terminal() {
        return fail("`pulsar team take` asks you, so run it yourself in a terminal. No agent session and no script can say yes");
    }
    computer.tell(format!("This team is in {file}. All of it, for you to read:\n{}\n", team.in_plain_words()));
    let theirs = team.replaces(computer)?;
    if !theirs.is_empty() {
        computer.tell(format!("These take the place of the ones you have: {}\n", theirs.join(", ")));
    }
    let off = team.timed(computer)?;
    if !off.is_empty() {
        let named: Vec<String> = off.iter().map(|(repo, name)| format!("{name} in {repo}")).collect();
        computer.tell(format!(
            "You have a time for {}. The taken one is switched off there, so nothing starts before you switch it on\n",
            named.join(", ")
        ));
    }
    if !says_yes("Use this team, in all your projects?") {
        return fail("nothing changed");
    }
    team.take(computer, &off)?.iter().for_each(|line| computer.tell(line));
    Ok(())
}

fn refuse_a_session() -> Result<()> {
    if base::computer::in_session_of_an_agent() {
        return fail("the team is the owner's; an agent session neither saves nor takes one");
    }
    Ok(())
}
