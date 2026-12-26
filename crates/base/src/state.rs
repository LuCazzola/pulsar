//! What pulsar finds on this computer of a program that it needs, such as a coding agent or a timer.

/// Why a program cannot be used yet, and the one step that repairs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    pub why: String,
    pub fix: String,
}

#[derive(Debug, Default)]
pub struct State {
    pub installed: bool,
    /// "" when it does not tell it.
    pub version: String,
    /// The first thing that is missing. A program with nothing missing is ready.
    pub missing: Option<Missing>,
    /// What could not be measured.
    pub unchecked: Vec<String>,
}

impl State {
    pub fn ready(&self) -> bool {
        self.installed && self.missing.is_none()
    }

    /// The same program with this fault.
    pub fn lacks(self, why: impl Into<String>, fix: impl Into<String>) -> State {
        State { missing: Some(Missing { why: why.into(), fix: fix.into() }), ..self }
    }

    /// Why it is not ready, with the step that repairs it. "" when it is.
    pub fn reason(&self) -> String {
        self.missing.as_ref().map_or_else(String::new, |missing| format!("{}. {}", missing.why, missing.fix).trim().to_string())
    }
}
