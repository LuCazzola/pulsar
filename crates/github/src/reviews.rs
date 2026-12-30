//! What a review and the checks say of a commit, what each open pull request waits for, and the owner's own approval.
use std::collections::BTreeSet;

use base::repository::{Clone as Cached, collection};
use base::text::{cut, plain_line};
use base::{Computer, Fault, Result, Table, consent, fail, tables};
use guard::role::touches;
use guard::trust::{Account, Standing};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::data::{self, CheckRun, Comment, Pull, Status};
use crate::gh::quoted;
use crate::trust::Whose;
use crate::{Asks, Gh, Policy};

/// The commit status that lets a pull request merge.
pub const REVIEW: &str = "pulsar/review";
/// In the comment of a verdict that sends back, in front of the commit. It counts only with that commit's failed status.
const SENT_BACK: &str = "<!-- pulsar-sent-back ";
/// The same for a send-back that is no review round: a conflict, or the CI's own failure.
const SPARED: &str = "<!-- pulsar-spared ";
/// So many review rounds, or so many send-backs in a row that are none, and the owner is asked.
const ROUNDS: usize = 3;
const SPARED_IN_A_ROW: usize = 5;
/// So many sent-back commits of one pull request are asked about for the board.
const ROUNDS_ASKED: usize = 10;
/// So many of the target's own commits are read for where a check last passed or failed.
const TARGET_COMMITS: usize = 10;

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

/// What the checks of a commit say. Those that a pull request from a fork started on it say nothing.
pub fn checks_of(github: &impl Asks, sha: &str) -> Result<Checks> {
    checks(github, None, sha)
}

/// The same, and those that a stranger started with a pull request between two branches of this repository say nothing either:
/// its opening, and each later event of theirs. After a push of the agents such a pull request's checks count.
pub fn checks_for(github: &impl Asks, policy: &Policy, sha: &str) -> Result<Checks> {
    checks(github, Some(policy), sha)
}

fn checks(github: &impl Asks, policy: Option<&Policy>, sha: &str) -> Result<Checks> {
    let (runs, now): (Vec<CheckRun>, _) = of_commit(github, policy, sha)?;
    Ok(Checks::of(&runs, &now))
}

/// The check runs and the statuses of one commit, without the runs that a stranger started.
fn of_commit<R: DeserializeOwned>(github: &impl Asks, policy: Option<&Policy>, sha: &str) -> Result<(Vec<R>, Vec<Status>)> {
    let now: Vec<Status> = github.all_under(&format!("/commits/{sha}/status"), "statuses")?;
    let found: Vec<Value> = github.all_under(&format!("/commits/{sha}/check-runs"), "check_runs")?;
    // A check names its suite, and a workflow run says who started the suite and from where.
    let suite = |check: &Value| check["check_suite"]["id"].as_u64();
    let strange = if found.iter().any(|check| suite(check).is_some()) { strange_suites(github, policy, sha)? } else { BTreeSet::new() };
    let ours = found.into_iter().filter(|check| suite(check).is_none_or(|id| !strange.contains(&id)));
    Ok((data::read(ours.collect::<Vec<_>>().into(), "/check-runs")?, now))
}

/// The check suites of the workflow runs that a pull request from a fork, or one of a stranger, started on this commit.
/// Such a pull request can stand on any branch, so GitHub runs other checks for it than for the agents' own.
///
/// The limit: a run names who caused its event, not who opened its pull request. A push to the branch of a stranger's
/// pull request between two branches here starts a run whose actor is the pusher, and it counts. The run's list of pull
/// requests holds each one on that head, so it does not tell which one started it.
fn strange_suites(github: &impl Asks, policy: Option<&Policy>, sha: &str) -> Result<BTreeSet<u64>> {
    #[derive(Deserialize)]
    struct Repo {
        id: u64,
    }
    #[derive(Deserialize)]
    struct Started {
        check_suite_id: u64,
        event: String,
        actor: Option<Account>,
        repository: Repo,
        head_repository: Option<Repo>,
    }
    let runs: Vec<Started> = github.all_under(&format!("/actions/runs?head_sha={}", quoted(sha)), "workflow_runs")?;
    let strange = |run: &Started| {
        let fork = run.head_repository.as_ref().is_none_or(|from| from.id != run.repository.id);
        run.event.starts_with("pull_request") && (fork || policy.is_some_and(|policy| !policy.trusts(run.actor.as_ref())))
    };
    Ok(runs.iter().filter(|run| strange(run)).map(|run| run.check_suite_id).collect())
}

/// The line that a verdict which sends `sha` back ends with.
pub fn sent_back_mark(sha: &str, is_round: bool) -> String {
    format!("{}{sha} -->", if is_round { SENT_BACK } else { SPARED })
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Rounds {
    pub real: usize,
    /// Send-backs that are no round, since the last one that is.
    pub spared_in_a_row: usize,
}

impl Rounds {
    /// Whether the review rounds alone are so many that the owner is asked.
    pub(crate) fn asks_for_rounds(&self) -> bool {
        self.real >= ROUNDS
    }

    /// Whether the owner is asked: for the review rounds, or for send-backs in a row that are none.
    pub(crate) fn asks(&self) -> bool {
        self.asks_for_rounds() || self.spared_in_a_row >= SPARED_IN_A_ROW
    }

    /// What a builder reads of them, behind the word of the review.
    pub fn said(&self) -> String {
        format!(", rounds: {}{}", self.real, if self.asks() { ", ask the owner" } else { "" })
    }
}

/// Whether a comment has the mark of a verdict that sent back.
pub(crate) fn is_send_back(text: &str) -> bool {
    text.contains(SENT_BACK) || text.contains(SPARED)
}

/// The commits that the agents' comments name as sent back, each once, with whether that was a review round. In the order of
/// the comments.
fn marked(github: &impl Asks, policy: &Policy, number: u64) -> Result<Vec<(bool, String)>> {
    let comments: Vec<Comment> = github.all(&format!("/issues/{number}/comments"))?;
    let ours = comments.iter().filter(|one| policy.standing(one.user.as_ref()) == Some(Standing::Agents));
    let (mut found, mut seen) = (Vec::new(), BTreeSet::new());
    for (text, mark, is_round) in ours.flat_map(|one| [(one.text(), SENT_BACK, true), (one.text(), SPARED, false)]) {
        for sha in text.split(mark).skip(1).filter_map(|rest| rest.split_once(" -->").map(|(sha, _)| sha)) {
            let whole = sha.len() == 40 && sha.bytes().all(|sign| sign.is_ascii_hexdigit());
            if whole && seen.insert((is_round, sha.to_string())) {
                found.push((is_round, sha.to_string()));
            }
        }
    }
    Ok(found)
}

/// Whether a verdict failed this commit. A comment alone says nothing.
fn was_failed(github: &impl Asks, sha: &str) -> Result<bool> {
    let posted: Vec<Status> = github.all(&format!("/commits/{sha}/statuses"))?;
    Ok(posted.iter().any(|status| status.context == REVIEW && status.state == "failure"))
}

/// How often a verdict sent this pull request back, before the commit `head`. The comments of the agents name the commits,
/// also those that a later push dropped, and GitHub says which of them a verdict failed.
pub fn rounds(github: &impl Asks, policy: &Policy, number: u64, head: &str) -> Result<Rounds> {
    let mut found = Rounds::default();
    for (is_round, sha) in marked(github, policy, number)? {
        if sha == head || !was_failed(github, &sha)? {
            continue;
        }
        if is_round {
            found = Rounds { real: found.real + 1, spared_in_a_row: 0 };
        } else {
            found.spared_in_a_row += 1;
        }
    }
    Ok(found)
}

/// The review rounds of a pull request whose present head did not pass, when they are [`ROUNDS`] or more. The flag says that
/// there can be more: only the newest [`ROUNDS_ASKED`] commits are asked for, so the calls stay bounded.
pub(crate) fn struggles(github: &impl Asks, policy: &Policy, number: u64, head: &str) -> Result<Option<(usize, bool)>> {
    let mut sent: Vec<String> = marked(github, policy, number)?.into_iter().filter_map(|(is_round, sha)| is_round.then_some(sha)).collect();
    if sent.len() < ROUNDS {
        return Ok(None);
    }
    let older = sent.len().saturating_sub(ROUNDS_ASKED);
    let mut real = 0;
    for sha in sent.split_off(older) {
        real += usize::from(was_failed(github, &sha)?);
    }
    if real < ROUNDS {
        return Ok(None);
    }
    let passed = last_review(github, head)?.is_some_and(|last| {
        last.state == "success" && matches!(policy.standing(last.creator.as_ref()), Some(Standing::Agents | Standing::Owner))
    });
    Ok((!passed).then_some((real, older > 0)))
}

/// Each check of a commit by its name, with how it ended: None while it runs. The review's own status is no check.
fn ends_of(github: &impl Asks, policy: &Policy, sha: &str) -> Result<Vec<(String, Option<String>)>> {
    #[derive(Deserialize)]
    struct Named {
        name: String,
        status: String,
        conclusion: Option<String>,
    }
    let (runs, posted): (Vec<Named>, _) = of_commit(github, Some(policy), sha)?;
    let runs = runs.into_iter().map(|run| (run.name, (run.status == "completed").then(|| run.conclusion.unwrap_or_default())));
    let posted = posted.into_iter().filter(|one| one.context != REVIEW);
    Ok(runs.chain(posted.map(|one| (one.context, (one.state != "pending").then_some(one.state)))).collect())
}

/// Whether checks of `sha` failed, and each for the CI's own reasons: it was cancelled, ran out of time or never started, or
/// the check of its name fails on `target` too, where it last passed or failed. While a check still runs, nobody knows.
pub fn failed_by_the_ci(github: &impl Asks, policy: &Policy, sha: &str, target: &str) -> Result<bool> {
    const PASSED: [&str; 3] = ["success", "neutral", "skipped"];
    let ends = ends_of(github, policy, sha)?;
    if ends.iter().any(|(_, end)| end.is_none()) {
        return Ok(false);
    }
    let failed = ends.iter().filter(|(_, end)| end.as_deref().is_some_and(|end| !PASSED.contains(&end)));
    let mut failed = failed.peekable();
    if failed.peek().is_none() {
        return Ok(false);
    }
    let own = failed.filter(|(_, end)| !matches!(end.as_deref(), Some("cancelled" | "timed_out" | "startup_failure")));
    let mut open: BTreeSet<&String> = own.map(|(name, _)| name).collect();
    if open.is_empty() {
        return Ok(true);
    }
    #[derive(Deserialize)]
    struct Parent {
        sha: String,
    }
    #[derive(Deserialize)]
    struct Commit {
        sha: String,
        #[serde(default)]
        parents: Vec<Parent>,
    }
    // The list also holds what came in with each merge. The target's own commits are those that first parents lead to.
    let listed: Vec<Commit> = github.get(&format!("/commits?sha={}&per_page=50", quoted(target)))?;
    let mut next = listed.first();
    for _ in 0..TARGET_COMMITS {
        let Some(commit) = next.filter(|_| !open.is_empty()) else { break };
        let there = ends_of(github, policy, &commit.sha)?;
        // A check that runs, was cancelled or is not there says nothing: an older commit does.
        let said = |name: &String, words: &[&str]| {
            there.iter().any(|(other, end)| other == name && end.as_deref().is_some_and(|end| words.contains(&end)))
        };
        if open.iter().any(|name| !said(name, &["failure"]) && said(name, &PASSED[..2])) {
            return Ok(false);
        }
        open.retain(|name| !said(name, &["failure"]));
        next = commit.parents.first().and_then(|parent| listed.iter().find(|one| one.sha == parent.sha));
    }
    Ok(open.is_empty())
}

/// The newest review status of a commit. Only this list says who posted a status.
pub(crate) fn last_review(github: &impl Asks, sha: &str) -> Result<Option<Status>> {
    let posted: Vec<Status> = github.all(&format!("/commits/{sha}/statuses"))?;
    Ok(posted.into_iter().find(|status| status.context == REVIEW))
}

/// The word of the newest review status when the reviewer or the owner posted it, else "": everybody who can push can post
/// one. And what the checks say.
pub fn review_of(gh: &Gh, sha: &str, policy: &Policy) -> Result<(String, Checks)> {
    let ours = |status: &Status| matches!(policy.standing(status.creator.as_ref()), Some(Standing::Agents | Standing::Owner));
    let review = last_review(gh, sha)?.filter(ours).map(|status| status.state);
    Ok((review.unwrap_or_default(), checks_for(gh, policy, sha)?))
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
    /// A fault when a list cannot be read: what the owner keeps for themself is then not known, so nothing merges.
    pub fn of(config: &Table) -> Result<MergeRules> {
        let branches = tables::owner_branches(config)?;
        Ok(MergeRules { branches, paths: tables::owner_merges(config)? })
    }

    /// Whether the owner keeps any file for themself.
    pub fn keeps_files(&self) -> bool {
        !self.paths.is_empty()
    }

    /// Whether only the owner merges a change of these files.
    pub fn keeps<'a>(&self, files: impl IntoIterator<Item = &'a String>) -> bool {
        files.into_iter().any(|name| self.paths.iter().any(|rule| touches(name, rule)))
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
        Ok(self.keeps(files.iter().flat_map(|file| std::iter::once(&file.filename).chain(&file.previous_filename))))
    }
}

/// One line for each open pull request that only a person or the reviewer can move, and one for each of a stranger.
pub fn waiting(computer: &Computer, clone: &Cached) -> Result<Vec<String>> {
    let gh = Gh::at(&clone.folder);
    let (policy, rules) = (Policy::accepted(computer, &gh, clone)?, MergeRules::of(&consent::accepted_config(computer, clone)?)?);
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
        let status = |state: &str, context: &str| Status { state: state.into(), context: context.into(), description: None, creator: None };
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
