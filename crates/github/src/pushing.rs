//! The session's side of a push. Git runs here, in the sandbox of the session, and packs the commits that GitHub does not
//! have. The runner looks at them and pushes.
use std::fs::File;
use std::path::Path;
use std::process::Stdio;

use base::programs::{command, git, must};
use base::{Fault, Result, fail};
use serde_json::json;

use crate::Session;

/// The runner takes the commits from this reference of the bundle.
const PACKED: &str = "refs/pulsar/push";

/// The branch that a command is about: the one that it names, or the one that is checked out in `folder`.
pub fn branch_or_here(folder: &Path, named: Option<String>, command: &str) -> Result<String> {
    let here = || git(folder, &["symbolic-ref", "--short", "-q", "HEAD"]).text();
    let branch = named.filter(|name| !name.is_empty()).unwrap_or_else(here);
    if branch.is_empty() {
        return fail(format!("no branch is checked out here: write `pulsar {command} <branch>`"));
    }
    Ok(branch)
}

/// Ask the runner to put `branch` on GitHub. A `dry` push checks everything and changes nothing.
pub fn push(session: &Session, folder: &Path, branch: &str, force: bool, dry: bool) -> Result<String> {
    let commit = |name: &str| git(folder, &["rev-parse", "-q", "--verify", name]).text();
    let sha = commit(&format!("refs/heads/{branch}^{{commit}}"));
    if sha.is_empty() && !dry {
        return fail(format!("there is no branch {branch} here"));
    }
    if sha.is_empty() {
        // A trial of the way itself: the runner takes a commit that changes nothing.
        let trial = json!({"branch": branch, "sha": "", "was": "", "new": false, "force": false, "dry": true});
        return session.ask("push", trial);
    }
    let known = format!("refs/remotes/origin/{branch}");
    let missing = must(git(folder, &["rev-list", "--max-count=1", &sha, "--not", "--remotes=origin"]), "git rev-list")?;
    let given = json!({"branch": branch, "sha": sha, "was": commit(&known), "new": !missing.is_empty(), "force": force, "dry": dry});
    let said =
        if missing.is_empty() { session.ask("push", given)? } else { session.ask_with("push", given, &|file| pack(folder, &sha, file))? };
    if !dry {
        must(git(folder, &["update-ref", &known, &sha]), "git update-ref")
            .map_err(|fault| fault.after(format!("{said}, but this copy does not know it yet. Run `git fetch origin`")))?;
    }
    Ok(said)
}

/// The commits up to `sha` that GitHub does not have, as a bundle.
fn pack(folder: &Path, sha: &str, file: File) -> Result<()> {
    must(git(folder, &["update-ref", PACKED, sha]), "git update-ref")?;
    let mut git = command("git", &["bundle", "create", "-", PACKED, "--not", "--remotes=origin"], Some(folder));
    let done = git.stdin(Stdio::null()).stdout(file).output().map_err(|error| Fault::new(format!("git: {error}")))?;
    if done.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&done.stderr);
    fail(format!("git could not pack the commits: {}", said.trim().lines().last().unwrap_or("no reason given")))
}
