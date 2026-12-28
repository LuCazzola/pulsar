//! The person's order and the supervisor's on the same two tasks. GitHub is a table in memory that keeps what is written.
use std::cell::{Cell, RefCell};

use base::supervisor::{Acted, Ordered};
use base::{Result, Table};
use github::data::Comment;
use github::labels::Labels;
use github::order::{lift_supervised, may_order, order, supervised_order};
use github::unblock::Frees;
use github::{Asks, Policy};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const APP: &str = "pulsar-acme-demo[bot]";

#[derive(Default)]
struct Hub {
    issues: RefCell<Vec<Value>>,
    comments: RefCell<Vec<(u64, Value)>>,
    /// Who writes the next comments: the person, or else the agents.
    person: Cell<bool>,
}

fn user(login: &str) -> Value {
    let kind = if login == APP { "Bot" } else { "User" };
    json!({"login": login, "id": login.len(), "type": kind})
}

fn read<T: DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|error| base::Fault::new(error.to_string()))
}

impl Hub {
    fn of(numbers: &[u64]) -> Hub {
        let issue = |number: &u64| {
            json!({"number": number, "node_id": format!("I_{number}"), "title": "a task", "user": user(APP), "state": "open",
                   "labels": [{"name": "ready-for-agent"}], "assignees": [], "milestone": null, "body": ""})
        };
        Hub { issues: RefCell::new(numbers.iter().map(issue).collect()), ..Hub::default() }
    }

    fn find(&self, number: u64) -> Value {
        self.issues.borrow().iter().find(|one| one["number"] == number).cloned().expect("an issue")
    }

    fn label(&self, number: u64) -> String {
        self.find(number)["labels"][0]["name"].as_str().expect("a label").into()
    }
}

impl Asks for Hub {
    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        match path.strip_prefix("/issues/") {
            Some(number) => read(self.find(number.parse().expect("a number"))),
            None => read(json!({"owner": user("acme")})),
        }
    }

    fn all<T: DeserializeOwned>(&self, _: &str) -> Result<Vec<T>> {
        Ok(Vec::new())
    }

    fn all_under<T: DeserializeOwned>(&self, path: &str, _: &str) -> Result<Vec<T>> {
        self.all(path)
    }
}

impl guard::GitHub for Hub {
    fn get(&self, path: &str) -> std::result::Result<Value, String> {
        Err(format!("no answer to {path}"))
    }

    fn about(&self, _: &str, _: &[&str]) -> std::result::Result<Value, String> {
        Ok(json!({"data": {"nodes": []}}))
    }
}

impl Frees for Hub {
    fn comments_to_believe(&self, _: &Policy, number: u64) -> Result<Vec<Comment>> {
        self.comments.borrow().iter().filter(|(on, _)| *on == number).map(|(_, one)| read(one.clone())).collect()
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value> {
        let number = path.split('/').nth(2).and_then(|one| one.parse().ok()).expect("an issue");
        let at = self.comments.borrow().len();
        let by = user(if self.person.get() { "acme" } else { APP });
        let comment =
            json!({"node_id": format!("C{at}"), "user": by, "body": body["body"], "created_at": format!("2026-12-22T01:{at:02}:00Z")});
        self.comments.borrow_mut().push((number, comment));
        Ok(json!({}))
    }

    fn patch(&self, path: &str, body: &Value) -> Result<Value> {
        let number: u64 = path.rsplit('/').next().and_then(|one| one.parse().ok()).expect("an issue");
        let mut issues = self.issues.borrow_mut();
        let found = issues.iter_mut().find(|one| one["number"] == number).expect("an issue");
        found["labels"] = body["labels"].as_array().expect("labels").iter().map(|name| json!({ "name": name })).collect();
        Ok(found.clone())
    }
}

/// The person orders the two the other way round: their order stands once the supervisor's is taken back, and the check
/// before that says so without a change.
#[test]
fn the_persons_reverse_order_passes_and_a_refusal_is_found_before_anything_changes() {
    let hub = Hub::of(&[4, 5]);
    let policy = Policy::by_settings(&hub, &Table::new(), APP, 0).expect("a policy");
    let labels = Labels::noted(&Default::default());
    let theirs = Ordered { task: 5, first: 4, ..Ordered::default() };
    supervised_order(&hub, &policy, &labels, 5, 4, false, |_| Ok(())).expect("ordered");
    let held = Acted { orders: vec![theirs.clone()], starts: Vec::new() };

    let written = hub.comments.borrow().len();
    may_order(&hub, &policy, &labels, 4, 5, &held).expect("it would pass without the supervisor's wait");
    assert_eq!((hub.comments.borrow().len(), hub.label(5).as_str()), (written, "blocked"));
    assert!(order(&hub, &policy, &labels, 4, 5, &held).is_err(), "it is a circle while that wait stands");

    lift_supervised(&hub, &policy, &labels, &theirs).expect("lifted");
    hub.person.set(true);
    order(&hub, &policy, &labels, 4, 5, &Acted::default()).expect("the person's order");
    assert_eq!((hub.label(4).as_str(), hub.label(5).as_str()), ("blocked", "ready-for-agent"));
}
