//! The pause of a repository on this computer: one file, which each start and each write on GitHub looks for.
//!
//! A person's pause is an empty file. When pulsar itself stops a repository because a guarantee is broken, the reason is in
//! it, and only a person at a terminal ends such a pause.
use std::path::PathBuf;

use jiff::Timestamp;

use crate::routines::{self, named_or_here, owner_of};
use crate::{Computer, Fault, Result, files};

fn flag(computer: &Computer, repo: &str) -> PathBuf {
    computer.state.join("paused").join(repo)
}

pub fn on(computer: &Computer, repo: &str) -> bool {
    flag(computer, repo).exists()
}

/// Since when it is paused: the time of its file.
pub fn since(computer: &Computer, repo: &str) -> Option<Timestamp> {
    Timestamp::try_from(std::fs::metadata(flag(computer, repo)).ok()?.modified().ok()?).ok()
}

/// The guarantee that is broken, "" for a person's own pause and for none.
pub fn why(computer: &Computer, repo: &str) -> Result<String> {
    let flag = flag(computer, repo);
    match std::fs::read(&flag) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).trim().to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(Fault::at(&flag, error)),
    }
}

/// A person's pause. It does not hide one of pulsar itself.
pub fn put(computer: &Computer, repo: &str) -> Result<()> {
    let _alone = files::lock(computer, &format!("{repo}.pause.lock"), true)?;
    if on(computer, repo) { Ok(()) } else { files::write_whole(&flag(computer, repo), "") }
}

/// Pulsar's own pause, because a guarantee is broken. It takes the place of a person's, so that nobody but a person at a
/// terminal ends it.
pub fn stop(computer: &Computer, repo: &str, reason: &str) -> Result<()> {
    let reason = reason.trim();
    let reason = if reason.is_empty() { "a guarantee is broken" } else { reason }; // an empty file is a person's pause
    let _alone = files::lock(computer, &format!("{repo}.pause.lock"), true)?;
    files::write_whole(&flag(computer, repo), &format!("{reason}\n"))
}

/// End the pause. One of pulsar itself stays, unless `person` is at a terminal.
pub fn lift(computer: &Computer, repo: &str, person: bool) -> Result<()> {
    let _alone = files::lock(computer, &format!("{repo}.pause.lock"), true)?; // a pause can come at the same moment
    let why = why(computer, repo)?;
    if !why.is_empty() && !person {
        return Err(Fault::new(format!("pulsar itself stopped {repo}: {why}")));
    }
    files::remove(&flag(computer, repo))
}

/// The repository that a person means: its short name here or `owner/name`, in any case of the letters. With no name it is
/// that of the present folder. A name that is not known stops the command: nothing would be paused.
pub fn known(computer: &Computer, name: &str) -> Result<String> {
    let mut repos: Vec<String> = routines::all(computer).iter().map(|routine| routine.repo().to_string()).collect();
    repos.sort();
    repos.dedup();
    let asked = named_or_here(computer, name)?.to_lowercase();
    let mut found = Vec::new();
    for repo in &repos {
        if repo.to_lowercase() == asked || owner_of(computer, repo)?.to_lowercase() == asked {
            found.push(repo.clone());
        }
    }
    match &found[..] {
        [one] => Ok(one.clone()),
        _ => {
            let there = if repos.is_empty() { "There is none yet".to_string() } else { format!("There is: {}", repos.join(", ")) };
            Err(Fault::new(format!("no repository `{asked}` on this computer, so nothing changed. {there}")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systemd::Systemd;

    #[test]
    fn a_later_pause_of_a_person_does_not_hide_pulsars_own_stop() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = |name: &str| folder.path().join(name);
        let computer = Computer::at(&at("home"), at("state"), at("config"), Systemd { units: at("units"), live: false }, Vec::new());
        stop(&computer, "demo", "the agents' app changed `main` itself").expect("a stop");
        put(&computer, "demo").expect("a person's pause");
        assert_eq!(why(&computer, "demo"), Ok("the agents' app changed `main` itself".into()));
        assert!(lift(&computer, "demo", false).is_err(), "nobody but a person at a terminal ends it");
        lift(&computer, "demo", true).expect("that person");
        assert!(!on(&computer, "demo"));
    }
}
