//! The question whether a person merges the agents' collected work. Its context comes from data, and from no agent's words: which
//! changes are in it, and that checks and review passed.
use std::collections::BTreeSet;
use std::sync::LazyLock;

use base::repository::Clone;
use base::text::{cut, pattern};
use base::{Computer, Result, Table, tables};
use github::collection::{Collected, Word};
use github::data::Pull;
use github::due::{About, Due, Named, changes_in};
use github::gh::quoted;
use github::reviews::{Checks, REVIEW, review_of};
use github::{Gh, Policy};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::plain::{person_line, title_of};
use crate::times::iso_or_empty;

const WORDS_OF_NAMES: usize = 70;

/// What the question is made from.
pub struct Asker<'a> {
    pub computer: &'a Computer,
    /// The label of a task that waits for the person.
    pub waits: &'a str,
    pub clone: &'a Clone,
    pub gh: &'a Gh,
    pub policy: &'a Policy,
    pub work: &'a Collected<'a>,
    /// The commit of each pull request, by its number, that the person said "Not now" to.
    pub declined: &'a Table,
}

#[derive(Deserialize)]
struct Commit {
    sha: String,
}

impl Asker<'_> {
    /// The question about one collection pull request. None while a person can do nothing with it.
    pub fn ask(&self, number: u64) -> Result<Option<Value>> {
        let (gh, path) = (self.gh, format!("/pulls/{number}"));
        let pull: Pull = gh.get(&path)?;
        let (sha, main) = (&pull.head.sha, &pull.base.branch);
        if pull.mergeable == Some(false) || tables::text(self.declined, &number.to_string()) == sha {
            return Ok(None);
        }
        let (review, checks) = review_of(gh, sha, self.policy)?;
        let config = self.clone.config()?.unwrap_or_default();
        // With `runs_checks`, a commit without a check is one that GitHub did not come to yet.
        let waits = checks == Checks::None && tables::says(tables::table(&config, "ci").get("runs_checks"));
        if waits || matches!(checks, Checks::Failure | Checks::Pending) {
            return Ok(None);
        }
        let inside: BTreeSet<String> = gh.all::<Commit>(&format!("{path}/commits"))?.into_iter().map(|commit| commit.sha).collect();
        let changes = changes_in(gh, self.policy, &inside)?;
        let about =
            About { computer: self.computer, repo: &self.clone.repo, gh, default: main, target: &pull.head.branch, waits: self.waits };
        let due = about.due(&changes)?;
        if !due.now {
            return Ok(None);
        }

        let count = changes.len();
        let mut context: Vec<String> = due.done.iter().map(|goal| format!("The goal \"{}\" is done.", goal.title)).collect();
        context.push(match count {
            0 => format!(
                "The agents' branch has {} commits in {} files that {main} does not have.",
                pull.commits.unwrap_or(0),
                pull.changed_files.unwrap_or(0)
            ),
            _ => format!("The agents finished {count} change{} since your last merge into {main}.", if count == 1 { "" } else { "s" }),
        });
        context.extend(names_of(&changes));
        context.extend(of_goals(&due));
        let passed = if checks == Checks::Success { "All checks of this commit passed" } else { "No check ran on this commit" };
        context.push(format!("{passed} on GitHub."));
        context.extend(self.look_yourself(main, sha));
        // Always looked at: everybody who can push can post the status that GitHub asks for.
        let next = match self.work.vouch(&pull)? {
            Word::Given => String::new(),
            Word::Withheld(why) if review != "success" && self.is_gated(main) => format!(
                " GitHub asks for your approval first, because {why}. Read it, then run `pulsar approve {number} {}` in a terminal.",
                sha.chars().take(10).collect::<String>()
            ),
            Word::Withheld(why) => format!(" Read it first: pulsar does not vouch for it, because {why}."),
        };
        context.push(format!("You merge it on GitHub: pulsar never does that itself.{next}"));
        context.push("Until you answer, the changes wait there and the agents go on.".into());
        let gets = match count {
            0 => "the work".to_string(),
            1 => "this change".into(),
            _ => format!("all {count} changes"),
        };
        let title = match &due.done[..] {
            [goal] => format!("Merge the goal \"{}\" into {main}?", goal.title),
            _ => format!("Merge the agents' work into {main}?"),
        };
        let mut options = vec![
            json!({"text": "Yes, merge", "effect": format!("You press Merge on GitHub. {main} gets {gets}. The next tasks start from it.")}),
            json!({"text": "Not now", "effect": format!("{main} stays as it is. Pulsar asks again when there is new work.")}),
        ];
        if !due.later.is_empty() {
            let names: Vec<String> = due.later.iter().map(|(_, title)| format!("\"{title}\"")).collect();
            let effect = format!("Pulsar writes it into {}, and asks when the last task there is closed.", names.join(" and "));
            options.push(json!({"text": "Not until the goal is done", "effect": effect}));
        }
        Ok(Some(json!({
            "id": format!("merge-{number}"), "kind": "merge", "title": title, "context": context,
            "options": options,
            "best": 0, "url": pull.html_url, "asked": iso_or_empty(pull.created_at.as_deref().unwrap_or("")), "head": sha, "media": null,
        })))
    }

    /// Whether GitHub refuses a merge into the branch without the review's status. A login that may not see the rules does not know.
    fn is_gated(&self, branch: &str) -> bool {
        let rules: Value = self.gh.get(&format!("/branches/{}/protection", quoted(branch))).unwrap_or_default();
        let needs = &rules["required_status_checks"];
        let checks = needs["checks"].as_array().into_iter().flatten().map(|check| &check["context"]);
        needs["contexts"].as_array().into_iter().flatten().chain(checks).any(|name| name == REVIEW)
    }

    /// What a reviewer that is a model can let pass, from git and not from what an agent said: tests that go, and a changed CI.
    fn look_yourself(&self, main: &str, sha: &str) -> Option<String> {
        static TEST: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i:(^|[/_.-])(tests?|specs?)([/_.-]|$))|[a-z0-9](Test|Spec)s?\.\w+$"));
        let range = format!("refs/remotes/origin/{main}...{sha}");
        let files = |how: &[&str], below: &str| -> Vec<String> {
            let args = [&["diff", "--name-only", "--no-ext-diff", "-z"], how, &[&range, "--", below]].concat();
            self.clone.git(&args).text().split('\0').filter(|file| !file.is_empty()).map(str::to_string).collect()
        };
        let mut gone = files(&["-M", "--diff-filter=D"], ".");
        gone.retain(|file| TEST.is_match(file));
        let ci = files(&["--no-renames"], ".github/workflows/");
        let told = |what: String, found: &[String]| {
            let more = if found.len() > 3 { format!(" and {} more", found.len() - 3) } else { String::new() };
            (!found.is_empty()).then(|| format!("It {what}: {}{more}.", found[..found.len().min(3)].join(", ")))
        };
        let tests = told(format!("deletes {} test file{}", gone.len(), if gone.len() == 1 { "" } else { "s" }), &gone);
        let said: Vec<String> = [tests, told("changes the CI".into(), &ci)].into_iter().flatten().collect();
        (!said.is_empty()).then(|| format!("{} Look at that yourself.", said.join(" ")))
    }
}

/// What the question says of the goals: the unfinished ones in it, and what waits for the person.
fn of_goals(due: &Due) -> Vec<String> {
    let has = |goal: &Named| {
        let changes = if goal.changes == 1 { "change" } else { "changes" };
        format!("The goal \"{}\" is not done, and {} {changes} of it are in it too.", goal.title, goal.changes)
    };
    let mut said: Vec<String> = if due.done.is_empty() { Vec::new() } else { due.unfinished.iter().map(has).collect() };
    if !due.waiting.is_empty() {
        let numbers: Vec<String> = due.waiting.iter().map(|number| format!("#{number}")).collect();
        said.push(format!("These tasks of it wait for you, and are not in it: {}.", numbers.join(", ")));
    }
    said
}

/// The names of the changes, as many as a person reads.
fn names_of(changes: &[Pull]) -> Option<String> {
    let name = |pull: &Pull| {
        let line = person_line(pull.body.as_deref().unwrap_or(""));
        let name = if line.is_empty() { title_of(&pull.title) } else { line };
        name.trim_end_matches('.').to_string()
    };
    let names: Vec<String> = changes.iter().map(name).collect();
    let mut words = 0;
    let fits = |name: &&String| {
        words += name.split_whitespace().count();
        words <= WORDS_OF_NAMES
    };
    let shown = names.iter().take_while(fits).count();
    let first = cut(names.first()?, 300);
    let told = if shown == 0 { first } else { names[..shown].join(". ") };
    let more = names.len() - shown.max(1);
    Some(format!("New: {told}.{}", if more > 0 { format!(" And {more} more.") } else { String::new() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_names_the_unfinished_goals_in_it_and_what_waits() {
        let named = |title: &str, changes| Named { title: title.into(), changes };
        let due = Due { done: vec![named("Export", 1)], unfinished: vec![named("Import", 2)], waiting: vec![5], ..Due::default() };
        assert_eq!(
            of_goals(&due),
            [
                "The goal \"Import\" is not done, and 2 changes of it are in it too.",
                "These tasks of it wait for you, and are not in it: #5."
            ]
        );
        let due = Due { done: Vec::new(), ..due };
        assert!(!of_goals(&due).iter().any(|line| line.contains("Import")), "without a finished goal the list of changes says it");
    }
}
