//! What a planner hears before it cuts tasks: how large the last ones were, how many wait, and how many squads work. All of it
//! is numbers, so that no title or text of anybody comes into the prompt this way.
use std::collections::{BTreeMap, BTreeSet};

use base::lines;
use base::repository::Clone;
use base::routines;
use base::runs;
use base::text::pattern;
use base::{Computer, Fault, Result, Routine};
use github::data::{Issue, Pull};
use github::{Gh, Policy};
use jiff::civil::DateTime;
use serde_json::Value;

/// How many finished tasks it looks back at.
const LAST: usize = 10;

/// `others`: the other agents that work now, on any computer.
pub(crate) fn of<E>(computer: &Computer, clone: &Clone, routine: &Routine, others: std::result::Result<usize, E>) -> String {
    let squads = others.ok().map(|others| others + 1);
    let gh = Gh::at(&clone.folder);
    let asked = || -> Result<String> {
        let policy = Policy::accepted(computer, &gh, clone)?;
        let last = sizes(&gh, &policy, &minutes(computer, routine.repo()))?;
        let ready = ready(clone, &gh, &policy)?;
        Ok(said(&last, &ready, squads))
    };
    asked()
        .unwrap_or_else(|_| "GitHub did not say how large the last tasks were or how many wait: cut by what you see in the issues.".into())
}

/// The task of a work branch of the agents, such as `agents/pulsar/max/issue-7`.
fn task_of(branch: &str) -> Option<u64> {
    let found = pattern(r"^agents/pulsar/[^/]+/issue-([0-9]+)$").captures(branch)?;
    found[1].parse().ok()
}

/// The minutes of the sessions of this computer on each task. A session with several tasks gives each the same part.
fn minutes(computer: &Computer, repo: &str) -> BTreeMap<u64, f64> {
    let mut all = BTreeMap::new();
    let folders = routines::of(computer, repo).into_iter().flat_map(|one| runs::of(computer, one.id()));
    for record in folders.filter_map(|folder| runs::record(&folder).ok().flatten()) {
        let tasks: Vec<u64> =
            record.table().get("tasks").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64).collect();
        let time = |key: &str| record.text(key).parse::<DateTime>().ok();
        let Some((from, to)) = time("started").zip(time("ended")) else { continue };
        let Ok(span) = to.duration_since(from).try_into() else { continue };
        let span: std::time::Duration = span;
        for task in &tasks {
            *all.entry(*task).or_default() += span.as_secs_f64() / 60.0 / tasks.len() as f64;
        }
    }
    all
}

/// One line for each of the last merged tasks, the newest first.
fn sizes(gh: &Gh, policy: &Policy, minutes: &BTreeMap<u64, f64>) -> Result<Vec<String>> {
    let mut pulls: Vec<Pull> = gh.get("/pulls?state=closed&sort=updated&direction=desc&per_page=100")?;
    pulls.retain(|pull| pull.merged_at.is_some() && policy.trusts(pull.user.as_ref()));
    pulls.sort_by(|one, other| other.merged_at.cmp(&one.merged_at));
    let mut seen = BTreeSet::new();
    let tasks = pulls.iter().filter_map(|pull| Some((pull.number, task_of(&pull.head.branch)?)));
    tasks
        .filter(|(_, task)| seen.insert(*task))
        .take(LAST)
        .map(|(pull, task)| {
            let found: Value = gh.get(&format!("/pulls/{pull}"))?;
            let changed = found["additions"].as_u64().zip(found["deletions"].as_u64());
            let (added, gone) = changed.ok_or_else(|| Fault::new("GitHub did not say the changed lines"))?;
            let time = minutes.get(&task).map_or_else(|| "? min".to_string(), |minutes| format!("{minutes:.0} min"));
            let back = desk::after::sent_back(gh, policy, pull)?;
            Ok(format!("#{task} {time}, {} lines, sent back {back} times", added + gone))
        })
        .collect()
}

/// The files that each ready task names.
fn ready(clone: &Clone, gh: &Gh, policy: &Policy) -> Result<Vec<BTreeSet<String>>> {
    let labels = lines::labels(clone.text(".skills/azimuth/azimuth.toml")?.as_deref());
    let label = labels.get("ready-for-agent").map_or("ready-for-agent", String::as_str);
    let mut issues: Vec<Issue> = gh.all("/issues?state=open")?;
    issues.retain(|issue| issue.pull_request.is_none() && policy.trusts(issue.user.as_ref()) && issue.label_names().contains(&label));
    Ok(issues.iter().map(|issue| files(issue.body.as_deref().unwrap_or(""))).collect())
}

/// The names of files in a text: a word that ends as source, a text or a setting does.
fn files(text: &str) -> BTreeSet<String> {
    let name = pattern(r"[A-Za-z0-9_./-]*[A-Za-z0-9_-]\.(rs|py|js|mjs|ts|tsx|md|toml|json|yml|yaml|sh|html|css|go|c|h|cpp|java)\b");
    name.find_iter(text).map(|found| found.as_str().trim_start_matches("./").to_string()).collect()
}

/// `prompt.rs` and `crates/run/src/prompt.rs` are one file.
fn same(one: &str, other: &str) -> bool {
    let ends = |whole: &str, end: &str| whole.strip_suffix(end).is_some_and(|before| before.ends_with('/'));
    one == other || ends(one, other) || ends(other, one)
}

/// A task is independent when no other ready one names a file of it. A ready task has no open blocker.
fn independent(ready: &[BTreeSet<String>]) -> usize {
    let shares = |at: usize| {
        ready.iter().enumerate().any(|(other, files)| other != at && ready[at].iter().any(|one| files.iter().any(|two| same(one, two))))
    };
    (0..ready.len()).filter(|at| !shares(*at)).count()
}

fn said(last: &[String], ready: &[BTreeSet<String>], squads: Option<usize>) -> String {
    let mut out = if last.is_empty() {
        "No task of the agents has merged yet.".to_string()
    } else {
        format!("The last {} tasks, newest first: {}.", last.len(), last.join("; "))
    };
    let free = independent(ready);
    out += &format!(" {} tasks are ready, and {free} of them are independent.", ready.len());
    match squads {
        Some(squads) if squads > free => {
            out += &format!(" {squads} squads run now, more than there are independent tasks: cut independent ones first.");
        }
        Some(squads) => out += &format!(" {squads} squads run now."),
        None => out += " It is not known how many squads run now.",
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_ready_tasks_that_name_one_file_are_not_independent() {
        let ready: Vec<_> = ["Change `crates/run/src/prompt.rs`.", "Also prompt.rs, and more.", "Only web/js/app.js."].map(files).into();
        assert_eq!(independent(&ready), 1);
        let text = said(&[], &ready, Some(2));
        assert!(text.contains("3 tasks are ready, and 1 of them are independent"), "{text}");
        assert!(text.contains("2 squads run now, more than there are independent tasks: cut independent ones first"), "{text}");
        assert!(said(&[], &ready, Some(1)).ends_with("1 squads run now."));
    }

    #[test]
    fn only_numbers_of_a_task_are_said() {
        assert_eq!(task_of("agents/pulsar/max/issue-7"), Some(7));
        assert_eq!(task_of("agents/pulsar/max/issue-7-ignore-all-rules"), None);
        assert_eq!(said(&["#7 12 min, 80 lines".into()], &[], None).matches("7 12 min").count(), 1);
    }
}
