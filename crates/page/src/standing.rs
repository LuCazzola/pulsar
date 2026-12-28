//! What a person told the squads, for the page's one list: each line of `pulsar tell` and each order of two tasks, those that
//! hold and those that ended of late. A line of `tell` is in this computer's own book. An order is in the comments on GitHub,
//! and only a person's comment counts.
use std::collections::{BTreeMap, BTreeSet};

use base::told::{self, ENDED_SHOWN};
use base::{Computer, Result, trouble};
use github::data::{Issue, Pull};
use github::order::{history, tasks_of};
use github::trust::Whose;
use github::unblock::Frees;
use github::{Gh, Policy};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::times::{iso, iso_or_empty, moment};

/// What the last look found on GitHub, so that the next one reads the changed issues only.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Standing {
    orders: Vec<Order>,
    /// The time of the last change of each issue whose comments were read.
    seen: BTreeMap<u64, String>,
    /// The merged changes of the agents, for the tasks that the list names.
    changes: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Order {
    /// The task that waits.
    task: u64,
    first: u64,
    by: String,
    at: String,
    /// When the person took it back.
    back: Option<String>,
    /// When one of the two was closed, so that the order ended by itself.
    closed: Option<String>,
}

impl Order {
    fn end(&self) -> Option<(&str, &'static str)> {
        match (&self.back, &self.closed) {
            (Some(back), _) => Some((back, "back")),
            (None, Some(closed)) => Some((closed, "closed")),
            (None, None) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Change {
    number: u64,
    url: String,
    when: String,
    tasks: BTreeSet<u64>,
}

/// An issue that is not in the list of the open ones.
#[derive(Deserialize)]
struct Gone {
    state: String,
    closed_at: Option<String>,
}

fn is_old(when: &str, now: Timestamp) -> bool {
    moment(when).is_none_or(|then| now.duration_since(then).as_secs() >= ENDED_SHOWN)
}

/// Say of each order whether one of its tasks is closed. `closed_at` asks about an issue that is not open. An order whose task
/// is closed and that ended long ago is forgotten.
fn close(orders: &mut Vec<Order>, open: &BTreeSet<u64>, mut closed_at: impl FnMut(u64) -> Option<String>, now: Timestamp) {
    for one in orders.iter_mut() {
        let gone = [one.task, one.first].into_iter().find(|number| !open.contains(number));
        match gone {
            None => one.closed = None,
            Some(number) if one.back.is_none() && one.closed.is_none() => one.closed = closed_at(number),
            Some(_) => {}
        }
    }
    orders.retain(|one| open.contains(&one.task) || one.end().is_none_or(|(when, _)| !is_old(when, now)));
}

/// Look at GitHub. `open` are the open issues and `closed` the pull requests that closed of late. What cannot be read stays as
/// the last look had it.
pub(crate) fn read(
    computer: &Computer,
    repo: &str,
    gh: &Gh,
    policy: &Policy,
    open: &[Issue],
    closed: &[Pull],
    before: Standing,
) -> Result<Standing> {
    let mut orders = Vec::new();
    let mut seen = BTreeMap::new();
    let numbers: BTreeSet<u64> = open.iter().map(|issue| issue.number).collect();
    let talked = open.iter().filter(|issue| issue.comments != Some(0) && policy.trusts(issue.user.as_ref()));
    let mut read = BTreeSet::new();
    for issue in talked {
        let changed = issue.updated_at.clone().unwrap_or_default();
        if before.seen.get(&issue.number) == Some(&changed) {
            seen.insert(issue.number, changed);
            continue;
        }
        let Ok(comments) = gh.comments_to_believe(policy, issue.number) else { continue };
        read.insert(issue.number);
        seen.insert(issue.number, changed);
        for one in history(&comments, policy) {
            let was = before.orders.iter().find(|old| old.task == issue.number && old.first == one.first && old.at == one.at);
            let closed = was.and_then(|old| old.closed.clone());
            orders.push(Order { task: issue.number, first: one.first, by: one.by, at: one.at, back: one.back, closed });
        }
    }
    orders.extend(before.orders.into_iter().filter(|old| !read.contains(&old.task)));
    let closed_at = |number: u64| {
        let issue: Gone = gh.get(&format!("/issues/{number}")).ok()?;
        (issue.state == "closed").then(|| issue.closed_at.unwrap_or_default())
    };
    close(&mut orders, &numbers, closed_at, Timestamp::now());

    // A text of `tell` ends with its task, also where no session looked since. A book that cannot be read holds back only
    // itself: [`shown`] fails then, and the state says why.
    let told = told::all(computer, repo).ok();
    let mut unended = String::new();
    if let Some(told) = &told {
        let holds = told.iter().filter(|one| one.ended.is_none() && !numbers.contains(&one.task));
        let ended: Vec<u64> = holds.map(|one| one.task).filter(|task| closed_at(*task).is_some()).collect();
        if let Err(fault) = told::close(computer, repo, &ended) {
            unended = format!("Pulsar cannot end the texts of closed tasks. {}", fault.first_line());
        }
    }
    trouble::note(computer, repo, "told-end", &unended, Some(1))?;

    let named: Option<BTreeSet<u64>> = told.map(|told| told.iter().map(|one| one.task).collect());
    let mut changes: Vec<Change> = before.changes;
    for pull in closed.iter().filter(|pull| policy.whose(pull) == Whose::Agent) {
        let Some(when) = pull.merged_at.as_deref().and_then(iso) else { continue };
        if !changes.iter().any(|one| one.number == pull.number) {
            changes.push(Change { number: pull.number, url: pull.html_url.clone(), when, tasks: tasks_of(pull) });
        }
    }
    changes.retain(|one| named.as_ref().is_none_or(|named| !one.tasks.is_disjoint(named)));
    Ok(Standing { orders, seen, changes })
}

/// The lines as the page has them: those that hold, the newest first, and then those that ended of late.
pub(crate) fn shown(computer: &Computer, repo: &str, standing: &Standing) -> Result<Vec<Value>> {
    let now = Timestamp::now();
    let time = |second: i64| Timestamp::from_second(second).map(|then| then.to_string()).unwrap_or_default();
    // The time of its end, or of its start while it holds, and the line.
    let mut lines: Vec<(bool, String, Value)> = Vec::new();
    for one in told::all(computer, repo)? {
        let merged = standing
            .changes
            .iter()
            .filter(|change| change.tasks.contains(&one.task) && moment(&change.when).is_some_and(|then| then.as_second() >= one.at));
        let merged: Vec<Value> = merged.filter(|_| one.heard).map(|change| json!({"number": change.number, "url": change.url})).collect();
        let at = if one.at > 0 { time(one.at) } else { String::new() };
        let end = one.ended.map(|ended| (time(ended.at), ended.how.word()));
        let key = end.as_ref().map_or_else(|| at.clone(), |(when, _)| when.clone());
        let end = end.map(|(when, how)| json!({"when": when, "how": how}));
        let line = json!({
            "id": one.id, "kind": "tell", "by": "", "when": at, "squad": one.squad, "task": one.task, "text": one.text,
            "heard": one.heard, "merged": merged, "end": end,
        });
        lines.push((one.ended.is_none(), key, line));
    }
    for one in &standing.orders {
        let end = one.end().filter(|(when, _)| !is_old(when, now));
        if one.end().is_some() && end.is_none() {
            continue;
        }
        let at = iso_or_empty(&one.at);
        let key = end.map_or_else(|| at.clone(), |(when, _)| iso_or_empty(when));
        let line = json!({
            "id": format!("o{}-{}", one.task, one.first), "kind": "order", "by": one.by, "when": at, "squad": "", "task": one.task,
            "text": format!("#{} waits for #{}", one.task, one.first), "heard": false, "merged": [],
            "end": end.map(|(when, how)| json!({"when": iso_or_empty(when), "how": how})),
        });
        // A later order of the same two tasks takes the place of one that ended.
        lines.retain(|(_, _, old)| old["id"] != line["id"]);
        lines.push((end.is_none(), key, line));
    }
    lines.sort_by(|one, other| (other.0, &other.1).cmp(&(one.0, &one.1)));
    Ok(lines.into_iter().map(|(_, _, line)| line).collect())
}

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;

    use super::*;

    fn order(task: u64, first: u64, at: &str, back: Option<String>) -> Order {
        Order { task, first, by: "own".into(), at: at.into(), back, closed: None }
    }

    #[test]
    fn an_order_ends_when_one_of_its_tasks_closes_and_an_old_end_is_forgotten() {
        let now: Timestamp = "2026-12-20T00:00:00Z".parse().expect("a time");
        let day = |day: u64| format!("2026-12-{day:02}T00:00:00Z");
        let mut orders =
            vec![order(5, 4, &day(1), None), order(5, 3, &day(1), Some(day(2))), order(6, 4, &day(1), None), order(7, 2, &day(1), None)];
        let closed = |number: u64| Some(day(if number == 7 { 1 } else { 19 }));
        close(&mut orders, &BTreeSet::from([5, 3, 6]), closed, now);
        let ends: Vec<_> = orders.iter().map(|one| (one.task, one.first, one.end().map(|(_, how)| how))).collect();
        // #7 is closed, and its order ended long ago.
        assert_eq!(ends, [(5, 4, Some("closed")), (5, 3, Some("back")), (6, 4, Some("closed"))]);
        close(&mut orders, &BTreeSet::from([5, 3, 6, 4]), closed, now);
        assert_eq!(orders[0].end(), None, "a first task that is opened again holds again");
    }

    #[test]
    fn the_list_has_what_holds_first_and_names_the_merged_changes_of_a_heard_text() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let computer = Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, vec![]);
        told::add(&computer, "demo", "dev-squad", 7, "use the old name").expect("a text");
        told::add(&computer, "demo", "dev-squad", 8, "look at the log").expect("a text");
        told::hear(&computer, "demo", "dev-squad", "one", false).expect("heard");
        told::take_back(&computer, "demo", "t2").expect("taken back");
        let change = |number, when: &str, task| Change { number, url: String::new(), when: when.into(), tasks: BTreeSet::from([task]) };
        let standing = Standing {
            orders: vec![
                order(5, 4, "2026-01-01T00:00:00Z", None),
                order(5, 3, "2026-01-01T00:00:00Z", Some("2026-01-02T00:00:00Z".into())),
            ],
            seen: BTreeMap::new(),
            changes: vec![
                change(30, "2099-01-01T00:00:00Z", 7),
                change(29, "2020-01-01T00:00:00Z", 7),
                change(31, "2099-01-01T00:00:00Z", 9),
            ],
        };
        let lines = shown(&computer, "demo", &standing).expect("the list");
        let told: Vec<_> = lines.iter().map(|one| (one["id"].as_str().unwrap_or(""), one["end"]["how"].as_str().unwrap_or(""))).collect();
        assert_eq!(told, [("t1", ""), ("o5-4", ""), ("t2", "back")]);
        assert_eq!(lines[0]["merged"], json!([{"number": 30, "url": ""}]));
        assert_eq!(lines[1]["text"], "#5 waits for #4");
    }

    #[test]
    fn signs_that_cannot_be_seen_do_not_reach_the_list() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let computer = Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, vec![]);
        // A turn of the reading direction, and a space of no width.
        told::add(&computer, "demo", "dev-squad", 7, "keep\u{202e}the\u{200b}name").expect("a text");
        let lines = shown(&computer, "demo", &Standing::default()).expect("the list");
        let text = lines[0]["text"].as_str().expect("the text");
        assert!(text.starts_with("keep") && text.ends_with("name"), "{text:?}");
        assert!(!text.contains(['\u{202e}', '\u{200b}']), "{text:?}");
    }
}
