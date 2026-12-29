//! The commands of the control page.
use std::path::PathBuf;
use std::time::Duration;

use base::{Computer, Fault, Result, computer, fail, routines, tables, text};
use clap::Args;
use page::connect::{self, Person, Wish as Connect};
use page::devices::{self, Devices, LastRequest, Standing};
use page::keep;
use page::publish::{self, Outcome};
use page::secret::Secret;
use page::show::{self, Wish};
use page::site;
use page::token::TOKENS;

use crate::sign_in::{SignIn, SignedIn, show_secret};
use crate::terminal::{ask, line, open_here, says_yes};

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
    /// List the devices that signed in from this computer, and the computers on the page
    #[arg(long, conflicts_with_all = ["off", "name", "create", "address", "site", "repo", "code", "new_secret"])]
    devices: bool,
    /// Shut a lost device out, by its nickname in `--devices`: a new secret, after your yes
    #[arg(long, value_name = "NICKNAME", conflicts_with_all = ["off", "name", "create", "address", "site", "repo", "code", "new_secret", "devices"])]
    lock_out: Option<String>,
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
    if asked.devices {
        return show_devices(computer);
    }
    if let Some(name) = &asked.lock_out {
        return lock_out(computer, name);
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
    let wait = if is_there { FIRST_BUILD } else { Duration::ZERO };
    let (connected, report) = put_on(computer, &wish, &person, asked.site.as_deref(), wait)?;
    if let Some(told) = report {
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

/// Put a repository on the page, for `pulsar page` and for the screen Phones: connect it, and bring a page of one's own up
/// to date. `site`: a new organization for that page. Returns also what the person should hear about a double report.
pub(crate) fn put_on(
    computer: &Computer,
    wish: &Connect,
    person: &Person,
    site: Option<&str>,
    wait: Duration,
) -> Result<(connect::Connected, Option<String>)> {
    let connected = connect::connect(computer, wish, person)?;
    let setup = connect::after_connect(computer)?;
    let site = site.map_or_else(|| tables::text(&setup.0, "site").to_string(), str::to_string);
    if !site.is_empty() && wish.address.is_none() {
        connect::give_site(computer, &site, wait, person)?;
    }
    Ok((connected, connect::double_report(computer, wish.repo)?))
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

/// `pulsar page --devices`.
fn show_devices(computer: &Computer) -> Result<()> {
    let devices = devices::list(computer)?;
    computer.tell("Devices that signed in from this computer. One that signed in from another computer is not in this list.");
    for one in &devices.named {
        let how = standing(one.standing, &one.ends);
        computer.tell(format!("  {:28}  signed in {}, {how}, {}", one.name, one.signed_in, last_request(one.last_request)));
    }
    if let Some((ends, how)) = &devices.unnamed {
        let how = standing(*how, ends);
        computer
            .tell(format!("  A device signed in before pulsar kept this list, so its name is not known: {how}, last request: not known"));
    }
    if devices.named.is_empty() && devices.unnamed.is_none() {
        computer.tell("  none. Sign one in with: pulsar page");
    }
    computer.tell("Only a request counts, such as an answer or a pause: a device that only reads leaves no sign.");
    match devices::computers(computer) {
        Ok(all) => {
            computer.tell("\nComputers on the page:");
            for one in all {
                let seen = one.seen.map_or_else(|| "not known".into(), |seen| seen.strftime("%Y-%m-%d %H:%M UTC").to_string());
                computer.tell(format!("  {:28}  last sign of life: {seen}", one.name));
            }
        }
        Err(fault) => computer.tell(format!("\nThe computers on the page are not known: {}", fault.first_line())),
    }
    Ok(())
}

fn last_request(last: LastRequest) -> String {
    match last {
        LastRequest::NotKnown => "last request: not known".into(),
        LastRequest::NoneYet => "no request yet".into(),
        LastRequest::At(at) => format!("last request: {}", at.strftime("%Y-%m-%d %H:%M UTC")),
    }
}

fn standing(standing: Standing, ends: &str) -> String {
    match standing {
        Standing::SignedIn => format!("good until {ends}"),
        Standing::Ended => format!("ended: its last day was {ends}"),
        Standing::SignInAgain => "must sign in again".into(),
    }
}

/// `pulsar page --lock-out <nickname>`: what follows, then the yes. At a terminal only, since the yes is the person's.
fn lock_out(computer: &Computer, name: &str) -> Result<()> {
    if !crate::at_terminal() {
        return fail("a device is locked out at a terminal only: run `pulsar page --lock-out` in one");
    }
    let others = others_than(&devices::list(computer)?, name)?;
    let others = if others.is_empty() { "none in this list".into() } else { others.join(", ") };
    computer.tell(format!(
        "\nTo lock out `{name}`:\n- The page gets a new secret. No old device and no old request does anything here any more.\n- \
         These devices must sign in again, with `pulsar page`: {others}. So must each one that signed in from another computer.\n- \
         Each other computer of yours needs the new code: `pulsar page --code` shows it here.\n- You delete the token \
         pulsar-page-{name} on GitHub."
    ));
    if !says_yes(&format!("\nLock out `{name}`?")) {
        return fail("nothing is changed");
    }
    let person = Person { hears: &|line| computer.tell(line), lets_make: &|_| false, names: &|_| String::new(), code: &|| None };
    devices::lock_out(computer, name, &person)?;
    computer.tell(format!("`{name}` is locked out. Now delete its token pulsar-page-{name} on GitHub. Pulsar cannot delete it:\n{TOKENS}"));
    open_here(TOKENS);
    Ok(())
}

/// The devices that must sign in again after a lock-out of `name`. Refused for a name that is not in the list.
pub(crate) fn others_than(devices: &Devices, name: &str) -> Result<Vec<String>> {
    if !devices.named.iter().any(|one| one.name == name) {
        let name = text::plain_line(name);
        return fail(format!("no device `{name}` is in the list: `pulsar page --devices` shows them"));
    }
    let mut others: Vec<String> = devices.named.iter().filter(|one| one.name != name).map(|one| one.name.clone()).collect();
    if devices.unnamed.is_some() {
        others.push("the device without a name".into());
    }
    Ok(others)
}

/// Sign a device in, and note that one is.
fn sign_in(computer: &Computer, full: &str, address: &str, known: &str, was_used: bool) -> Result<()> {
    let why_not = keep::why_no_sign_in(address);
    if !why_not.is_empty() {
        return fail(why_not);
    }
    let secret = Secret::need(computer)?;
    let devices = devices::list(computer)?;
    let note = |done: &SignedIn| devices::note_sign_in(computer, &done.device, &done.ends, &done.mark);
    SignIn { full, address, known, was_used, secret: &secret, devices: &devices, note: &note }.run(computer)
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
