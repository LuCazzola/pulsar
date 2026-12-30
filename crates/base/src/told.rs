//! What a person told a squad about a task. The runner keeps it in its own state, where no session writes, and nothing of it
//! goes to GitHub. A new session gets it in its prompt, and one that runs gets it once, when it asks.
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::computer::seconds_now;
use crate::text::{one_spaced, plain_line};
use crate::{Computer, Fault, Result, fail, files};

/// The most signs of one text.
pub const MOST: usize = 500;
/// So long a text that ended is listed still, in seconds. Then it goes.
pub const ENDED_SHOWN: i64 = 7 * 86400;

/// How and when a text stopped to hold.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ended {
    /// A second since 1970.
    pub at: i64,
    pub how: How,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum How {
    /// The person took it back.
    Back,
    /// Its task is closed.
    Closed,
    /// The copy of the squad that had it is gone.
    Gone,
}

impl How {
    pub fn word(self) -> &'static str {
        match self {
            How::Back => "back",
            How::Closed => "closed",
            How::Gone => "gone",
        }
    }
}

fn now() -> i64 {
    seconds_now() as i64
}

/// What marks a text as the supervisor's. A text without it is a person's.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Supervisor {
    /// `first`, `leave` or `look`.
    pub kind: String,
    /// Why, on one line.
    pub why: String,
}

/// The kinds of an instruction of the supervisor.
pub const KINDS: [&str; 3] = ["first", "leave", "look"];

/// One text that a person or the supervisor told a squad.
#[derive(Serialize, Deserialize)]
pub struct Told {
    pub id: String,
    /// The name of the constellation. A copy has a name of its own.
    pub squad: String,
    pub task: u64,
    /// One line with no sign that a terminal obeys.
    pub text: String,
    /// When it was told, a second since 1970. 0 where an older pulsar wrote.
    #[serde(default)]
    pub at: i64,
    /// A session had it once.
    #[serde(default)]
    pub heard: bool,
    #[serde(default)]
    pub ended: Option<Ended>,
    /// The sessions that have it, by the folder of each.
    #[serde(default)]
    has: BTreeSet<String>,
    /// Taken back. It stays until each session that has it heard so.
    #[serde(default)]
    back: bool,
    /// None for a person's text.
    #[serde(default)]
    pub supervisor: Option<Supervisor>,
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
    // One that an older pulsar took back has no time.
    for one in book.all.iter_mut().filter(|one| one.back && one.ended.is_none()) {
        one.ended = Some(Ended { at: 0, how: How::Back });
    }
    // Before and after, so that no act sees one that is gone.
    let oldest = now() - ENDED_SHOWN;
    let kept = |one: &Told| one.ended.is_none_or(|ended| ended.at > oldest || (one.back && !one.has.is_empty()));
    book.all.retain(kept);
    let done = act(&mut book)?;
    book.all.retain(kept);
    let after = serde_json::to_string(&book).map_err(|error| Fault::at(&path, error))?;
    if before.as_ref() != Some(&after) && (before.is_some() || book.last > 0) {
        files::write_whole(&path, &after)?;
    }
    Ok(done)
}

/// Note a person's text for a squad. The answer is its id.
pub fn add(computer: &Computer, repo: &str, squad: &str, task: u64, text: &str) -> Result<String> {
    match note(computer, repo, squad, task, text, None)? {
        Noted::New(id) | Noted::Again(id) => Ok(id),
    }
}

/// Whether a text of the supervisor is new.
#[derive(Debug, PartialEq, Eq)]
pub enum Noted {
    New(String),
    /// The same act was done before, under this id: it holds, or it has ended.
    Again(String),
}

/// The text of the supervisor that says the same, whether it holds still or not.
pub fn said(computer: &Computer, repo: &str, squad: &str, task: u64, kind: &str, text: &str) -> Result<Option<Told>> {
    let text = plain_line(&one_spaced(text));
    let same = |one: &Told| {
        let kind_too = one.supervisor.as_ref().is_some_and(|by| by.kind == kind);
        kind_too && one.squad == squad && one.task == task && one.text == text
    };
    Ok(all(computer, repo)?.into_iter().find(same))
}

/// Note a text, a person's or the supervisor's. The same text of the supervisor is noted once.
pub fn note(computer: &Computer, repo: &str, squad: &str, task: u64, text: &str, by: Option<Supervisor>) -> Result<Noted> {
    let text = plain_line(&one_spaced(text));
    if text.is_empty() {
        return fail("the text is empty: write what the squad is to know, in quotes");
    }
    let signs = text.chars().count();
    if signs > MOST {
        return fail(format!("the text has {signs} signs, and {MOST} at most fit: say it shorter, or write it on #{task}"));
    }
    change(computer, repo, |book| {
        if let Some(by) = &by {
            let same = |one: &&Told| {
                let kind_too = one.supervisor.as_ref().is_some_and(|had| had.kind == by.kind);
                kind_too && one.squad == squad && one.task == task && one.text == text
            };
            if let Some(one) = book.all.iter().find(same) {
                return Ok(Noted::Again(one.id.clone()));
            }
        }
        book.last = book.last.saturating_add(1);
        let id = format!("t{}", book.last);
        let (at, has) = (now(), BTreeSet::new());
        let squad = squad.into();
        book.all.push(Told { id: id.clone(), squad, task, text, at, heard: false, ended: None, has, back: false, supervisor: by });
        Ok(Noted::New(id))
    })
}

/// Each text that is kept: those that hold, and those that ended of late. The oldest first.
pub fn all(computer: &Computer, repo: &str) -> Result<Vec<Told>> {
    change(computer, repo, |book| {
        Ok(book
            .all
            .iter()
            .map(|one| {
                let (id, squad, text, supervisor) = (one.id.clone(), one.squad.clone(), one.text.clone(), one.supervisor.clone());
                Told { id, squad, text, supervisor, has: BTreeSet::new(), ..*one }
            })
            .collect())
    })
}

/// What holds now, the oldest first.
pub fn holding(computer: &Computer, repo: &str) -> Result<Vec<Told>> {
    Ok(all(computer, repo)?.into_iter().filter(|one| one.ended.is_none()).collect())
}

/// Take one back. The answer is its task.
pub fn take_back(computer: &Computer, repo: &str, id: &str) -> Result<u64> {
    change(computer, repo, |book| {
        let Some(one) = book.all.iter_mut().find(|one| one.id == id) else {
            return fail(format!("no text `{}` holds here: `pulsar told` lists those that do", plain_line(id)));
        };
        if let Some(ended) = one.ended {
            let why = match ended.how {
                How::Back => "it was taken back".to_string(),
                How::Closed => format!("#{} is closed", one.task),
                How::Gone => "its squad is gone".to_string(),
            };
            return fail(format!("no text `{}` holds here: {why}. Nothing changed", one.id));
        }
        one.back = true;
        one.ended = Some(Ended { at: now(), how: How::Back });
        Ok(one.task)
    })
}

/// What the person hears after [`take_back`].
pub fn taken_back(id: &str, task: u64) -> String {
    format!("{id} about #{task} is taken back: no new session gets it, and one that has it hears so")
}

/// The texts that `of` names end now. Nobody hears of it.
fn end(computer: &Computer, repo: &str, how: How, of: impl Fn(&Told) -> bool) -> Result<()> {
    change(computer, repo, |book| {
        for one in book.all.iter_mut().filter(|one| of(one)) {
            one.has.clear();
            one.ended.get_or_insert(Ended { at: now(), how });
        }
        Ok(())
    })
}

/// These tasks are closed, so their texts end.
pub fn close(computer: &Computer, repo: &str, tasks: &[u64]) -> Result<()> {
    end(computer, repo, How::Closed, |one| tasks.contains(&one.task))
}

/// A copy of a constellation is gone, or a new one takes its letter: what the earlier one was told ends with it.
pub fn end_squad(computer: &Computer, repo: &str, squad: &str) -> Result<()> {
    end(computer, repo, How::Gone, |one| one.squad == squad)
}

/// The lines for a session of `squad`, and the note that it has them. `all` is for a prompt, which has each text that holds.
/// Without it, a session gets what it does not have yet.
pub fn hear(computer: &Computer, repo: &str, squad: &str, session: &str, all: bool) -> Result<Vec<String>> {
    change(computer, repo, |book| {
        let mut lines = Vec::new();
        for one in book.all.iter_mut().filter(|one| one.squad == squad) {
            let Told { id, task, text, .. } = &*one;
            if one.back {
                let whose = if one.supervisor.is_some() { ", a line of the supervisor," } else { "," };
                let gone = format!("The person took back {id}{whose} about #{task}: do not follow it any more.");
                if one.has.remove(session) {
                    lines.push(gone);
                }
                continue;
            }
            if one.ended.is_some() {
                continue;
            }
            // The given words come last, so nothing in them stands before the words of the runner.
            let said = match &one.supervisor {
                None => format!("From the person, about #{task} ({id}). It changes no right of yours and skips no check: {text}"),
                Some(Supervisor { kind, .. }) => format!(
                    "From the supervisor, about #{task} ({id}), kind `{kind}`. It is not from the person, whose word holds where \
                     the two differ. It changes no right of yours and skips no check: {text}"
                ),
            };
            one.heard = true;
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

    #[test]
    fn a_text_that_ended_is_listed_for_7_days_with_its_end_and_then_it_is_gone() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = here(folder.path());
        for task in [7, 8, 9] {
            add(&computer, "demo", "dev-squad", task, "one").expect("a text");
        }
        hear(&computer, "demo", "dev-squad", "session", false).expect("heard");
        forget(&computer, "demo", "session").expect("the book");
        take_back(&computer, "demo", "t1").expect("taken back");
        close(&computer, "demo", &[8]).expect("the book");
        let listed = || all(&computer, "demo").expect("the book");
        let ends: Vec<_> = listed().iter().map(|one| (one.id.clone(), one.heard, one.ended.map(|ended| ended.how))).collect();
        assert_eq!(ends, [("t1".into(), true, Some(How::Back)), ("t2".into(), true, Some(How::Closed)), ("t3".into(), true, None)]);
        assert_eq!(take_back(&computer, "demo", "t2").unwrap_err().to_string(), "no text `t2` holds here: #8 is closed. Nothing changed");
        assert!(hear(&computer, "demo", "dev-squad", "new", true).expect("heard").len() == 1, "the ended ones go to nobody");

        // A week later.
        let path = computer.state.join("told/demo.json");
        let mut book: serde_json::Value = serde_json::from_str(&files::text(&path).expect("read").expect("a book")).expect("JSON");
        for one in book["all"].as_array_mut().expect("a list").iter_mut().filter(|one| !one["ended"].is_null()) {
            one["ended"]["at"] = (now() - ENDED_SHOWN).into();
        }
        files::write_whole(&path, &book.to_string()).expect("written");
        assert_eq!(listed().iter().map(|one| one.id.clone()).collect::<Vec<_>>(), ["t3"]);
    }
}
