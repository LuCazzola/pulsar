//! Whether the question about a merge into the default branch is due. Each goal chose when its work is asked about: at each
//! change, when it is done, or never. Work of no goal goes with the next question, unless no unfinished goal will ask one.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use base::repository::Clone;
use base::text::{cut, pattern, plain_line};
use base::{Computer, Result, fail};
use regex::Regex;
use serde::Deserialize;

use crate::data::{Issue, Milestone, Pull};
use crate::milestones::is_bucket;
use crate::way::{self, Ask, Way};
use crate::{Gh, Policy};

/// How much of a title a question has, in signs.
const TITLE: usize = 60;

/// The most commits that GitHub lists of a pull request.
const LISTED_MOST: usize = 250;

#[derive(Deserialize)]
struct Commit {
    sha: String,
}

/// Each commit that the collection pull request brings. git has them all. Where the clone does not have its last one yet,
/// GitHub's list serves, but not one that may be cut.
pub fn commits_of(gh: &Gh, clone: &Clone, pull: &Pull) -> Result<BTreeSet<String>> {
    let said = clone.git(&["rev-list", &format!("{}..{}", clone.main(), pull.head.sha)]);
    if said.ok {
        return Ok(said.text().lines().map(str::to_string).collect());
    }
    let listed: Vec<Commit> = gh.all(&format!("/pulls/{}/commits", pull.number))?;
    if listed.len() >= LISTED_MOST {
        return fail(format!(
            "GitHub lists {LISTED_MOST} commits of #{} at most, and this computer does not have them all yet",
            pull.number
        ));
    }
    Ok(listed.into_iter().map(|commit| commit.sha).collect())
}

/// The merged pull requests of trusted authors whose merge is one of the commits in `inside`.
pub fn changes_in(gh: &Gh, policy: &Policy, inside: &BTreeSet<String>) -> Result<Vec<Pull>> {
    // Each page: a change that is missed here can be the one that makes the question due.
    let mut closed: Vec<Pull> = gh.all("/pulls?state=closed")?;
    let is_inside = |one: &Pull| one.merge_commit_sha.as_ref().is_some_and(|sha| inside.contains(sha));
    closed.retain(|one| one.merged_at.is_some() && is_inside(one) && policy.trusts(one.user.as_ref()));
    Ok(closed)
}

/// A goal with work in the question, and how many changes of it are there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub title: String,
    pub changes: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Due {
    pub now: bool,
    /// The finished goals that ask.
    pub done: Vec<Named>,
    /// The unfinished goals that have work in it too.
    pub unfinished: Vec<Named>,
    /// The unfinished goals that the person can put off until they are done. Empty when a finished goal asks.
    pub later: Vec<(u64, String)>,
    /// The tasks of the finished goals that wait for the person.
    pub waiting: Vec<u64>,
}

/// What one goal says about the question.
struct Goal {
    title: String,
    ask: Ask,
    open: bool,
    /// It has a task that is open and does not wait for the person.
    unfinished: bool,
    /// Its work reaches the branch that is asked about.
    here: bool,
    waiting: Vec<u64>,
    tasks: BTreeSet<u64>,
}

/// Where the question is asked, and with whose choices.
pub struct About<'a> {
    pub computer: &'a Computer,
    pub repo: &'a str,
    pub gh: &'a Gh,
    pub default: &'a str,
    /// The collection branch.
    pub target: &'a str,
    /// The label of a task that waits for the person.
    pub waits: &'a str,
}

impl About<'_> {
    /// `changes`: of [`changes_in`]. A milestone that cannot be read, or an answer of GitHub that fails, is a fault.
    pub fn due(&self, changes: &[Pull]) -> Result<Due> {
        let all: Vec<Milestone> = self.gh.all("/milestones?state=all")?;
        let mut goals = BTreeMap::new();
        for one in all.iter().filter(|one| !is_bucket(&one.title) && one.state.as_deref() != Some("closed")) {
            goals.insert(one.number, self.goal(one)?);
        }
        // How many changes each goal has here, and under None those of no goal.
        let mut work: BTreeMap<Option<u64>, usize> = BTreeMap::new();
        for change in changes {
            let number = self.goal_of(change, &goals)?;
            if let Some(number) = number
                && !goals.contains_key(&number)
                && let Some(closed) = all.iter().find(|one| one.number == number)
            {
                goals.insert(number, self.goal(closed)?);
            }
            *work.entry(number.filter(|number| goals.contains_key(number))).or_default() += 1;
        }
        // Commits that no pull request explains are work of no goal too.
        if work.is_empty() {
            work.insert(None, 0);
        }
        Ok(decide(&goals, &work))
    }

    fn goal(&self, milestone: &Milestone) -> Result<Goal> {
        let way: Way = way::trusted(self.computer, self.repo, milestone, self.default)?;
        let elsewhere = |branch: &Option<way::Collection>| branch.as_ref().is_some_and(|one| one.branch() != self.target);
        let open = milestone.state.as_deref() != Some("closed");
        let mut goal = Goal {
            title: cut(&plain_line(&milestone.title), TITLE),
            ask: way.ask,
            open,
            unfinished: false,
            here: !(elsewhere(&way.collect) && elsewhere(&way.next)),
            waiting: Vec::new(),
            tasks: BTreeSet::new(),
        };
        if open {
            let listed: Vec<Issue> = self.gh.all(&format!("/issues?state=all&milestone={}", milestone.number))?;
            let its = |one: &&Issue| one.pull_request.is_none() && one.milestone.as_ref().is_some_and(|of| of.number == milestone.number);
            for task in listed.iter().filter(its) {
                goal.tasks.insert(task.number);
                if task.state != "open" {
                    continue;
                }
                if task.label_names().contains(&self.waits) {
                    goal.waiting.push(task.number);
                } else {
                    goal.unfinished = true;
                }
            }
        }
        Ok(goal)
    }

    /// The milestone of the task that a change fixed. None for no task and for `Issueless`.
    fn goal_of(&self, change: &Pull, goals: &BTreeMap<u64, Goal>) -> Result<Option<u64>> {
        static FIXES: LazyLock<Regex> = LazyLock::new(|| pattern(r"^Fixes #(\d+)"));
        let found = FIXES.captures(change.body.as_deref().unwrap_or(""));
        let Some(task) = found.and_then(|found| found[1].parse::<u64>().ok()) else { return Ok(None) };
        if let Some((number, _)) = goals.iter().find(|(_, goal)| goal.tasks.contains(&task)) {
            return Ok(Some(*number));
        }
        let issue: Issue = self.gh.get(&format!("/issues/{task}"))?;
        Ok(issue.milestone.filter(|of| !is_bucket(&of.title)).map(|of| of.number))
    }
}

fn decide(goals: &BTreeMap<u64, Goal>, work: &BTreeMap<Option<u64>, usize>) -> Due {
    let each = |goal: &Goal| goal.open && goal.here && goal.ask == Ask::EachChange;
    let asks_later = |goal: &Goal| goal.here && goal.unfinished && goal.ask == Ask::GoalDone;
    // Work of no goal waits only when a goal will ask later, and none asks at each change.
    let loose_asks = goals.values().any(each) || !goals.values().any(asks_later);
    let mut due = Due::default();
    for (number, &changes) in work {
        let Some(goal) = number.and_then(|number| goals.get(&number)) else {
            due.now |= loose_asks;
            continue;
        };
        let named = Named { title: goal.title.clone(), changes };
        due.now |= goal.ask == Ask::EachChange || (goal.ask == Ask::GoalDone && !goal.unfinished);
        if goal.unfinished {
            due.unfinished.push(named);
        } else if goal.ask != Ask::Never {
            due.done.push(named);
            due.waiting.extend(&goal.waiting);
        }
    }
    if due.done.is_empty() {
        let put_off = goals.iter().filter(|(_, goal)| each(goal) && goal.unfinished);
        due.later = put_off.map(|(number, goal)| (*number, goal.title.clone())).collect();
    }
    due
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goal(title: &str, ask: Ask, unfinished: bool) -> Goal {
        Goal { title: title.into(), ask, open: true, unfinished, here: true, waiting: Vec::new(), tasks: BTreeSet::new() }
    }

    fn of(goals: Vec<Goal>, work: &[(Option<u64>, usize)]) -> Due {
        decide(&(1..).zip(goals).collect(), &work.iter().copied().collect())
    }

    #[test]
    fn a_goal_that_ends_in_the_default_branch_asks_when_it_is_done_and_never_before() {
        let one = |unfinished| of(vec![goal("Export", Ask::GoalDone, unfinished)], &[(Some(1), 3)]);
        assert!(!one(true).now);
        assert_eq!((one(false).now, one(false).done), (true, vec![Named { title: "Export".into(), changes: 3 }]));
    }

    #[test]
    fn each_change_asks_at_once_and_can_be_put_off_and_never_asks_nothing() {
        let due = of(vec![goal("Export", Ask::EachChange, true)], &[(Some(1), 1)]);
        assert_eq!((due.now, due.later), (true, vec![(1, "Export".to_string())]));
        assert!(!of(vec![goal("Export", Ask::Never, true)], &[(Some(1), 1)]).now);
        assert!(!of(vec![goal("Export", Ask::Never, false)], &[(Some(1), 1)]).now, "nor when it is done");
    }

    #[test]
    fn a_done_goal_asks_and_says_which_unfinished_one_has_work_in_it() {
        let goals = vec![goal("Export", Ask::GoalDone, false), goal("Import", Ask::EachChange, true)];
        let due = of(goals, &[(Some(1), 1), (Some(2), 2)]);
        assert_eq!(due.unfinished, [Named { title: "Import".into(), changes: 2 }]);
        assert!(due.now && due.later.is_empty(), "a finished goal cannot be put off until it is done: {due:?}");
    }

    #[test]
    fn work_of_no_goal_waits_for_a_goal_that_will_ask() {
        assert!(!of(vec![goal("Export", Ask::GoalDone, true)], &[(None, 1)]).now);
        assert!(of(vec![goal("Export", Ask::GoalDone, false)], &[(None, 1)]).now, "it asked already");
        assert!(of(vec![goal("Export", Ask::Never, true)], &[(None, 1)]).now, "this one never asks");
        assert!(of(vec![goal("Export", Ask::GoalDone, true), goal("Import", Ask::EachChange, true)], &[(None, 1)]).now);
        assert!(of(Vec::new(), &[(None, 0)]).now);
        let elsewhere = Goal { here: false, ..goal("Export", Ask::GoalDone, true) };
        assert!(of(vec![elsewhere], &[(None, 1)]).now, "its work goes another way");
    }
}
