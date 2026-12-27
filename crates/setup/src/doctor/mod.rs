//! `pulsar doctor`: an install against what this program expects, item by item. It changes nothing but the timers, which it
//! brings in step as every run does, and one lock on GitHub, which it takes and frees.
//!
//! - [`computer`] is what is on this computer: the programs, the accounts, the places for jobs.
//! - [`project`] is what the files on the default branch say.
//! - [`hosted`] is what GitHub holds: the locks on the branches, the workflows, the labels.
//! - [`page`] is the control page: its private repository, and who keeps it going.
//! - [`repair()`] does one of the repairs that need no decision. It is the only part that changes anything more.
//! - [`repairable`] says which of them are due, and changes nothing at all.
//!
//! An item is good only when something said so. What gave no answer is a [`Found::Wrong`] or a [`Found::Note`].
mod computer;
mod hosted;
mod page;
mod project;
mod repair;

use std::path::Path;

pub(crate) use computer::{pushes_as_the_app, pushes_workflows};
pub(crate) use project::proof_of;
pub use repair::{Act, repair};

use base::repository::Clone;
use base::text::as_written;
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
    Wrong(Repair),
    /// It was wrong, and pulsar repaired it.
    Repaired,
    /// Something to know, which holds nothing back. Or something that nobody could say.
    Note(String),
}

impl Found {
    /// Wrong, with a repair that is the person's.
    fn person(words: impl Into<String>) -> Found {
        Found::Wrong(Repair::Person(words.into()))
    }
}

/// How a wrong item is repaired. Each has the words for the person.
pub enum Repair {
    /// Pulsar can do it alone.
    Pulsar(Act, String),
    Person(String),
}

impl Repair {
    pub fn words(&self) -> &str {
        match self {
            Repair::Pulsar(_, words) | Repair::Person(words) => words,
        }
    }
}

/// Does one act of the list.
type Mend<'a> = &'a dyn Fn(Act) -> Result<()>;

/// Who hears each item as soon as it is known, and who repairs, when a repair was asked for.
struct Report<'a> {
    hear: &'a mut dyn FnMut(Line),
    mend: Option<Mend<'a>>,
}

impl Report<'_> {
    fn say(&mut self, item: impl Into<String>, found: Found) {
        (self.hear)(Line { item: item.into(), found });
    }

    /// Say what `look` finds. When pulsar can repair it and may, it does, and looks again.
    fn mended(&mut self, item: impl Into<String>, look: impl Fn() -> Found) {
        let found = match (look(), self.mend) {
            (Found::Wrong(Repair::Pulsar(act, words)), Some(mend)) => match mend(act) {
                Ok(()) => match look() {
                    Found::Good(_) => Found::Repaired,
                    Found::Wrong(still) => Found::person(format!("{}. The repair ran, and the item is still wrong", still.words())),
                    still => still,
                },
                Err(fault) => Found::person(format!("{words}. The repair failed: {}", as_written(fault.first_line(), 200))),
            },
            (found, _) => found,
        };
        self.say(item, found);
    }

    fn good(&mut self, item: impl Into<String>, found: impl Into<String>) {
        self.say(item, Found::Good(found.into()));
    }

    fn wrong(&mut self, item: impl Into<String>, repair: impl Into<String>) {
        self.say(item, Found::Wrong(Repair::Person(repair.into())));
    }

    fn note(&mut self, item: impl Into<String>, text: impl Into<String>) {
        self.say(item, Found::Note(text.into()));
    }

    /// Good, or wrong with this repair.
    fn check(&mut self, item: impl Into<String>, good: bool, repair: impl Into<String>) {
        self.say(item, if good { Found::Good(String::new()) } else { Found::Wrong(Repair::Person(repair.into())) });
    }

    /// Good, or wrong with the fault, which names the repair.
    fn done(&mut self, item: impl Into<String>, done: Result<()>) {
        match done {
            Ok(()) => self.good(item, ""),
            Err(fault) => self.wrong(item, fault.to_string()),
        }
    }
}

/// The words for a question that got no answer.
fn not_known(fault: &Fault) -> String {
    format!("not known: {}. When GitHub answers again, run `pulsar doctor` once more", as_written(fault.first_line(), 200))
}

/// What all items are about.
struct Install<'a> {
    computer: &'a Computer,
    repo: &'a str,
    url: &'a str,
    /// As GitHub names it.
    full_name: String,
}

/// The address of the repository that `checkout` belongs to.
fn address(checkout: &Path) -> Result<String> {
    // As the person wrote it when that names GitHub: an `insteadOf` of their git settings may send it to a mirror. Else as
    // git reads it, because an `insteadOf` may also make a short address whole.
    let written = programs::git(checkout, &["config", "--get", "remote.origin.url"]).text();
    let url = if routines::github_name(&written).is_some() { Some(written) } else { routines::address_in(checkout) };
    url.ok_or_else(|| Fault::at(checkout, "is no git repository with an origin"))
}

/// Look at the install of the repository that `checkout` belongs to. `plugin` is the program that the installed one must be.
/// `mend`: do each repair that pulsar can do alone, and say what it repaired.
pub fn look(computer: &Computer, checkout: &Path, plugin: Option<&Path>, mend: bool, hear: &mut dyn FnMut(Line)) -> Result<()> {
    let url = address(checkout)?;
    let repo = routines::short_name(computer, &url)?;
    if routines::github_name(&url).is_none() {
        return fail(format!("no agent works outside GitHub, and the remote is {url}"));
    }
    let install = Install { computer, repo: &repo, url: &url, full_name: routines::full_name(&url) };
    let act = |act| repair(computer, checkout, act);
    let mut report = Report { hear, mend: mend.then_some(&act as Mend) };
    computer::look(&install, plugin, &mut report);

    let checks = app_checks::of(computer, &repo, &url, &Api::here);
    let sessions_held = app_checks::no_session_writes_code(&checks);
    for check in checks {
        let found = match check.end {
            End::Passed(found) => Found::Good(found),
            End::Wrong(repair) => Found::Wrong(Repair::Person(repair)),
            End::NotKnown(why) => Found::Wrong(Repair::Person(not_known(&Fault::new(why)))),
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

/// What [`repair()`] can do now for the repository that `checkout` belongs to, with the words for the person. It asks, and
/// changes nothing, here or on GitHub: no sync, no trial of what a token may do, no lock. So it may run by a clock.
pub fn repairable(computer: &Computer, checkout: &Path) -> Result<Vec<(Act, String)>> {
    let url = address(checkout)?;
    let repo = routines::short_name(computer, &url)?;
    let clone = Clone::as_fetched(computer, &repo)?;
    let install = Install { computer, repo: &repo, url: &url, full_name: routines::full_name(&url) };
    let mut found = Vec::new();
    let mut hear = |line: Line| {
        if let Found::Wrong(Repair::Pulsar(act, words)) = line.found {
            found.push((act, format!("{}: {words}", line.item)));
        }
    };
    let mut report = Report { hear: &mut hear, mend: None };
    hosted::plan(&clone, &mut report);
    page::repairable(&install, &mut report);
    Ok(found)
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
