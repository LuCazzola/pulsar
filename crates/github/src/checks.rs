//! What the checks on GitHub say of the branches that collect the work and of the open changes of the agents, as a part of
//! [`crate::board`]. One list of the newest runs of the CI answers for all of them.
//!
//! A run of a fork, one that a stranger started and one that an issue or a comment started count for nothing. A branch or a
//! change with no finished run in the list is not known, and never green.
use std::collections::BTreeMap;

use base::Result;
use base::repository::COLLECT;
use base::routines::Routine;
use base::text::plain_line;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::data::{self, Run};
use crate::reading::is_own;
use crate::{Asks, Policy};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum State {
    #[serde(rename = "red")]
    Red,
    #[serde(rename = "green")]
    Green,
    #[serde(rename = "not known")]
    NotKnown,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Check {
    /// A branch, or an open change as `#12`.
    pub on: String,
    pub state: State,
    /// The files of the workflows that failed.
    pub failed: Vec<String>,
}

/// The branches where the constellations of a repository collect their work.
pub fn targets(routines: &[Routine]) -> Vec<String> {
    let each = routines.iter().filter(|routine| routine.constellation().is_some()).map(|routine| routine.text("target"));
    let mut targets: Vec<String> = each.map(|target| if target.is_empty() { COLLECT } else { target }.into()).collect();
    if targets.is_empty() {
        targets.push(COLLECT.into());
    }
    targets.sort();
    targets.dedup();
    targets
}

/// The newest runs of the CI that count.
pub(crate) fn newest(github: &impl Asks, policy: &Policy) -> Result<Vec<Run>> {
    #[derive(Deserialize)]
    struct Runs {
        workflow_runs: Vec<Value>,
    }
    let found: Runs = github.get("/actions/runs?per_page=100")?;
    let mut runs = Vec::new();
    for run in found.workflow_runs {
        let run: Run = data::read(run, "/actions/runs")?;
        if is_own(&run, policy) {
            runs.push(run);
        }
    }
    runs.sort_by(|one, other| (&other.created_at, other.id).cmp(&(&one.created_at, one.id)));
    Ok(runs)
}

/// What these runs say, the newest first. Of each workflow and event the newest that finished counts: a `push` run and a
/// `pull_request` run of one file test different code, so neither hides the other. A run that was skipped says nothing,
/// and one that was cancelled only that it has no result of its own.
pub(crate) fn check<'a>(on: String, runs: impl Iterator<Item = &'a Run>) -> Check {
    let mut workflows = BTreeMap::<(String, &str), Option<bool>>::new();
    for run in runs {
        let file = run.path.rsplit('/').next().unwrap_or("").split('@').next().unwrap_or("");
        let passed = match run.conclusion.as_deref() {
            Some("skipped") => continue,
            None | Some("cancelled" | "stale") => None,
            Some(conclusion) => Some(["success", "neutral"].contains(&conclusion)),
        };
        let result = workflows.entry((plain_line(file), run.event.as_str())).or_default();
        *result = result.or(passed);
    }
    let mut failed: Vec<String> =
        workflows.iter().filter(|(_, passed)| **passed == Some(false)).map(|((file, _), _)| file.clone()).collect();
    failed.dedup();
    let state = if !failed.is_empty() {
        State::Red
    } else if !workflows.is_empty() && workflows.values().all(|passed| *passed == Some(true)) {
        State::Green
    } else {
        State::NotKnown
    };
    Check { on, state, failed }
}

impl Check {
    /// One line, as `pulsar board` shows it.
    pub fn line(&self) -> String {
        match self.state {
            State::Red => format!("  {}: red ({})", self.on, self.failed.join(", ")),
            State::Green => format!("  {}: green", self.on),
            State::NotKnown => format!("  {}: not known", self.on),
        }
    }
}
