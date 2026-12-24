//! Each blocked issue whose blockers are closed goes back into the queue.
use std::path::Path;

use base::{Computer, Result};
use serde_json::json;

use crate::data::Issue;
use crate::labels::Labels;
use crate::records::blockers;
use crate::writers::{Writers, comments_of};
use crate::{Gh, Policy};

/// The states that make an issue the agents' work.
const QUEUE: [&str; 2] = ["ready-for-agent", "in-progress"];

/// What blocks an issue says the newest such comment of the agents or of a trusted person. A stranger's says nothing.
pub fn unblock(computer: &Computer, gh: &Gh, policy: &Policy) -> Result<()> {
    let labels = Labels::of(Path::new("."))?;
    let blocked = [labels.name("blocked"), "blocked".into()];
    let mut issues: Vec<Issue> = gh.all("/issues?state=open")?;
    issues.retain(|issue| {
        issue.pull_request.is_none() && policy.trusts(issue.user.as_ref()) && issue.labels.iter().any(|label| blocked.contains(&label.name))
    });
    let writers = Writers::of_issues(gh, &issues)?;
    for issue in issues.iter().filter(|issue| writers.stranger(issue.number, policy).is_none()) {
        let comments = comments_of(gh, issue.number)?;
        let last = comments.iter().rev().filter(|comment| policy.trusts(comment.user.as_ref())).find_map(|one| blockers(one.text()));
        // Blocked by hand with no blocker named, a person releases it. The watcher of a job releases one of a job.
        let Some((Some(by), was)) = last else { continue };
        if !all_closed(gh, &by)? {
            continue;
        }
        let back = if QUEUE.contains(&was.as_str()) { "ready-for-agent" } else { "needs-triage" };
        let path = format!("/issues/{}", issue.number);
        gh.patch(&path, &json!({"labels": labels.moved(&issue.label_names(), back)}))?;
        let by: Vec<String> = by.iter().map(|number| format!("#{number}")).collect();
        gh.post(&format!("{path}/comments"), &json!({"body": format!("Unblocked: {} closed.", by.join(", "))}))?;
        computer.tell(format!("#{} {back}", issue.number));
    }
    Ok(())
}

fn all_closed(gh: &Gh, issues: &[u64]) -> Result<bool> {
    for number in issues {
        if gh.get::<Issue>(&format!("/issues/{number}"))?.state != "closed" {
            return Ok(false);
        }
    }
    Ok(!issues.is_empty())
}
