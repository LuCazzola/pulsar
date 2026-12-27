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

use crate::{Held, data};

/// A branch that can collect the work of a goal: `agents/pulsar/<name>`, and never the default branch. No other way makes
/// this value, so nothing collects work anywhere else.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Collection(String);

impl Collection {
    /// The most signs in the name of such a branch. The page cuts a longer name, and sends the cut one back as the choice.
    pub const LONGEST: usize = 120;

    /// `default` is the default branch of the repository.
    pub fn of(branch: &str, default: &str) -> Result<Collection> {
        static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"^agents/pulsar/[A-Za-z0-9_][A-Za-z0-9_.-]*$"));
        if branch.len() > Collection::LONGEST {
            return fail(format!(
                "`{}...` can collect no work: a branch name has at most {} signs",
                plain_line(&branch.chars().take(40).collect::<String>()),
                Collection::LONGEST
            ));
        }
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

    /// The one of these words, as a line `Ask:` writes it.
    pub fn of_word(word: &str) -> Option<Ask> {
        Ask::WORDS.iter().find(|(one, _)| *one == word).map(|(_, ask)| *ask)
    }

    pub fn word(self) -> &'static str {
        match self {
            Ask::EachChange => "each change",
            Ask::GoalDone => "goal done",
            Ask::Never => "never",
        }
    }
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
                    let words = || Ask::WORDS.map(|(word, _)| format!("`Ask: {word}`")).join(", ");
                    way.ask = Ask::of_word(value).ok_or_else(|| Fault::new(format!("the line `Ask:` is one of {}", words())))?;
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
/// them count, and [`disown`] keeps a change out after them. A milestone that an app made chooses nothing.
pub fn trusted(computer: &Computer, repo: &str, milestone: &data::Milestone, default: &str) -> Result<Way> {
    Way::of_text(&counted(computer, Some(repo), milestone)?, default)
}

/// The lines of those choices. `repo`: whose sessions can have made a milestone that no note holds, None for the person's
/// own edit.
pub(crate) fn counted(computer: &Computer, repo: Option<&str>, milestone: &data::Milestone) -> Result<String> {
    // Only the owner makes milestones, so one of an app, such as the agents' own, chooses nothing.
    if milestone.creator.as_ref().is_some_and(|by| by.kind == "Bot" || by.login.ends_with("[bot]")) {
        return Ok(String::new());
    }
    let now = match files::text(&seen_at(computer, milestone))? {
        Some(noted) => noted,
        None => match repo {
            // It was not there before the sessions that work now.
            Some(repo) if sessions_work(computer, repo)? => vouched(computer, milestone)?,
            _ => chosen(milestone),
        },
    };
    Ok(disowned(computer, milestone)?.filter(|record| record.now == now).map_or(now, |record| record.was))
}

/// The choices that the person wrote with pulsar, "" when they wrote none.
fn vouched(computer: &Computer, milestone: &data::Milestone) -> Result<String> {
    Ok(disowned(computer, milestone)?.filter(|record| record.was == record.now).map_or_else(String::new, |record| record.now))
}

/// The title of an open milestone with an open task whose work collects on `branch`, so that the branch is not finished. One
/// whose choice cannot be read may collect there.
pub fn still_collecting<'a>(
    computer: &Computer,
    repo: &str,
    open: &'a [data::Milestone],
    default: &str,
    branch: &Collection,
) -> Option<&'a str> {
    let may = |one: &&data::Milestone| {
        one.open_issues > 0 && trusted(computer, repo, one, default).map_or(true, |way| way.collect.as_ref() == Some(branch))
    };
    open.iter().find(may).map(|one| one.title.as_str())
}

/// The names of the lock that each working session of a repository holds, and of the one for their starts and ends. A lock file
/// named `<id>.lock` reads as a run of its own to an install, and one that ends in `.seen` does not.
fn locks_of(repo: &str) -> [String; 2] {
    [format!("{repo}.goals.seen.lock"), format!("{repo}.goals-gate.seen.lock")]
}

fn sessions_work(computer: &Computer, repo: &str) -> Result<bool> {
    let [sessions, gate] = locks_of(repo);
    let _one = files::lock(computer, &gate, true)?;
    Ok(files::lock(computer, &sessions, false)?.map(Held).is_none())
}

/// The person writes the milestone with pulsar. A new text that names no choice keeps those that counted.
pub(crate) fn rewritten(computer: &Computer, before: &data::Milestone, new: &str) -> Result<String> {
    Ok(kept(new, &counted(computer, None, before)?))
}

/// The text of a milestone with `Ask: goal done`, and with the other choices that count: none that a session wrote.
pub(crate) fn when_done(computer: &Computer, before: &data::Milestone) -> Result<String> {
    let counted = counted(computer, None, before)?;
    let mut chosen: Vec<&str> = counted.lines().filter(|line| !line.starts_with("Ask:")).collect();
    chosen.push("Ask: goal done");
    Ok(with_choices(before.description.as_deref().unwrap_or(""), &chosen))
}

/// A text of a milestone with these lines in the place of those at its end. It drops its rank too.
pub(crate) fn with_choices(text: &str, choices: &[&str]) -> String {
    let text = text.replace("\r\n", "\n");
    let mut body: Vec<&str> = text.lines().collect();
    while body.last().is_some_and(|line| line.trim().is_empty() || is_choice(line.trim_end())) {
        body.pop();
    }
    let body = body.join("\n");
    if choices.is_empty() { body } else { format!("{body}\n\n{}", choices.join("\n")) }
}

/// Where the runner notes the branch that a task started with: it keeps that one.
pub fn started_note(computer: &Computer, repo: &str, issue: u64) -> PathBuf {
    computer.state.join("goals").join(repo).join(issue.to_string())
}

/// GitHub took the person's text, so its choices count: the one way to vouch for them. A rank or a day that the person sets
/// does not, because the text that GitHub answers then can hold a line of a session.
pub(crate) fn vouch(computer: &Computer, made: &data::Milestone) -> Result<()> {
    let now = chosen(made);
    note_disowned(computer, made, now.clone(), now)?; // the same twice: the person wrote these
    let seen = seen_at(computer, made);
    if files::text(&seen)?.is_some() {
        files::write_private(&seen, &chosen(made))?; // sessions work, and this counts while they do
    }
    Ok(())
}

/// One session that can change milestones, from just before it starts until it is over. Sessions overlap, so the choices
/// noted before the first of them stay until the last one ends.
pub struct Watching {
    lock: Held,
    gate: String,
}

impl Watching {
    /// `milestones`: all of the repository, as they are before the session. When no other session works, a note that is
    /// still there is of one that was cut off, and a change since counts for nothing.
    pub fn start(computer: &Computer, repo: &str, milestones: &[data::Milestone]) -> Result<Watching> {
        let [name, gate] = locks_of(repo);
        let _one = files::lock(computer, &gate, true)?; // the starts and the ends come one after another
        let alone = files::lock(computer, &name, false)?.map(Held);
        let first = alone.is_some();
        if first {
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
                // One that the first session did not find was made while sessions worked.
                let holds = if first { chosen(one) } else { vouched(computer, one)? };
                files::write_private(&seen, &holds)?;
            }
        }
        Ok(Watching { lock: Held(lock), gate })
    }

    /// The session is over. The last one that ends drops the notes, so a later change of the person counts again.
    pub fn end(self, computer: &Computer, milestones: &[data::Milestone]) -> Result<()> {
        let _one = files::lock(computer, &self.gate, true)?;
        self.lock.0.unlock().map_err(|error| Fault::new(format!("the lock of the goals: {error}")))?;
        match self.lock.0.try_lock() {
            Ok(()) => {
                // Those made while the sessions worked have no note yet, and `disown` has told of none of them.
                for one in milestones {
                    let seen = seen_at(computer, one);
                    if files::text(&seen)?.is_none() {
                        files::write_private(&seen, &vouched(computer, one)?)?;
                        if disown(computer, one, one)? {
                            computer.warn(format!(
                                "the milestone \"{}\" was made while sessions worked, so its choice of a branch counts for \
                                 nothing. If it was you, set it with `pulsar milestone edit`",
                                plain_line(&one.title)
                            ));
                        }
                    }
                }
                settle(computer, milestones).map(drop) // `disown` told of each one already
            }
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
    note_disowned(computer, new, was, now)?;
    Ok(true)
}

fn note_disowned(computer: &Computer, milestone: &data::Milestone, was: String, now: String) -> Result<()> {
    let record = serde_json::to_string(&Disowned { was, now }).map_err(|error| Fault::new(error.to_string()))?;
    files::write_private(&record_of(computer, milestone), &record)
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
pub(crate) fn chosen(milestone: &data::Milestone) -> String {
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

    /// A name of this many signs that is good in every other way.
    fn name_of(signs: usize) -> String {
        format!("agents/pulsar/{}", "a".repeat(signs - "agents/pulsar/".len()))
    }

    #[test]
    fn a_branch_name_is_never_longer_than_the_page_shows() {
        let (longest, longer) = (name_of(120), name_of(121));
        for key in ["Branch", "Next"] {
            assert!(way(&format!("{key}: {longest}")).is_ok(), "{key}");
            let said = way(&format!("{key}: {longer}"));
            assert!(said.as_ref().is_err_and(|fault| fault.to_string().contains("120 signs")), "{key}: {said:?}");
        }
        // The page cuts each name at its own limit and sends it back: the two limits are one.
        let page = include_str!("../../../web/js/logic.js");
        let limit = format!("export const LONGEST_BRANCH = {};", Collection::LONGEST);
        assert!(page.contains(&limit), "web/js/logic.js does not say `{limit}`");
    }

    #[test]
    fn a_question_that_is_put_off_keeps_the_other_choices() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = computer(folder.path());
        let before = goal("A goal.\r\n\r\nBranch: agents/pulsar/rust\r\nAsk: each change\r\nRank: 2\r\n");
        assert_eq!(when_done(&computer, &before), Ok("A goal.\n\nBranch: agents/pulsar/rust\nAsk: goal done".to_string()));
        let session = start(&computer, OLD);
        assert_eq!(when_done(&computer, &goal(EVIL)), Ok("A goal.\n\nAsk: goal done".to_string()), "no choice of a session");
        session.end(&computer, &[goal(OLD)]).expect("over");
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
        let way = trusted(computer, REPO, &goal(text), "main").expect("a way");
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
        assert!(trusted(&computer, REPO, &goal(EVIL), "main").is_err(), "a damaged record holds the tasks");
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

    fn other(number: u64, open_issues: u64, text: &str) -> data::Milestone {
        data::Milestone { number, open_issues, title: format!("Goal {number}"), ..goal(text) }
    }

    fn branch_of(computer: &Computer, milestone: &data::Milestone) -> Option<String> {
        trusted(computer, REPO, milestone, "main").expect("a way").collect.map(|one| one.branch().to_string())
    }

    #[test]
    fn a_milestone_made_while_sessions_work_chooses_nothing() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = computer(folder.path());
        let new = other(4, 1, EVIL);
        let first = start(&computer, OLD);
        assert_eq!(branch_of(&computer, &new), None, "not while the session works");
        let second = Watching::start(&computer, REPO, &[goal(OLD), new.clone()]).expect("noted");
        assert_eq!(branch_of(&computer, &new), None, "a later session does not take it over");
        first.end(&computer, &[goal(OLD), new.clone()]).expect("over");
        second.end(&computer, &[goal(OLD), new.clone()]).expect("over");
        assert_eq!(branch_of(&computer, &new), None, "nor after them");

        // What the person makes with pulsar meanwhile counts, and by hand before any session too.
        let session = start(&computer, OLD);
        let theirs = other(5, 1, "Branch: agents/pulsar/rust");
        vouch(&computer, &theirs).expect("noted");
        assert_eq!(branch_of(&computer, &theirs), Some("agents/pulsar/rust".into()));
        session.end(&computer, &[goal(OLD), theirs.clone()]).expect("over");
        assert_eq!(branch_of(&computer, &theirs), Some("agents/pulsar/rust".into()));
        assert_eq!(branch_of(&computer, &other(6, 1, EVIL)), Some("agents/pulsar/evil".into()));
    }

    /// A program that another thread starts just now holds each open file for a moment, and a lock with it.
    #[test]
    fn a_session_that_is_over_holds_no_lock_also_while_a_program_starts() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = computer(folder.path());
        for ended in [true, false] {
            let session = start(&computer, OLD);
            let _copy = session.lock.0.try_clone().expect("a second handle of the same lock");
            if ended {
                session.end(&computer, &[goal(OLD)]).expect("over");
            } else {
                drop(session); // cut off
            }
            assert_eq!(sessions_work(&computer, REPO), Ok(false), "ended: {ended}");
        }
    }

    #[test]
    fn a_milestone_of_an_app_chooses_nothing_ever() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = computer(folder.path());
        let account = |login: &str, kind: &str| Some(guard::trust::Account { login: login.into(), id: Some(9), kind: kind.into() });
        for creator in [account("pulsar-demo[bot]", ""), account("some-app", "Bot")] {
            let made = data::Milestone { creator, ..goal(EVIL) };
            vouch(&computer, &made).expect("noted");
            assert_eq!(branch_of(&computer, &made), None);
        }
    }

    #[test]
    fn a_branch_with_an_open_task_of_another_goal_is_not_finished() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = computer(folder.path());
        let rust = Collection::of("agents/pulsar/rust", "main").expect("a branch");
        let waits = |text: &str, open: u64| {
            let all = [other(1, 0, "Branch: agents/pulsar/rust"), other(2, open, text)];
            still_collecting(&computer, REPO, &all, "main", &rust).map(str::to_string)
        };
        let second = Some("Goal 2".to_string());
        assert_eq!(waits("Branch: agents/pulsar/rust", 1), second);
        assert_eq!(waits("Branch: main", 1), second, "one that cannot be read may collect there");
        assert_eq!(waits("Branch: agents/pulsar/rust", 0), None);
        assert_eq!(waits("Branch: agents/pulsar/go", 1), None);
        assert_eq!(waits("", 1), None);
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
