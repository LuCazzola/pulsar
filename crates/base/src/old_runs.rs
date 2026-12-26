//! The runs of the program in Python that work at this moment (#244). Their hooks start Python with the installed link.
//! A link that leads to this program then makes each later session of such a run useless: its guards refuse every call.
//!
//! A run holds `<state>/locks/<id>.lock` until its process ends, in Python as here. So a lock that is free is nobody's run,
//! also when its file is still there.
use std::fs::File;

use crate::routines::{self, Routine};
use crate::{Computer, Result, fail, files};

/// The locks of each run and talk, none of which works now. No new one of them starts while the caller keeps these.
/// A fault names each that works, and how to end it.
pub(crate) fn hold_off(computer: &Computer) -> Result<Vec<File>> {
    let (mut held, mut working) = (Vec::new(), Vec::new());
    // The constellations first: the agents of one that runs end with it, and have no stop of their own.
    let (constellations, agents): (Vec<_>, Vec<_>) = routines::all(computer).into_iter().partition(|one| one.constellation().is_some());
    let mut inside: Vec<String> = Vec::new();
    for routine in constellations {
        match files::lock(computer, &format!("{}.lock", routine.id()), false)? {
            Some(lock) => held.push(lock),
            None => {
                working.push(of_constellation(computer, &routine));
                inside.extend(routines::members(computer, &routine).unwrap_or_default().iter().map(|one| one.id().to_string()));
            }
        }
    }
    for routine in agents {
        match files::lock(computer, &format!("{}.lock", routine.id()), false)? {
            Some(lock) => held.push(lock),
            None if inside.iter().any(|id| id == routine.id()) => {}
            None => working.push(format!(
                "{id} runs: `systemctl --user stop pulsar-{id}.service` ends it now (Ctrl-C where you started it by hand)",
                id = routine.id()
            )),
        }
    }
    // A talk of the control page is a thread of the page's loop, which holds `page.lock`.
    match files::lock(computer, "page.lock", false)? {
        Some(lock) => held.push(lock),
        None if talks(computer) => working.push(
            "a talk on the control page works: wait for its next question, or end it with `systemctl --user stop pulsar-page.service`"
                .into(),
        ),
        None => {}
    }
    if working.is_empty() {
        return Ok(held);
    }
    fail(format!(
        "the installed pulsar is the one in Python, and it works now. Its later sessions could do nothing with this one in its \
         place. End what is below, or wait for its end, and run this again:\n  {}",
        working.join("\n  ")
    ))
}

fn of_constellation(computer: &Computer, routine: &Routine) -> String {
    let name = routine.constellation().unwrap_or_default();
    format!(
        "{name} of {repo} runs: `{program} stop {name} --repo {repo}` ends it after its present session",
        repo = routine.repo(),
        program = computer.installed().display()
    )
}

/// Whether a talk of some repository waits for its session.
fn talks(computer: &Computer) -> bool {
    let repos = std::fs::read_dir(computer.state.join("page")).into_iter().flatten().flatten();
    repos
        .flat_map(|repo| files::with_ending(&repo.path().join("talks"), "json"))
        .any(|talk| files::note(&talk).get("status").and_then(|status| status.as_str()) == Some("thinking"))
}
