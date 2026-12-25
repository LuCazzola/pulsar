//! The line of a task: a label on its issue, the mark, says whose agents take it.
use std::collections::BTreeSet;

use base::lines;
use base::repository::Clone as Cached;
use base::{Computer, Result, Routine, fail, routines};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::Gh;
use crate::data::Label;
use crate::gh::quoted;

/// The states in which no agent works on a task, so that a person can move it.
const QUEUED: [&str; 4] = ["ready-for-agent", "changes-requested", "blocked", "ready-for-human"];

/// The marks of the lines of these constellations. A line leaves a task with the mark of another one alone.
pub fn marks<'a>(all: impl IntoIterator<Item = &'a Routine>) -> BTreeSet<String> {
    all.into_iter().flat_map(Routine::lines).map(|line| line.mark).filter(|mark| !mark.is_empty()).collect()
}

/// A person puts a task on the line with this mark. None: on the one that takes every other task.
pub fn move_task(computer: &Computer, gh: &Gh, clone: &Cached, number: u64, mark: Option<&str>) -> Result<()> {
    #[derive(Deserialize)]
    struct Task {
        state: String,
        labels: Vec<Label>,
        pull_request: Option<Value>,
    }
    let known = marks(&routines::of(computer, &clone.repo));
    if let Some(mark) = mark.filter(|mark| !known.contains(*mark)) {
        return fail(format!("no constellation here takes tasks with the label {mark}"));
    }
    let (task, labels): (Task, _) =
        (gh.get(&format!("/issues/{number}"))?, lines::labels(clone.text(".skills/azimuth/azimuth.toml")?.as_deref()));
    let has = |name: &str| task.labels.iter().any(|label| label.name == name);
    if task.state != "open" || task.pull_request.is_some() || !QUEUED.iter().any(|state| labels.get(*state).is_some_and(|label| has(label)))
    {
        return fail(format!("an agent works on #{number} now, or it is no open task: it stays on its line"));
    }
    // One label at a time: a list of all of them would take away one that somebody adds now. The new mark comes first, so that the
    // task is never without one.
    if let Some(mark) = mark.filter(|mark| !has(mark)) {
        if !gh.all::<Label>("/labels")?.iter().any(|label| label.name == mark) {
            gh.post("/labels", &json!({"name": mark, "color": "1d76db", "description": "pulsar: an open question"}))?;
        }
        gh.post(&format!("/issues/{number}/labels"), &json!({"labels": [mark]}))?;
    }
    for old in known.iter().filter(|old| has(old) && Some(old.as_str()) != mark) {
        gh.delete(&format!("/issues/{number}/labels/{}", quoted(old)))?;
    }
    Ok(())
}
