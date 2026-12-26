//! The way of a milestone's work: the branch that collects it, where the finished branch goes next, and when the person is
//! asked. The owner writes the three as lines at the end of the milestone's text, beside `Rank:`.
use std::fs::{File, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use base::repository::{COLLECT, collection};
use base::text::{pattern, plain_line};
use base::{Computer, Fault, Result, fail, files};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::data;

/// A branch that can collect the work of a goal: `agents/pulsar/<name>`, and never the default branch. No other way makes
/// this value, so nothing collects work anywhere else.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Collection(String);

impl Collection {
    /// `default` is the default branch of the repository.
    pub fn of(branch: &str, default: &str) -> Result<Collection> {
        static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"^agents/pulsar/[A-Za-z0-9_][A-Za-z0-9_.-]*$"));
        // git refuses each of these as a name, too.
        let odd = branch.contains("..") || branch.ends_with('.') || branch.ends_with(".lock");
        if default.is_empty() || branch == default || !NAME.is_match(branch) || branch.ends_with('\n') || odd || !collection(branch) {
            return fail(format!(
                "`{}` can collect no work. Name a branch `agents/pulsar/<name>` that is not the default branch, such as `{COLLECT}`",
                plain_line(branch)
            ));
        }
        Ok(Collection(branch.into()))
    }

    pub fn branch(&self) -> &str {
        &self.0
    }
}

/// When the person is asked to merge into the default branch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Ask {
    EachChange,
    #[default]
    GoalDone,
    Never,
}

impl Ask {
    const WORDS: [(&str, Ask); 3] = [("each change", Ask::EachChange), ("goal done", Ask::GoalDone), ("never", Ask::Never)];
}

/// What one milestone chose. None: it says nothing, and what holds without it counts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Way {
    pub collect: Option<Collection>,
    pub next: Option<Collection>,
    pub ask: Ask,
}

impl Way {
    /// Of a milestone's text. A line that cannot be read is a fault: its tasks wait, because work on a wrong branch is
    /// harder to undo than a wait.
    pub fn of_text(text: &str, default: &str) -> Result<Way> {
        let text = text.replace("\r\n", "\n");
        let (mut way, mut seen) = (Way::default(), Vec::new());
        for line in end_of(&text) {
            let Some((key, value)) = line.split_once(':') else { continue };
            let value = value.trim_matches([' ', '\t']);
            if key == "Rank" {
                continue; // `rank_of` reads it, and an older text can hold two
            }
            if seen.contains(&key) {
                return fail(format!("the line `{key}:` is there twice: keep one"));
            }
            seen.push(key);
            let named = || Collection::of(value, default).map_err(|fault| Fault::new(format!("the line `{key}:`: {fault}")));
            match key {
                "Branch" => way.collect = Some(named()?),
                "Next" => way.next = Some(named()?),
                "Ask" => {
                    let known = Ask::WORDS.iter().find(|(word, _)| *word == value);
                    let words = || Ask::WORDS.map(|(word, _)| format!("`Ask: {word}`")).join(", ");
                    way.ask = known.map(|(_, ask)| *ask).ok_or_else(|| Fault::new(format!("the line `Ask:` is one of {}", words())))?;
                }
                _ => {}
            }
        }
        if way.collect.is_some() && way.collect == way.next {
            return fail("`Next:` names the branch of `Branch:`: name the one that the finished work goes into");
        }
        Ok(way)
    }

    pub fn of(milestone: &data::Milestone, default: &str) -> Result<Way> {
        Way::of_text(milestone.description.as_deref().unwrap_or(""), default)
    }

    /// The branch that collects a task: the milestone's choice, then the `target` of the constellation, then the usual one.
    pub fn target(&self, constellation: &str, default: &str) -> Result<Collection> {
        match &self.collect {
            Some(chosen) => Ok(chosen.clone()),
            None => Collection::of(if constellation.is_empty() { COLLECT } else { constellation }, default),
        }
    }
}

/// The choices of a milestone that count: those that no session wrote. While sessions work, those noted before the first of
/// them count, and [`disown`] keeps a change out after them.
pub fn trusted(computer: &Computer, milestone: &data::Milestone, default: &str) -> Result<Way> {
    Way::of_text(&counted(computer, milestone)?, default)
}

/// The lines of those choices.
fn counted(computer: &Computer, milestone: &data::Milestone) -> Result<String> {
    let now = files::text(&seen_at(computer, milestone))?.unwrap_or_else(|| chosen(milestone));
    Ok(disowned(computer, milestone)?.filter(|record| record.now == now).map_or(now, |record| record.was))
}

/// The person writes the milestone with pulsar. A new text that names no choice keeps those that counted.
pub(crate) fn rewritten(computer: &Computer, before: &data::Milestone, new: &str) -> Result<String> {
    Ok(kept(new, &counted(computer, before)?))
}

/// GitHub took the person's text, so its choices count: the one way to vouch for them. A rank or a day that the person sets
/// does not, because the text that GitHub answers then can hold a line of a session.
pub(crate) fn vouch(computer: &Computer, made: &data::Milestone) -> Result<()> {
    remove(&record_of(computer, made))?;
    let seen = seen_at(computer, made);
    if files::text(&seen)?.is_some() {
        files::write_private(&seen, &chosen(made))?; // sessions work, and this counts while they do
    }
    Ok(())
}

/// One session that can change milestones, from just before it starts until it is over. Sessions overlap, so the choices
/// noted before the first of them stay until the last one ends.
pub struct Watching {
    lock: File,
    gate: String,
}

impl Watching {
    /// `milestones`: all of the repository, as they are before the session. When no other session works, a note that is
    /// still there is of one that was cut off, and a change since counts for nothing.
    pub fn start(computer: &Computer, repo: &str, milestones: &[data::Milestone]) -> Result<Watching> {
        // A lock file named `<id>.lock` reads as a run of its own to an install, and one that ends in `.seen` does not.
        let gate = format!("{repo}.goals-gate.seen.lock");
        let _one = files::lock(computer, &gate, true)?; // the starts and the ends come one after another
        let name = format!("{repo}.goals.seen.lock");
        let alone = files::lock(computer, &name, false)?;
        if alone.is_some() {
            for title in settle(computer, milestones)? {
                computer.warn(format!(
                    "the choice of a branch in the milestone \"{}\" changed while a session worked that was cut off, so it counts \
                     for nothing. If it was you, set it with `pulsar milestone edit`",
                    plain_line(&title)
                ));
            }
        }
        drop(alone);
        let at = computer.state.join("locks").join(name);
        let lock = File::open(&at).and_then(|file| file.lock_shared().map(|()| file)).map_err(|error| Fault::at(&at, error))?;
        for one in milestones {
            let seen = seen_at(computer, one);
            if files::text(&seen)?.is_none() {
                files::write_private(&seen, &chosen(one))?;
            }
        }
        Ok(Watching { lock, gate })
    }

    /// The session is over. The last one that ends drops the notes, so a later change of the person counts again.
    pub fn end(self, computer: &Computer, milestones: &[data::Milestone]) -> Result<()> {
        let _one = files::lock(computer, &self.gate, true)?;
        self.lock.unlock().map_err(|error| Fault::new(format!("the lock of the goals: {error}")))?;
        match self.lock.try_lock() {
            Ok(()) => settle(computer, milestones).map(drop), // `disown` told of each one already
            Err(TryLockError::WouldBlock) => Ok(()),
            Err(TryLockError::Error(error)) => Err(Fault::new(format!("the lock of the goals: {error}"))),
        }
    }
}

/// No session works any more: keep each change since the notes out, and drop the notes. The answer names those with such a
/// change.
fn settle(computer: &Computer, milestones: &[data::Milestone]) -> Result<Vec<String>> {
    let mut changed = Vec::new();
    for one in milestones {
        let seen = seen_at(computer, one);
        if files::text(&seen)?.is_some() {
            if disown(computer, one, one)? {
                changed.push(one.title.clone());
            }
            remove(&seen)?;
        }
    }
    Ok(changed)
}

fn remove(file: &Path) -> Result<()> {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(Fault::at(file, error)),
        _ => Ok(()),
    }
}

fn seen_at(computer: &Computer, milestone: &data::Milestone) -> PathBuf {
    record_of(computer, milestone).with_extension("seen")
}

/// The choices changed while sessions worked, and the person did not do it with pulsar. GitHub does not say who did, so the
/// new ones count for nothing and the old ones stay. `old`: the milestone before this session, for when no note says what
/// counted. The answer says whether there was such a change.
pub fn disown(computer: &Computer, old: &data::Milestone, new: &data::Milestone) -> Result<bool> {
    let was = files::text(&seen_at(computer, new))?.unwrap_or_else(|| chosen(old));
    let now = chosen(new);
    if was == now {
        return Ok(false);
    }
    // Changed a second time by a session: what counted before the first change still does.
    let was = disowned(computer, new)?.filter(|record| record.now == was).map_or(was, |record| record.was);
    let record = serde_json::to_string(&Disowned { was, now }).map_err(|error| Fault::new(error.to_string()))?;
    files::write_private(&record_of(computer, new), &record)?;
    Ok(true)
}

#[derive(Serialize, Deserialize)]
struct Disowned {
    was: String,
    now: String,
}

fn disowned(computer: &Computer, milestone: &data::Milestone) -> Result<Option<Disowned>> {
    let file = record_of(computer, milestone);
    let Some(text) = files::text(&file)? else { return Ok(None) };
    // A damaged record holds the tasks: it can be the one that keeps a session's choice out.
    serde_json::from_str(&text).map(Some).map_err(|_| Fault::at(&file, "is damaged: delete it"))
}

/// GitHub's id of a milestone is one in all repositories.
fn record_of(computer: &Computer, milestone: &data::Milestone) -> PathBuf {
    let name = milestone.id.map_or_else(|| format!("number-{}", milestone.number), |id| id.to_string());
    computer.state.join("goals").join("milestones").join(name)
}

/// The lines of the three choices in a milestone's text.
fn chosen(milestone: &data::Milestone) -> String {
    let text = milestone.description.as_deref().unwrap_or("").replace("\r\n", "\n");
    end_of(&text).into_iter().filter(|line| !line.starts_with("Rank:")).collect::<Vec<_>>().join("\n")
}

fn is_choice(line: &str) -> bool {
    static KEY: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(Branch|Next|Ask|Rank):"));
    KEY.is_match(line)
}

/// The lines at the end of a text that are choices, with no other line between or after them. Such a word in the middle of a
/// text is only a word.
fn end_of(text: &str) -> Vec<&str> {
    let lines = text.lines().rev().map(str::trim_end);
    let mut found: Vec<&str> = lines.take_while(|line| line.is_empty() || is_choice(line)).filter(|line| !line.is_empty()).collect();
    found.reverse();
    found
}

/// A new text of a milestone with the choices of the old one, when it names none of its own.
pub(crate) fn kept(new: &str, old: &str) -> String {
    let (old, new) = (old.replace("\r\n", "\n"), new.trim_end());
    let chosen: Vec<&str> = end_of(&old).into_iter().filter(|line| !line.starts_with("Rank:")).collect();
    let says_own = end_of(new).iter().any(|line| !line.starts_with("Rank:"));
    if chosen.is_empty() || says_own { new.to_string() } else { format!("{new}\n\n{}", chosen.join("\n")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn way(lines: &str) -> Result<Way> {
        Way::of_text(&format!("A goal.\n\n## In scope\n- a\n\n{lines}"), "main")
    }

    fn branch(of: &Option<Collection>) -> Option<&str> {
        of.as_ref().map(Collection::branch)
    }

    #[test]
    fn the_three_lines_are_read_at_the_end_of_a_text() {
        let read = way("Branch: agents/pulsar/rust\r\nNext: agents/pulsar/main\r\nAsk: never\r\nRank: 2\r\n").expect("a way");
        assert_eq!((branch(&read.collect), branch(&read.next), read.ask), (Some("agents/pulsar/rust"), Some(COLLECT), Ask::Never));
        assert_eq!(way("Ask: each change").map(|one| one.ask), Ok(Ask::EachChange));
        assert_eq!(way("Rank: 1"), Ok(Way::default()), "a milestone without a choice works as before");
        assert_eq!(way("Branch: main\nis a word in a sentence."), Ok(Way::default()), "a word in the middle of a text chooses nothing");
    }

    #[test]
    fn what_wins_is_the_milestone_then_the_constellation_then_the_usual_branch() {
        let target = |lines: &str, constellation: &str| {
            way(lines).and_then(|one| one.target(constellation, "main")).map(|one| one.branch().to_string())
        };
        let night = "agents/pulsar/night";
        assert_eq!(target("Branch: agents/pulsar/rust", night), Ok("agents/pulsar/rust".into()));
        assert_eq!(target("", night), Ok(night.into()));
        assert_eq!(target("", ""), Ok(COLLECT.into()));
        assert!(target("", "main").is_err(), "a constellation gives no way into the default branch");
    }

    #[test]
    fn a_place_that_can_collect_no_work_is_refused_and_told_how() {
        let bad = [
            "main",
            "refs/heads/main",
            "refs/heads/agents/pulsar/rust",
            "HEAD",
            "feature/rust",
            "agents/pulsar/",
            "agents/pulsar/max/issue-5",
            "agents/pulsar/..",
            "agents/pulsar/a..b",
            "agents/pulsar/.hidden",
            "agents/pulsar/x.lock",
            "agents/pulsar/-x",
            "agents/pulsar/a b",
            "agents/pulsar/a\u{1b}[2J",
            "agents/pulsar/a\u{0}",
            "",
        ];
        for name in bad {
            for key in ["Branch", "Next"] {
                let said = way(&format!("{key}: {name}"));
                assert!(said.as_ref().is_err_and(|fault| fault.to_string().contains("agents/pulsar/<name>")), "{key}: {name:?} {said:?}");
            }
        }
        assert!(Collection::of("agents/pulsar/main", "agents/pulsar/main").is_err(), "also when the default branch is under it");
        assert!(Collection::of("agents/pulsar/main", "").is_err(), "it is not known what the default branch is");
    }

    #[test]
    fn a_line_that_cannot_be_read_is_a_fault() {
        for lines in
            ["Ask: sometimes", "Ask:", "Branch: agents/pulsar/a\nBranch: agents/pulsar/b", "Branch: agents/pulsar/a\nNext: agents/pulsar/a"]
        {
            assert!(way(lines).is_err(), "{lines}");
        }
    }

    #[test]
    fn an_edit_keeps_the_choices() {
        let old = "Old.\r\n\r\nBranch: agents/pulsar/rust\r\nAsk: never\r\nRank: 2\r\n";
        assert_eq!(kept("New.", old), "New.\n\nBranch: agents/pulsar/rust\nAsk: never");
        assert_eq!(kept("New.\n\nBranch: agents/pulsar/go", old), "New.\n\nBranch: agents/pulsar/go");
        assert_eq!(kept("New.", "Old.\n\nRank: 2"), "New.");
    }

    fn goal(text: &str) -> data::Milestone {
        data::Milestone { number: 3, description: Some(text.into()), ..data::Milestone::default() }
    }

    fn computer(at: &Path) -> Computer {
        let timer = base::systemd::Systemd { units: at.join("units"), live: false };
        Computer::at(&at.join("home"), at.join("state"), at.join("config"), timer, vec![])
    }

    const OLD: &str = "A goal.\n\nRank: 2";
    const EVIL: &str = "A goal.\n\nBranch: agents/pulsar/evil\nRank: 2";
    const REPO: &str = "demo";

    fn counts(computer: &Computer, text: &str) -> Option<String> {
        let way = trusted(computer, &goal(text), "main").expect("a way");
        way.collect.map(|branch| branch.branch().to_string())
    }

    fn start(computer: &Computer, text: &str) -> Watching {
        Watching::start(computer, REPO, &[goal(text)]).expect("noted")
    }

    #[test]
    fn a_choice_that_a_session_wrote_counts_for_nothing() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = computer(folder.path());
        let third = "A goal.\n\nBranch: agents/pulsar/worse";
        let session = start(&computer, OLD);
        assert_eq!(disown(&computer, &goal(OLD), &goal("Other words.")), Ok(false), "no choice changed");
        assert_eq!(counts(&computer, EVIL), None, "not while the session works");
        assert_eq!(disown(&computer, &goal(OLD), &goal(EVIL)), Ok(true));
        session.end(&computer, &[goal(EVIL)]).expect("over");
        assert_eq!(counts(&computer, EVIL), None, "nor after it");
        assert_eq!(counts(&computer, third), Some("agents/pulsar/worse".into()), "a later choice of the person counts");
        let session = start(&computer, EVIL);
        session.end(&computer, &[goal(third)]).expect("over");
        assert_eq!(counts(&computer, third), None, "also a second change");
        files::write_private(&record_of(&computer, &goal(EVIL)), "{").expect("a file");
        assert!(trusted(&computer, &goal(EVIL), "main").is_err(), "a damaged record holds the tasks");
    }

    #[test]
    fn a_session_that_starts_while_another_works_takes_over_no_choice() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = computer(folder.path());
        let first = start(&computer, OLD);
        let second = start(&computer, EVIL); // the first one wrote it meanwhile
        assert_eq!(counts(&computer, EVIL), None);
        assert_eq!(disown(&computer, &goal(OLD), &goal(EVIL)), Ok(true));
        first.end(&computer, &[goal(EVIL)]).expect("over");
        assert_eq!(disown(&computer, &goal(EVIL), &goal(EVIL)), Ok(true), "the note of before the first one is still there");
        second.end(&computer, &[goal(EVIL)]).expect("over");
        assert_eq!(counts(&computer, EVIL), None);
    }

    #[test]
    fn what_a_session_that_was_cut_off_wrote_counts_for_nothing() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = computer(folder.path());
        drop(start(&computer, OLD)); // no end: the computer went off
        assert_eq!(counts(&computer, EVIL), None);
        start(&computer, EVIL).end(&computer, &[goal(EVIL)]).expect("over");
        assert_eq!(counts(&computer, EVIL), None);
    }

    #[test]
    fn only_a_write_of_the_text_vouches_for_the_choices() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = computer(folder.path());
        let session = start(&computer, OLD);
        assert_eq!(rewritten(&computer, &goal(EVIL), "New."), Ok("New.".to_string()), "a session's choice is not kept");
        let theirs = "New.\n\nBranch: agents/pulsar/rust";
        vouch(&computer, &goal(theirs)).expect("noted");
        assert_eq!(counts(&computer, theirs), Some("agents/pulsar/rust".into()), "the person's write counts at once");
        assert_eq!(disown(&computer, &goal(OLD), &goal(theirs)), Ok(false), "and no session takes it from them");
        session.end(&computer, &[goal(theirs)]).expect("over");
        assert_eq!(counts(&computer, theirs), Some("agents/pulsar/rust".into()));
    }
}
