//! The files among the requests, as the state repository has them, and what each one is worth.
//!
//! This crate reads no git and asks GitHub nothing here: [`StateFiles`] gives it both.
use base::Result;
use github::Policy;
use guard::trust::Account;
use jiff::{SignedDuration, Timestamp};

use crate::No;
use crate::shape::{AHEAD, BYTES_MOST, Id, Request, VALID, made_in};

/// The state repository at one moment.
pub trait StateFiles {
    /// Each file under this folder. GitHub's record of the pushes is read back to `since`, and no further.
    fn under(&self, folder: &str, since: Timestamp) -> Result<Vec<Letter>>;

    /// What is in it. None when it has more than `most` bytes: then nothing of it is read.
    fn read(&self, letter: &Letter, most: usize) -> Result<Option<Vec<u8>>>;
}

/// One file.
#[derive(Debug, Clone)]
pub struct Letter {
    /// From the top of the repository.
    pub path: String,
    /// Git's hash of it, None for what is no plain file. The page compares it with what it sent.
    pub sum: Option<String>,
    pub came: Came,
}

/// How a file came into the repository.
#[derive(Debug, Clone)]
pub enum Came {
    /// GitHub's record names the account that pushed the commit, which added this file and nothing else.
    From(Account, Timestamp),
    /// It came so too, and GitHub's record does not name the push yet. The time is that of the commit, which anybody can choose.
    Unnamed(Option<Timestamp>),
    /// Not alone in one commit, or not as it is now. So nobody can say who sent it.
    Mixed,
}

/// A file among the requests, after all questions but one: whether it was done before.
pub(crate) struct Opened {
    pub letter: Letter,
    /// None when its name is no id.
    pub id: Option<Id>,
    /// Who sent it, "" when that is not known.
    pub login: String,
    pub request: Result<Request, No>,
}

/// Everything that waits under a folder, in the order in which the page made it. A request whose push GitHub does not name yet is
/// left out: a later look takes it, as long as it is valid.
pub(crate) fn open(box_: &dyn StateFiles, folder: &str, policy: &Policy, now: Timestamp) -> Result<Vec<Opened>> {
    let mut rows = Vec::new();
    for letter in box_.under(folder, now - VALID - SignedDuration::from_hours(1))? {
        let data = if letter.sum.is_some() { box_.read(&letter, BYTES_MOST) } else { Ok(Some(Vec::new())) };
        let pushed = if let Came::From(_, at) = letter.came { at } else { now };
        let made = data.as_ref().ok().and_then(|data| made_in(data.as_deref()?)).unwrap_or(pushed);
        rows.push((made, pushed, letter, data));
    }
    rows.sort_by(|a, b| (a.0, a.1, &a.2.path).cmp(&(b.0, b.1, &b.2.path)));
    let one = |(_, _, letter, data): (_, _, Letter, Result<Option<Vec<u8>>>)| {
        let name = letter.path.strip_prefix(folder).and_then(|name| name.strip_suffix(".json"));
        let id = name.and_then(Id::of);
        let login = if let Came::From(who, _) = &letter.came { who.login.clone() } else { String::new() };
        let request = match (&id, &letter.came) {
            (None, _) => No::because("Its name is not an id."),
            (_, Came::Mixed) => No::because("The request did not come alone in one commit, so nobody can say who sent it."),
            (_, Came::Unnamed(Some(written))) if now.duration_since(*written) < VALID && written.duration_since(now) <= AHEAD => {
                return None;
            }
            (_, Came::Unnamed(_)) => {
                No::because("GitHub did not say for 24 hours who sent this request, so it was dropped. Send it again.")
            }
            (_, Came::From(who, _)) if !policy.may_control(who) => No::because(
                "The request was not sent by a person who may control pulsar here. The owner names such a person in `[trust] control` of \
                 config.toml.",
            ),
            (Some(id), Came::From(_, pushed)) => match data {
                Ok(Some(data)) => Request::read(&data, id, *pushed, now),
                Ok(None) => No::because("The request is too long."),
                Err(_) => No::because("The request could not be read."), // it goes away like any other: one that stays comes back at each look
            },
        };
        Some(Opened { letter, id, login, request })
    };
    Ok(rows.into_iter().filter_map(one).collect())
}
