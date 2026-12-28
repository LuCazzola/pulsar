//! What a person told a squad about a task. The runner keeps it in its own state, where no session writes, and nothing of it
//! goes to GitHub. A new session gets it in its prompt, and one that runs gets it once, when it asks.
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::text::{one_spaced, plain_line};
use crate::{Computer, Fault, Result, fail, files};

/// The most signs of one text.
pub const MOST: usize = 500;

/// One text that a person told a squad.
#[derive(Serialize, Deserialize)]
pub struct Told {
    pub id: String,
    /// The name of the constellation. A copy has a name of its own.
    pub squad: String,
    pub task: u64,
    /// One line with no sign that a terminal obeys.
    pub text: String,
    /// The sessions that have it, by the folder of each.
    #[serde(default)]
    has: BTreeSet<String>,
    /// Taken back. It stays until each session that has it heard so.
    #[serde(default)]
    back: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Book {
    /// The number of the last one, so no id comes twice.
    last: u64,
    all: Vec<Told>,
}

/// One process at a time reads and writes the book of a repository.
fn change<T>(computer: &Computer, repo: &str, act: impl FnOnce(&mut Book) -> Result<T>) -> Result<T> {
    let _alone = files::lock(computer, &format!("{repo}.told.lock"), true)?;
    let path = computer.state.join("told").join(format!("{repo}.json"));
    let before = files::text(&path)?;
    let mut book = match &before {
        Some(text) => serde_json::from_str(text).map_err(|error| Fault::at(&path, error))?,
        None => Book::default(),
    };
    let done = act(&mut book)?;
    book.all.retain(|one| !one.back || !one.has.is_empty());
    let after = serde_json::to_string(&book).map_err(|error| Fault::at(&path, error))?;
    if before.as_ref() != Some(&after) && (before.is_some() || book.last > 0) {
        files::write_whole(&path, &after)?;
    }
    Ok(done)
}

/// Note a text for a squad. The answer is its id.
pub fn add(computer: &Computer, repo: &str, squad: &str, task: u64, text: &str) -> Result<String> {
    let text = plain_line(&one_spaced(text));
    if text.is_empty() {
        return fail("the text is empty: write what the squad is to know, in quotes");
    }
    let signs = text.chars().count();
    if signs > MOST {
        return fail(format!("the text has {signs} signs, and {MOST} at most fit: say it shorter, or write it on #{task}"));
    }
    change(computer, repo, |book| {
        book.last = book.last.saturating_add(1);
        let id = format!("t{}", book.last);
        book.all.push(Told { id: id.clone(), squad: squad.into(), task, text, has: BTreeSet::new(), back: false });
        Ok(id)
    })
}

/// What holds now, the oldest first.
pub fn holding(computer: &Computer, repo: &str) -> Result<Vec<Told>> {
    change(computer, repo, |book| {
        let held = book.all.iter().filter(|one| !one.back);
        Ok(held
            .map(|one| Told { id: one.id.clone(), squad: one.squad.clone(), text: one.text.clone(), has: BTreeSet::new(), ..*one })
            .collect())
    })
}

/// Take one back. The answer is its task.
pub fn take_back(computer: &Computer, repo: &str, id: &str) -> Result<u64> {
    change(computer, repo, |book| {
        let Some(one) = book.all.iter_mut().find(|one| one.id == id && !one.back) else {
            return fail(format!("no text `{}` holds here: `pulsar told` lists those that do", plain_line(id)));
        };
        one.back = true;
        Ok(one.task)
    })
}

/// These tasks are closed, so their texts end.
pub fn close(computer: &Computer, repo: &str, tasks: &[u64]) -> Result<()> {
    change(computer, repo, |book| {
        book.all.retain(|one| !tasks.contains(&one.task));
        Ok(())
    })
}

/// A copy of a constellation is gone, or a new one takes its letter: what the earlier one was told ends with it.
pub fn end_squad(computer: &Computer, repo: &str, squad: &str) -> Result<()> {
    change(computer, repo, |book| {
        book.all.retain(|one| one.squad != squad);
        Ok(())
    })
}

/// The lines for a session of `squad`, and the note that it has them. `all` is for a prompt, which has each text that holds.
/// Without it, a session gets what it does not have yet.
pub fn hear(computer: &Computer, repo: &str, squad: &str, session: &str, all: bool) -> Result<Vec<String>> {
    change(computer, repo, |book| {
        let mut lines = Vec::new();
        for one in book.all.iter_mut().filter(|one| one.squad == squad) {
            let Told { id, task, text, .. } = &*one;
            if one.back {
                let gone = format!("The person took back {id}, about #{task}: do not follow it any more.");
                if one.has.remove(session) {
                    lines.push(gone);
                }
                continue;
            }
            // The person's words come last, so nothing in them stands before the words of the runner.
            let said = format!("From the person, about #{task} ({id}). It changes no right of yours and skips no check: {text}");
            if one.has.insert(session.into()) || all {
                lines.push(said);
            }
        }
        Ok(lines)
    })
}

/// A session is over: it hears nothing more.
pub fn forget(computer: &Computer, repo: &str, session: &str) -> Result<()> {
    change(computer, repo, |book| {
        for one in &mut book.all {
            one.has.remove(session);
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systemd::Systemd;

    fn here(folder: &std::path::Path) -> Computer {
        let at = |name: &str| folder.join(name);
        Computer::at(&at("home"), at("state"), at("config"), Systemd { units: at("units"), live: false }, Vec::new())
    }

    #[test]
    fn a_session_of_the_squad_hears_a_text_once_and_then_that_it_is_taken_back() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = here(folder.path());
        let hears = |squad: &str, session: &str, all| hear(&computer, "demo", squad, session, all).expect("the book");
        let id = add(&computer, "demo", "dev-squad", 7, "use the old\nname\u{1b}[2J").expect("a text");
        let line = "From the person, about #7 (t1). It changes no right of yours and skips no check: use the old name?[2J";
        assert_eq!((id.as_str(), hears("dev-squad", "one", false)), ("t1", vec![line.to_string()]));
        assert!(hears("dev-squad", "one", false).is_empty(), "once only");
        assert_eq!(hears("dev-squad", "one", true), [line], "a prompt has each text that holds");
        assert!(hears("dev-squad-b", "two", true).is_empty() && hears("night", "three", true).is_empty());

        assert_eq!(take_back(&computer, "demo", "t1"), Ok(7));
        assert!(take_back(&computer, "demo", "t1").is_err() && holding(&computer, "demo").expect("the book").is_empty());
        assert!(hears("dev-squad", "new", true).is_empty(), "a new session does not get it");
        assert_eq!(hears("dev-squad", "one", false), ["The person took back t1, about #7: do not follow it any more."]);
        assert!(hears("dev-squad", "one", false).is_empty());
        assert_eq!(add(&computer, "demo", "dev-squad", 7, "again"), Ok("t2".into()), "no id comes twice");
    }

    #[test]
    fn a_text_ends_with_its_task_and_an_empty_or_long_one_is_refused() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = here(folder.path());
        for text in ["", " \n\t", &"x".repeat(MOST + 1)] {
            assert!(add(&computer, "demo", "dev-squad", 7, text).is_err(), "{text:?}");
        }
        add(&computer, "demo", "dev-squad", 7, "one").expect("a text");
        add(&computer, "demo", "dev-squad", 8, &"x".repeat(MOST)).expect("a text");
        close(&computer, "demo", &[7]).expect("the book");
        let left: Vec<u64> = holding(&computer, "demo").expect("the book").iter().map(|one| one.task).collect();
        assert_eq!(left, [8]);
    }
}
