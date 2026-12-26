//! Until when an account waits, after a session of it reached the usage limit: one file for each account of this computer.
//!
//! The moment comes out of a message of the coding agent, so it is data from outside. Only one that is still to come, and no
//! more than [`LONGEST`] ahead, is kept. No other computer reads it: it learns of the limit by one session of its own.
use std::path::{Path, PathBuf};

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use crate::{Computer, Fault, Result, files, text};

/// A weekly limit is the longest one. A later time would stop the agents for no reason.
pub const LONGEST: SignedDuration = SignedDuration::from_hours(8 * 24);

/// One file for one account, however its folder is named: two names of one folder lead to the same file.
fn path(computer: &Computer, account: &Path) -> PathBuf {
    let folder = account.canonicalize().unwrap_or_else(|_| account.to_path_buf());
    let name = folder.to_string_lossy().replace('%', "%25").replace('/', "%2F");
    computer.state.join("limits").join(name)
}

/// The moment by the clock of this computer, as a person reads it.
pub fn words(moment: Timestamp) -> String {
    moment.to_zoned(TimeZone::system()).strftime("%-d %B, %H:%M").to_string()
}

/// Keep that the account waits until `until`. False when the moment is none to wait for, and then nothing changes.
pub fn note(computer: &Computer, account: &Path, until: Timestamp) -> Result<bool> {
    let ahead = until.duration_since(Timestamp::now());
    if !ahead.is_positive() || ahead > LONGEST {
        return Ok(false);
    }
    files::write_whole(&path(computer, account), &text::json(&json!({"until": until.as_second()})))?;
    Ok(true)
}

/// Until when the account waits now. None when nothing holds it, also once the moment came. A note that cannot be read is a
/// fault: nobody can tell whether a session would do any work.
pub fn until(computer: &Computer, account: &Path) -> Result<Option<Timestamp>> {
    let file = path(computer, account);
    let damaged = || Fault::at(&file, "is damaged: it does not say until when the account waits. `pulsar resume` in a terminal removes it");
    let Some(note) = files::object(&file).map_err(|_| damaged())? else { return Ok(None) };
    let until = note.get("until").and_then(Value::as_i64).and_then(|second| Timestamp::from_second(second).ok()).ok_or_else(damaged)?;
    let ahead = until.duration_since(Timestamp::now());
    if ahead > LONGEST {
        return Err(damaged());
    }
    Ok(ahead.is_positive().then_some(until))
}

/// When the wait was noted: the time of its file.
pub fn noted(computer: &Computer, account: &Path) -> Option<Timestamp> {
    Timestamp::try_from(std::fs::metadata(path(computer, account)).ok()?.modified().ok()?).ok()
}

/// End the wait. Returns whether there was a note.
pub fn lift(computer: &Computer, account: &Path) -> Result<bool> {
    let file = path(computer, account);
    let there = file.exists();
    files::remove(&file)?;
    Ok(there)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systemd::Systemd;

    fn computer(at: &Path) -> Computer {
        Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, vec![])
    }

    fn in_hours(hours: i64) -> Timestamp {
        Timestamp::from_second((Timestamp::now() + SignedDuration::from_hours(hours)).as_second()).expect("a moment")
    }

    #[test]
    fn a_wait_holds_each_name_of_one_account_and_no_other() {
        let folder = tempfile::tempdir().expect("a folder");
        let here = computer(folder.path());
        let (account, other, link) = (folder.path().join("a"), folder.path().join("b"), folder.path().join("c"));
        std::fs::create_dir_all(&account).expect("a folder");
        std::os::unix::fs::symlink(&account, &link).expect("a link");
        let then = in_hours(3);
        assert_eq!(note(&here, &link, then), Ok(true));
        assert_eq!(until(&here, &account), Ok(Some(then)));
        assert_eq!(until(&here, &other), Ok(None));
        assert_eq!(lift(&here, &account), Ok(true));
        assert_eq!(until(&here, &link), Ok(None));
        assert_eq!(lift(&here, &account), Ok(false));
    }

    #[test]
    fn a_time_that_is_past_or_more_than_8_days_ahead_sets_no_wait() {
        let folder = tempfile::tempdir().expect("a folder");
        let here = computer(folder.path());
        for hours in [-1, 0, 8 * 24 + 1, 24 * 400] {
            assert_eq!(note(&here, folder.path(), in_hours(hours)), Ok(false), "{hours}");
            assert_eq!(until(&here, folder.path()), Ok(None));
        }
        assert_eq!(note(&here, folder.path(), in_hours(8 * 24 - 1)), Ok(true));
    }

    #[test]
    fn a_wait_that_is_over_holds_nothing_and_a_damaged_note_is_told() {
        let folder = tempfile::tempdir().expect("a folder");
        let here = computer(folder.path());
        let file = path(&here, folder.path());
        files::write_whole(&file, r#"{"until": 100}"#).expect("an old note");
        assert_eq!(until(&here, folder.path()), Ok(None));
        for damaged in ["not json", "{}", r#"{"until": "soon"}"#, r#"{"until": 253402207200}"#] {
            files::write_whole(&file, damaged).expect("a note");
            assert!(until(&here, folder.path()).is_err_and(|fault| fault.to_string().contains("is damaged")), "{damaged}");
        }
        assert_eq!(lift(&here, folder.path()), Ok(true));
        assert_eq!(until(&here, folder.path()), Ok(None));
    }
}
