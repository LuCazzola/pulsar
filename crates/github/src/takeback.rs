//! Taking one merged change of the agents back: which change it can be, the branch of the pull request that undoes it, and
//! whether git can undo it by itself. The page, the request and the runner ask here, so the three say the same.
use std::sync::LazyLock;

use base::programs::Said;
use base::repository::Clone;
use base::text::pattern;
use guard::role::touches;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::Policy;
use crate::data::Pull;
use crate::trust::Whose;

/// The block of the comment with which a person asks, and of the comment with which the runner says that it has heard.
pub const ASKED: &str = "takeback";
pub const HEARD: &str = "tookback";

/// The line of that comment that holds the task, so that no older `Blocked by` line frees it. It names no issue, as the line
/// of a job does: neither the runner nor `pulsar unblock` releases such a task. Only the take-back step of the runner does.
pub const HOLDS: &str = "Blocked by job takeback.";

/// What a person asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub pull: u64,
    pub reason: String,
}

/// The branch that undoes `pull`. It names the task, so the desk sends it where the task went.
pub fn branch(issue: u64, pull: u64) -> String {
    format!("agents/pulsar/takeback/issue-{issue}-pull-{pull}")
}

/// Whether a branch is one that takes a change back.
pub fn is_one(branch: &str) -> bool {
    branch.starts_with("agents/pulsar/takeback/")
}

/// The task of a work branch.
pub fn task(branch: &str) -> Option<u64> {
    static TASK: LazyLock<Regex> = LazyLock::new(|| pattern(r"^agents/pulsar/[^/]+/issue-([0-9]{1,9})"));
    TASK.captures(branch)?[1].parse().ok()
}

/// The commit of the merge, and the task, of a change that can be taken back. The error says why not, for the person.
pub fn of(pull: &Pull, policy: &Policy, clone: &Clone, protected: &[String]) -> Result<(String, u64), String> {
    let number = pull.number;
    let merged = pull.merged_at.as_ref().and(pull.merge_commit_sha.clone());
    let Some(sha) = merged.filter(|_| policy.whose(pull) == Whose::Agent) else {
        return Err(format!("#{number} is no merged change of the agents."));
    };
    let Some(issue) = task(&pull.head.branch).filter(|_| !is_one(&pull.head.branch)) else {
        return Err(format!("#{number} has no task of its own that could open again."));
    };
    let git = |args: &[&str]| clone.git(args);
    let files = git(&["diff-tree", "-r", "-z", "--name-only", "--no-renames", &format!("{sha}^"), &sha]);
    if !files.ok {
        return Err(format!("This computer does not have the commit of #{number} yet. Send it again later."));
    }
    if is_shipped(pull, clone) {
        return Err(format!("#{number} is in {} already, which pulsar never changes. Open it on GitHub.", clone.default));
    }
    let names = String::from_utf8_lossy(&files.out);
    if names.split('\0').any(|name| !name.is_empty() && protected.iter().any(|rule| touches(name, rule))) {
        return Err(format!("#{number} changed protected files, which only you change. Undo it yourself."));
    }
    Ok((sha, issue))
}

/// Whether the change of a merged pull request is in the default branch.
pub fn is_shipped(pull: &Pull, clone: &Clone) -> bool {
    let into = format!("origin/{}", clone.default);
    pull.base.branch == clone.default || pull.merge_commit_sha.as_ref().is_some_and(|sha| is_in(&|args| clone.git(args), sha, &into))
}

/// Whether `branch` has the change, as the commit itself or as its text, such as after a squash.
fn is_in(git: &impl Fn(&[&str]) -> Said, sha: &str, branch: &str) -> bool {
    if git(&["merge-base", "--is-ancestor", sha, branch]).ok {
        return true;
    }
    let made = git(&["merge-tree", "--write-tree", &format!("--merge-base={sha}^"), branch, sha]);
    made.ok && made.text() == git(&["rev-parse", &format!("{branch}^{{tree}}")]).text()
}

/// The tree of `tip` without the change of `sha`. None when git cannot undo it without a conflict.
pub fn undone(git: impl Fn(&[&str]) -> Said, sha: &str, tip: &str) -> Option<String> {
    let made = git(&["merge-tree", "--write-tree", "--no-messages", &format!("--merge-base={sha}"), tip, &format!("{sha}^")]);
    made.ok.then(|| made.text())
}

/// The commits after `sha` on `tip` that changed a file of it.
pub fn later(git: impl Fn(&[&str]) -> Said, sha: &str, tip: &str) -> Vec<String> {
    let files = git(&["diff-tree", "-r", "--name-only", "--no-renames", &format!("{sha}^"), sha]).text();
    let range = format!("{sha}..{tip}");
    let mut args = vec!["--literal-pathspecs", "log", "--format=%H", &range, "--"];
    args.extend(files.lines());
    git(&args).text().lines().map(str::to_string).collect()
}
