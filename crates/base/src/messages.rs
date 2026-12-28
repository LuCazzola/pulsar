//! The switch for pulsar's own message to the person's phone, and the hours in which none goes: for one repository on this
//! computer, under `[messages]` in its settings file.
use jiff::civil::Time;
use serde_json::Value;

use crate::computer::in_session_of_an_agent;
use crate::{Computer, Result, fail, local, set};

/// The hours in which no message goes, by the clock of this computer. They can run over midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quiet {
    from: Time,
    to: Time,
}

impl Quiet {
    /// `22:00-07:00`, and nothing else. A span that begins where it ends is none.
    pub fn read(text: &str) -> Option<Quiet> {
        let time = |part: &str| -> Option<Time> {
            let (hour, minute) = part.split_once(':')?;
            let two = |digits: &str| digits.len() == 2 && digits.bytes().all(|sign| sign.is_ascii_digit());
            (two(hour) && two(minute)).then(|| Time::new(hour.parse().ok()?, minute.parse().ok()?, 0, 0).ok())?
        };
        let (from, to) = text.split_once('-')?;
        let quiet = Quiet { from: time(from)?, to: time(to)? };
        (quiet.from != quiet.to).then_some(quiet)
    }

    pub fn holds(&self, now: Time) -> bool {
        if self.from < self.to { self.from <= now && now < self.to } else { self.from <= now || now < self.to }
    }

    pub fn text(&self) -> String {
        format!("{}-{}", self.from.strftime("%H:%M"), self.to.strftime("%H:%M"))
    }
}

/// What a repository has set. With nothing set, a question calls the owner itself, and pulsar sends nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Messages {
    pub on: bool,
    pub quiet: Option<Quiet>,
}

impl Messages {
    pub fn of(computer: &Computer, repo: &str) -> Result<Messages> {
        Ok(local::read(computer, repo)?.messages)
    }
}

/// Change the switch, the quiet hours or both. An empty text ends the quiet hours. No agent's session can.
pub fn change(computer: &Computer, repo: &str, on: Option<bool>, quiet: Option<&str>) -> Result<Messages> {
    if in_session_of_an_agent() {
        return fail("settings are the owner's; an agent session changes none");
    }
    let quiet = match quiet {
        None => None,
        Some("") => Some(None),
        Some(text) => match Quiet::read(text) {
            Some(quiet) => Some(Some(Value::from(quiet.text()))),
            None => return fail(format!("`{text}` is no span of quiet hours: write it as 22:00-07:00")),
        },
    };
    let _alone = set::one_change(computer, repo)?;
    if let Some(on) = on {
        local::change(computer, repo, "messages", "on", on.then_some(&Value::Bool(true)))?;
    }
    if let Some(quiet) = quiet {
        local::change(computer, repo, "messages", "quiet", quiet.as_ref())?;
    }
    Messages::of(computer, repo)
}

#[cfg(test)]
mod tests {
    use jiff::civil::time;

    use super::*;

    #[test]
    fn quiet_hours_run_over_midnight_and_a_wrong_form_is_none() {
        let night = Quiet::read("22:00-07:00").expect("hours");
        assert!(night.holds(time(22, 0, 0, 0)) && night.holds(time(3, 0, 0, 0)));
        assert!(!night.holds(time(7, 0, 0, 0)) && !night.holds(time(12, 0, 0, 0)));
        let noon = Quiet::read("12:00-13:30").expect("hours");
        assert!(noon.holds(time(13, 29, 0, 0)) && !noon.holds(time(13, 30, 0, 0)) && !noon.holds(time(3, 0, 0, 0)));
        for wrong in ["", "22-07", "22:00", "24:00-07:00", "22:00-22:00", "2:00-07:00", "22:00-07:00 ", "+2:00-07:00", "22:00-07:00-08:00"]
        {
            assert_eq!(Quiet::read(wrong), None, "{wrong}");
        }
    }
}
