//! What a review and the checks say of a commit, what each open pull request waits for, and the owner's own approval.
use base::repository::{Clone as Cached, collection};
use base::text::{cut, plain_line};
use base::{Computer, Fault, Result, Table, consent, fail, tables};
use guard::trust::Standing;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::data::{CheckRun, Pull, Status};
use crate::gh::quoted;
use crate::trust::Whose;
use crate::{Asks, Gh, Policy};

/// The commit status that lets a pull request merge.
pub const REVIEW: &str = "pulsar/review";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    /// No check ran at all. A run that was skipped proves nothing.
    None,
    Pending,
    Failure,
    Success,
}

impl Checks {
    pub fn word(self) -> &'static str {
        match self {
            Checks::None => "none",
            Checks::Pending => "pending",
            Checks::Failure => "failure",
            Checks::Success => "success",
        }
    }

    /// What the check runs and the statuses of one commit say together. The review's own status is no check.
    fn of(runs: &[CheckRun], statuses: &[Status]) -> Checks {
        let ended: Vec<&str> =
            runs.iter().filter(|run| run.status == "completed").map(|run| run.conclusion.as_deref().unwrap_or("")).collect();
        let others: Vec<&str> = statuses.iter().filter(|one| one.context != REVIEW).map(|one| one.state.as_str()).collect();
        let bad = ended.iter().any(|end| !["success", "neutral", "skipped"].contains(end))
            || others.iter().any(|state| !["success", "pending"].contains(state));
        if bad {
            Checks::Failure
        } else if ended.len() < runs.len() || others.contains(&"pending") {
            Checks::Pending
        } else if ended.iter().chain(&others).any(|end| *end == "success") {
            Checks::Success
        } else {
            Checks::None
        }
    }
}

/// What the checks of a commit say.
pub fn checks_of(github: &impl Asks, sha: &str) -> Result<Checks> {
    let now: Vec<Status> = github.all_under(&format!("/commits/{sha}/status"), "statuses")?;
    Ok(Checks::of(&github.all_under::<CheckRun>(&format!("/commits/{sha}/check-runs"), "check_runs")?, &now))
}

/// The newest review status of a commit. Only this list says who posted a status.
fn last_review(github: &impl Asks, sha: &str) -> Result<Option<Status>> {
    let posted: Vec<Status> = github.all(&format!("/commits/{sha}/statuses"))?;
    Ok(posted.into_iter().find(|status| status.context == REVIEW))
}

/// The word of the newest review status when the reviewer or the owner posted it, else "": everybody who can push can post
/// one. And what the checks say.
pub fn review_of(gh: &Gh, sha: &str, policy: &Policy) -> Result<(String, Checks)> {
    let ours = |status: &Status| matches!(policy.standing(status.creator.as_ref()), Some(Standing::Agents | Standing::Owner));
    let review = last_review(gh, sha)?.filter(ours).map(|status| status.state);
    Ok((review.unwrap_or_default(), checks_of(gh, sha)?))
}

/// The words of the reviewer's approval. A status is a commit's, and two pull requests can have one commit: so they name the
/// pull request and the branch that it goes into.
pub fn approval(number: u64, base: &str) -> String {
    format!("The reviewer approved #{number} into {base}").chars().take(140).collect()
}

/// Whether the reviewer, which is the agents' app, approved this commit for this pull request and this branch.
pub fn is_approved(github: &impl Asks, policy: &Policy, sha: &str, number: u64, base: &str) -> Result<bool> {
    Ok(last_review(github, sha)?.is_some_and(|last| {
        last.state == "success"
            && policy.standing(last.creator.as_ref()) == Some(Standing::Agents)
            && last.description.as_deref() == Some(&*approval(number, base))
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Waits {
    Reviewer,
    Owner,
}

/// `[merge]` of the accepted settings: what the owner merges, also after the reviewer's approval.
pub struct MergeRules {
    pub branches: Vec<String>,
    paths: Vec<String>,
}

impl MergeRules {
    pub fn of(config: &Table) -> MergeRules {
        let merge = tables::table(config, "merge");
        let list = |key: &str| -> Vec<String> {
            let found = merge.get(key).and_then(Value::as_array).into_iter().flatten();
            found.filter_map(Value::as_str).filter(|one| !one.is_empty()).map(str::to_string).collect()
        };
        MergeRules { branches: list("owner_branches"), paths: list("owner_merges") }
    }

    /// Whether only the owner merges it.
    pub fn are_the_owners(&self, github: &impl Asks, pull: &Pull) -> Result<bool> {
        #[derive(Deserialize)]
        struct Changed {
            filename: String,
            previous_filename: Option<String>,
        }
        if self.branches.contains(&pull.base.branch) {
            return Ok(true);
        }
        if self.paths.is_empty() {
            return Ok(false);
        }
        let files: Vec<Changed> = github.all(&format!("/pulls/{}/files", pull.number))?;
        if pull.changed_files.is_some_and(|all| files.len() < all) {
            return fail(format!("GitHub did not list all files of #{}", pull.number));
        }
        let mut names = files.iter().flat_map(|file| std::iter::once(&file.filename).chain(&file.previous_filename));
        Ok(names.any(|name| self.paths.iter().any(|rule| touches(name, rule))))
    }
}

/// Whether a changed file is under a rule. A name with no `/` is that file at any depth, a single name that ends in `/` is
/// that folder at any depth, and all else is a path from the top. Some disks do not tell large letters from small ones.
pub fn touches(path: &str, rule: &str) -> bool {
    let (path, rule) = (path.to_lowercase(), rule.to_lowercase());
    match rule.strip_suffix('/').unwrap_or(&rule) {
        name if !rule.contains('/') => path.rsplit('/').next() == Some(name),
        folder if rule.ends_with('/') && !folder.contains('/') => path.split('/').any(|part| part == folder),
        // Where a folder above it was, a file or a link can stand now.
        place => path == place || path.starts_with(&format!("{place}/")) || place.starts_with(&format!("{path}/")),
    }
}

/// One line for each open pull request that only a person or the reviewer can move, and one for each of a stranger.
pub fn waiting(computer: &Computer, clone: &Cached) -> Result<Vec<String>> {
    let gh = Gh::at(&clone.folder);
    let (policy, rules) = (Policy::accepted(computer, &gh, clone)?, MergeRules::of(&consent::accepted_config(computer, clone)?));
    let (mut lines, mut strange, mut for_review) = (Vec::new(), Vec::new(), false);
    for pull in gh.all::<Pull>("/pulls?state=open")? {
        let whose = policy.whose(&pull);
        if let Some(why) = whose.strange() {
            strange.push(format!("#{:<5} {why}: pulsar leaves it alone, you decide  {}", pull.number, plain_line(&pull.html_url)));
        }
        let what = match waits_for(&gh, &policy, &rules, &pull, whose)? {
            None => continue,
            Some(Waits::Reviewer) => "the reviewer",
            Some(Waits::Owner) => "you, to merge it",
        };
        for_review |= what == "the reviewer";
        let title = if whose.strange().is_some() { "(title left out)".to_string() } else { cut(&plain_line(&pull.title), 60) };
        lines.push(format!("#{:<5} waits for {what:18} {title}  {}", pull.number, plain_line(&pull.html_url)));
    }
    let none = lines.is_empty();
    lines.extend(strange);
    if none {
        lines.push("no pull request waits".into());
    } else if for_review && base::pause::on(computer, &clone.repo) {
        lines.push(format!(
            "{} is paused, so the reviewer does not run and these cannot merge: `pulsar review <pr>` reviews one now, \
             `pulsar resume` starts the agents again",
            clone.repo
        ));
    }
    Ok(lines)
}

fn waits_for(gh: &Gh, policy: &Policy, rules: &MergeRules, pull: &Pull, whose: Whose) -> Result<Option<Waits>> {
    if pull.draft || whose.strange().is_some() {
        return Ok(None);
    }
    if collection(&pull.head.branch) {
        return Ok(Some(Waits::Owner)); // the agents' work on its way to the default branch
    }
    let (review, checks) = review_of(gh, &pull.head.sha, policy)?;
    Ok(match review.as_str() {
        "" | "pending" if checks != Checks::Failure => Some(Waits::Reviewer),
        "success" if rules.are_the_owners(gh, pull)? => Some(Waits::Owner),
        _ => None,
    })
}

/// The owner's own approval: the status that lets a pull request merge, posted by the owner and saying so. It is for when no
/// reviewer can run, or when the owner has read the change. `commit` is the one that they read. The answer is a line.
pub fn approve(gh: &Gh, number: u64, commit: Option<&str>) -> Result<String> {
    if base::computer::in_session_of_an_agent() {
        return fail("`pulsar approve` is the owner's command; an agent session does not approve");
    }
    let failed = |fault: Fault| fault.after(format!("could not approve pull request #{number}"));
    let pull: Pull = gh.get(&format!("/pulls/{number}")).map_err(failed)?;
    let sha = &pull.head.sha;
    if sha.len() != 40 || !sha.bytes().all(|sign| sign.is_ascii_hexdigit()) {
        return fail(format!("could not approve pull request #{number}: GitHub names no commit of it"));
    }
    let short = &sha[..10];
    if let Some(read) = commit.filter(|read| read.len() < 7 || !sha.starts_with(&read.to_lowercase())) {
        return fail(format!("nothing was approved: #{number} is at {short} now, not at {read}. Read what came after it"));
    }
    let path = format!("/activity?ref=refs/heads/{}&per_page=1", quoted(&pull.head.branch));
    let pushed: Vec<Value> = gh.get(&path).map_err(failed)?;
    let by = pushed.iter().find(|push| push["after"] == sha.as_str()).and_then(|push| push["actor"]["login"].as_str());
    let status = json!({"state": "success", "context": REVIEW, "description": "Approved by the owner with `pulsar approve`"});
    gh.post(&format!("/statuses/{sha}"), &status).map_err(failed)?;
    Ok(format!(
        "#{number} \"{}\", commit {short}, last pushed by {}: {REVIEW} is posted as approved by the owner. \
         Nobody reviewed it for you; merge it when its other checks pass.",
        plain_line(&pull.title),
        plain_line(by.unwrap_or("somebody that GitHub does not name"))
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_check_that_passed_is_a_success() {
        let run = |status: &str, end: Option<&str>| CheckRun { status: status.into(), conclusion: end.map(str::to_string) };
        let status = |state: &str, context: &str| Status { state: state.into(), context: context.into(), creator: None, description: None };
        let done = |end: &str| run("completed", Some(end));
        assert_eq!(Checks::of(&[], &[]), Checks::None);
        assert_eq!(Checks::of(&[done("skipped")], &[status("success", REVIEW)]), Checks::None);
        assert_eq!(Checks::of(&[done("success"), done("skipped")], &[]), Checks::Success);
        assert_eq!(Checks::of(&[done("success"), run("queued", None)], &[]), Checks::Pending);
        for bad in [done("cancelled"), done("a new word"), run("completed", None)] {
            assert_eq!(Checks::of(&[done("success"), run("queued", None), bad], &[]), Checks::Failure);
        }
        assert_eq!(Checks::of(&[], &[status("error", "ci")]), Checks::Failure);
    }

    #[test]
    fn a_rule_of_the_owner_is_a_file_a_folder_or_a_path() {
        for (path, rule) in
            [("a/GOALS.md", "goals.md"), ("a/deploy/x", "deploy/"), ("src/a/b", "src/a"), ("src/a", "src/a/"), ("src", "src/a")]
        {
            assert!(touches(path, rule), "{path} {rule}");
        }
        for (path, rule) in [("a/goals.md.txt", "goals.md"), ("deploys/x", "deploy/"), ("src/ab", "src/a"), ("x/src/a", "src/a")] {
            assert!(!touches(path, rule), "{path} {rule}");
        }
    }
}
