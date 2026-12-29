//! The commands of the control page.
use std::path::PathBuf;
use std::time::Duration;

use base::{Computer, Fault, Result, computer, fail, routines, tables};
use clap::Args;
use page::connect::{self, Person, Wish as Connect};
use page::keep;
use page::publish::{self, Outcome};
use page::secret::Secret;
use page::show::{self, Wish};
use page::site;

use crate::sign_in::{SignIn, show_secret};
use crate::terminal::{ask, line, says_yes};

/// So long the first build of a page of one's own may take at GitHub.
const FIRST_BUILD: Duration = Duration::from_secs(5 * 60);

/// And so long a page may take that is there already: GitHub keeps the old files for 10 minutes.
const BRING_OUT: Duration = Duration::from_secs(12 * 60);

/// It asks for all that it needs. Run it again to add a repository or a phone.
#[derive(Args)]
pub struct Setup {
    #[arg(long, default_value = "")]
    repo: String,
    /// The page shows this repository no more
    #[arg(long, conflicts_with_all = ["name", "create", "address", "site"])]
    off: bool,
    /// Show the code that another computer of yours asks for, and do nothing else
    #[arg(long, conflicts_with_all = ["off", "name", "create", "address", "site", "repo"])]
    code: bool,
    /// After a lost device: a new secret, so that no old device and no old request does anything
    #[arg(long, conflicts_with_all = ["off", "name", "create", "address", "site", "repo", "code"])]
    new_secret: bool,
    /// The name of this computer on the page
    #[arg(long, default_value = "")]
    name: String,
    /// Your yes to a new private repository of this name, `<your login>/pulsar-state`
    #[arg(long, value_name = "OWNER/NAME", default_value = "")]
    create: String,
    /// Another address of the page, "" for the usual one
    #[arg(long, value_name = "URL")]
    address: Option<String>,
    /// A page of your own, at an organization that holds nothing else
    #[arg(long, value_name = "ORGANIZATION", conflicts_with = "address")]
    site: Option<String>,
    /// For a release: bring this version's page to the site of an organization, and change nothing on this computer
    #[arg(long, value_name = "ORGANIZATION", hide = true, conflicts_with_all = ["off", "name", "create", "address", "site", "repo", "code", "new_secret"])]
    bring_out: Option<String>,
}

/// Connect a repository with the control page, or take it off.
pub fn page(computer: &Computer, asked: &Setup) -> Result<()> {
    if computer::in_session_of_an_agent() {
        return fail("the control page is the owner's; an agent session does not set it up");
    }
    if let Some(org) = &asked.bring_out {
        if !site::publish(computer, org, BRING_OUT)? {
            return fail(format!("{} does not show the page of this version yet. Try again", site::address_of(org)));
        }
        computer.tell(format!("{} shows the page of this version", site::address_of(org)));
        return Ok(());
    }
    if asked.code {
        if !crate::at_terminal() {
            return fail("the code is shown at a terminal only: run `pulsar page --code` in one");
        }
        return show_secret(&Secret::need(computer)?);
    }
    if asked.new_secret {
        return new_secret(computer);
    }
    let repo = routines::named_or_here(computer, &asked.repo)?;
    if asked.off {
        computer.tell(connect::take_off(computer, &repo)?);
        return Ok(());
    }
    let is_there = crate::at_terminal();
    let question = |full: &str| format!("Create the PRIVATE repository {full} on GitHub? It holds what the page shows.");
    let person = Person {
        hears: &|line| computer.tell(line),
        lets_make: &|full| if asked.create.is_empty() { is_there && says_yes(&question(full)) } else { asked.create == full },
        names: &|free| {
            let question = format!("The name of this computer on the page. People who can read the project see it too. [{free}] ");
            if is_there { ask(&question).unwrap_or_default() } else { String::new() }
        },
        code: &|| {
            let question =
                "Another computer of yours seals the page. On it, run `pulsar page --code`, and type that code here (it does not show): ";
            is_there.then(|| line(question, false).ok()).flatten()
        },
    };
    let wish = Connect { repo: &repo, address: asked.address.as_deref(), name: &asked.name, state_repo: &asked.create };
    let connected = connect::connect(computer, &wish, &person)?;
    let setup = connect::after_connect(computer)?;
    let site = asked.site.clone().unwrap_or_else(|| tables::text(&setup.0, "site").into());
    if !site.is_empty() && asked.address.is_none() {
        connect::give_site(computer, &site, if is_there { FIRST_BUILD } else { Duration::ZERO }, &person)?;
    }
    if let Some(told) = connect::double_report(computer, &repo)? {
        computer.tell(told);
    }
    let setup = connect::after_connect(computer)?;
    let address = connect::address(&setup).to_string();
    computer.tell(format!("\nThe page: {address}"));
    if !is_there {
        computer.tell("Sign your phone in: run `pulsar page` in a terminal.");
        return Ok(());
    }
    // A sign-in from before the page was sealed opens nothing any more.
    let needed = tables::says(setup.0.get("sign_in_needed"));
    if needed && connected.was_used {
        computer.tell("\nThe page is sealed now. Each device that was signed in signs in once more.");
    }
    let known = if needed { String::new() } else { tables::text(&setup.0, "sign_in_ends").to_string() };
    sign_in(computer, &connected.full, &address, &known, connected.was_used && !needed)
}

/// `pulsar page --new-secret`: the secret, then the sign-in of a device that gets it. At a terminal only, since it shows the code.
fn new_secret(computer: &Computer) -> Result<()> {
    if !crate::at_terminal() {
        return fail("a new secret is shown at a terminal only: run `pulsar page --new-secret` in one");
    }
    let person = Person { hears: &|line| computer.tell(line), lets_make: &|_| false, names: &|_| String::new(), code: &|| None };
    let setup = connect::new_secret(computer, &person)?;
    sign_in(computer, setup.state_repo(), connect::address(&setup), "", false)
}

/// Sign a device in, and note that one is.
fn sign_in(computer: &Computer, full: &str, address: &str, known: &str, was_used: bool) -> Result<()> {
    let why_not = keep::why_no_sign_in(address);
    if !why_not.is_empty() {
        return fail(why_not);
    }
    let secret = Secret::need(computer)?;
    let note = |ends: &str| {
        let mut setup = connect::after_connect(computer)?; // the page's loop can have written it since
        setup.0.remove("sign_in_needed");
        setup.0.insert("sign_in_ends".into(), ends.into());
        setup.write(computer)
    };
    SignIn { full, address, known, was_used, secret: &secret, note: &note }.run(computer)
}

/// One for each task: the control page shows the last one. A question that you ask later on the same issue carries it too.
#[derive(Args)]
pub struct Show {
    /// png, jpg, webp, gif, mp4 or webm, from the working copy, 8 MB at most
    file: Option<PathBuf>,
    /// The same picture before the change
    #[arg(long, value_name = "FILE")]
    before: Option<PathBuf>,
    /// Numbers that the page draws: {"type": "line" or "bar", "unit": "s", "x": ["Mon", "Tue"], "series": [{"name": "a", "values": [1, 2], "main": true}]}
    #[arg(long, value_name = "FILE")]
    chart: Option<PathBuf>,
    /// 10 words at most
    #[arg(long)]
    title: String,
    /// One plain sentence: what the person sees in it
    #[arg(long)]
    text: String,
    /// The issue
    #[arg(long, value_name = "N")]
    task: u64,
}

pub fn show(computer: &Computer, asked: &Show) -> Result<()> {
    let Some(note) = computer::variable("PULSAR_SESSION").map(PathBuf::from) else {
        return fail("`pulsar show` works in an agent session, and this is not one");
    };
    let wish = Wish {
        file: asked.file.as_deref(),
        before: asked.before.as_deref(),
        chart: asked.chart.as_deref(),
        title: &asked.title,
        text: &asked.text,
        task: asked.task,
    };
    show::show(&note.with_file_name("work"), &wish).map_err(|why| Fault::new(format!("nothing is shown: {}", why.first_line())))?;
    computer.tell(format!("it goes on the page with #{} after this session. The page shows the last one of each task", asked.task));
    Ok(())
}

/// Returns whether nothing failed.
pub fn publish(computer: &Computer, repo: &str) -> bool {
    let outcome = publish::publish(computer, repo);
    computer.tell(format!("{repo}: state {outcome}"));
    !matches!(outcome, Outcome::Failed(_))
}
