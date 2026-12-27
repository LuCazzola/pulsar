//! The control page: who may ask for something there, its private state repository, and whether this computer keeps it going.
use base::computer::seconds_now;
use base::repository::Clone;
use base::text::plain_line;
use base::version::Version;
use base::{Result, files, tables};
use github::gh::Gh;
use github::trust::Policy;
use page::connect::{self, TIMER};
use page::secret;
use page::setup::Setup;
use page::statebox::StateBox;
use page::{publish, site};
use run::preflight;

use super::{Act, Found, Install, Repair, Report, not_known};

const PAGE: &str = "the control page";
/// The page's loop writes at least this often, in minutes.
const FRESH: f64 = 20.0;

/// `clone` is None when nobody can read the repository's files.
pub fn look(install: &Install, clone: Option<&Clone>, report: &mut Report) {
    let setup = match Setup::read(install.computer) {
        Ok(Some(setup)) if setup.shows(install.repo) => setup,
        Ok(_) => return report.note(PAGE, "not set up here: `pulsar page`"),
        Err(fault) => return report.wrong(PAGE, fault.to_string()),
    };
    if let Some(clone) = clone {
        control(install, clone, report);
    }
    let item = "this computer has the secret of the page";
    match secret::lack(install.computer) {
        why if why.is_empty() => report.good(item, ""),
        why => report.wrong(item, why),
    }
    let state = StateBox::of(install.computer, setup.state_repo());
    repository(install, &state, report);
    let closed = preflight::page_is_closed(install.computer, install.repo, install.url);
    report.done("no agent session reaches the state repository", closed);

    looks_for_requests(install, report);
    last_written(install, &state, report);
    if let Some(org) = Some(tables::text(&setup.0, "site")).filter(|org| !org.is_empty()) {
        report.done("nothing else is at the page's address", site::is_fit(org));
    }
    report.good("the page's address", connect::address(&setup));
    files_of_this_version(install, connect::address(&setup), report);
}

fn control(install: &Install, clone: &Clone, report: &mut Report) {
    let item = "your login may control pulsar in this repository";
    let gh = Gh::at(&clone.folder);
    let may = || -> Result<(bool, String)> {
        let me = gh.me()?;
        Ok((Policy::accepted(install.computer, &gh, clone)?.may_control(&me), me.login))
    };
    match may() {
        Ok((may, login)) => {
            let repair = format!("the page's requests are refused. Name {login} in `[trust] control` of .skills/pulsar/config.toml");
            report.check(item, may, repair);
        }
        Err(fault) => report.note(item, not_known(&fault)),
    }
}

/// Each question needs the answer before it, so the first fault ends them.
fn repository(install: &Install, state: &StateBox, report: &mut Report) {
    const ITEM: &str = "the state repository";
    if let Err(fault) = state.private() {
        return report.wrong(ITEM, fault.to_string());
    }
    report.good("the state repository is private", &state.full);
    let tree = match state.fetch(&publish::written_blobs(state)) {
        Ok(tree) => tree,
        Err(fault) => return report.wrong(ITEM, fault.to_string()),
    };
    let only = "the state repository holds pulsar's files only";
    match tree.odd().first() {
        None => report.good(only, ""),
        Some(odd) => report.note(only, format!("{} is not of pulsar. It stays there, and stops nothing", plain_line(odd))),
    }
    on_the_page(install, state, report);
}

/// The two items of the page that pulsar can repair, without the rest of the look.
pub fn repairable(install: &Install, report: &mut Report) {
    let Ok(Some(setup)) = Setup::read(install.computer) else { return };
    if !setup.shows(install.repo) {
        return;
    }
    looks_for_requests(install, report);
    on_the_page(install, &StateBox::of(install.computer, setup.state_repo()), report);
}

fn looks_for_requests(install: &Install, report: &mut Report) {
    report.mended("this computer looks for the page's requests", || match install.computer.timer.has(TIMER) {
        true => Found::Good(String::new()),
        false => Found::Wrong(Repair::Pulsar(Act::PageTimer, "run `pulsar page`".into())),
    });
}

fn on_the_page(install: &Install, state: &StateBox, report: &mut Report) {
    const ITEM: &str = "this computer is on the page";
    match publish::place_of(install.computer, install.url) {
        Ok(place) => report.mended(ITEM, || {
            // Anew each time: a repair writes between two looks.
            match state.fetch(&publish::written_blobs(state)) {
                Ok(tree) if tree.files.contains_key(&format!("{place}/state.json")) => Found::Good(String::new()),
                Ok(_) => {
                    let words = format!("nothing wrote its state yet: `pulsar publish {}`", install.repo);
                    Found::Wrong(Repair::Pulsar(Act::State, words))
                }
                Err(fault) => Found::Wrong(Repair::Person(fault.to_string())),
            }
        }),
        Err(fault) => report.wrong(ITEM, fault.to_string()),
    }
}

fn last_written(install: &Install, state: &StateBox, report: &mut Report) {
    let now = seconds_now();
    let age = state.last_look().map(|written| (now - written) / 60.0);
    let mut text = age.map_or("none yet".into(), |age| format!("{age:.0} minutes ago"));
    let outage = files::note(&install.computer.state.join("page/outage.json"));
    let why = tables::text(&outage, "why");
    if !why.is_empty() {
        text += &format!(". Since then: {why}");
    }
    let item = "the last state written";
    if age.is_some_and(|age| age < FRESH) { report.good(item, text) } else { report.wrong(item, text) }
}

/// The page's loop compares the page once a day, and notes what it found. Its word counts for the address and the version that
/// it compared, but a warning about the address counts for each version.
fn files_of_this_version(install: &Install, address: &str, report: &mut Report) {
    let item = "the page has the files of this version";
    let live = files::note(&install.computer.state.join("page/live.json"));
    let said = |key: &str| tables::text(&live, key);
    let mine = Version::mine().to_string();
    let here = said("address") == address;
    if here && !said("said").is_empty() {
        report.wrong(item, said("said"));
    } else if !here || said("version") != mine || live.get("sure").is_none_or(|sure| sure != true) {
        report.note(item, "not compared yet");
    } else if !said("other").is_empty() {
        report.note(item, format!("it is of pulsar {}, and this computer has {mine}: it cannot be compared", said("other")));
    } else {
        report.good(item, "");
    }
}
