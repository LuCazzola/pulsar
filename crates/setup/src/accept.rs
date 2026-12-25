//! The start of a setup, after the person's yes to one plan: what they said yes to goes into the record of this computer.
//! The yes itself is asked by the program that talks to the person.
use base::ordered::Json;
use base::programs::{FETCH, git, git_far, must};
use base::repository::Clone;
use base::text::{last_line, mark_of, plain_line};
use base::{Computer, Result, fail, files, tables};
use serde_json::Value;

use crate::plan::{self, Number};
use crate::project::Project;
use crate::record::Record;

/// A plan as the person is asked about it.
pub struct Asked {
    /// All of it.
    pub text: String,
    /// What the yes is for, in a few lines.
    pub short: String,
    /// The settings in the repository that decide what runs here, and that this computer did not accept yet.
    pub unaccepted: Vec<String>,
    /// How many things the plan asks the person to read.
    pub notes: u64,
}

/// Take the plan with this number as accepted, when `yes` says so. The plan is made again: its file is only where the
/// answers were kept, and a yes counts for what would happen now.
pub fn accept(project: &Project, number: &Number, yes: impl FnOnce(&Asked) -> Result<()>) -> Result<()> {
    let file = number.file(project.computer, "json");
    let Some(kept) = files::text(&file)?.and_then(|text| serde_json::from_str::<Json>(&text).ok()) else {
        return fail(format!("there is no plan {number} here: run `pulsar setup plan`"));
    };
    let Some(given) = kept.get("given") else {
        return fail(format!("the file of plan {number} is damaged: run `pulsar setup plan`"));
    };
    let fresh = plan::make(project, given)?;
    if fresh.number != *number {
        return fail(format!("something changed since plan {number} was shown. Run `pulsar setup plan` and show the new one"));
    }
    let plan = files::object(&file)?.unwrap_or_default();
    let lines = plan.get("unaccepted").and_then(Value::as_array).into_iter().flatten();
    yes(&Asked {
        text: fresh.text,
        short: tables::text(&plan, "short").to_string(),
        unaccepted: lines.filter_map(Value::as_str).map(plain_line).collect(),
        notes: plan.get("notes").and_then(Value::as_u64).unwrap_or(0),
    })?;
    // The number holds these settings, so the yes was for them.
    if project.installed().is_some() {
        let clone = Clone::open(project.computer, &project.repo, &project.url)?;
        base::consent::Shown::of(project.computer, &clone)?.accept(project.computer, &clone)?;
    }
    let of = |key: &str| kept.get(key).cloned().unwrap_or(Json::Null(()));
    // A branch or a check that was good stays good: only the measured state counts.
    Record::of(project.computer, &project.repo)?.save([
        ("answers", of("answers")),
        ("accepted", Json::Text(number.to_string())),
        ("seen", Json::Text(mark_of(&project.settings()))),
        ("ready", Json::Text(String::new())),
        ("protect", of("protect")),
        ("events", of("events")),
    ])
}

/// Whether a person said yes to a plan here.
pub fn accepted(computer: &Computer, repo: &str) -> Result<bool> {
    Ok(Record::of(computer, repo)?.says("accepted"))
}

/// Whether this is the number of the plan that the person said yes to last.
pub fn is_the_accepted(computer: &Computer, repo: &str, number: &str) -> Result<bool> {
    Ok(Record::of(computer, repo)?.get("accepted") == *number)
}

/// Whether a setup was started here.
pub fn started(computer: &Computer, repo: &str) -> Result<bool> {
    Ok(Record::of(computer, repo)?.says("answers"))
}

/// After the yes, in a repository with nothing in it: a commit with no file, so nothing of the person's goes out unseen.
/// Whether it made one: then the project is another one now.
pub fn first_commit(project: &Project) -> Result<bool> {
    if !project.is_empty() {
        return Ok(false);
    }
    let (root, branch) = (project.root(), &project.default);
    let tree = must(git(root, &["hash-object", "-t", "tree", "-w", "/dev/null"]), "git hash-object")?;
    let made = must(git(root, &["commit-tree", &tree, "-m", "chore: start the repository"]), "git commit-tree")?;
    let out = git_far(root, &["push", "-q", "origin", &format!("{made}:refs/heads/{branch}")], FETCH);
    if !out.ok {
        return fail(format!("the first commit did not go out: {}", last_line(&out.err)));
    }
    git_far(root, &["fetch", "-q", "origin"], FETCH);
    must(git(root, &["update-ref", &format!("refs/heads/{branch}"), &made]), "git update-ref")?;
    Ok(true)
}
