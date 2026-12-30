//! Connect a repository of this computer with the control page, and take it off again. Each condition is looked at before
//! anything is written: a page that a session could reach, or that somebody else controls, is not set up.
use base::messages::Messages;
use base::repository::Clone;
use base::routines::{self, full_name};
use base::text::pattern;
use base::{Computer, Fault, Result, consent, fail, files, tables, text, trouble};
use desk::identity::{Identity, NAMES};
use github::{Gh, Policy, data};
use guard::trust::Account;
use serde_json::json;

use crate::devices;
use crate::github_api::{ask, make};
use crate::publish::{self, place_of};
use crate::secret::{self, Keys, Secret};
use crate::setup::{Setup, readers};
use crate::site;
use crate::statebox::{StateBox, Tree};

/// The page of all users: plain files without project data. What a person sees there comes from their own state repository.
pub const SHARED: &str = "https://lucazzola-pulsar.github.io/";
/// The page looks for this name, in the account of its token.
const STATE_REPO: &str = "pulsar-state";
pub const TIMER: &str = "page";
/// One look at most, with an interview in it: then the timer starts a new one.
const LOOK_HOURS: u32 = 6;

/// The person who sets the page up, or nobody at a terminal.
pub struct Person<'a> {
    pub hears: &'a dyn Fn(&str),
    /// Their yes to a new private repository of this name.
    pub lets_make: &'a dyn Fn(&str) -> bool,
    /// Their name for this computer, "" for the one that is offered.
    pub names: &'a dyn Fn(&str) -> String,
    /// The code of another computer of theirs, which seals the page already. None when nobody is there.
    pub code: &'a dyn Fn() -> Option<String>,
}

impl Person<'_> {
    fn passed(&self, what: &str, more: &str) {
        (self.hears)(&if more.is_empty() { format!("pass  {what}") } else { format!("pass  {what}: {more}") });
    }
}

/// What a person asked for.
pub struct Wish<'a> {
    pub repo: &'a str,
    /// The page's address when it is another one than before, "" for the usual one.
    pub address: Option<&'a str>,
    /// The name of this computer on the page, "" to be asked.
    pub name: &'a str,
    /// The state repository that they expect, "" when they named none.
    pub state_repo: &'a str,
}

pub struct Connected {
    /// The state repository.
    pub full: String,
    /// Whether the page showed something before.
    pub was_used: bool,
}

fn needs(good: bool, what: &str, why: impl FnOnce() -> String) -> Result<()> {
    if good { Ok(()) } else { fail(format!("{what}: {}", why())) }
}

/// Set the page up for a repository: its state goes to the private state repository, and this computer looks for requests.
pub fn connect(computer: &Computer, wish: &Wish, person: &Person) -> Result<Connected> {
    // One that cannot be read is set up again.
    let mut setup = Setup::read(computer).ok().flatten().unwrap_or_default();
    if let Some(address) = wish.address {
        setup.0.remove("site");
        setup.0.insert("address".into(), checked_address(address)?.into());
    }
    let url = routines::address_of(computer, wish.repo)?;
    let project = full_name(&url);
    // Also one whose setup failed after its merge: the page is where the person looks.
    let failed = !trouble::under(computer, wish.repo, "setup").is_empty();
    let runs = !project.is_empty() && (failed || !routines::of(computer, wish.repo).is_empty());
    needs(runs, &format!("{} runs with pulsar here", wish.repo), || "run `pulsar setup` in the repository first".into())?;
    person.passed(&format!("{} runs with pulsar here", wish.repo), "");

    let me = ask("user")?;
    needs(me.status == 200, "the `gh` login of this computer", || "run `gh auth login`".into())?;
    let me: Account = data::read(me.body, "user")?;
    person.passed("the `gh` login of this computer", &me.login);
    let full = format!("{}/{STATE_REPO}", me.login);
    if full.eq_ignore_ascii_case(&project) {
        return fail(format!("{full} is the page's own repository: it gets no agents"));
    }
    let clone = Clone::open(computer, wish.repo, &url)?;
    let waits = consent::check(computer, &clone).err(); // the person's own change of `[trust]` is taken here
    let policy = Policy::accepted(computer, &Gh::at(&clone.folder), &clone)?;
    let may = "your login may control pulsar in this repository";
    needs(policy.may_control(&me), may, || {
        waits.map_or_else(|| format!("name {} in `[trust] control` of .skills/pulsar/config.toml", me.login), |why| why.to_string())
    })?;
    person.passed(may, "");

    let is_there = ask(&format!("repos/{full}"))?.status != 404;
    if is_there && !["", &full].contains(&wish.state_repo) {
        return fail(format!("the state repository is {full}, not {}", wish.state_repo));
    }
    if !is_there {
        if !(person.lets_make)(&full) {
            return fail(format!(
                "nothing was made. The page needs one private repository, {full}, for what it shows. Pulsar makes it after your yes: \
                 `pulsar page --create {full}`"
            ));
        }
        let about = "What pulsar's control page shows. Pulsar writes it; keep it private.";
        make(
            "user/repos",
            &json!({"name": STATE_REPO, "private": true, "has_issues": false, "has_wiki": false, "has_projects": false, "description": about}),
        )?;
    }
    let state = StateBox::of(computer, &full);
    state.private()?;
    person.passed("the state repository is private", &full);
    let readers = readers(computer, wish.repo, &url, &full)?;
    needs(readers.is_empty(), "no agent session reaches it", || {
        let who = readers.join(", ");
        format!("the token of {who} sessions can read it, and it must open the project's repository alone: `pulsar app` checks the app")
    })?;
    person.passed("no agent session reaches it", "");

    let before = state.fetch(&publish::written_blobs(&state))?;
    // Before anything is written: a wrong code leaves all as it was.
    // Its own states do not count: a computer that lost its secret, and is the only one, makes a new one.
    let own = format!(".{}/", Identity::here(computer)?.id);
    let mut others = state.sealed_states(&before)?;
    others.retain(|(place, _)| !place.contains(&own));
    // One that another computer replaced is given up first, so that the person is asked for the new one.
    if let Some(old) = Secret::read(computer)?
        && let Some(note) = before.files.get(&old.keys().note_path())
        && old.keys().says_changed(&state.read(Some(note))?)
    {
        Secret::give_up(computer)?;
    }
    // A secret that this computer did not have is not the one of its devices: the next one was made, or typed.
    let had_secret = Secret::read(computer)?.is_some();
    let (secret, is_new) = secret::of_the_page(computer, &others, person.code)?;
    let name = name_it(computer, wish.name, &state, &before, &secret.keys(), person)?;
    person.passed("the name of this computer on the page", &name);
    secret.keep(computer)?;
    person.passed("the page is sealed: GitHub cannot read it", "");
    // One that cannot be read is replaced first. Then only what belongs here changes, on top of what is there now.
    if !matches!(Setup::read(computer), Ok(Some(_))) {
        setup.0.insert("state_repo".into(), full.clone().into());
        setup.write(computer)?;
    }
    let address = wish.address.map(|_| setup.0.get("address").cloned().unwrap_or_default());
    let setup = Setup::update(computer, |now| {
        if let Some(address) = address {
            now.0.remove("site");
            now.0.insert("address".into(), address);
        }
        // The repositories as they are now: another process may have changed the list while the person was asked.
        let mut repos = if ["", &full].contains(&now.state_repo()) { now.repos() } else { Vec::new() };
        repos.push(wish.repo.into());
        repos.sort();
        repos.dedup();
        now.0.insert("state_repo".into(), full.clone().into());
        now.0.insert("repos".into(), repos.into());
        if !had_secret {
            devices::all_again(now);
        }
        if is_new {
            // A device that was signed in before has no secret. The next sign-in says so.
            now.0.insert("sign_in_needed".into(), true.into());
        }
    })?;
    publish::publish_after_the_loop(computer, &setup, wish.repo)?;
    person.passed("the state is written", &format!("{}/state.json", place_of(computer, &url)?));
    keep_looking(computer)?;
    person.passed("this computer looks for requests each minute", "");
    Ok(Connected { full, was_used: before.files.keys().any(|path| path.ends_with("/state.json")) })
}

/// The timer that looks for the page's requests, each minute.
pub fn keep_looking(computer: &Computer) -> Result<()> {
    let env = [("PATH".to_string(), routines::unit_path(computer))];
    computer.timer.install_each_minute(TIMER, &computer.installed(), &["page-look"], &env, LOOK_HOURS)
}

fn checked_address(address: &str) -> Result<&str> {
    let address = address.trim_end();
    if address.is_empty() || pattern(r"\Ahttps://[\w.-]+(:\d+)?(/[\w./~-]*)?\z").is_match(address) {
        return Ok(address);
    }
    fail("the address starts with https:// and holds no query")
}

/// The name of this computer, which tells it from the person's others. It is asked for once.
fn name_it(computer: &Computer, wanted: &str, state: &StateBox, before: &Tree, keys: &Keys, person: &Person) -> Result<String> {
    let mine = Identity::here(computer)?;
    let states = before.files.keys().filter(|path| path.ends_with("/state.json"));
    let others = states.flat_map(|path| state.computers_in(before, path, Some(keys))).filter(|one| one["id"] != mine.id.as_str());
    let used: Vec<String> = others.filter_map(|one| one["name"].as_str().map(str::to_string)).collect();
    let is_free = |name: &&str| !used.iter().any(|one| one == name);
    let free = std::iter::once(mine.name.as_str()).chain(NAMES).find(is_free).unwrap_or(&mine.name).to_string();
    let said = if wanted.is_empty() && !mine.is_named { (person.names)(&free) } else { wanted.to_string() };
    let name = Some(said.trim().to_string()).filter(|name| !name.is_empty()).unwrap_or(free);
    if !pattern(r"\A\w[\w .-]{0,39}\z").is_match(&name) || !is_free(&name.as_str()) {
        return fail(format!(
            "the name of this computer: `{}` is taken by another one of yours, or is not up to 40 letters, digits and spaces",
            text::plain_line(&name)
        ));
    }
    Identity::rename(computer, &name)?;
    Ok(name)
}

/// Bring the page to an address of the person's own as well, at an organization that holds nothing else. `wait`: how long
/// GitHub may take to show it.
pub fn give_site(computer: &Computer, org: &str, wait: std::time::Duration, person: &Person) -> Result<()> {
    let is_there = site::publish(computer, org, wait)?;
    let address = site::address_of(org);
    let more = [("site", org.to_string()), ("address", address.clone()), ("site_files", site::stamp_of(&site::files_of(org)))];
    Setup::update(computer, |setup| setup.0.extend(more.map(|(key, value)| (key.to_string(), value.into()))))?;
    let later = if is_there { "" } else { " (GitHub shows it in a few minutes)" };
    person.passed("the page has an address of its own", &format!("{address}{later}"));
    Ok(())
}

/// A new secret for the page, after a device was lost: no device and no request of the old one does anything here any more,
/// nor on another computer once it has read the note. Returns the setup, whose devices all sign in again.
pub fn new_secret(computer: &Computer, person: &Person) -> Result<Setup> {
    // With the last repository off the page, the devices stay signed in, so one of them can still be lost.
    let shown = Setup::read(computer)?.filter(|setup| !setup.state_repo().is_empty());
    let Some(setup) = shown else { return fail("the control page is not set up here: run `pulsar page`") };
    let old = Secret::need(computer)?;
    let late = publish::change_secret(computer, &setup, &old, &Secret::new()?)?;
    let setup = Setup::update(computer, |setup| {
        devices::all_again(setup);
        setup.0.insert("sign_in_needed".into(), true.into());
    })?;
    for late in late {
        (person.hears)(&format!("note  the new secret holds, and this state is written later: {late}"));
    }
    person.passed("the page has a new secret", "no device and no request from before it does anything here");
    (person.hears)(
        "      Each other computer of yours gives the old one up at its next look, and then does nothing until you run \
         `pulsar page` there and type the code that `pulsar page --code` shows here.",
    );
    Ok(setup)
}

/// No page for this repository from this computer any more. Another computer can take it at once. Returns what the person hears.
pub fn take_off(computer: &Computer, repo: &str) -> Result<String> {
    let Some((setup, was_shown)) = drop_repo(computer, repo)? else {
        return Ok(format!("{repo}: the control page was not set up here"));
    };
    if was_shown && let Err(fault) = routines::address_of(computer, repo).and_then(|url| publish::release(computer, &setup, &url)) {
        let why = fault.first_line();
        computer.tell(format!("note  this computer is still in the state on GitHub: {why}. The page leaves it out after 30 days"));
    }
    Ok(format!(
        "{repo}: the control page gets no more state and sends no more requests. {} stays on GitHub: delete it there if you want",
        setup.state_repo()
    ))
}

/// The half of [`take_off`] on this computer: the page's settings name the repository no more, and with the last one
/// the timer of the page goes. Says what the settings are now and whether they named it, or None with no page here.
pub fn drop_repo(computer: &Computer, repo: &str) -> Result<Option<(Setup, bool)>> {
    let Some(setup) = Setup::read(computer)? else { return Ok(None) };
    let was_shown = setup.shows(repo);
    let setup = Setup::update(computer, |setup| {
        let left: Vec<String> = setup.repos().into_iter().filter(|one| one != repo).collect();
        setup.0.insert("repos".into(), left.into());
    })?;
    let tells = |routine: &base::Routine| Messages::of(computer, routine.repo()).is_ok_and(|messages| messages.on);
    if setup.repos().is_empty() && !routines::all(computer).iter().any(tells) {
        computer.timer.remove(TIMER)?;
    }
    Ok(Some((setup, was_shown)))
}

/// The half on GitHub: this computer's folder for the project at `url` leaves the state repository. It waits `wait` at
/// most for the page's loop, which can stay for hours while a talk goes on.
pub fn release_state(computer: &Computer, setup: &Setup, url: &str, wait: std::time::Duration) -> Result<()> {
    publish::release_within(computer, setup, url, wait)
}

/// The page's own report needs no model, and the session of a reporter does. It is told once, and never switched off.
pub fn double_report(computer: &Computer, repo: &str) -> Result<Option<String>> {
    let note = computer.state.join("page").join(repo).join("reporter.told");
    let is_double = |one: &&base::Routine| {
        one.enabled()
            && !one.text("schedule").is_empty()
            && one.names("agents").iter().map(|name| routines::agent_in(name)).eq(["reporter"])
    };
    let all = routines::of(computer, repo);
    let Some(name) = all.iter().find(is_double).and_then(|one| one.constellation()).filter(|_| !note.exists()) else { return Ok(None) };
    files::write_whole(&note, "")?;
    Ok(Some(format!(
        "\nThe page shows a report that costs nothing. {name} still runs a paid session each day for its own report, and the page does not \
         show that one.\nNothing was switched off. To stop it: `pulsar set {name}.enabled off`"
    )))
}

/// Where the page is that the phones of this computer's person open.
pub fn address(setup: &Setup) -> &str {
    Some(tables::text(&setup.0, "address")).filter(|address| !address.is_empty()).unwrap_or(SHARED)
}

/// The setup that [`connect`] left.
pub fn after_connect(computer: &Computer) -> Result<Setup> {
    Setup::read(computer)?.ok_or_else(|| Fault::new("the control page is not set up here any more"))
}
