//! How a person ends a run: what is planned, the way back, and the moment when the run takes it.
use std::fs;
use std::io::ErrorKind;

use base::runs::{self, After};
use base::{Computer, Fault, Result, Routine, fail, files, tables, text};
use serde_json::json;

/// A run begins or is over, and with it what a person wished for the one before.
pub fn forget(computer: &Computer, id: &str) -> Result<()> {
    files::remove(&runs::wish_path(computer, id))?;
    files::remove(&runs::taken_path(computer, id))
}

/// The run asks this between two sessions and, with [`After::Round`], between two rounds. A yes takes the wish away in one step
/// of the file system, and so does an undo. Only one of the two finds it: the run ends, or the person hears that it goes on.
pub fn ends(computer: &Computer, id: &str, border: After) -> Result<bool> {
    let (wish, taken) = (runs::wish_path(computer, id), runs::taken_path(computer, id));
    if taken.exists() {
        return Ok(true);
    }
    match runs::wish(computer, id)? {
        Some(After::Session) => {}
        Some(After::Round) if border == After::Round => {}
        _ => return Ok(false),
    }
    match fs::rename(&wish, &taken) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false), // the person was faster
        Err(error) => Err(Fault::at(&wish, error)),
    }
}

/// Plan the end of its run. Returns what the person hears.
pub fn plan(computer: &Computer, routine: &Routine, after: After) -> Result<String> {
    let name = routine.constellation().unwrap_or_default();
    let Some(active) = runs::active(computer, routine)? else { return fail(format!("{name} does not run now.")) };
    let after = match after {
        After::Session => "session",
        After::Round => "round",
    };
    files::write_whole(&runs::wish_path(computer, routine.id()), &text::json(&json!({"after": after})))?;
    Ok(format!("{name} {}.", runs::planned_end(computer, routine.id(), &active)?))
}

/// Take the plan back. Returns what the person hears when the run goes on, and a fault when it does not.
pub fn undo(computer: &Computer, routine: &Routine) -> Result<String> {
    let (name, wish) = (routine.constellation().unwrap_or_default(), runs::wish_path(computer, routine.id()));
    let found = match fs::remove_file(&wish) {
        Ok(()) => true,
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => return Err(Fault::at(&wish, error)),
    };
    let Some(active) = runs::active(computer, routine)? else {
        return fail(format!("It is too late: the run of {name} has ended."));
    };
    if runs::taken_path(computer, routine.id()).exists() {
        return fail(format!("It is too late: {name} ends now. Start it again after that."));
    }
    if !found {
        return fail(format!("No stop is planned for {name}, so there is nothing to undo."));
    }
    let until = (tables::text(&active, "mode") == "restless").then(|| tables::text(&active, "until"));
    let until = until.and_then(|until| until.parse::<jiff::civil::DateTime>().ok());
    Ok(format!("{name} goes on{}.", until.map_or_else(String::new, |until| until.strftime(" until %d %B, %H:%M").to_string())))
}
