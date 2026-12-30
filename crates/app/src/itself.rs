//! The screen Pulsar: the version, an update and the way back, and the health check. Each long one runs beside the server,
//! and the screen asks for what it said so far.
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::Scope;

use base::computer::Hear;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::Pulsar;

/// All that the screen can ask for. A request with another word, or with one key more, is refused.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "act", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Act {
    /// The coding agent updates its plugin, and no program is installed.
    LookForUpdate {},
    /// Install what the last look found.
    Update {},
    /// The version before takes its place again.
    GoBack {},
    Health {},
}

/// One item of the health check of a repository.
pub struct Item {
    pub repo: String,
    pub name: String,
    /// `good`, `note` or `wrong`.
    pub found: &'static str,
    /// What was found, or the repair.
    pub words: String,
    /// The word of a repair that pulsar can do alone.
    pub repair: Option<&'static str>,
}

/// The change of the version that runs, or the last one.
struct Work {
    act: Act,
    lines: Vec<String>,
    /// None while it runs, then whether it went well.
    ok: Option<bool>,
}

#[derive(Default)]
struct Health {
    running: bool,
    items: Vec<Value>,
}

#[derive(Clone, Default)]
pub(crate) struct Screen {
    work: Arc<Mutex<Option<Work>>>,
    health: Arc<Mutex<Option<Health>>>,
}

/// A thread that panicked left whole values: each is written in one step.
fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Screen {
    /// Whether something runs that the end of the app would cut off.
    pub(crate) fn busy(&self) -> bool {
        self.changes() || held(&self.health).as_ref().is_some_and(|health| health.running)
    }

    fn changes(&self) -> bool {
        held(&self.work).as_ref().is_some_and(|work| work.ok.is_none())
    }

    /// Start the act. One change of the version runs at a time, and one health check.
    pub(crate) fn act<'s>(&self, scope: &'s Scope<'s, '_>, pulsar: &'s dyn Pulsar, act: Act) -> Value {
        let refused = |why: &str| json!({"ok": false, "lines": [why]});
        // Only the server's one thread starts an act, so nothing starts between the look and the start.
        if act == (Act::Health {}) {
            if held(&self.health).as_ref().is_some_and(|health| health.running) {
                return refused("the health check runs already: wait for its end");
            }
            *held(&self.health) = Some(Health { running: true, items: Vec::new() });
            let slot = self.health.clone();
            scope.spawn(move || {
                pulsar.health(&mut |item| {
                    if let Some(health) = held(&slot).as_mut() {
                        health.items.push(json!({"repo": item.repo, "name": item.name, "found": item.found,
                                                 "words": item.words, "repair": item.repair}));
                    }
                });
                if let Some(health) = held(&slot).as_mut() {
                    health.running = false;
                }
            });
        } else {
            if self.changes() {
                return refused("another act on the version runs: wait for its end");
            }
            *held(&self.work) = Some(Work { act, lines: Vec::new(), ok: None });
            let slot = self.work.clone();
            scope.spawn(move || {
                let lines = slot.clone();
                let hear: Hear = Arc::new(move |line| {
                    if let Some(work) = held(&lines).as_mut() {
                        work.lines.push(line.to_string());
                    }
                });
                let done = pulsar.change_version(act, &hear);
                let ok = done.is_ok();
                if let Err(fault) = done {
                    hear(&fault.to_string());
                }
                if let Some(work) = held(&slot).as_mut() {
                    work.ok = Some(ok);
                }
            });
        }
        json!({"ok": true, "started": true})
    }

    /// What the screen shows: the versions, and what runs or ran last.
    pub(crate) fn view(&self, pulsar: &dyn Pulsar) -> Value {
        let title = |act| match act {
            Act::LookForUpdate {} => "Look for an update",
            Act::Update {} => "Update",
            Act::GoBack {} => "Go back",
            Act::Health {} => "Health check",
        };
        // What runs is read first: an act that ended is seen with the versions that it left.
        let work = held(&self.work).as_ref().map(|work| json!({"title": title(work.act), "lines": work.lines, "ok": work.ok}));
        let health = self.checked();
        let mut shown = pulsar.versions();
        shown["work"] = json!(work);
        shown["health"] = health;
        shown
    }

    /// What the health check found so far, null before the first one.
    pub(crate) fn checked(&self) -> Value {
        json!(held(&self.health).as_ref().map(|health| json!({"running": health.running, "items": health.items})))
    }
}
