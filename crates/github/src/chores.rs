//! Small tasks that would cost two sessions each are one task together: each open issue with the label `chore` goes into the
//! one open chores task of its milestone.
use std::collections::BTreeSet;

use base::Result;
use guard::trust::{Account, Standing, Written};
use serde_json::{Value, json};

use crate::Policy;
use crate::data::Issue;
use crate::labels::Labels;
use crate::records::blockers;
use crate::unblock::Frees;

/// The label of a task that the planner marks as a chore, and that of the task that holds them.
pub const CHORE: &str = "chore";
pub const CHORES: &str = guard::session::CHORES;
/// These are never put away into another task.
const ALONE: [&str; 2] = ["Prio:CRITICAL", "Prio:HIGH"];
/// GitHub takes 65536 signs. What does not fit waits for the next chores task.
const LONGEST: usize = 60_000;

/// `said` hears of each chore that moved. With `red` the target branch is red, and any chore can be its repair: none moves.
/// `takes`: whether the milestone of a chore takes its text. One that it does not take stays a task of its own.
pub fn collect(
    github: &impl Frees,
    policy: &Policy,
    labels: &Labels,
    red: bool,
    takes: impl Fn(&Issue) -> bool,
    mut said: impl FnMut(u64, u64),
) -> Result<()> {
    if red {
        return Ok(());
    }
    let ready = labels.name("ready-for-agent");
    let mut open: Vec<Issue> = crate::Asks::all(github, "/issues?state=open")?;
    open.retain(|issue| issue.pull_request.is_none() && policy.trusts(issue.user.as_ref()));
    let new = |issue: &&Issue| {
        let names = issue.label_names();
        // With another state than the queue's, somebody has it or holds it back.
        let held = labels.cleared(&names).len() + usize::from(names.contains(&ready.as_str())) < names.len();
        names.contains(&CHORE)
            && !names.contains(&CHORES)
            && !held
            && !issue.is_assigned()
            && !names.iter().any(|name| ALONE.contains(name))
            && issue.milestone.is_some()
            && issue.body.as_deref().is_some_and(fits)
            && takes(issue)
    };
    let found: Vec<&Issue> = open.iter().filter(new).collect();
    if found.is_empty() {
        return Ok(());
    }
    let waited_for = waited_for(github, policy, labels, &open)?;
    let unchanged = unchanged(github, policy, &open)?;
    // Only a chores task that an agent made holds chores: a label alone makes none.
    let of_the_agents = |issue: &&Issue| policy.standing(issue.user.as_ref()) == Some(Standing::Agents);
    for chore in found.into_iter().filter(|one| !waited_for.contains(&one.number) && unchanged.contains(&one.number)) {
        let milestone = chore.milestone.as_ref().map_or(0, |one| one.number);
        let theirs: Vec<Issue> = crate::Asks::all(github, &format!("/issues?state=open&labels={CHORES}&milestone={milestone}"))?;
        let holds = |issue: &&Issue| issue.label_names().contains(&CHORES) && of_the_agents(issue);
        let collector = theirs.iter().filter(holds).min_by_key(|one| one.number);
        let part = format!("\n\n## #{}: {}\n\n{}", chore.number, chore.title, chore.body.as_deref().unwrap_or(""));
        let into = match collector {
            Some(task) => {
                let names = task.label_names();
                let body = task.body.as_deref().unwrap_or("");
                let free = names.contains(&ready.as_str()) && !task.is_assigned() && unchanged_one(github, policy, task)?;
                let there = body.contains(&format!("\n## #{}: ", chore.number));
                if !free || !there && body.len() + part.len() > LONGEST {
                    continue;
                }
                if !there {
                    github.patch(&format!("/issues/{}", task.number), &json!({"body": format!("{body}{part}")}))?;
                }
                task.number
            }
            None => {
                let title = chore.milestone.as_ref().map_or("", |one| one.title.as_str());
                let body = format!(
                    "Small tasks of this milestone, in one pull request. Each part has its own acceptance checks, and all of them \
                     count.{part}"
                );
                let made: Value = github.post(
                    "/issues",
                    &json!({"title": format!("Chores: {title}"), "body": body, "labels": [CHORES, ready], "milestone": milestone}),
                )?;
                made["number"].as_u64().ok_or_else(|| base::Fault::new("GitHub did not say the number of the chores task"))?
            }
        };
        let path = format!("/issues/{}", chore.number);
        github.post(&format!("{path}/comments"), &json!({"body": format!("This chore is part of #{into} now.")}))?;
        github.patch(&path, &json!({"state": "closed", "state_reason": "not_planned", "labels": labels.cleared(&chore.label_names())}))?;
        said(chore.number, into);
    }
    Ok(())
}

/// Whether a text can be a part of the chores task: it says when it is done, and calls nobody.
fn fits(body: &str) -> bool {
    body.to_lowercase().contains("acceptance checks") && guard::writing::mention(body).is_none()
}

/// Each task that another one names as its blocker.
fn waited_for(github: &impl Frees, policy: &Policy, labels: &Labels, open: &[Issue]) -> Result<BTreeSet<u64>> {
    let blocked = [labels.name("blocked"), "blocked".into()];
    let mut all = BTreeSet::new();
    for issue in open.iter().filter(|issue| issue.label_names().iter().any(|name| blocked.iter().any(|one| one == name))) {
        let comments = github.comments_to_believe(policy, issue.number)?;
        let trusted = comments.iter().filter(|comment| policy.trusts(comment.user.as_ref()));
        all.extend(trusted.filter_map(|one| blockers(one.text())?.0).flatten());
    }
    Ok(all)
}

/// The numbers of those in which no stranger wrote.
fn unchanged(github: &impl Frees, policy: &Policy, issues: &[Issue]) -> Result<BTreeSet<u64>> {
    let nobody = Account::default();
    let asked: Vec<Written> = issues
        .iter()
        .map(|issue| Written { number: issue.number, id: &issue.node_id, author: issue.user.as_ref().unwrap_or(&nobody) })
        .collect();
    let changed = policy.trust.each_changed_by(github, &asked).map_err(base::Fault::new)?;
    Ok(issues.iter().zip(changed).filter(|(_, changed)| changed.stranger.is_none()).map(|(issue, _)| issue.number).collect())
}

fn unchanged_one(github: &impl Frees, policy: &Policy, issue: &Issue) -> Result<bool> {
    Ok(!unchanged(github, policy, std::slice::from_ref(issue))?.is_empty())
}
