//! What the page's loop keeps right after each look: the person's own site has the files of this version, and the page that
//! the phones open is the one of this version.
use std::time::Duration;

use base::computer::seconds_now;
use base::text::json;
use base::version::Version;
use base::{Computer, Result, files, tables, trouble};
use serde_json::{Value, json};

use crate::connect::{self, SHARED};
use crate::setup::Setup;
use crate::site::{self, Changed};
use crate::token::TOKENS;

/// The organization that holds the page which all people share.
const SHARED_BY: &str = "lucazzola-pulsar";
const DAY: f64 = 86400.0;
const HOUR: f64 = 3600.0;

/// After an update of pulsar, the page that pulsar hosts gets the new files, with no step of a person. Only the installed
/// program does that: one that somebody runs by hand publishes nothing alone.
pub fn renew_site(computer: &Computer) -> Result<()> {
    let Some(setup) = Setup::read(computer)? else { return Ok(()) };
    let org = tables::text(&setup.0, "site").to_string();
    if org.is_empty() {
        return Ok(());
    }
    let stamp = site::stamp_of(&site::files_of(&org));
    let is_old = stamp != tables::text(&setup.0, "site_files") && computer.program()? == computer.installed();
    let looked = setup.0.get("site_looked").and_then(Value::as_f64).unwrap_or(0.0);
    if seconds_now() - looked < if is_old { HOUR } else { DAY } {
        return Ok(());
    }
    let setup = Setup::update(computer, |setup| {
        setup.0.insert("site_looked".into(), seconds_now().into());
    })?;
    let done = if is_old {
        site::publish(computer, &org, Duration::ZERO).and_then(|_| {
            Setup::update(computer, |now| {
                now.0.insert("site_files".into(), stamp.into());
            })
            .map(drop)
        })
    } else {
        site::is_fit(&org) // once a day: whether the page is still alone at its address
    };
    let said = done.map_or_else(
        |fault| format!("The page at {} was not brought up to date: {}", tables::text(&setup.0, "address"), fault.first_line()),
        |()| String::new(),
    );
    for repo in setup.repos() {
        trouble::note(computer, &repo, "site", &said, None)?;
    }
    Ok(())
}

/// Why a device cannot sign in at the page now: it is older than the form of the code that this version makes, so it would
/// refuse each code, with the right characters too. "" when it can, or when nothing says so: a page of another host has no mark.
pub fn why_no_sign_in(address: &str) -> String {
    /// The first page that opens the present form of the code (`crate::seal`).
    const FIRST: &str = "0.4.1";
    if base::computer::variable("PULSAR_NO_PAGE_CHECK").is_some() {
        return String::new();
    }
    let version = site::version_at(address).unwrap_or_default().unwrap_or_default();
    if !Version::of(&version).zip(Version::of(FIRST)).is_some_and(|(there, first)| there < first) {
        return String::new();
    }
    format!(
        "The page at {address} is still the one of pulsar {version}, and it cannot open a new sign-in. Try again in an hour. If the page is \
         your own, `pulsar page` in a repository on it brings it up to date"
    )
}

/// Once a day: whether the page that this computer's phones open holds the files of this version. Who can change them could
/// read the token. A first difference is looked at again after an hour, because GitHub can show the old files for some
/// minutes. Without an answer nothing is said, and it tries again after an hour.
pub fn check_page(computer: &Computer) -> Result<()> {
    let Some(setup) = Setup::read(computer)? else { return Ok(()) };
    if base::computer::variable("PULSAR_NO_PAGE_CHECK").is_some() {
        return Ok(());
    }
    compare(computer, &setup, connect::address(&setup), site::changed)
}

fn compare(computer: &Computer, setup: &Setup, address: &str, changed: impl Fn(&str, &str) -> Result<Changed>) -> Result<()> {
    let file = computer.state.join("page/live.json");
    let version = Version::mine().to_string();
    let mut known = files::note(&file);
    if tables::text(&known, "address") != address || tables::text(&known, "version") != version {
        known.clear();
    }
    let at = known.get("at").and_then(Value::as_f64).unwrap_or(0.0);
    if seconds_now() - at < if tables::says(known.get("sure")) { DAY } else { HOUR } {
        return Ok(());
    }
    let (seen, said) = (tables::says(known.get("seen")), tables::text(&known, "said").to_string());
    let other = tables::text(&known, "other").to_string();
    let found = |sure: bool, said: &str, other: &str, seen: bool| {
        let found =
            json!({"address": address, "version": version, "at": seconds_now(), "sure": sure, "said": said, "other": other, "seen": seen});
        files::write_whole(&file, &json(&found))
    };
    found(false, &said, &other, seen)?; // first: a fault does not make each look try again
    let org = Some(tables::text(&setup.0, "site")).filter(|org| !org.is_empty());
    let org = org.unwrap_or(if address == SHARED { SHARED_BY } else { "" });
    let (odd, other) = match changed(address, org) {
        Ok(Changed::Files(odd)) => (odd, String::new()),
        Ok(Changed::Version(other)) => (Vec::new(), other),
        Err(fault) => {
            computer.warn(format!("the page at {address} was not compared: {}", fault.first_line()));
            return Ok(());
        }
    };
    let said = if odd.is_empty() || !seen {
        String::new()
    } else {
        let more = if odd.len() > 3 { format!(" and {} more", odd.len() - 3) } else { String::new() };
        format!(
            "The page at {address} is not the one of pulsar {version}: {}{more} differ{}. Do not sign in there. If you did not \
             change it, delete the page's tokens on GitHub: {TOKENS}",
            odd[..odd.len().min(3)].join(", "),
            if odd.len() == 1 { "s" } else { "" },
        )
    };
    found(odd.is_empty() || !said.is_empty(), &said, &other, !odd.is_empty())?;
    for repo in setup.repos() {
        trouble::note(computer, &repo, "live", &said, None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;

    use super::*;

    #[test]
    fn a_page_that_differs_twice_is_told_and_one_without_an_answer_is_not() {
        let made = tempfile::tempdir().expect("a folder");
        let timer = Systemd { units: made.path().join("units"), live: false };
        let computer = Computer::at(made.path(), made.path().join("state"), made.path().join("config"), timer, vec![]);
        let table = json!({"state_repo": "acme/pulsar-state", "repos": ["demo"]});
        let setup = Setup(table.as_object().cloned().unwrap_or_default());
        let look = |changed: &dyn Fn(&str, &str) -> Result<Changed>| {
            // As if an hour had passed.
            let file = computer.state.join("page/live.json");
            let mut known = files::note(&file);
            if known.contains_key("at") {
                known.insert("at".into(), 0.into());
                files::write_whole(&file, &json(&known)).expect("the note");
            }
            compare(&computer, &setup, "https://page.example/", changed).expect("a look");
            let said = tables::text(&files::note(&file), "said").to_string();
            (said, trouble::noted(&computer, "demo").len())
        };
        let differs = |_: &str, _: &str| Ok(Changed::Files(vec!["js/main.js"]));
        assert_eq!(look(&differs), (String::new(), 0));
        let (said, told) = look(&differs);
        assert!(said.contains("js/main.js differs") && said.contains("Do not sign in there") && told == 1, "{said}");
        assert_eq!(look(&|_, _| base::fail("no answer")), (said, 1));
        assert_eq!(look(&|_, _| Ok(Changed::Files(Vec::new()))), (String::new(), 0));
    }
}
