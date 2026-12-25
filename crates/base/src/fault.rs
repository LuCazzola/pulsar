//! What ends a command: one text for the person.
use std::fmt;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault(String);

pub type Result<T, E = Fault> = std::result::Result<T, E>;

impl Fault {
    pub fn new(text: impl Into<String>) -> Fault {
        Fault(text.into())
    }

    /// Something went wrong with this file.
    pub fn at(path: &Path, what: impl fmt::Display) -> Fault {
        Fault(format!("{}: {what}", path.display()))
    }

    /// The same in one line, after the words that say what did not work.
    pub fn after(self, what: impl fmt::Display) -> Fault {
        Fault(format!("{what}: {}", self.first_line()))
    }

    /// Its first line, for a message of one line.
    pub fn first_line(&self) -> &str {
        self.0.trim().lines().next().unwrap_or("no reason given")
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        to.write_str(&self.0)
    }
}

pub fn fail<T>(text: impl Into<String>) -> Result<T> {
    Err(Fault::new(text))
}
