//! The lines of a constellation on GitHub: whether one has work now, and the labels that put a task on one.
use std::collections::{BTreeMap, BTreeSet};

use base::lines::{self, Line};
use base::repository::{COLLECT, Clone};
use base::{Computer, Fault, Result, Routine, pause, routines};
use desk::hands::Hands;
use desk::locks::{Locks, Name};
use github::data::{Issue, Label, Pull};
use github::reviews::{Checks, review_of};
use github::{Gh, Policy};
use serde_json::json;

/// The states of a task that waits for some agent of a line.
const WAITS: [&str; 3] = ["ready-for-agent", "changes-requested", "in-progress"];
/// The same for a line with a mark, whose results are reviewed on the issue. Those of the other line are pull requests.
const REVIEWED: &str = "in-review";
const AZIMUTH: &str = ".skills/azimuth/azimuth.toml";

/// Whether a line starts. Without an answer of GitHub it does, as a constellation without lines would: its agents then look for
/// themselves. In a pause it does too, and its first session says so.
pub fn has_work(computer: &Computer, clone: &Clone, routine: &Routine, line: &Line) -> bool {
    let looked = || -> Result<bool> {
        let gh = Gh::at(&clone.folder);
        let policy = Policy::accepted(computer, &gh, clone)?;
        Ok(a_task_waits(computer, clone, routine, line, &gh, &policy)?
            || line.mark.is_empty() && (a_pull_waits(&gh, &policy)? || target_is_red(clone, routine, &gh, &policy)?))
    };
    pause::on(computer, routine.repo())
        || looked().unwrap_or_else(|fault| {
            computer.warn(format!("it is not known whether {} has work, so it runs: {}", line.name, fault.first_line()));
            true
        })
}

/// Whether an open issue of a trusted person or of the agents is this line's, and no person and no other computer works on it.
fn a_task_waits(computer: &Computer, clone: &Clone, routine: &Routine, line: &Line, gh: &Gh, policy: &Policy) -> Result<bool> {
    let labels = lines::labels(clone.text(AZIMUTH)?.as_deref());
    let known = marks(&routines::of(computer, routine.repo()));
    let mut found: Vec<Issue> = gh.all("/issues?state=open")?;
    found.retain(|issue| {
        issue.pull_request.is_none()
            && !issue.is_assigned()
            && policy.trusts(issue.user.as_ref())
            && waits_for(line, issue, &known, &labels)
    });
    if found.is_empty() {
        return Ok(false);
    }
    let hands = Hands::open(computer, routine.repo(), routine.text("url"))?;
    let held = Locks::of(computer, routine.repo(), "")?.held(&hands)?;
    let elsewhere = |issue: &Issue| held.iter().any(|lock| !lock.here && lock.name == Some(Name::Issue(issue.number)));
    Ok(!found.iter().all(elsewhere))
}

fn waits_for(line: &Line, issue: &Issue, known: &BTreeSet<String>, labels: &BTreeMap<String, String>) -> bool {
    let names = issue.label_names();
    let mark = names.iter().find(|name| known.contains(**name)).copied().unwrap_or("");
    let mut states = WAITS.iter().chain((!line.mark.is_empty()).then_some(&REVIEWED));
    mark == line.mark && states.any(|state| labels.get(*state).is_some_and(|label| names.contains(&label.as_str())))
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

fn target_is_red(clone: &Clone, routine: &Routine, gh: &Gh, policy: &Policy) -> Result<bool> {
    let target = Some(routine.text("target")).filter(|target| !target.is_empty()).unwrap_or(COLLECT);
    let sha = clone.git(&["rev-parse", "--verify", "--quiet", &format!("refs/remotes/origin/{target}")]).text();
    Ok(!sha.is_empty() && review_of(gh, &sha, policy)?.1 == Checks::Failure)
}

/// The labels of the lines of these constellations. A line leaves a task with the label of another one alone.
fn marks<'a>(all: impl IntoIterator<Item = &'a Routine>) -> BTreeSet<String> {
    all.into_iter().flat_map(Routine::lines).map(|line| line.mark).filter(|mark| !mark.is_empty()).collect()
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
        let line = |mark: &str| Line { name: "x".into(), mark: mark.into(), agents: vec!["max".into()] };
        let known = BTreeSet::from(["explore".to_string(), "repair".to_string()]);
        let labels = lines::labels(Some("[labels]\nblocked = \"waits\"\nin-progress = \"doing\"\n"));
        let waits = |mark: &str, names: &[&str]| {
            let names: Vec<Value> = names.iter().map(|name| json!({"name": name})).collect();
            let issue = json!({"number": 5, "node_id": "I", "title": "x", "state": "open", "labels": names});
            waits_for(&line(mark), &github::data::read(issue, "a test").expect("an issue"), &known, &labels)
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
