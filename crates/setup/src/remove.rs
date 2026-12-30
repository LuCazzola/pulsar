//! Take one repository off this computer: all that starts or shows it goes, and a second link asks for the yes again.
//! Nothing of it on GitHub goes but what this computer told the control page.
//!
//! What brings timers back goes first, and what asks GitHub goes last. Each step takes what is there, so a command that
//! was cut in the middle ends the same way at the next start. The accepted settings go only after the last routine: a
//! `sync` of a repository that has a routine and no accepted settings takes the ones it finds, as for an old install,
//! so a timer that stayed would run settings that nobody here said yes to. The name of the repository here stays: it
//! keeps the agents' key from a second repository of that name, and it is how the command finds this one without its
//! checkout.
use std::fs::{self, File};
use std::path::Path;
use std::time::Duration;

use base::computer::in_session_of_an_agent;
use base::repository::Clone;
use base::routines::{self, Routine};
use base::text::{plain_line, slug};
use base::{Computer, Fault, Result, fail, files, tables, trouble};
use github::app;
use jobs::store;
use page::{PageLock, connect};

use crate::gates;

/// How long the command waits for the page's loop to end its look.
const PAGE_WAIT: Duration = Duration::from_secs(20);

struct Target {
    repo: String,
    /// The address of the repository on GitHub.
    url: String,
}

/// Take a repository off this computer: `named`, or with "" the one of the checkout in `folder`. `hears` gets each text
/// for the person, and `yes` is asked once, after they saw what goes and what stays. Without a yes nothing changes.
/// Returns whether it was removed.
pub fn remove(computer: &Computer, named: &str, folder: &Path, hears: &dyn Fn(&str), yes: &dyn Fn() -> Result<bool>) -> Result<bool> {
    if in_session_of_an_agent() {
        return fail("`pulsar setup remove` is the owner's; an agent session does not run it");
    }
    let target = which(computer, named, folder)?;
    drop(free(computer, &target.repo)?); // what goes on is said before the question
    hears(&shown(computer, &target));
    if !yes()? {
        return Ok(false);
    }
    let (_held, page) = free(computer, &target.repo)?; // again: a run can have started while the question stood
    let left = take_off(computer, &target, page)?;
    hears(&done(computer, &target, left.as_deref()));
    Ok(true)
}

fn which(computer: &Computer, named: &str, folder: &Path) -> Result<Target> {
    let here = || {
        routines::address_in(folder)
            .ok_or_else(|| Fault::new("not inside a git repository with an origin: name the repository, as `pulsar setup remove <name>`"))
    };
    let repo = match named {
        "" => routines::short_name(computer, &here()?)?,
        // A name becomes a part of the paths of files.
        name if name == slug(name) => name.into(),
        name => return fail(format!("`{}` is no name of a repository here, so nothing changed", plain_line(name))),
    };
    let full = routines::owner_of(computer, &repo)?;
    let url = if full.is_empty() {
        let note = files::note(&computer.state.join("setup").join(format!("{repo}.json")));
        tables::text(&note, "url").to_string()
    } else {
        format!("https://github.com/{full}")
    };
    if url.is_empty() {
        let mut linked: Vec<String> = routines::all(computer).iter().map(|one| one.repo().to_string()).collect();
        linked.sort();
        linked.dedup();
        let linked = if linked.is_empty() { "none".into() } else { linked.join(", ") };
        return fail(format!("`{repo}` is not linked on this computer, so nothing changed. Linked here: {linked}"));
    }
    Ok(Target { repo, url })
}

/// The locks that keep the repository still, or a fault that names what of it goes on, and how to end each.
fn free(computer: &Computer, repo: &str) -> Result<(Vec<File>, Option<PageLock>)> {
    let (mut held, mut working) = base::hold_off_repo(computer, repo)?;
    match files::lock(computer, &format!("setup-{repo}"), false)? {
        Some(lock) => held.push(lock),
        None => working.push("a `pulsar setup` of it runs: wait for its end".into()),
    }
    for job in store::active(computer).into_iter().filter(|job| job.repo == repo) {
        working.push(format!("the job {id} goes on: `pulsar job stop {id}` ends it", id = job.id));
    }
    // A talk is a thread of the page's loop, which holds the page's lock as long as it lives.
    let page = PageLock::hold(computer, false)?;
    let talks = files::with_ending(&computer.state.join("page").join(repo).join("talks"), "json");
    if page.is_none() && talks.iter().any(|talk| tables::text(&files::note(talk), "status") == "thinking") {
        working.push(
            "a talk on the control page works: wait for its next question, or end it with `systemctl --user stop pulsar-page.service 'pulsar-look-*'`"
                .into(),
        );
    }
    if working.is_empty() {
        return Ok((held, page));
    }
    fail(format!("`{repo}` is at work, so nothing changed. End what is below, or wait for its end:\n  {}", working.join("\n  ")))
}

fn shown(computer: &Computer, target: &Target) -> String {
    let Target { repo, url } = target;
    let timers: Vec<String> = routines::of(computer, repo).iter().map(|one| one.id().to_string()).collect();
    let timers = if timers.is_empty() { "none".into() } else { timers.join(", ") };
    format!(
        "Take `{repo}` ({url}) off this computer.\n\nGoes:\n  its timers and routines: {timers}\n  its place on the control page\n  \
         the settings that you accepted, and the notes of its setup\n\nStays:\n  on GitHub: each branch, issue and file, and the \
         agents' app\n  the history of its runs: {runs}\n  your own files for it: {config}/{repo}.toml and {config}/{repo}/\n  the \
         agents' key: {key}{kept}",
        url = plain_line(url),
        runs = computer.state.join("runs").display(),
        config = computer.config.display(),
        key = app::files_of(computer, repo)[1].display(),
        kept = kept(computer, repo),
    )
}

/// The lines for what pulsar noted about the repository and leaves where it is: one for each that is there.
fn kept(computer: &Computer, repo: &str) -> String {
    let notes = [
        ("the Claude account that you chose for it", format!("accounts/{repo}")),
        ("pulsar's own clone of it, with its code", format!("repos/{repo}")),
        ("what its sessions cost", format!("spent/{repo}.json")),
        ("its talks and pictures on the control page", format!("page/{repo}")),
        ("the work folders of its sessions", format!("scratch/{repo}")),
        ("the caches of its builds", format!("caches/{repo}")),
        ("your pause of it", format!("paused/{repo}")),
        ("what you told its squads", format!("told/{repo}.json")),
    ];
    let there = notes.into_iter().map(|(what, path)| (what, computer.state.join(path))).filter(|(_, path)| path.exists());
    there.map(|(what, path)| format!("\n  {what}: {}", path.display())).collect()
}

/// Returns why the state repository of the control page still has this computer, when it does.
fn take_off(computer: &Computer, target: &Target, page_lock: Option<PageLock>) -> Result<Option<String>> {
    let Target { repo, url } = target;
    routines::take_name(computer, repo, url)?;
    let setup = computer.state.join("setup");
    files::remove(&setup.join(format!("{repo}.json")))?;
    for routine in routines::of(computer, repo) {
        take_routine(computer, &routine)?;
    }
    files::remove(&setup.join(format!("{repo}.accepted.json")))?;
    let copies = computer.state.join("copies").join(repo);
    match fs::remove_dir_all(&copies) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(Fault::at(&copies, error)),
        _ => {}
    }
    trouble::note(computer, repo, gates::TROUBLE, "", None)?;
    let Some((settings, _)) = connect::drop_repo(computer, repo)? else { return Ok(None) };
    drop(page_lock); // the next step takes it for itself
    // Asked also for a repository that the page's settings name no more: a command that was cut may have come that far.
    Ok(connect::release_state(computer, &settings, url, PAGE_WAIT).err().map(|fault| fault.first_line().to_string()))
}

fn take_routine(computer: &Computer, routine: &Routine) -> Result<()> {
    if routine.copy().is_none() {
        return routines::delete(computer, routine.id());
    }
    // A copy is made out of its original, so nothing of it is worth keeping.
    computer.timer.remove(routine.id())?;
    files::remove(&routines::path_of(computer, routine.id()))
}

fn done(computer: &Computer, target: &Target, left: Option<&str>) -> String {
    let repo = &target.repo;
    let mut said = format!("\n`{repo}` is off this computer. `pulsar setup` in a checkout links it again.");
    if let Some(why) = left {
        said.push_str(&format!(
            "\nLeft on GitHub: this computer's entry in the state of the control page, if it had one ({why}). Run this command again, or the page \
             leaves it out after 30 days."
        ));
    }
    let key = app::files_of(computer, repo)[1].display().to_string();
    let app = app_of(computer, repo)
        .map_or_else(|| "https://github.com/settings/apps".into(), |name| format!("https://github.com/settings/apps/{name}/advanced"));
    said.push_str(&format!(
        "\nThe agents' key stays in {key}, because GitHub gives it only once. To end the app for good, delete it at {app}"
    ));
    said
}

/// The name of the agents' app, from what this computer has: no network is asked.
fn app_of(computer: &Computer, repo: &str) -> Option<String> {
    let noted = files::note(&computer.state.join("app").join(format!("{repo}.json")));
    let name = Some(tables::text(&noted, "slug").to_string()).filter(|name| !name.is_empty()).or_else(|| {
        let config = Clone::as_fetched(computer, repo).ok()?.config().ok()??;
        Some(tables::text(tables::table(&config, "identity"), "github_app").to_string())
    })?;
    // The repository wrote it, and the person opens the address.
    (!name.is_empty() && name == slug(&name)).then_some(name)
}
