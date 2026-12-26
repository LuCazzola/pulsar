//! The owner's workflow after `pulsar update`: where a repository has an untouched older one, one pull request brings the one of
//! this program. A person merges it.
use base::programs::{FETCH, git, git_far, must};
use base::repository::Clone;
use base::{Computer, Fault, Result, fail, files, github, routines};

use crate::cleanup::Copy;
use crate::compare::{State, state_of};
use crate::templates::{WORKFLOW, untouched};

const BRANCH: &str = "pulsar-workflow";
const TITLE: &str = "Bring pulsar's workflow for your own pull requests up to date";
const BODY: &str = "This computer has a newer pulsar, and its template of `.github/workflows/pulsar-owner.yml` differs from yours, which \
                    nobody changed since pulsar wrote it. Merge this to take the new one. Closing it keeps yours.";

/// What became of the workflow of one repository.
#[derive(Debug, PartialEq, Eq)]
pub enum Brought {
    /// It is the one of this program.
    Same,
    /// The address of the pull request that was opened now.
    Opened(String),
    /// The address of the one that is open already.
    Waits(String),
    /// Why nothing was pushed or opened.
    Left(String),
}

/// Compare the workflow on the default branch with the template, and open a pull request where that is the right step.
pub fn bring(computer: &Computer, repo: &str, url: &str) -> Result<Brought> {
    let clone = Clone::open(computer, repo, url)?;
    let target = WORKFLOW.target;
    match state_of(clone.text(target)?.as_deref(), WORKFLOW) {
        State::Same => return Ok(Brought::Same),
        State::Update => {}
        State::New => return Ok(Brought::Left(format!("it has no {target}, so none is added: `pulsar doctor` says whether it needs one"))),
        _ => {
            return Ok(Brought::Left(format!("{target} was changed by a person, so it stays. `pulsar compare --diff {target}` shows how")));
        }
    }
    let (owner, name) = routines::github_name(url).ok_or_else(|| Fault::new(format!("{url} is not on GitHub")))?;
    let copy = Copy::of(&clone)?;
    let at = copy.folder();
    let listed = must(git_far(&at, &["ls-remote", url, &format!("refs/heads/{BRANCH}")], FETCH), "git ls-remote")?;
    let there = listed.split_whitespace().next().unwrap_or_default().to_string();
    let mut head = there.clone();
    if !there.is_empty() {
        must(git_far(&at, &["fetch", "-q", url, &format!("refs/heads/{BRANCH}")], FETCH), "git fetch")?;
        if !only_pulsars(&at, &clone.main(), &there)? {
            return Ok(Brought::Left(format!(
                "the branch `{BRANCH}` has a commit that is not pulsar's, so nothing was pushed. Merge or delete it, then run \
                 `pulsar update` again"
            )));
        }
    }
    let pushed = there.is_empty() || must(git(&at, &["show", &format!("{there}:{target}")]), "git show")?.trim() != WORKFLOW.text.trim();
    if pushed {
        files::write_inside(&at, target, WORKFLOW.text)?;
        must(git(&at, &["add", "--", target]), "git add")?;
        must(git(&at, &["commit", "-q", "-m", TITLE]), "git commit")?;
        head = must(git(&at, &["rev-parse", "HEAD"]), "git rev-parse")?.trim().to_string();
    }
    let pulls = format!("repos/{owner}/{name}/pulls");
    let asked = format!("{pulls}?state=all&head={owner}:{BRANCH}&base={}", clone.default);
    let known = github::ask(&clone.folder, &asked)?;
    let known = known.as_array().map_or(&[][..], Vec::as_slice);
    let address = |pull: &serde_json::Value| pull["html_url"].as_str().map_or_else(|| format!("#{}", pull["number"]), str::to_string);
    let open = known.iter().find(|pull| pull["state"] == "open");
    // Judged by what it held, so that it stays closed when its branch is deleted. A newer template is a new question.
    if open.is_none() {
        for pull in known.iter().filter(|pull| pull["state"] == "closed" && pull["merged_at"].is_null()) {
            if offered(&at, url, &clone.main(), pull["head"]["sha"].as_str().unwrap_or_default())? {
                return Ok(Brought::Left(format!("you closed {} without a merge, so yours stays", address(pull))));
            }
        }
    }
    if pushed {
        // Only onto what was looked at: a commit that came since makes the push fail.
        let lease = format!("--force-with-lease=refs/heads/{BRANCH}:{there}");
        let pushed = git_far(&at, &["push", "-q", &lease, url, &format!("{head}:refs/heads/{BRANCH}")], FETCH);
        if !pushed.ok {
            return fail(format!("`{BRANCH}` was not pushed: {}", base::text::last_line(&pushed.err)));
        }
    }
    if let Some(open) = open {
        return Ok(Brought::Waits(address(open)));
    }
    let fields = [("title", TITLE), ("head", BRANCH), ("base", &clone.default), ("body", BODY)];
    Ok(Brought::Opened(address(&github::make(&clone.folder, &pulls, &fields)?)))
}

/// Whether a commit of this head beyond the default branch held the template of this program. GitHub keeps the head of a pull
/// request after its branch is gone, so it can still be fetched.
fn offered(at: &std::path::Path, url: &str, main: &str, head: &str) -> Result<bool> {
    must(git_far(at, &["fetch", "-q", url, head], FETCH), "git fetch")?;
    let list = must(git(at, &["rev-list", &format!("{main}..{head}")]), "git rev-list")?;
    Ok(list.lines().any(|commit| {
        let text = git(at, &["show", &format!("{commit}:{}", WORKFLOW.target)]);
        text.ok && text.text().trim() == WORKFLOW.text.trim()
    }))
}

/// Whether each commit of the branch beyond the default one has one parent, and changes the workflow alone to a text that some
/// version of pulsar wrote. By its content, not by its author: anybody can write that.
fn only_pulsars(at: &std::path::Path, main: &str, head: &str) -> Result<bool> {
    let list = must(git(at, &["rev-list", "--parents", &format!("{main}..{head}")]), "git rev-list")?;
    for line in list.lines() {
        let mut commits = line.split_whitespace();
        let (Some(commit), Some(_), None) = (commits.next(), commits.next(), commits.next()) else { return Ok(false) };
        let changed = must(git(at, &["diff-tree", "--no-commit-id", "-r", "--name-only", commit]), "git diff-tree")?;
        if changed.trim() != WORKFLOW.target {
            return Ok(false);
        }
        let text = git(at, &["cat-file", "blob", &format!("{commit}:{}", WORKFLOW.target)]);
        let text = format!("{}\n", text.text());
        if !text_of_pulsar(&text) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn text_of_pulsar(text: &str) -> bool {
    text == WORKFLOW.text || untouched(WORKFLOW, text)
}
