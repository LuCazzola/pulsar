//! The commands of the control page.
use std::path::PathBuf;
use std::time::Duration;

use base::{Computer, Fault, Result, computer, fail, routines, tables};
use clap::Args;
use page::connect::{self, Person, Wish as Connect};
use page::publish::{self, Outcome};
use page::show::{self, Wish};

use crate::sign_in::SignIn;
use crate::terminal::{ask, says_yes};

/// So long the first build of a page of one's own may take at GitHub.
const FIRST_BUILD: Duration = Duration::from_secs(5 * 60);

/// It asks for all that it needs. Run it again to add a repository or a phone.
#[derive(Args)]
pub struct Setup {
    #[arg(long, default_value = "")]
    repo: String,
    /// The page shows this repository no more
    #[arg(long, conflicts_with_all = ["name", "create", "address", "site"])]
    off: bool,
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
}

/// Connect a repository with the control page, or take it off.
pub fn page(computer: &Computer, asked: &Setup) -> Result<()> {
    if computer::in_session_of_an_agent() {
        return fail("the control page is the owner's; an agent session does not set it up");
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
    let known = tables::text(&setup.0, "sign_in_ends").to_string();
    let sign_in = SignIn { full: &connected.full, address: &address, known: &known, was_used: connected.was_used };
    if let Some(ends) = sign_in.run(computer)? {
        let mut setup = connect::after_connect(computer)?; // the page's loop can have written it since
        setup.0.insert("sign_in_ends".into(), ends.into());
        setup.write(computer)?;
    }
    Ok(())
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
