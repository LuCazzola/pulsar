//! The lines of a constellation on GitHub: whether one has work now, and the labels that put a task on one.
use std::collections::{BTreeMap, BTreeSet};

use base::lines::{self, Line};
use base::repository::{COLLECT, Clone};
use base::{Computer, Fault, Result, Routine, pause, routines};
use desk::hands::Hands;
use desk::locks::{Locks, Name};
use github::data::{Issue, Label, Pull};
use github::lines::marks;
use github::reviews::{Checks, review_of};
use github::{Gh, Policy};
use serde_json::json;

/// The states of a task that waits for some agent of a line.
const WAITS: [&str; 3] = ["ready-for-agent", "changes-requested", "in-progress"];
/// The same for a line with a mark, whose results are reviewed on the issue. Those of the other line are pull requests.
const REVIEWED: &str = "in-review";
pub(crate) const AZIMUTH: &str = ".skills/azimuth/azimuth.toml";

/// Whether a line starts. Without an answer of GitHub it does, as a constellation without lines would: its agents then look for
/// themselves. In a pause it does too, and its first session says so.
pub fn has_work(computer: &Computer, clone: &Clone, routine: &Routine, line: &Line) -> bool {
    let looked = || -> Result<bool> {
        let gh = Gh::at(&clone.folder);
        let policy = Policy::accepted(computer, &gh, clone)?;
        let tasks = Tasks { computer, clone, repo: routine.repo(), url: routine.text("url"), gh: &gh, policy: &policy };
        Ok(tasks.waiting(routine.copy(), |mark| mark == line.mark)?.contains_key(&line.mark)
            || line.mark.is_empty() && (a_pull_waits(&gh, &policy)? || target_is_red(clone, routine, &gh, &policy)?))
    };
    pause::on(computer, routine.repo())
        || looked().unwrap_or_else(|fault| {
            computer.warn(format!("it is not known whether {} has work, so it runs: {}", line.name, fault.first_line()));
            true
        })
}

/// The tasks of one repository on GitHub.
pub struct Tasks<'a> {
    pub computer: &'a Computer,
    pub clone: &'a Clone,
    pub repo: &'a str,
    pub url: &'a str,
    pub gh: &'a Gh,
    pub policy: &'a Policy,
}

impl Tasks<'_> {
    /// How many tasks an agent can take now, by the mark of their line: "" is the line that takes every other task. A task is an
    /// open issue of a trusted person or of the agents, and no person, no other computer and no other copy of a constellation
    /// works on it. `copy` is the letter of the one that asks, and `wanted` picks the marks.
    pub fn waiting(&self, copy: Option<&str>, wanted: impl Fn(&str) -> bool) -> Result<BTreeMap<String, usize>> {
        let open = self.gh.all("/issues?state=open")?;
        Ok(self.takeable(&open, copy, wanted)?.into_iter().map(|(mark, numbers)| (mark, numbers.len())).collect())
    }

    /// The same tasks by their numbers, among these open issues. Who also needs their labels reads them once and gives them here:
    /// a second read can have another answer.
    pub(crate) fn takeable(
        &self,
        issues: &[Issue],
        copy: Option<&str>,
        wanted: impl Fn(&str) -> bool,
    ) -> Result<BTreeMap<String, Vec<u64>>> {
        let labels = lines::labels(self.clone.text(AZIMUTH)?.as_deref());
        let known = marks(&routines::of(self.computer, self.repo));
        let free = |issue: &&Issue| issue.pull_request.is_none() && !issue.is_assigned() && self.policy.trusts(issue.user.as_ref());
        let waits = |issue: &Issue| Some((issue.number, waits_with(issue, &known, &labels)?));
        let found: Vec<(u64, &str)> = issues.iter().filter(free).filter_map(waits).filter(|(_, mark)| wanted(mark)).collect();
        let mut takeable: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        if found.is_empty() {
            return Ok(takeable);
        }
        let hands = Hands::open(self.computer, self.repo, self.url)?;
        let held = Locks::of(self.computer, self.repo, "")?.held(&hands)?;
        let of_another = |agent: &str| routines::load(self.computer, agent).is_ok_and(|agent| agent.copy() != copy);
        let elsewhere =
            |number: u64| held.iter().any(|lock| lock.name == Some(Name::Issue(number)) && (!lock.here || of_another(&lock.agent)));
        for (number, mark) in found.into_iter().filter(|(number, _)| !elsewhere(*number)) {
            takeable.entry(mark.to_string()).or_default().push(number);
        }
        Ok(takeable)
    }
}

/// The mark of an issue that waits for an agent of its line. None for one that does not wait.
fn waits_with<'a>(issue: &Issue, known: &'a BTreeSet<String>, labels: &BTreeMap<String, String>) -> Option<&'a str> {
    let names = issue.label_names();
    let mark = names.iter().find_map(|name| known.get(*name)).map_or("", String::as_str);
    let mut states = WAITS.iter().chain((!mark.is_empty()).then_some(&REVIEWED));
    states.any(|state| labels.get(*state).is_some_and(|label| names.contains(&label.as_str()))).then_some(mark)
}

/// Whether a pull request waits for the reviewer or for its author: nobody approved it, or a check failed.
fn a_pull_waits(gh: &Gh, policy: &Policy) -> Result<bool> {
    for pull in gh.all::<Pull>("/pulls?state=open")?.iter().filter(|pull| policy.is_reviewed(policy.whose(pull))) {
        let (review, checks) = review_of(gh, &pull.head.sha, policy)?;
        if review != "success" || checks == Checks::Failure {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn target_is_red(clone: &Clone, routine: &Routine, gh: &Gh, policy: &Policy) -> Result<bool> {
    let target = Some(routine.text("target")).filter(|target| !target.is_empty()).unwrap_or(COLLECT);
    let sha = clone.git(&["rev-parse", "--verify", "--quiet", &format!("refs/remotes/origin/{target}")]).text();
    Ok(!sha.is_empty() && review_of(gh, &sha, policy)?.1 == Checks::Failure)
}

/// Make the label of each line that starts here, so that it is there before a planner puts it on an issue.
pub fn make_labels(computer: &Computer, repo: &str, clone: &Clone) -> Result<()> {
    let mut wanted = marks(routines::of(computer, repo).iter().filter(|routine| routine.enabled()));
    if wanted.is_empty() {
        return Ok(());
    }
    let failed = |fault: Fault| fault.after("the labels of the lines could not be made");
    let gh = Gh::at(&clone.folder);
    for label in gh.all::<Label>("/labels").map_err(failed)? {
        wanted.remove(&label.name);
    }
    for mark in wanted {
        gh.post("/labels", &json!({"name": mark, "color": "1d76db", "description": "pulsar: an open question"})).map_err(failed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn a_task_waits_for_the_line_of_its_label_in_a_state_that_an_agent_moves_on() {
        let known = BTreeSet::from(["explore".to_string(), "repair".to_string()]);
        let labels = lines::labels(Some("[labels]\nblocked = \"waits\"\nin-progress = \"doing\"\n"));
        let waits = |mark: &str, names: &[&str]| {
            let names: Vec<Value> = names.iter().map(|name| json!({"name": name})).collect();
            let issue = json!({"number": 5, "node_id": "I", "title": "x", "state": "open", "labels": names});
            waits_with(&github::data::read(issue, "a test").expect("an issue"), &known, &labels) == Some(mark)
        };
        for state in ["ready-for-agent", "changes-requested", "doing"] {
            assert!(waits("", &[state, "bug"]) && waits("explore", &["explore", state]), "{state}");
            assert!(!waits("", &["explore", state]) && !waits("explore", &["repair", state]) && !waits("explore", &[state]), "{state}");
        }
        assert!(waits("explore", &["explore", "in-review"]) && !waits("", &["in-review"]), "its pull request counts, and not the issue");
        for state in ["waits", "in-progress", "needs-human", "idea"] {
            assert!(!waits("", &[state]) && !waits("explore", &["explore", state]), "{state}");
        }
    }
}
