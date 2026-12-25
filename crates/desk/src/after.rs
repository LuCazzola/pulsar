//! What the runner does by itself after a pass. No model takes part, and nothing happens in a pause.
use std::collections::BTreeSet;

use base::Result;
use base::text::cut;
use github::Asks;
use github::data::Pull;

use crate::project::PREFIX;
use crate::review::{Merging, merge_one};
use crate::{Locks, Project};

/// Merge what the reviewer approved and GitHub did not merge then: no reviewer looks at an approved commit again. One line for
/// each pull request that it touched.
pub fn merge_approved(project: &Project) -> Vec<String> {
    let mut lines = Vec::new();
    if project.is_paused() {
        return lines;
    }
    let mut each = || -> Result<()> {
        let now = project.open()?;
        let Ok(target) = now.target() else { return Ok(()) };
        for pull in now.open_pulls()?.iter().filter(|pull| pull.base.branch == target.branch()) {
            if project.is_paused() {
                return Ok(());
            }
            match merge_one(&now, pull.number) {
                Ok(Merging::Merged(line) | Merging::Waits(line)) => lines.push(line),
                Ok(Merging::Left) => {}
                Err(fault) => lines.push(format!(
                    "#{} is approved or could be, and did not merge: {}. `pulsar doctor` checks the branch protection",
                    pull.number,
                    cut(fault.first_line(), 200)
                )),
            }
        }
        Ok(())
    };
    if let Err(fault) = each() {
        lines.push(format!("approved pull requests were not looked at: {}", cut(fault.first_line(), 160)));
    }
    lines
}

/// Delete each work branch whose pull request ended at its last commit. No session has to remember it.
pub fn delete_ended(project: &Project) -> Vec<String> {
    let mut lines = Vec::new();
    if project.is_paused() {
        return lines;
    }
    let mut each = || -> Result<()> {
        let now = project.open()?;
        let mut closed: Vec<Pull> = now.hands.github().get("/pulls?state=closed&sort=updated&direction=desc&per_page=100")?;
        closed.retain(|pull| pull.state == "closed" && now.policy.whose(pull).strange().is_none());
        let opened: BTreeSet<String> = now.open_pulls()?.into_iter().map(|pull| pull.head.branch).collect();
        let is_work = |branch: &str| branch.strip_prefix(PREFIX).is_some_and(|name| name.contains('/')) && !now.is_shut(branch);
        let mut done = BTreeSet::new();
        for pull in closed.iter().filter(|pull| is_work(&pull.head.branch) && !opened.contains(&pull.head.branch)) {
            let (branch, sha) = (&pull.head.branch, &pull.head.sha);
            if !sha.is_empty() && now.tip(branch) == *sha && done.insert(branch) {
                lines.push(match now.delete(branch, sha) {
                    Ok(()) => format!("{branch} deleted: its pull request ended"),
                    Err(fault) => format!("{branch} was not deleted: {}", cut(fault.first_line(), 160)),
                });
            }
        }
        Ok(())
    };
    if let Err(fault) = each() {
        lines.push(format!("leftover branches were not looked at: {}", cut(fault.first_line(), 160)));
    }
    lines
}

/// Take away the locks that a computer that never came back left.
pub fn delete_old_locks(project: &Project) -> Vec<String> {
    if project.is_paused() {
        return Vec::new();
    }
    let swept = || Locks::of(project.computer, project.routine.repo(), project.routine.id())?.sweep(&(project.hands)()?);
    let told = |fault: base::Fault| format!("old locks were not looked at: {}", cut(fault.first_line(), 160));
    swept().err().map(told).into_iter().collect()
}
