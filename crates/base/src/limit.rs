//! Until when an account waits, after a session of it reached the usage limit: one file for each account of this computer.
//!
//! The moment comes out of a message of the coding agent, so it is data from outside. Only one that is still to come, and no
//! more than [`LONGEST`] ahead, is kept. No other computer reads it: it learns of the limit by one session of its own.
//!
//! The clock of this computer can jump back, and the wait would then be longer by the jump. So the note also says when it was
//! written: by that clock (`at`), and by the time since the start of the computer (`up`, of the start `boot`), which never
//! jumps. A jump ahead changes nothing: it can be the correction of a clock that was behind, and a session that starts too
//! early only hears of the limit again.
use std::path::{Path, PathBuf};

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use rustix::time::{ClockId, clock_gettime};
use serde_json::{Value, json};

use crate::{Computer, Fault, Result, files, text};

/// A weekly limit is the longest one. A later time would stop the agents for no reason.
pub const LONGEST: SignedDuration = SignedDuration::from_hours(8 * 24);
/// Less than this between the two clocks is no jump: they are read one after the other, and the network corrects the wall's.
const NO_JUMP: i64 = 60;

/// The seconds since the start of this computer, its sleep included, and which start that was.
fn since_start() -> Option<(i64, String)> {
    let start = files::text(Path::new("/proc/sys/kernel/random/boot_id")).ok()??;
    Some((clock_gettime(ClockId::Boottime).tv_sec, start.trim().to_string()))
}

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
    let mut kept = json!({"until": until.as_second()});
    if let Some((up, boot)) = since_start() {
        (kept["at"], kept["up"], kept["boot"]) = (Timestamp::now().as_second().into(), up.into(), boot.into());
    }
    files::write_whole(&path(computer, account), &text::json(&kept))?;
    Ok(true)
}

/// Until when the account waits now, on the clock as it reads now. None when nothing holds it, also once the moment came. A note
/// that cannot be read is a fault: nobody can tell whether a session would do any work.
pub fn until(computer: &Computer, account: &Path) -> Result<Option<Timestamp>> {
    Ok(wait(computer, account)?.map(|wait| wait.until))
}

/// A wait that holds an account now.
pub struct Wait {
    pub until: Timestamp,
    /// The clock of this computer went back since the limit was noted, and `until` allows for that.
    pub jumped: bool,
}

/// The same as [`until`], with what a person should know of it. No jump of the clock makes a wait longer.
pub fn wait(computer: &Computer, account: &Path) -> Result<Option<Wait>> {
    let file = path(computer, account);
    let damaged = || Fault::at(&file, "is damaged: it does not say until when the account waits. `pulsar resume` in a terminal removes it");
    let Some(note) = files::object(&file).map_err(|_| damaged())? else { return Ok(None) };
    let second = |key: &str| note.get(key).and_then(Value::as_i64);
    let mut until = second("until").ok_or_else(damaged)?;
    let now = Timestamp::now().as_second();
    let mut jumped = false;
    // A note of an older version has the moment alone.
    if let Some(at) = second("at") {
        let same_start = since_start().filter(|(_, boot)| note.get("boot").and_then(Value::as_str) == Some(boot));
        // After another start nobody knows how long the computer was off, so it counts as no time.
        let passed = same_start.zip(second("up")).map(|((up, _), then)| up.saturating_sub(then));
        let went = now.saturating_sub(at).saturating_sub(passed.unwrap_or(0));
        // With no time since the start to compare, only a clock that reads less than at the note did surely go back.
        jumped = went <= -NO_JUMP;
        if jumped {
            until = until.saturating_add(went);
        }
    }
    let until = Timestamp::from_second(until).map_err(|_| damaged())?;
    let ahead = until.duration_since(Timestamp::now());
    if ahead > LONGEST {
        return Err(damaged());
    }
    Ok(ahead.is_positive().then_some(Wait { until, jumped }))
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
