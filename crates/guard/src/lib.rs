//! The guards of an agent's session: what a tool call may do, and who is trusted.
//!
//! The program starts one of the three before a tool call. [`role`] knows the files and the acts that no session may touch,
//! [`login`] hides what no file tool may read, and [`session`] holds what needs GitHub's answer or a memory of the session.
//! They decide from what they are given: the call, the note that the runner keeps beside the working copy, and GitHub's
//! answers, which the program fetches. What a guard cannot read, it refuses.
//!
//! A talk with the person has a guard of its own, [`talk`]: its session only reads.
//!
//! [`questions`] is for a person's own session. It names what the person wants to be asked about, and is no lock.
//!
//! They read the text of a command, so they stop slips and requests that somebody hid in a text. They stop no disguised
//! command: the token of the session, the sandbox and the runner do.
//!
//! ## Decisions
//!
//! - **Real bash tests the reader of a command.** `shell/search.rs` in `guard` makes short texts from the signs that bash
//!   treats in a special way. Bash runs each one with a stand-in for `gh`. Where the stand-in starts, both guards must see
//!   the call. Where a guard refuses the text, the call does not run either.
//! - **A guard in doubt refuses.** A command's name is one plain word, such as `git` or `"$HOME/bin/tool"`: `shell.rs` does
//!   not work out what `g${x}h` or `g''h` is. A text with a form that the reader does not know is refused too, and the
//!   refusal says what to write. An earlier form rebuilt each way in which bash can put a name together, and three reviews
//!   in a row found one more. A name that is one whole variable, such as `$CC`, passes, because compilers and tools are
//!   called like that.
//! - **What a shell reads from outside is read as commands, or refused.** `shell/input.rs` takes the written text of a pipe,
//!   of the input of a group and of another file number. A source that the text does not show, such as `cat file | bash`, is
//!   refused.
//! - **A guard starts in less than 10 ms.** The median of 20 starts on one command was 4.4 to 6.9 ms for `session-guard`,
//!   7.1 to 7.9 ms for `role-guard`, and 5.1 to 5.7 ms for `login-guard`. That was on 2026-12-25, in three rounds on 20
//!   processors with a load of 67. No test asserts it, because a slow computer would fail by chance.
pub mod call;
pub mod claude_code;
pub mod login;
pub mod note;
pub mod notebook;
pub mod paths;
pub mod questions;
pub mod role;
mod running;
pub mod session;
mod shell;
pub mod strict;
pub mod talk;
pub mod trust;
pub mod writing;

use std::fmt;

use regex::Regex;
use serde_json::Value;

/// Why a call does not run: one text for the agent, which says how to do it right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(String);

pub type Result<T = (), E = Refused> = std::result::Result<T, E>;

impl Refused {
    pub fn new(why: impl Into<String>) -> Refused {
        Refused(why.into())
    }

    /// The guard could not find out, so the answer is no.
    pub fn unchecked(what: impl fmt::Display) -> Refused {
        let what: String = what.to_string().trim().lines().next().unwrap_or("no reason given").chars().take(200).collect();
        Refused(format!("this call could not be checked, so it does not run: {what}. Try it once more"))
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        to.write_str(&self.0)
    }
}

fn refuse<T>(why: impl Into<String>) -> Result<T> {
    Err(Refused::new(why))
}

/// GitHub's answers, which the program fetches. This crate has no way to ask by itself.
pub trait GitHub {
    /// The answer to a `GET`. In `path`, `{owner}/{repo}` is the repository of the session.
    fn get(&self, path: &str) -> Result<Value, String>;
    /// The answer to a question in GraphQL about these nodes: the variable `ids` of the query.
    fn about(&self, query: &str, ids: &[&str]) -> Result<Value, String>;
}

/// Every page of a list.
fn each_page(github: &dyn GitHub, path: &str) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    for page in 1.. {
        let Value::Array(found) = github.get(&format!("{path}?per_page=100&page={page}")).map_err(Refused::unchecked)? else {
            return Err(Refused::unchecked("GitHub's answer is no list"));
        };
        let last = found.len() < 100;
        out.extend(found);
        if last {
            break;
        }
    }
    Ok(out)
}

/// A pattern of this program. Each one is used in a test, so a wrong one does not reach a session.
fn compiled(text: &str) -> Regex {
    Regex::new(text).expect("a pattern of the program")
}

/// A pattern that is compiled when it is first asked: most calls need few of them, and each costs time.
macro_rules! pattern {
    ($text:expr) => {{
        static PATTERN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| $crate::compiled($text));
        &*PATTERN
    }};
}
use pattern;
