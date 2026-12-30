//! Which chores go into the chores task of their milestone, and which stay alone. GitHub is a table in memory.
use std::cell::RefCell;

use base::{Result, Table};
use github::chores::collect;
use github::data::{Comment, Issue};
use github::labels::Labels;
use github::unblock::{Frees, Unread, Waiting, release};
use github::{Asks, Policy};
use guard::session::Goal;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const APP: &str = "pulsar-acme-demo[bot]";

#[derive(Default)]
struct Hub {
    issues: RefCell<Vec<Value>>,
    comments: Vec<(u64, Value)>,
    /// The `node_id` of each issue that a stranger changed.
    changed: Vec<String>,
}

fn user(login: &str) -> Value {
    let kind = if login == APP { "Bot" } else { "User" };
    json!({"login": login, "id": login.len(), "type": kind})
}

fn issue(number: u64, by: &str, labels: &[&str]) -> Value {
    json!({"number": number, "node_id": format!("I_{number}"), "title": format!("chore {number}"), "user": user(by), "state": "open",
           "labels": labels.iter().map(|name| json!({ "name": name })).collect::<Vec<_>>(), "assignees": [],
           "milestone": {"number": 1, "title": "First", "node_id": "M", "state": "open", "open_issues": 1},
           "body": format!("## Acceptance checks\n\n- check {number}")})
}

fn read<T: DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|error| base::Fault::new(error.to_string()))
}

impl Hub {
    fn of(issues: Vec<Value>) -> Hub {
        Hub { issues: RefCell::new(issues), ..Hub::default() }
    }

    fn find(&self, number: u64) -> Value {
        self.issues.borrow().iter().find(|one| one["number"] == number).cloned().expect("an issue")
    }

    fn open(&self, label: &str) -> Vec<Value> {
        let has = |one: &&Value| one["labels"].as_array().is_some_and(|all| all.iter().any(|one| one["name"] == label));
        self.issues.borrow().iter().filter(|one| one["state"] == "open").filter(has).cloned().collect()
    }

    fn run(&self, red: bool) -> Vec<(u64, u64)> {
        self.run_taking(red, |_| true)
    }

    fn run_taking(&self, red: bool, takes: impl Fn(&Issue) -> bool) -> Vec<(u64, u64)> {
        let policy = Policy::by_settings(self, &Table::new(), APP, 0).expect("a policy");
        let mut moved = Vec::new();
        let labels = Labels::noted(&Default::default());
        collect(self, &policy, &labels, red, takes, |chore, into| moved.push((chore, into))).expect("it looked");
        moved
    }
}

impl Asks for Hub {
    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        match path.strip_prefix("/issues/") {
            Some(number) => read(self.find(number.parse().expect("a number"))),
            None => read(json!({"owner": user("acme")})),
        }
    }

    fn all<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
        let found = if path.contains("labels=chores") { self.open("chores") } else { self.issues.borrow().clone() };
        found.into_iter().filter(|one| one["state"] == "open").map(read).collect()
    }

    fn all_under<T: DeserializeOwned>(&self, path: &str, _: &str) -> Result<Vec<T>> {
        self.all(path)
    }
}

impl guard::GitHub for Hub {
    fn get(&self, path: &str) -> std::result::Result<Value, String> {
        Err(format!("no answer to {path}"))
    }

    fn about(&self, _: &str, ids: &[&str]) -> std::result::Result<Value, String> {
        let mallory = json!({"login": "mallory", "__typename": "User", "databaseId": 666});
        let none = json!({"totalCount": 0, "filteredCount": 0, "nodes": []});
        let node = |id: &&str| {
            let by = self.changed.iter().any(|one| one == id).then_some(&mallory);
            json!({"id": id, "lastEditedAt": by.map(|_| "now"), "editor": by, "userContentEdits": none, "timelineItems": none})
        };
        Ok(json!({"data": {"nodes": ids.iter().map(node).collect::<Vec<_>>()}}))
    }
}

impl Frees for Hub {
    fn comments_to_believe(&self, _: &Policy, number: u64) -> Result<Vec<Comment>> {
        self.comments.iter().filter(|(on, _)| *on == number).map(|(_, one)| read(one.clone())).collect()
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value> {
        if path != "/issues" {
            return Ok(json!({}));
        }
        let mut made = issue(100 + self.issues.borrow().len() as u64, APP, &[]);
        made["title"] = body["title"].clone();
        made["body"] = body["body"].clone();
        made["labels"] = body["labels"].as_array().expect("labels").iter().map(|name| json!({ "name": name })).collect();
        self.issues.borrow_mut().push(made.clone());
        Ok(made)
    }

    fn patch(&self, path: &str, body: &Value) -> Result<Value> {
        let number: u64 = path.rsplit('/').next().and_then(|one| one.parse().ok()).expect("an issue");
        let mut issues = self.issues.borrow_mut();
        let found = issues.iter_mut().find(|one| one["number"] == number).expect("an issue");
        for (key, value) in body.as_object().expect("a body") {
            let labels = || value.as_array().expect("labels").iter().map(|name| json!({ "name": name })).collect();
            found[key] = if key == "labels" { labels() } else { value.clone() };
        }
        Ok(found.clone())
    }
}

/// #645: what `collect` writes is what the claim and the look at the queue take, with a closed finish line.
#[test]
fn what_collect_writes_is_taken_part_by_part() {
    let text = |number: u64| {
        let proves = "Proves: the list is sorted fast";
        format!("## Acceptance checks\r\n\r\n## #{number}: a heading of its own\r\n\r\n{proves}\r\n")
    };
    let chores: Vec<Value> = [5, 6, 7]
        .map(|number| {
            let mut one = issue(number, APP, &["chore"]);
            one["body"] = json!(text(number));
            one
        })
        .into();
    for count in [1, 3] {
        let hub = Hub::of(chores[..count].to_vec());
        assert_eq!(hub.run(false).len(), count);
        let task = hub.open("chores").remove(0);
        let goal = Goal { title: "First", kind: "User", login: "acme", description: "## Done when\n- the list is sorted fast" };
        let policy = Policy::by_settings(&hub, &Table::new(), APP, 0).expect("a policy");
        let part = |number: u64| Ok(hub.find(number));
        let body = task["body"].as_str().expect("a text");
        assert_eq!(goal.lacks(body, true, &Default::default(), &policy.trust, part), Ok(None), "{count} parts");
    }
}

#[test]
fn the_first_chore_makes_the_chores_task_and_the_second_joins_it() {
    let hub = Hub::of(vec![issue(5, APP, &["chore"])]);
    assert_eq!(hub.run(false), [(5, 101)]);
    let task = hub.find(101);
    assert_eq!(task["title"], "Chores: First");
    assert_eq!(hub.open("ready-for-agent").len(), 1);
    assert_eq!(hub.find(5)["state"], "closed");
    hub.issues.borrow_mut().push(issue(7, "acme", &["chore", "ready-for-agent"]));
    assert_eq!(hub.run(false), [(7, 101)]);
    let body = hub.find(101)["body"].as_str().expect("a text").to_string();
    assert!(body.contains("## #5: chore 5") && body.contains("- check 7"), "{body}");
    assert_eq!(hub.open("chores").len(), 1);
}

#[test]
fn what_stays_alone() {
    for labels in
        [&["chore", "Prio:CRITICAL"][..], &["chore", "Prio:HIGH"], &["chore", "in-progress"], &["chore", "blocked"], &["ready-for-agent"]]
    {
        let hub = Hub::of(vec![issue(5, APP, labels)]);
        assert_eq!(hub.run(false), [], "{labels:?}");
        assert_eq!(hub.find(5)["state"], "open");
    }
    // With a red target branch any chore can be its repair.
    assert_eq!(Hub::of(vec![issue(5, APP, &["chore"])]).run(true), []);
    // Another task waits for it.
    let mut hub = Hub::of(vec![issue(5, APP, &["chore"]), issue(7, APP, &["blocked"])]);
    hub.comments.push((7, json!({"node_id": "C", "body": "Blocked by #5.", "user": user(APP)})));
    assert_eq!(hub.run(false), []);
}

#[test]
fn a_chore_that_its_milestone_does_not_take_stays_a_task_of_its_own() {
    let hub = Hub::of(vec![issue(5, APP, &["chore"]), issue(7, "acme", &["chore", "ready-for-agent"])]);
    let left = [hub.find(5), hub.find(7)];
    assert_eq!(hub.run_taking(false, |_| false), []);
    assert_eq!([hub.find(5), hub.find(7)], left);
    assert!(hub.open("chores").is_empty());
    // One that it takes moves, and the other one stays beside it.
    assert_eq!(hub.run_taking(false, |chore| chore.number == 7), [(7, 102)]);
    assert_eq!(hub.find(5), left[0]);
    assert!(!hub.find(102)["body"].as_str().expect("a text").contains("## #5"));
}

#[test]
fn a_stranger_brings_nothing_into_the_queue() {
    let hub = Hub::of(vec![issue(5, "mallory", &["chore"])]);
    assert_eq!(hub.run(false), []);
    let mut hub = Hub::of(vec![issue(5, "acme", &["chore"])]);
    hub.changed.push("I_5".into());
    assert_eq!(hub.run(false), []);
    // A stranger wrote in the chores task: nothing is added to it, and no second one is made.
    let mut hub = Hub::of(vec![issue(5, APP, &["chore"]), issue(9, APP, &["chores", "ready-for-agent"])]);
    hub.changed.push("I_9".into());
    assert_eq!(hub.run(false), []);
    assert_eq!(hub.open("chores").len(), 1);
    // A chores task that a stranger opened is none: the agents make their own.
    let hub = Hub::of(vec![issue(5, APP, &["chore"]), issue(9, "mallory", &["chores", "ready-for-agent"])]);
    assert_eq!(hub.run(false), [(5, 102)]);
}

#[test]
fn a_task_that_was_blocked_before_this_change_is_freed_as_ever() {
    let mut closed = issue(3, APP, &[]);
    closed["state"] = json!("closed");
    let mut hub = Hub::of(vec![closed, issue(7, APP, &["blocked"])]);
    hub.comments.push((7, json!({"node_id": "C", "body": "Blocked by #3. Was: ready-for-agent.", "user": user(APP)})));
    let policy = Policy::by_settings(&hub, &Table::new(), APP, 0).expect("a policy");
    let mut freed = Vec::new();
    release(&hub, &policy, &Labels::noted(&Default::default()), &Waiting::All, |number, back, _| freed.push((number, back.to_string())))
        .expect("it looked");
    assert_eq!(freed, [(7, "ready-for-agent".to_string())]);
}

/// `pulsar unblock` leaves a task whose take-back waits, also with an older blocker that is closed.
#[test]
fn an_old_blocker_does_not_free_a_task_whose_take_back_waits() {
    let mut closed = issue(3, APP, &[]);
    closed["state"] = json!("closed");
    let mut hub = Hub::of(vec![closed, issue(7, APP, &["blocked"])]);
    let said = |by: &str, body: &str| (7, json!({"node_id": "C", "body": body, "user": user(by)}));
    hub.comments =
        vec![said(APP, "Blocked by #3. Was: ready-for-agent."), said("acme", &format!("Take back #9.\n\n{}", github::takeback::HOLDS))];
    let policy = Policy::by_settings(&hub, &Table::new(), APP, 0).expect("a policy");
    let mut freed = Vec::new();
    let labels = Labels::noted(&Default::default());
    let unread = release(&hub, &policy, &labels, &Waiting::All, |number, _, _| freed.push(number)).expect("it looked");
    assert_eq!((freed, unread), (vec![], vec![]));
}

/// A stranger closes their own issue whenever they like.
#[test]
fn a_task_is_not_freed_by_a_stranger_who_closes_their_issue() {
    for (opened, closed_by, freed_is) in [
        ("mallory", Some("mallory"), false),
        ("mallory", None, false),
        ("mallory", Some("acme"), true),
        ("mallory", Some(APP), true),
        ("acme", None, true),
    ] {
        let mut blocker = issue(3, opened, &[]);
        blocker["state"] = json!("closed");
        blocker["closed_by"] = closed_by.map_or(Value::Null, user);
        let mut hub = Hub::of(vec![blocker, issue(7, APP, &["blocked"])]);
        hub.comments.push((7, json!({"node_id": "C", "body": "Blocked by #3. Was: ready-for-agent.", "user": user(APP)})));
        let policy = Policy::by_settings(&hub, &Table::new(), APP, 0).expect("a policy");
        let mut freed = Vec::new();
        let labels = Labels::noted(&Default::default());
        let unread = release(&hub, &policy, &labels, &Waiting::All, |number, _, _| freed.push(number)).expect("it looked");
        assert_eq!(freed == [7], freed_is, "{opened} {closed_by:?}");
        assert_eq!(unread == [(7, Unread::Stranger)], !freed_is, "{opened} {closed_by:?}");
    }
}

#[test]
fn a_release_answers_with_each_blocked_issue_whose_blocker_it_cannot_read() {
    let mut closed = issue(3, APP, &[]);
    closed["state"] = json!("closed");
    let mut issues = vec![closed, issue(4, APP, &[])];
    issues.extend((5..=11).map(|number| issue(number, APP, &["blocked"])));
    let mut hub = Hub::of(issues);
    let said = |on: u64, by: &str, body: &str| (on, json!({"node_id": "C", "body": body, "user": user(by)}));
    let freed_once = "Unblocked: #3 closed.";
    hub.comments = vec![
        said(5, "acme", "- **Blocked by:** #3"),
        said(6, APP, "Blocked by #3."),
        said(6, APP, freed_once),
        said(7, APP, "Blocked by #4."),
        said(8, APP, "Blocked by job ab12. Was: in-progress."),
        said(9, APP, "Blocked by #3."),
        said(10, "mallory", "Blocked by #3."),
        said(11, APP, "Blocked by #3."),
    ];
    hub.changed.push("I_9".into());
    let policy = Policy::by_settings(&hub, &Table::new(), APP, 0).expect("a policy");
    let ended = std::collections::BTreeSet::from([3]);
    for waiting in [Waiting::For(&ended), Waiting::All] {
        let mut freed = Vec::new();
        let unread = release(&hub, &policy, &Labels::noted(&Default::default()), &waiting, |number, _, _| freed.push(number));
        let unread = unread.expect("it looked");
        let wanted = [(5, Unread::NoLine), (6, Unread::HeldAgain), (9, Unread::Changed), (10, Unread::NoLine)];
        // The first round freed #11, so the second names the same ones and frees nothing.
        assert_eq!(unread, wanted);
        assert_eq!(freed, if matches!(waiting, Waiting::All) { vec![] } else { vec![11] });
    }
}
