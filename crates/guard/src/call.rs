//! A tool call in pulsar's own words. The module of a coding agent makes it from what that agent hands a hook.
use std::path::{Path, PathBuf};

/// A call, and the folder in which it was made.
#[derive(Debug)]
pub struct Asked {
    pub call: Call,
    pub cwd: Option<PathBuf>,
    /// The session shows no question about a permission, so nobody would answer one.
    pub unasked: bool,
}

#[derive(Debug)]
pub enum Call {
    /// A command for the shell.
    Command(String),
    Files(Files),
    Subagent(Subagent),
    /// A tool of the session that touches no file, no program and no network by itself.
    Plain,
    /// A tool that pulsar does not know. No guard can say what it does.
    Other(String),
}

/// What a file tool asks for.
#[derive(Debug)]
pub struct Files {
    pub act: Act,
    /// As the agent wrote them. A search can have none: it looks in the folder of the call.
    pub paths: Vec<String>,
    /// Of a search by name, which can begin with a folder.
    pub pattern: String,
    /// What a [`Act::Write`] puts into the file.
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Read,
    Edit,
    Write,
    Search,
}

impl Act {
    pub fn changes(self) -> bool {
        matches!(self, Act::Edit | Act::Write)
    }
}

#[derive(Debug, Default)]
pub struct Subagent {
    pub model: String,
    pub effort: String,
    /// It takes over the whole talk of the session.
    pub fork: bool,
    /// What it is started with besides, by name.
    pub unknown: Vec<String>,
}

impl Asked {
    /// The folder of the call, or the working copy.
    pub fn folder<'a>(&'a self, work: &'a Path) -> &'a Path {
        self.cwd.as_deref().unwrap_or(work)
    }
}
