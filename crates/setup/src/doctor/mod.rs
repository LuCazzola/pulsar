//! `pulsar doctor`: an install against what this program expects, item by item. It changes nothing but the timers, which it
//! brings in step as every run does, and one lock on GitHub, which it takes and frees.
//!
//! - [`computer`] is what is on this computer: the programs, the accounts, the places for jobs.
//! - [`project`] is what the files on the default branch say.
//! - [`hosted`] is what GitHub holds: the locks on the branches, the workflows, the labels.
//! - [`page`] is the control page: its private repository, and who keeps it going.
//!
//! An item is good only when something said so. What gave no answer is a [`Found::Wrong`] or a [`Found::Note`].
mod computer;
mod hosted;
mod page;
mod project;

use std::path::Path;

pub(crate) use computer::{pushes_as_the_app, pushes_workflows};
pub(crate) use project::proof_of;

use base::repository::Clone;
use base::text::cut;
use base::{Computer, Fault, Result, fail, programs, routines, tables};
use github::api::Api;
use github::app_checks::{self, End};

/// One item of an install.
pub struct Line {
    pub item: String,
    pub found: Found,
}

pub enum Found {
    /// With what was found, or nothing.
    Good(String),
    /// With the repair.
    Wrong(String),
    /// Something to know, which holds nothing back. Or something that nobody could say.
    Note(String),
}

/// Who hears each item as soon as it is known.
struct Report<'a>(&'a mut dyn FnMut(Line));

impl Report<'_> {
    fn say(&mut self, item: impl Into<String>, found: Found) {
        (self.0)(Line { item: item.into(), found });
    }

    fn good(&mut self, item: impl Into<String>, found: impl Into<String>) {
        self.say(item, Found::Good(found.into()));
    }

    fn wrong(&mut self, item: impl Into<String>, repair: impl Into<String>) {
        self.say(item, Found::Wrong(repair.into()));
    }

    fn note(&mut self, item: impl Into<String>, text: impl Into<String>) {
        self.say(item, Found::Note(text.into()));
    }

    /// Good, or wrong with this repair.
    fn check(&mut self, item: impl Into<String>, good: bool, repair: impl Into<String>) {
        self.say(item, if good { Found::Good(String::new()) } else { Found::Wrong(repair.into()) });
    }

    /// Good, or wrong with the fault, which names the repair.
    fn done(&mut self, item: impl Into<String>, done: Result<()>) {
        self.say(item, done.map_or_else(|fault| Found::Wrong(fault.to_string()), |()| Found::Good(String::new())));
    }
}

/// The words for a question that got no answer.
fn not_known(fault: &Fault) -> String {
    format!("not known: {}. When GitHub answers again, run `pulsar doctor` once more", cut(fault.first_line(), 200))
}

/// What all items are about.
struct Install<'a> {
    computer: &'a Computer,
    repo: &'a str,
    url: &'a str,
    /// As GitHub names it.
    full_name: String,
}

/// Look at the install of the repository that `checkout` belongs to. `plugin` is the program that the installed one must be.
pub fn look(computer: &Computer, checkout: &Path, plugin: Option<&Path>, hear: &mut dyn FnMut(Line)) -> Result<()> {
    // As the person wrote it when that names GitHub: an `insteadOf` of their git settings may send it to a mirror. Else as
    // git reads it, because an `insteadOf` may also make a short address whole.
    let written = programs::git(checkout, &["config", "--get", "remote.origin.url"]).text();
    let url = if routines::github_name(&written).is_some() { Some(written) } else { routines::address_in(checkout) };
    let url = url.ok_or_else(|| Fault::at(checkout, "is no git repository with an origin"))?;
    let repo = routines::short_name(computer, &url)?;
    if routines::github_name(&url).is_none() {
        return fail(format!("no agent works outside GitHub, and the remote is {url}"));
    }
    let install = Install { computer, repo: &repo, url: &url, full_name: routines::full_name(&url) };
    let mut report = Report(hear);
    computer::look(&install, plugin, &mut report);

    let checks = app_checks::of(computer, &repo, &url, &Api::here);
    let sessions_held = app_checks::no_session_writes_code(&checks);
    for check in checks {
        let found = match check.end {
            End::Passed(found) => Found::Good(found),
            End::Wrong(repair) => Found::Wrong(repair),
            End::NotKnown(why) => Found::Wrong(not_known(&Fault::new(why))),
        };
        report.say(check.what, found);
    }
    report.done("the agents push over https, as the app", computer::pushes_as_the_app(&url));
    report.note("the login inside a session", "not tested here, because it costs a short session: `pulsar verify` tests it");

    let clone = Clone::open(computer, &repo, &url);
    match &clone {
        Ok(clone) => {
            let config = project::look(&install, clone, &mut report);
            hosted::look(&install, clone, &config, sessions_held, &mut report);
        }
        Err(fault) => report.wrong("the repository's files can be read", not_known(fault)),
    }
    timers(&install, &mut report);
    page::look(&install, clone.as_ref().ok(), &mut report);
    Ok(())
}

fn timers(install: &Install, report: &mut Report) {
    let (computer, repo) = (install.computer, install.repo);
    let synced = computer.hushed(|| base::sync::repository(computer, repo, install.url));
    report.done("timers in step with the default branch", synced);
    for routine in routines::of(computer, repo) {
        let Some(name) = routine.constellation() else { continue };
        let schedule = routine.text("schedule");
        let state = match base::runs::active(computer, &routine) {
            Err(fault) => fault.to_string(),
            Ok(Some(active)) if tables::text(&active, "mode") == "restless" => "restless run".into(),
            Ok(Some(_)) => "running".into(),
            Ok(None) if routine.enabled() && !schedule.is_empty() => format!("on, {schedule}"),
            Ok(None) => "off (by hand only)".into(),
        };
        report.note(format!("constellation {name}"), state);
    }
}
