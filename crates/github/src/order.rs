//! What a person said goes first: a task waits for another one, and its open change waits with it.
//!
//! The wait is a `Blocked by` line as each other one, so a release frees it. Beside it stands a line `Order:`. Only a person's
//! comment with it counts: each session comments as the agents' app, so no session lifts what a person ordered.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use base::supervisor::{Acted, Ordered as BySupervisor};
use base::text::pattern;
use base::{Computer, Result, fail};
use guard::trust::Standing;
use regex::Regex;
use serde_json::json;

use crate::Policy;
use crate::data::{Comment, Issue, Pull};
use crate::labels::Labels;
use crate::records::{blockers, ends_a_block};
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
pub fn is_ordered_wait(comment: &Comment, policy: &Policy) -> bool {
    of_a_person(comment, policy) && lines(comment.text()).any(|(set, _)| set)
}

/// One order of a person, as the comments of the task that waits tell it.
pub struct Ordered {
    /// The task that goes first.
    pub first: u64,
    /// The login of the person who gave it.
    pub by: String,
    pub at: String,
    /// When the person took it back.
    pub back: Option<String>,
}

/// Each order on a task, the oldest first. A comment of another order says the ones that hold again: each counts from its
/// first time.
pub fn history(comments: &[Comment], policy: &Policy) -> Vec<Ordered> {
    let mut all: Vec<Ordered> = Vec::new();
    for comment in comments.iter().filter(|one| of_a_person(one, policy)) {
        for (set, first) in lines(comment.text()) {
            let holds = all.iter_mut().find(|one| one.first == first && one.back.is_none());
            match holds {
                None if set => {
                    let by = comment.user.as_ref().map(|user| user.login.clone()).unwrap_or_default();
                    all.push(Ordered { first, by, at: comment.when().to_string(), back: None });
                }
                Some(one) if !set => one.back = Some(comment.when().to_string()),
                _ => {}
            }
        }
    }
    all
}

/// The tasks that hold this one now: a person or the supervisor put each before it, and it is open still. `supervised` is
/// what the runner's own record says of the supervisor's orders on it: no comment tells that.
pub fn held_behind(github: &impl Frees, policy: &Policy, task: u64, supervised: &[u64]) -> Result<Vec<u64>> {
    behind(github, policy, github.comments_to_believe(policy, task), supervised)
}

fn behind(github: &impl Frees, policy: &Policy, comments: Result<Vec<Comment>>, supervised: &[u64]) -> Result<Vec<u64>> {
    let mut held = Vec::new();
    let comments = match comments {
        // A branch can name an issue that GitHub does not have: nobody ordered that one.
        Err(fault) if ["HTTP 404", "HTTP 410"].iter().any(|gone| fault.to_string().contains(gone)) => return Ok(Vec::new()),
        said => said?,
    };
    let mut before = put_before(&comments, policy);
    before.extend(supervised);
    for first in before {
        if stands_open(github, policy, first)? {
            held.push(first);
        }
    }
    Ok(held)
}

/// The number in a branch that names an issue, such as `.../issue-5-again`, as `desk::project::issue_of` reads it.
pub fn branch_number(branch: &str) -> Option<&str> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"/issue-([0-9]+)"));
    NAME.captures(branch).and_then(|found| found.get(1)).map(|number| number.as_str())
}

/// The issues that a text closes on GitHub, in each form that GitHub reads.
pub fn closed_by(body: &str) -> Vec<String> {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        let word = r"\b(?:fix(?:es|ed)?|close[sd]?|resolve[sd]?):?\s+";
        pattern(&format!(r"(?i){word}(?:(?:[\w.-]+/[\w.-]+)?#|https?://github\.com/[\w.-]+/[\w.-]+/(?:issues|pull)/)([0-9]+)"))
    });
    NAMED.captures_iter(body).map(|found| found[1].to_string()).collect()
}

/// The tasks of a change: the one that its branch names, and each one that its text closes.
pub fn tasks_of(pull: &Pull) -> BTreeSet<u64> {
    let closed = closed_by(pull.body.as_deref().unwrap_or_default());
    let named = branch_number(&pull.head.branch).map(str::to_string);
    named.into_iter().chain(closed).filter_map(|number| number.parse().ok()).collect()
}

/// The same for an open change: what holds one of its tasks holds it.
pub fn held_change(github: &impl Frees, policy: &Policy, pull: &Pull, supervised: &Acted) -> Result<Vec<u64>> {
    held_change_by(github, policy, pull, supervised, |task| github.comments_to_believe(policy, task))
}

/// [`held_change`] for who has its own way to the comments of a task, such as a look that reads each task once.
pub fn held_change_by(
    github: &impl Frees,
    policy: &Policy,
    pull: &Pull,
    supervised: &Acted,
    mut comments: impl FnMut(u64) -> Result<Vec<Comment>>,
) -> Result<Vec<u64>> {
    let mut held = BTreeSet::new();
    for task in tasks_of(pull) {
        held.extend(behind(github, policy, comments(task), &supervised.before(task))?);
    }
    Ok(held.into_iter().collect())
}

/// The tasks that a task waited for also without the person's order, so an undo of the order leaves these waits. The order
/// notes the ones from before it. The agents may name one after it.
fn waited_without(comments: &[Comment], policy: &Policy) -> BTreeSet<u64> {
    static NOTED: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^Waited before: #(\d+)\.\r?$"));
    let (mut ordered, mut without) = (BTreeSet::new(), BTreeSet::new());
    for comment in comments.iter().filter(|one| policy.trusts(one.user.as_ref())) {
        let text = comment.text();
        if of_a_person(comment, policy) {
            for (set, number) in lines(text) {
                if set {
                    ordered.insert(number);
                } else {
                    ordered.remove(&number);
                    without.remove(&number);
                }
            }
            without.extend(NOTED.captures_iter(text).filter_map(|found| found[1].parse::<u64>().ok()));
        } else if ends_a_block(text) {
            without.clear();
        } else if let Some((Some(by), _)) = blockers(text) {
            without.extend(by.into_iter().filter(|one| ordered.contains(one)));
        }
    }
    without
}

/// Whose order holds, for a refusal: `tasks` are those that wait.
pub fn whose(supervised: &Acted, tasks: impl IntoIterator<Item = u64>) -> &'static str {
    let supervisor = tasks.into_iter().any(|task| !supervised.before(task).is_empty());
    if supervisor { "the supervisor's order" } else { "the person's order" }
}

/// A supervisor's order ends when one of its two tasks is closed, and stays ended when that one is opened again. A task
/// that GitHub does not show keeps its order.
pub fn close_supervised(github: &impl Frees, computer: &Computer, repo: &str) -> Result<()> {
    let holds: Vec<(u64, u64)> =
        Acted::of(computer, repo)?.orders.iter().filter(|one| one.holds()).map(|one| (one.task, one.first)).collect();
    let closed = |number: u64| crate::Asks::get::<Issue>(github, &format!("/issues/{number}")).is_ok_and(|issue| issue.state == "closed");
    let over: Vec<(u64, u64)> = holds.into_iter().filter(|(task, first)| closed(*task) || closed(*first)).collect();
    if over.is_empty() {
        return Ok(());
    }
    Acted::change(computer, repo, |acted| {
        for one in acted.orders.iter_mut().filter(|one| one.holds() && over.contains(&(one.task, one.first))) {
            one.closed = Some(base::computer::seconds_now() as i64);
        }
        Ok(())
    })
}

/// `#4, #5`, for a sentence.
pub fn numbers(all: &[u64]) -> String {
    all.iter().map(|one| format!("#{one}")).collect::<Vec<_>>().join(", ")
}

/// An open issue of a trusted person or of the agents. The refusal says which of the two it is not.
pub fn task(github: &impl Frees, policy: &Policy, number: u64) -> Result<Issue> {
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

/// The way from `from` to `to` through what each task waits for, when there is one. `without` is one wait that is not
/// counted: the task that waits, and what it waits for.
fn way(github: &impl Frees, policy: &Policy, labels: &Labels, from: u64, to: u64, without: Option<(u64, u64)>) -> Result<Option<Vec<u64>>> {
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
            next.extend(by.into_iter().filter(|one| without != Some((at, *one))));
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

/// What a person's order has to know, when none of its checks refused it.
struct Checked {
    issue: Issue,
    /// The tasks that a person put before this one before.
    already: BTreeSet<u64>,
    wait: Option<Wait>,
    was: String,
}

/// Each refusal of a person's order. None when the order holds already.
fn checked(
    github: &impl Frees,
    policy: &Policy,
    labels: &Labels,
    waits_task: u64,
    first: u64,
    without: Option<(u64, u64)>,
) -> Result<Option<Checked>> {
    if waits_task == first {
        return fail("a task cannot wait for itself. Nothing changed");
    }
    let issue = task(github, policy, waits_task)?;
    task(github, policy, first)?;
    let already = put_before(&github.comments_to_believe(policy, waits_task)?, policy);
    if already.contains(&first) {
        return Ok(None);
    }
    if let Some(way) = way(github, policy, labels, first, waits_task, without)? {
        let circle = [waits_task].iter().chain(&way).map(|one| format!("#{one}")).collect::<Vec<_>>();
        return fail(format!("that makes a circle, so none of them would ever start: {}. Nothing changed", circle.join(" waits for ")));
    }
    let wait = waits(github, policy, labels, &issue)?;
    let was = wait.as_ref().map_or_else(|| state_of(labels, &issue), |wait| wait.was.clone());
    if was == "ready-for-human" {
        return fail(format!("#{waits_task} waits for your answer. Answer it first. Nothing changed"));
    }
    Ok(Some(Checked { issue, already, wait, was }))
}

/// Whether the wait of `task` for `first` is there by the supervisor's order alone.
fn by_supervisor_alone(supervised: &Acted, task: u64, first: u64) -> bool {
    supervised.orders.iter().any(|one| one.task == task && one.first == first && one.holds() && !one.waited)
}

/// Whether a person's [`order`] would pass once a supervisor's order the other way round is gone. The caller asks before it
/// takes that one back, so that a refusal changes nothing.
pub fn may_order(github: &impl Frees, policy: &Policy, labels: &Labels, waits_task: u64, first: u64, supervised: &Acted) -> Result<()> {
    let without = by_supervisor_alone(supervised, first, waits_task).then_some((first, waits_task));
    checked(github, policy, labels, waits_task, first, without).map(drop)
}

/// `waits` waits for `first` from now on. The answer is one line that says what happens.
pub fn order(github: &impl Frees, policy: &Policy, labels: &Labels, waits_task: u64, first: u64, supervised: &Acted) -> Result<String> {
    let Some(Checked { issue, already, wait, was }) = checked(github, policy, labels, waits_task, first, None)? else {
        return Ok(format!("#{waits_task} waits for #{first} already"));
    };
    let mut by: BTreeSet<u64> = wait.map(|wait| wait.by.into_iter().collect()).unwrap_or_default();
    // A wait that only the supervisor's order made was not there without the two orders.
    let waited = !by.insert(first) && !by_supervisor_alone(supervised, waits_task, first);
    let was_line = if was.is_empty() { String::new() } else { format!(" Was: {was}.") };
    let mut body = format!("Blocked by {}.{was_line}", numbers(&by.iter().copied().collect::<Vec<_>>()));
    for one in already.iter().chain([&first]) {
        body.push_str(&format!("\nOrder: #{one} goes first."));
    }
    if waited {
        body.push_str(&format!("\nWaited before: #{first}."));
    }
    // The comment holds the change already, so it comes before the label.
    github.post(&format!("/issues/{waits_task}/comments"), &json!({"body": body}))?;
    github.patch(&format!("/issues/{waits_task}"), &json!({"labels": labels.moved(&issue.label_names(), "blocked")}))?;
    Ok(format!("#{waits_task} waits for #{first}: nobody takes it, and its open change is neither reviewed nor merged"))
}

/// Take the order back: this one wait, and no other.
pub fn take_back(github: &impl Frees, policy: &Policy, labels: &Labels, waits_task: u64, first: u64, supervised: &Acted) -> Result<String> {
    let issue = task(github, policy, waits_task)?;
    let comments = github.comments_to_believe(policy, waits_task)?;
    let mut others = put_before(&comments, policy);
    if !others.remove(&first) {
        return fail(format!("you did not put #{first} before #{waits_task}. Nothing changed"));
    }
    let wait = waits(github, policy, labels, &issue)?;
    let mut body = format!("Order taken back: #{first}.");
    let supervisors = supervised.before(waits_task).contains(&first);
    let stays = supervisors || waited_without(&comments, policy).contains(&first);
    let kept = |one: &u64| *one != first || stays;
    let left: Vec<u64> = wait.as_ref().map(|wait| wait.by.iter().copied().filter(kept).collect()).unwrap_or_default();
    if let Some(wait) = wait.as_ref().filter(|_| !left.is_empty()) {
        let was = if wait.was.is_empty() { String::new() } else { format!(" Was: {}.", wait.was) };
        body.push_str(&format!("\nBlocked by {}.{was}", numbers(&left)));
        for one in &others {
            body.push_str(&format!("\nOrder: #{one} goes first."));
        }
    }
    github.post(&format!("/issues/{waits_task}/comments"), &json!({"body": body}))?;
    let Some(wait) = wait else { return Ok(format!("#{waits_task} waits for #{first} no more")) };
    if left.contains(&first) {
        let why = if supervisors { "by the supervisor's order" } else { "as it did without the order" };
        return Ok(format!("your order is taken back. #{waits_task} still waits for {}, {why}", numbers(&left)));
    }
    if !left.is_empty() {
        return Ok(format!("#{waits_task} waits for #{first} no more, and still for {}", numbers(&left)));
    }
    let back = if KEPT.contains(&wait.was.as_str()) { wait.was.as_str() } else { "needs-triage" };
    github.patch(&format!("/issues/{waits_task}"), &json!({"labels": labels.moved(&issue.label_names(), back)}))?;
    Ok(format!("#{waits_task} waits for #{first} no more, and is {back} again"))
}

/// The supervisor's order: the same wait and the same refusals as a person's [`order`], with no line that only a person
/// writes. What makes it an order is the record that the caller keeps: `keep` notes it before GitHub hears of it.
pub fn supervised_order(
    github: &impl Frees,
    policy: &Policy,
    labels: &Labels,
    waits_task: u64,
    first: u64,
    recorded: bool,
    keep: impl FnOnce(bool) -> Result<()>,
) -> Result<()> {
    if waits_task == first {
        return fail("a task cannot wait for itself. Nothing changed");
    }
    let issue = task(github, policy, waits_task)?;
    task(github, policy, first)?;
    let comments = github.comments_to_believe(policy, waits_task)?;
    if history(&comments, policy).iter().any(|one| one.first == first) {
        return fail(format!("the person decided on the order of #{waits_task} and #{first}, and their word holds. Nothing changed"));
    }
    if let Some(way) = way(github, policy, labels, first, waits_task, None)? {
        let circle = [waits_task].iter().chain(&way).map(|one| format!("#{one}")).collect::<Vec<_>>();
        return fail(format!("that makes a circle, so none of them would ever start: {}. Nothing changed", circle.join(" waits for ")));
    }
    let wait = waits(github, policy, labels, &issue)?;
    // The record and GitHub both have it. A record without its wait is what a cut left, and the rest is done now.
    if recorded && wait.as_ref().is_some_and(|wait| wait.by.contains(&first)) {
        return Ok(());
    }
    let was = wait.as_ref().map_or_else(|| state_of(labels, &issue), |wait| wait.was.clone());
    if was == "ready-for-human" {
        return fail(format!("#{waits_task} waits for the person's answer. Nothing changed"));
    }
    let mut by: BTreeSet<u64> = wait.map(|wait| wait.by.into_iter().collect()).unwrap_or_default();
    let waited = !by.insert(first);
    keep(waited)?;
    let was_line = if was.is_empty() { String::new() } else { format!(" Was: {was}.") };
    let body = format!("Blocked by {}.{was_line}", numbers(&by.iter().copied().collect::<Vec<_>>()));
    github.post(&format!("/issues/{waits_task}/comments"), &json!({"body": body}))?;
    github.patch(&format!("/issues/{waits_task}"), &json!({"labels": labels.moved(&issue.label_names(), "blocked")}))?;
    Ok(())
}

/// Take the wait of a supervisor's order away again, and no other. A wait that a person ordered stays.
pub fn lift_supervised(github: &impl Frees, policy: &Policy, labels: &Labels, order: &BySupervisor) -> Result<String> {
    let (waits_task, first) = (order.task, order.first);
    let done = format!("the order is taken back: #{waits_task} waits for #{first} no more");
    let issue: Issue = crate::Asks::get(github, &format!("/issues/{waits_task}"))?;
    if issue.state != "open" {
        return Ok(done);
    }
    let comments = github.comments_to_believe(policy, waits_task)?;
    let persons = put_before(&comments, policy);
    let Some(wait) = waits(github, policy, labels, &issue)? else { return Ok(done) };
    if order.waited || persons.contains(&first) || !wait.by.contains(&first) {
        return Ok(format!("the order is taken back. #{waits_task} still waits for {}", numbers(&wait.by)));
    }
    let left: Vec<u64> = wait.by.iter().copied().filter(|one| *one != first).collect();
    if !left.is_empty() {
        let was = if wait.was.is_empty() { String::new() } else { format!(" Was: {}.", wait.was) };
        let mut body = format!("Blocked by {}.{was}", numbers(&left));
        for one in &persons {
            body.push_str(&format!("\nOrder: #{one} goes first."));
        }
        github.post(&format!("/issues/{waits_task}/comments"), &json!({"body": body}))?;
        return Ok(format!("{done}, and still waits for {}", numbers(&left)));
    }
    let back = if KEPT.contains(&wait.was.as_str()) { wait.was.as_str() } else { "needs-triage" };
    github.post(&format!("/issues/{waits_task}/comments"), &json!({"body": format!("Order taken back: #{first}.")}))?;
    github.patch(&format!("/issues/{waits_task}"), &json!({"labels": labels.moved(&issue.label_names(), back)}))?;
    Ok(format!("{done}, and is {back} again"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_persons_comment_makes_a_line_of_the_list_and_each_order_counts_from_its_first_time() {
        let policy = crate::trust::sample();
        let comment = |login: &str, id: u64, kind: &str, at: u64, body: &str| -> Comment {
            let user = json!({"login": login, "id": id, "type": kind});
            serde_json::from_value(
                json!({"node_id": format!("C{at}"), "user": user, "body": body, "created_at": format!("2026-12-2{at}T00:00:00Z")}),
            )
            .expect("a comment")
        };
        let owner = policy.trust.owner().clone();
        let mine = |at, body: &str| comment(&owner.login, owner.id.unwrap_or_default(), "User", at, body);
        let all = [
            comment("mallory", 66, "User", 1, "Order: #9 goes first."),
            comment("app[bot]", 77, "Bot", 2, "Order: #8 goes first."),
            mine(3, "Blocked by #4.\nOrder: #4 goes first."),
            mine(4, "Order: #4 goes first.\nOrder: #3 goes first."),
            mine(5, "Order taken back: #4."),
        ];
        let lines: Vec<_> = history(&all, &policy).into_iter().map(|one| (one.first, one.at, one.back)).collect();
        let day = |at: u64| format!("2026-12-2{at}T00:00:00Z");
        assert_eq!(lines, [(4, day(3), Some(day(5))), (3, day(4), None)]);
    }
}
