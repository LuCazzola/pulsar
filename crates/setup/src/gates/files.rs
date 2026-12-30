//! Pulsar's files in the repository, on the branch of the setup. What a person wrote stays.
use std::io::Write;
use std::process::Stdio;

use ::github::api::Api;
use ::github::app::{self, App};
use base::consent;
use base::programs::{FETCH, command, git_far, must};
use base::repository::{CONFIG, Clone};
use base::sync::is_linked;
use base::text::{last_line, mark_of};
use base::{Fault, Result, tables};
use repository::templates::SECTION;

use super::{Gate, Person, Setup, Stop};
use crate::answers::Answers;
use crate::files as own_files;
use crate::project::{BRANCH, SELF};

/// Every file of the repository that the setup writes.
fn managed() -> impl Iterator<Item = &'static str> {
    own_files::own().chain([SECTION.target])
}

/// The name of the agents' app, when it is on this computer and GitHub names it.
fn slug(setup: &Setup) -> Option<String> {
    let (computer, repo) = (setup.computer, &setup.project.repo);
    if !app::is_here(computer, repo) {
        return None;
    }
    let login = App::of(computer, repo).and_then(|app| app.login(computer, repo, &Api::here())).ok()?;
    Some(login.trim_end_matches("[bot]").to_string())
}

pub fn branch(setup: &mut Setup) -> Gate {
    if setup.installed()? {
        return Ok("the files are on the default branch".into());
    }
    let now = setup.branch();
    if now != BRANCH {
        let committed = setup.on_branch(CONFIG).and_then(|text| tables::parse(&text).ok());
        if committed.is_some_and(|config| is_linked(&config)) {
            return Ok(format!("`{BRANCH}` is committed"));
        }
        let now = if now.is_empty() { "no branch" } else { &now };
        return Err(Stop::missing(format!("the checkout is on `{now}`, not on `{BRANCH}`")));
    }
    // Only pulsar's files may be changed here: the commit must hold nothing of the person's.
    let status = setup.git(&["status", "--porcelain", "-uall"]);
    let others: Vec<String> = String::from_utf8_lossy(&status.out)
        .lines()
        .filter_map(|line| line.get(3..).map(|path| path.trim_matches('"').to_string()))
        .filter(|path| !managed().any(|own| own == path))
        .take(5)
        .collect();
    if !others.is_empty() {
        return Err(Stop::yours(format!(
            "files that are not pulsar's are changed: {}. Commit them on your own branch, or put them away: git stash -u",
            others.join(", ")
        )));
    }
    Ok(BRANCH.into())
}

/// Write in the person's checkout, with the rights that their own programs give a file there.
pub(super) fn as_the_person<T>(setup: &mut Setup, write: impl FnOnce(&mut Setup) -> T) -> T {
    setup.umask.lend(|| write(setup))
}

pub fn go_to_branch(setup: &mut Setup, _: &dyn Person) -> Result<(), Stop> {
    as_the_person(setup, on_the_branch)
}

fn on_the_branch(setup: &mut Setup) -> Result<(), Stop> {
    if setup.branch() == BRANCH {
        return Ok(());
    }
    if !setup.git(&["status", "--porcelain"]).text().is_empty() {
        return Err(Stop::yours("the checkout has changes that are not committed. Commit them, or put them away: git stash -u"));
    }
    let done = if setup.git(&["rev-parse", "--verify", "-q", &format!("refs/heads/{BRANCH}")]).ok {
        setup.git(&["switch", "-q", BRANCH])
    } else {
        let default = setup.project.default.clone();
        let there = format!("refs/remotes/origin/{default}");
        let spec = format!("+refs/heads/{default}:{there}");
        let got = git_far(setup.project.root(), &["fetch", "-q", "origin", &spec], FETCH);
        if !got.ok {
            return Err(Stop::missing(format!("git could not fetch {default}: {}", last_line(&got.err))));
        }
        let checkout = Clone { repo: setup.project.repo.clone(), folder: setup.project.root().into(), default: default.clone() };
        if setup.record.get("seen").as_str() != Some(&mark_of(&consent::binding(&checkout, &there)?)) {
            return Err(Stop::yours(format!(
                "somebody changed on `{default}` what binds this computer, after your yes. Run `pulsar setup` again: it shows it"
            )));
        }
        setup.git(&["switch", "-q", "--no-track", "-c", BRANCH, &there])
    };
    if done.ok { Ok(()) } else { Err(Stop::missing(format!("git could not go to `{BRANCH}`: {}", last_line(&done.err)))) }
}

/// The checkout on the branch of the setup, for a gate that runs what is there.
pub fn checked_out(setup: &mut Setup) -> Result<(), Stop> {
    as_the_person(setup, on_the_branch)
}

/// What is not as the plan says: in the checkout on the branch of the setup, else in that branch's last commit.
fn changes(setup: &Setup) -> Result<Vec<own_files::Change>> {
    let answers: Answers = serde_json::from_str(&setup.record.text("answers"))
        .map_err(|error| Fault::new(format!("the accepted answers are damaged: {error}. Run `pulsar setup plan`")))?;
    let app = slug(setup);
    if setup.branch() == BRANCH {
        return own_files::changes(setup.project.root(), &answers, app.as_deref());
    }
    own_files::changes_to(|name| Ok(setup.on_branch(name)), &answers, app.as_deref())
}

/// The guard's own test: it must refuse an agent's edit of the rules, exit 2.
fn guard_works(setup: &Setup) -> Result<bool> {
    let myself = &setup.project.myself;
    let program = if myself == std::path::Path::new(SELF) { setup.computer.program()? } else { myself.clone() };
    let event = r#"{"tool_name": "Edit", "tool_input": {"file_path": ".skills/pulsar/RULES.md"}}"#;
    let root = setup.project.root();
    let mut guard = command(&program.display().to_string(), &["role-guard"], Some(root));
    guard.arg(root).env_remove("PULSAR_HUMAN").env("PULSAR_CAN", "code");
    let started = guard.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let mut guard = started.map_err(|error| Fault::at(&program, error))?;
    if let Some(mut input) = guard.stdin.take() {
        // A guard that ends before it read this refused already.
        let _ = input.write_all(event.as_bytes());
    }
    Ok(guard.wait().map_err(|error| Fault::at(&program, error))?.code() == Some(2))
}

pub fn files(setup: &mut Setup) -> Gate {
    if setup.installed()? {
        return Ok("on the default branch".into());
    }
    let changes = changes(setup)?;
    if let Some(first) = changes.first() {
        return Err(Stop::missing(format!("{} files are not as the plan says, such as {}", changes.len(), first.path)));
    }
    // The guard judges the checkout, so it is tried on the branch of the setup.
    if setup.branch() == BRANCH && !guard_works(setup)? {
        return Err(Stop::missing("pulsar's guard does not refuse an agent's edit of the rules"));
    }
    Ok(format!("{} files, and the guard refuses an agent's edit", own_files::own().count()))
}

pub fn write(setup: &mut Setup, _: &dyn Person) -> Result<(), Stop> {
    write_files(setup)
}

pub fn write_files(setup: &mut Setup) -> Result<(), Stop> {
    as_the_person(setup, |setup| {
        on_the_branch(setup)?;
        Ok(own_files::write(setup.project.root(), &changes(setup)?)?)
    })
}

/// Whether a file of the setup is not committed on its branch.
pub fn uncommitted(setup: &Setup) -> bool {
    let changed = || {
        let mut args = vec!["status", "--porcelain", "-uall", "--"];
        args.extend(managed());
        !setup.git(&args).text().is_empty()
    };
    setup.branch() == BRANCH && changed() || managed().any(|path| setup.on_branch(path).is_none())
}

pub fn commit(setup: &mut Setup) -> Result<(), Stop> {
    checked_out(setup)?;
    let paths: Vec<&str> = managed().collect();
    let ignored = setup.git(&[&["check-ignore"][..], &paths].concat()).text();
    if !ignored.is_empty() {
        let first: Vec<&str> = ignored.lines().take(3).collect();
        return Err(Stop::yours(format!(
            "git ignores {}, and the agents need it in the repository. Take it out of .gitignore",
            first.join(", ")
        )));
    }
    // The person's own unsaved change to a shared file never goes into this commit.
    let shared = SECTION.target;
    let before = setup.git(&["show", &format!("HEAD:{shared}")]);
    let before = if before.ok { String::from_utf8_lossy(&before.out).into_owned() } else { String::new() };
    if base::files::text(&setup.project.root().join(shared))?.unwrap_or_default() != own_files::shared(&before) {
        return Err(Stop::yours(format!("{shared} has a change that is not pulsar's. Commit that change on your own branch first")));
    }
    // Git's objects of this commit are files of the person's checkout too.
    let done = as_the_person(setup, |setup| {
        must(setup.git(&[&["add", "-A", "--"][..], &paths].concat()), "git add")?;
        Ok::<_, Fault>(setup.git(&[&["commit", "-q", "-m", "Set up pulsar", "--"][..], &paths].concat()))
    })?;
    if done.ok { Ok(()) } else { Err(Stop::missing(format!("git could not commit: {}", last_line(&done.err)))) }
}
