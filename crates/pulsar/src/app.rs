//! `pulsar app`: the person gives the agents a GitHub identity of their own, and sees whether it has what it needs.
use std::path::Path;
use std::sync::mpsc::channel;
use std::time::Duration;

use base::repository::Clone;
use base::text::{plain_line, printable};
use base::{Computer, Fault, Result, fail, github as asked, routines, tables};
use github::api::Api;
use github::app::{App, files_of, is_here};
use github::app_checks::{self, Check, End};
use github::newapp::{self, Wanted, install_page, installed, wait_installed};

use crate::terminal;

/// For each of the two buttons.
const PATIENCE: Duration = Duration::from_secs(20 * 60);

/// Whether the app is made, installed, and has all that it needs.
pub fn app(computer: &Computer, named: &str, key: Option<&Path>) -> Result<bool> {
    if base::computer::in_session_of_an_agent() {
        return fail("`pulsar app` is for a person: no agent's session makes the app or takes a key");
    }
    let repo = routines::named_or_here(computer, named)?;
    let url = routines::address_of(computer, &repo)?;
    let Some((owner, name)) = routines::github_name(&url) else {
        return fail(format!("the agents' app needs a GitHub remote, and the remote is {url}"));
    };
    if let Some(key) = key {
        take_key(computer, &repo, &url, key)?;
    } else {
        let done = make(computer, &repo, &url, &owner, &name).map_err(|fault| Fault::new(format!("the agents' GitHub App: {fault}")))?;
        if !done {
            return Ok(false);
        }
    }
    Ok(report(computer, &app_checks::of(computer, &repo, &url, &Api::here)))
}

/// Make the app where this computer has none, and wait until it is installed. Whether both are done.
fn make(computer: &Computer, repo: &str, url: &str, owner: &str, name: &str) -> Result<bool> {
    let (person, browser) = (crate::at_terminal(), terminal::browser());
    let mut opened = false;
    if !is_here(computer, repo) {
        if !person && browser.is_none() {
            return fail(
                "the agents have none yet, and a person makes it: run `pulsar app` in your own terminal on this computer. It takes two \
                 buttons on GitHub",
            );
        }
        let clone = Clone::open(computer, repo, url)?;
        // Without an answer it counts as a person's. When that is wrong, the app belongs to somebody else and is not kept.
        let about = asked::ask(&clone.folder, &format!("repos/{owner}/{name}")).unwrap_or_default();
        let organization = about["owner"]["type"] == "Organization";
        no_second_app(&clone, owner, organization)?;
        let wanted = Wanted { computer, repo, url, owner, name, organization };
        let pasted = if person { terminal::typed() } else { channel().1 };
        let show = |at: &newapp::Addresses| {
            opened = browser.as_ref().is_some_and(|browser| terminal::open(browser, &at.here));
            computer.tell("Give the agents a GitHub identity of their own, a GitHub App. It takes two buttons.");
            if opened {
                computer.tell("1. Your browser opens GitHub. Press \"Create GitHub App\". If the name is taken, add a word to it.");
            } else if person {
                computer.tell(format!(
                    "1. Copy this whole address into your browser, on any computer:\n\n{}\n\n   On GitHub, press \"Create GitHub App\". If \
                     the name is taken, add a word to it.\n2. The browser then goes to a page that it cannot open. That is right. Copy the \
                     address of that page,\n   paste it here, and press Enter:",
                    at.elsewhere
                ));
            } else {
                return fail("no browser opened here. Run `pulsar app` in your own terminal");
            }
            Ok(())
        };
        if newapp::make(&wanted, &Api::here(), PATIENCE, &pasted, show, |fault| computer.tell(format!("{fault}.")))?.is_none() {
            computer.tell("No app came from GitHub. Run `pulsar app` again.");
            return Ok(false);
        }
        computer.tell("pass  the app is made, and its key is on this computer, readable by you only");
    }
    let (app, api) = (App::of(computer, repo)?, Api::here());
    if installed(&app, &api, owner, name)? {
        return Ok(true);
    }
    let login = app.login(computer, repo, &api)?;
    let page = install_page(login.trim_end_matches("[bot]"));
    computer.tell(format!(
        "{}. Install it: {page}\n   Choose \"Only select repositories\", then {owner}/{name}, then \"Install\". This program goes on by itself.",
        if opened { 2 } else { 3 }
    ));
    // The page of this program led the browser there already, when it opened one.
    if let Some(browser) = browser.filter(|_| !opened) {
        terminal::open(&browser, &page);
    }
    let done = wait_installed(&app, &api, owner, name, PATIENCE)?;
    if !done {
        computer.tell(format!("The app is not installed on {owner}/{name} yet. When it is, run `pulsar app` again."));
    }
    Ok(done)
}

/// A second app would be a stranger to the other computers of this project.
fn no_second_app(clone: &Clone, owner: &str, organization: bool) -> Result<()> {
    let config = clone.config()?.unwrap_or_default();
    let named = plain_line(tables::text(tables::table(&config, "identity"), "github_app"));
    if named.is_empty() {
        return Ok(());
    }
    let place = if organization { format!("organizations/{owner}/settings") } else { "settings".into() };
    fail(format!(
        "this project has its app already, `{named}`, and the agents of each computer act as that one. Give this computer a key of its own: \
         {owner} opens https://github.com/{place}/apps/{named}, then \"Credentials\", \"Key pairs\", \"New key\". Then run here: pulsar app \
         --key <the downloaded file>. The Client ID is on the same page"
    ))
}

/// Keep a new key of the app that exists already, for one more computer.
fn take_key(computer: &Computer, repo: &str, url: &str, from: &Path) -> Result<()> {
    if base::computer::variable("CLAUDECODE").is_some() {
        return fail(
            "run `pulsar app --key <file>` in your own terminal, not in a session of a coding agent: the key must never pass through the chat",
        );
    }
    let key = std::fs::read_to_string(from).map_err(|error| Fault::at(from, error))?;
    computer.tell("The app's Client ID, from the page that gave the key:");
    let mut client = String::new();
    std::io::stdin().read_line(&mut client).map_err(|error| Fault::new(format!("no Client ID came: {error}")))?;
    newapp::keep(computer, repo, url, client.trim(), &key)?;
    let [about, kept] = files_of(computer, repo);
    computer.tell(format!(
        "\nsaved {} and {}, readable by you only\ndelete {} now, and every other copy you made: pulsar uses only its own copy",
        about.display(),
        kept.display(),
        from.display()
    ));
    Ok(())
}

/// Each check on a line, and what comes next. Whether all passed.
fn report(computer: &Computer, checks: &[Check]) -> bool {
    for Check { what, end } in checks {
        let (word, more) = match end {
            End::Passed(found) => ("pass", found.clone()),
            End::Wrong(repair) => ("FAIL", repair.clone()),
            End::NotKnown(why) => ("FAIL", format!("not known: {why}")),
        };
        let more = if more.is_empty() { more } else { format!(": {more}") };
        computer.tell(format!("{word}  {what}{more}"));
    }
    let slug = checks.iter().find_map(|check| match &check.end {
        End::Passed(about) if check.what == "the app" => about.split(',').next(),
        _ => None,
    });
    let Some(slug) = slug.filter(|slug| printable(slug) && checks.iter().all(Check::passed)) else { return false };
    computer.tell(format!(
        "\nThe agents now act as {slug}[bot]. Next:\n- `[identity] github_app = \"{slug}\"` in .skills/pulsar/config.toml, through a pull \
         request: `/pulsar:init` writes it, and the owner's workflow then tells the agents' pull requests from yours."
    ));
    true
}
