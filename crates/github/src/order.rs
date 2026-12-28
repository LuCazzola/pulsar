//! What a person said goes first: a task waits for another one, and its open change waits with it.
//!
//! The wait is a `Blocked by` line as each other one, so a release frees it. Beside it stands a line `Order:`. Only a person's
//! comment with it counts: each session comments as the agents' app, so no session lifts what a person ordered.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use base::text::pattern;
use base::{Result, fail};
use guard::trust::Standing;
use regex::Regex;
use serde_json::json;

use crate::Policy;
use crate::data::{Comment, Issue};
use crate::labels::Labels;
use crate::unblock::{Frees, last_word, stands_open};

/// The states that a task keeps through an order, and gets back.
pub(crate) const KEPT: [&str; 4] = ["ready-for-agent", "in-progress", "in-review", "changes-requested"];

/// Whether a person wrote this, and not the agents.
fn of_a_person(comment: &Comment, policy: &Policy) -> bool {
    policy.trusts(comment.user.as_ref()) && policy.standing(comment.user.as_ref()) != Some(Standing::Agents)
}

fn lines(text: &str) -> impl Iterator<Item = (bool, u64)> + '_ {
    static LINE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^Order(?:: #(\d+) goes first| taken back: #(\d+))\.\r?$"));
    LINE.captures_iter(text).filter_map(|found| {
        let (set, number) = found.get(1).map(|one| (true, one)).or_else(|| found.get(2).map(|one| (false, one)))?;
        Some((set, number.as_str().parse().ok()?))
    })
}

/// The tasks that a person put before this one, by its comments, the oldest first.
fn put_before(comments: &[Comment], policy: &Policy) -> BTreeSet<u64> {
    let mut before = BTreeSet::new();
    for (set, number) in comments.iter().filter(|one| of_a_person(one, policy)).flat_map(|one| lines(one.text())) {
        if set {
            before.insert(number);
        } else {
            before.remove(&number);
        }
    }
    before
}

/// Whether this comment is a person's wait with an order in it.
pub(crate) fn is_ordered_wait(comment: &Comment, policy: &Policy) -> bool {
    of_a_person(comment, policy) && lines(comment.text()).any(|(set, _)| set)
}

/// The tasks that hold this one now: a person put each before it, and it is open still.
pub fn held_behind(github: &impl Frees, policy: &Policy, task: u64) -> Result<Vec<u64>> {
    let mut held = Vec::new();
    let comments = match github.comments_to_believe(policy, task) {
        // A branch can name an issue that GitHub does not have: nobody ordered that one.
        Err(fault) if ["HTTP 404", "HTTP 410"].iter().any(|gone| fault.to_string().contains(gone)) => return Ok(Vec::new()),
        said => said?,
    };
    for first in put_before(&comments, policy) {
        if stands_open(github, policy, first)? {
            held.push(first);
        }
    }
    Ok(held)
}

/// The same for the change on this branch, which is that of the task in its name.
pub fn held_branch(github: &impl Frees, policy: &Policy, branch: &str) -> Result<Vec<u64>> {
    match branch.rsplit_once("/issue-").and_then(|(_, number)| number.parse().ok()) {
        Some(task) => held_behind(github, policy, task),
        None => Ok(Vec::new()),
    }
}

/// `#4, #5`, for a sentence.
pub fn numbers(all: &[u64]) -> String {
    all.iter().map(|one| format!("#{one}")).collect::<Vec<_>>().join(", ")
}

/// An open issue of a trusted person or of the agents. The refusal says which of the two it is not.
fn task(github: &impl Frees, policy: &Policy, number: u64) -> Result<Issue> {
    let issue: Issue = crate::Asks::get(github, &format!("/issues/{number}"))?;
    if issue.pull_request.is_some() {
        return fail(format!("#{number} is a pull request: name the issue of the task. Nothing changed"));
    }
    if !policy.trusts(issue.user.as_ref()) {
        return fail(format!("#{number} is by a person who is not trusted here, so it is no task. Nothing changed"));
    }
    if issue.state != "open" {
        return fail(format!("#{number} is closed, so there is nothing to order. Nothing changed"));
    }
    Ok(issue)
}

/// What a task waits for, and the state from before: None where no wait stands.
struct Wait {
    by: Vec<u64>,
    was: String,
}

fn waits(github: &impl Frees, policy: &Policy, labels: &Labels, issue: &Issue) -> Result<Option<Wait>> {
    if !issue.label_names().contains(&&*labels.name("blocked")) {
        return Ok(None);
    }
    let comments = github.comments_to_believe(policy, issue.number)?;
    match last_word(&comments, policy) {
        Some((_, Some((Some(by), was)))) => Ok(Some(Wait { by, was })),
        Some((_, Some((None, _)))) => {
            fail(format!("#{} waits for a job. Give the order when the job has ended. Nothing changed", issue.number))
        }
        _ => Ok(None),
    }
}

/// The way from `from` to `to` through what each task waits for, when there is one.
fn way(github: &impl Frees, policy: &Policy, labels: &Labels, from: u64, to: u64) -> Result<Option<Vec<u64>>> {
    let mut came = BTreeMap::from([(from, from)]);
    let mut open = vec![from];
    while let Some(at) = open.pop() {
        if at == to {
            let mut way = vec![at];
            while let Some(&before) = way.last().filter(|one| **one != from).and_then(|one| came.get(one)) {
                way.push(before);
            }
            way.reverse();
            return Ok(Some(way));
        }
        let issue: Issue = crate::Asks::get(github, &format!("/issues/{at}"))?;
        if issue.state != "open" {
            continue;
        }
        let comments = github.comments_to_believe(policy, at)?;
        let mut next = put_before(&comments, policy);
        if issue.label_names().contains(&&*labels.name("blocked"))
            && let Some((_, Some((Some(by), _)))) = last_word(&comments, policy)
        {
            next.extend(by);
        }
        for one in next {
            if let std::collections::btree_map::Entry::Vacant(new) = came.entry(one) {
                new.insert(at);
                open.push(one);
            }
        }
    }
    Ok(None)
}

/// The state of a task that does not wait.
fn state_of(labels: &Labels, issue: &Issue) -> String {
    let names = issue.label_names();
    let found = KEPT.iter().chain(&["ready-for-human"]).find(|state| names.contains(&&*labels.name(state)));
    (*found.unwrap_or(&"needs-triage")).to_string()
}

/// `waits` waits for `first` from now on. The answer is one line that says what happens.
pub fn order(github: &impl Frees, policy: &Policy, labels: &Labels, waits_task: u64, first: u64) -> Result<String> {
    if waits_task == first {
        return fail("a task cannot wait for itself. Nothing changed");
    }
    let issue = task(github, policy, waits_task)?;
    task(github, policy, first)?;
    let already = put_before(&github.comments_to_believe(policy, waits_task)?, policy);
    if already.contains(&first) {
        return Ok(format!("#{waits_task} waits for #{first} already"));
    }
    if let Some(way) = way(github, policy, labels, first, waits_task)? {
        let circle = [waits_task].iter().chain(&way).map(|one| format!("#{one}")).collect::<Vec<_>>();
        return fail(format!("that makes a circle, so none of them would ever start: {}. Nothing changed", circle.join(" waits for ")));
    }
    let wait = waits(github, policy, labels, &issue)?;
    let was = wait.as_ref().map_or_else(|| state_of(labels, &issue), |wait| wait.was.clone());
    if was == "ready-for-human" {
        return fail(format!("#{waits_task} waits for your answer. Answer it first. Nothing changed"));
    }
    let mut by: BTreeSet<u64> = wait.map(|wait| wait.by.into_iter().collect()).unwrap_or_default();
    by.insert(first);
    let was_line = if was.is_empty() { String::new() } else { format!(" Was: {was}.") };
    let mut body = format!("Blocked by {}.{was_line}", numbers(&by.iter().copied().collect::<Vec<_>>()));
    for one in already.iter().chain([&first]) {
        body.push_str(&format!("\nOrder: #{one} goes first."));
    }
    // The comment holds the change already, so it comes before the label.
    github.post(&format!("/issues/{waits_task}/comments"), &json!({"body": body}))?;
    github.patch(&format!("/issues/{waits_task}"), &json!({"labels": labels.moved(&issue.label_names(), "blocked")}))?;
    Ok(format!("#{waits_task} waits for #{first}: nobody takes it, and its open change is neither reviewed nor merged"))
}

/// Take the order back: this one wait, and no other.
pub fn take_back(github: &impl Frees, policy: &Policy, labels: &Labels, waits_task: u64, first: u64) -> Result<String> {
    let issue = task(github, policy, waits_task)?;
    let mut others = put_before(&github.comments_to_believe(policy, waits_task)?, policy);
    if !others.remove(&first) {
        return fail(format!("you did not put #{first} before #{waits_task}. Nothing changed"));
    }
    let wait = waits(github, policy, labels, &issue)?;
    let mut body = format!("Order taken back: #{first}.");
    let left: Vec<u64> = wait.as_ref().map(|wait| wait.by.iter().copied().filter(|one| *one != first).collect()).unwrap_or_default();
    if let Some(wait) = wait.as_ref().filter(|_| !left.is_empty()) {
        let was = if wait.was.is_empty() { String::new() } else { format!(" Was: {}.", wait.was) };
        body.push_str(&format!("\nBlocked by {}.{was}", numbers(&left)));
        for one in &others {
            body.push_str(&format!("\nOrder: #{one} goes first."));
        }
    }
    github.post(&format!("/issues/{waits_task}/comments"), &json!({"body": body}))?;
    let Some(wait) = wait else { return Ok(format!("#{waits_task} waits for #{first} no more")) };
    if !left.is_empty() {
        return Ok(format!("#{waits_task} waits for #{first} no more, and still for {}", numbers(&left)));
    }
    let back = if KEPT.contains(&wait.was.as_str()) { wait.was.as_str() } else { "needs-triage" };
    github.patch(&format!("/issues/{waits_task}"), &json!({"labels": labels.moved(&issue.label_names(), back)}))?;
    Ok(format!("#{waits_task} waits for #{first} no more, and is {back} again"))
}
