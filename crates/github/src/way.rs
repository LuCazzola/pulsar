//! The way of a milestone's work: the branch that collects it, where the finished branch goes next, and when the person is
//! asked. The owner writes the three as lines at the end of the milestone's text, beside `Rank:`.
use std::sync::LazyLock;

use base::repository::{COLLECT, collection};
use base::text::{pattern, plain_line};
use base::{Fault, Result, fail};
use regex::Regex;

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
}
