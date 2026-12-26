//! What a person is shown of each goal's branches: where its work is collected, where it goes next, when they are asked, and
//! how many changes wait there. The control page and `pulsar status` show the same.
use std::collections::BTreeSet;

use base::repository::{COLLECT, Clone};
use base::text::{cut, plain_line};
use base::{Computer, files};
use serde::Serialize;

use crate::data::{Milestone, Pull};
use crate::due::changes_in;
use crate::way::{self, Way};
use crate::{Gh, Policy};

/// How many changes of a goal are listed.
const LISTED_MOST: usize = 30;
/// How much of a title or of a faulty line is shown, in signs.
const TITLE: usize = 90;

/// The way of one goal, in the words that `state.json` carries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Shown {
    /// The branch that collects its work, "" when the choice cannot be read.
    pub branch: String,
    /// Where that branch goes next, "" when the choice cannot be read.
    pub next: String,
    /// The default branch of the repository.
    pub main: String,
    /// The branch of a goal that chooses none.
    pub usual: String,
    /// `each change`, `goal done` or `never`, "" when the choice cannot be read.
    pub ask: String,
    /// What the milestone itself names, "" for the usual one.
    pub set_branch: String,
    pub set_next: String,
    /// The merged pull requests that are on `branch` and not yet on `next`. None: GitHub did not say.
    pub ahead: Option<usize>,
    pub changes: Vec<Change>,
    /// Why the choice cannot be read, with the lines as they stand, else "".
    pub fault: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub number: u64,
    pub title: String,
    pub url: String,
}

/// The branch where the work of a goal that chooses none is collected: the `target` of a constellation here.
pub fn usual<'a>(targets: impl IntoIterator<Item = &'a str>) -> String {
    targets.into_iter().find(|target| !target.is_empty()).unwrap_or(COLLECT).to_string()
}

/// Whether the runner carries the work of this branch on to a `Next:`. It does so for a branch of the goal's own only: the
/// usual one goes into the default branch.
pub fn carried_on(branch: &str, usual: &str) -> bool {
    !branch.is_empty() && branch != usual
}

impl Shown {
    /// The way of a goal before its changes are counted.
    fn of(computer: &Computer, repo: &str, milestone: &Milestone, usual: &str, default: &str) -> Shown {
        let main = default.to_string();
        match way::trusted(computer, repo, milestone, default) {
            Ok(way) => Shown::chosen(&way, usual, main),
            Err(fault) => {
                let lines = way::chosen(milestone);
                let lines: Vec<&str> = lines.lines().collect();
                let fault = format!("{}. The text says: {}", fault.first_line(), lines.join(" | "));
                Shown { main, usual: usual.to_string(), fault: cut(&plain_line(&fault), 4 * TITLE), ..Shown::default() }
            }
        }
    }

    fn chosen(way: &Way, usual: &str, main: String) -> Shown {
        let named = |branch: &Option<way::Collection>| branch.as_ref().map_or_else(String::new, |one| one.branch().to_string());
        let (set_branch, set_next) = (named(&way.collect), named(&way.next));
        let branch = if set_branch.is_empty() { usual.to_string() } else { set_branch.clone() };
        // What the runner does: a branch of its own goes into the usual one when `Next:` names none.
        let next = match &set_next {
            _ if !carried_on(&branch, usual) => main.clone(),
            next if next.is_empty() => usual.to_string(),
            next => next.clone(),
        };
        let usual = usual.to_string();
        Shown { branch, next, main, usual, ask: way.ask.word().into(), set_branch, set_next, ..Shown::default() }
    }

    /// The same in one sentence, for the terminal.
    pub fn sentence(&self) -> String {
        if !self.fault.is_empty() {
            return format!("its branch cannot be read, so its tasks wait: {}", self.fault);
        }
        let ahead = match self.ahead {
            None => "how far ahead is not known".to_string(),
            Some(1) => "1 change ahead".to_string(),
            Some(count) => format!("{count} changes ahead"),
        };
        let asks = match self.ask.as_str() {
            "each change" => "you are asked at each change",
            "never" => "you are never asked",
            _ => "you are asked when the goal is done",
        };
        format!("on `{}`, {ahead}, then into `{}`; {asks}", self.branch, self.next)
    }
}

/// What the count of the changes is made from.
pub struct Look<'a> {
    pub computer: &'a Computer,
    pub clone: &'a Clone,
    pub gh: &'a Gh,
    pub policy: &'a Policy,
    pub usual: &'a str,
}

impl Look<'_> {
    /// The way of each of these goals. One call of GitHub for all of them, and none when no branch is ahead.
    pub fn at(&self, milestones: &[Milestone]) -> Vec<(u64, Shown)> {
        let of = |one: &Milestone| (one.number, Shown::of(self.computer, &self.clone.repo, one, self.usual, &self.clone.default));
        let mut shown: Vec<(u64, Shown)> = milestones.iter().map(of).collect();
        let inside: Vec<Option<BTreeSet<String>>> = shown.iter().map(|(_, one)| self.inside(one)).collect();
        let all: BTreeSet<String> = inside.iter().flatten().flatten().cloned().collect();
        let changes = if all.is_empty() { Some(Vec::new()) } else { changes_in(self.gh, self.policy, &all).ok() };
        for ((_, one), inside) in shown.iter_mut().zip(inside) {
            count(one, inside.as_ref(), changes.as_deref());
        }
        shown
    }

    /// The commits that the branch has and the next one lacks. None: the clone lacks one of the two.
    fn inside(&self, shown: &Shown) -> Option<BTreeSet<String>> {
        if !shown.fault.is_empty() {
            return None;
        }
        let range = format!("refs/remotes/origin/{}..refs/remotes/origin/{}", shown.next, shown.branch);
        let said = self.clone.git(&["rev-list", &range, "--"]);
        said.ok.then(|| said.text().lines().map(str::to_string).collect())
    }

    /// The branch that a task goes to: the one that it started with, else that of its goal. None for no goal.
    pub fn of_task(&self, issue: u64, goal: Option<u64>, shown: &[(u64, Shown)]) -> String {
        let noted = files::text(&way::started_note(self.computer, &self.clone.repo, issue)).ok().flatten();
        if let Some(noted) = noted {
            return noted.trim().to_string();
        }
        let of_goal = goal.and_then(|goal| shown.iter().find(|(number, _)| *number == goal));
        of_goal.map_or_else(|| self.usual.to_string(), |(_, one)| one.branch.clone())
    }
}

/// `inside` and `changes`: None when not known, and then the count is not known either. It is never taken for 0.
fn count(shown: &mut Shown, inside: Option<&BTreeSet<String>>, changes: Option<&[Pull]>) {
    let (Some(inside), Some(changes)) = (inside, changes) else { return };
    let its = changes.iter().filter(|pull| pull.merge_commit_sha.as_ref().is_some_and(|sha| inside.contains(sha)));
    let its: Vec<&Pull> = its.collect();
    shown.ahead = Some(its.len());
    let listed = |pull: &&Pull| Change { number: pull.number, title: cut(&plain_line(&pull.title), TITLE), url: pull.html_url.clone() };
    shown.changes = its.iter().take(LISTED_MOST).map(listed).collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(lines: &str) -> Shown {
        let way = Way::of_text(lines, "main").expect("a way");
        Shown::chosen(&way, COLLECT, "main".into())
    }

    #[test]
    fn a_goal_that_chooses_nothing_goes_the_usual_way() {
        let one = shown("A goal.");
        assert_eq!((one.branch.as_str(), one.next.as_str(), one.ask.as_str()), (COLLECT, "main", "goal done"));
        assert_eq!((one.set_branch, one.set_next), (String::new(), String::new()));
    }

    #[test]
    fn a_branch_of_its_own_goes_into_the_usual_one_unless_it_says_otherwise() {
        let own = shown("Branch: agents/pulsar/rust\nAsk: never");
        assert_eq!((own.branch.as_str(), own.next.as_str(), own.ask.as_str()), ("agents/pulsar/rust", COLLECT, "never"));
        assert_eq!(shown("Branch: agents/pulsar/rust\nNext: agents/pulsar/night").next, "agents/pulsar/night");
    }

    #[test]
    fn a_next_of_a_goal_on_the_usual_branch_is_not_shown_as_its_way() {
        for lines in ["Next: agents/pulsar/night", "Next: agents/pulsar/main", "Branch: agents/pulsar/main\nNext: agents/pulsar/night"] {
            let one = shown(lines);
            assert_eq!((one.branch.as_str(), one.next.as_str()), (COLLECT, "main"), "{lines}");
        }
    }

    #[test]
    fn a_count_that_github_did_not_give_is_not_known_and_never_zero() {
        let inside: BTreeSet<String> = ["a".to_string()].into();
        let mut one = shown("");
        count(&mut one, None, Some(&[]));
        count(&mut one, Some(&inside), None);
        assert_eq!(one.ahead, None);
        assert!(one.sentence().contains("not known"), "{}", one.sentence());
        count(&mut one, Some(&inside), Some(&[]));
        assert_eq!(one.ahead, Some(0));
    }

    #[test]
    fn the_usual_branch_is_that_of_a_constellation_when_one_names_it() {
        assert_eq!(usual(["", "agents/pulsar/night"]), "agents/pulsar/night");
        assert_eq!(usual([""]), COLLECT);
    }
}
