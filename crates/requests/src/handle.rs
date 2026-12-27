//! One look at the requests that wait.
use std::panic::{AssertUnwindSafe, catch_unwind};

use base::text::line_of;
use base::trouble::time;
use base::{Computer, Result, trouble};
use github::Policy;
use jiff::Timestamp;
use page::PageLock;
use page::devices;
use page::secret::Secret;
use talk::Talks;

use crate::acts::{Actions, Offer};
use crate::book::{Book, Known, Outcome};
use crate::inbox::{self, Came, Letter, StateFiles};
use crate::{No, Request};

/// How many files that were refused unread the page hears of, one by one.
const TOLD: usize = 10;
/// How long the page shows that something was refused, or that a result was lost.
const NEWS_DAYS: i64 = 3;
const DAYS: Option<i64> = Some(NEWS_DAYS);
const TOKENS: &str = "https://github.com/settings/personal-access-tokens";

/// Where the requests of one repository are done.
pub struct Desk<'a> {
    pub computer: &'a Computer,
    /// Its short name here.
    pub repo: &'a str,
    pub policy: &'a Policy,
    /// What a coding agent offers here now, or why it is not ready.
    pub offers: &'a dyn Fn(&str) -> Result<Offer>,
    /// The talks of this repository.
    pub talks: &'a Talks,
}

/// What came of one look.
#[derive(Debug, Default)]
pub struct Handled {
    /// The files that were answered. They go away in the state repository.
    pub gone: Vec<String>,
    /// Something on GitHub changed, so its part of the state is old.
    pub github: bool,
}

impl Desk<'_> {
    /// Do each request in `folder` of the state repository, such as `acme/demo/requests/`. An id is written down before its request
    /// runs, so a stop in the middle never runs it twice. A fault here means that this cannot be written, or that the files cannot
    /// be read: what was not done is still there at the next look.
    ///
    /// The caller holds `page.lock`, as Python's loop does: two looks at one moment could both find a request that is new.
    pub fn handle(&self, _alone: &PageLock, state: &dyn StateFiles, folder: &str) -> Result<Handled> {
        let mut book = Book::open(self.computer, self.repo)?;
        let (mut handled, mut refused) = (Handled::default(), Vec::new());
        // A computer without its secret does no request: each one is refused, and says why.
        let keys = Secret::need(self.computer).map(|secret| secret.keys()).map_err(|fault| fault.first_line().to_string());
        for one in inbox::open(state, folder, self.policy, keys.as_ref().map_err(String::as_str), Timestamp::now())? {
            handled.gone.push(one.letter.path.clone());
            let known = one.id.as_ref().map_or(Known::New, |id| book.known(id));
            let (Some(id), true) = (&one.id, known != Known::New || one.request.is_ok()) else {
                refused.push(one);
                continue;
            };
            let kind = one.request.as_ref().map_or("", |request| request.kind);
            let end = match (known, &one.request) {
                (Known::Done, _) => None,
                (Known::New, Ok(request)) => {
                    book.note([id], false)?;
                    self.seen(request, &one.letter);
                    let (end, github) = self.run(request, &one.login);
                    handled.github |= github;
                    Some(end)
                }
                _ => Some(No::because("The computer stopped during this request. Look at the state before you send it again.")),
            };
            if let Some(end) = end {
                let outcome = outcome(id, &one.letter, end, &one.login, kind);
                book.add(&outcome);
                self.keep(&mut book, &outcome);
            }
            book.note([id], true)?;
        }
        if let Some(first) = refused.first() {
            // One line for all of them: a thousand files hide no request.
            let why = first.request.as_ref().err().map_or("", |No(why)| why);
            let said = match refused.len() {
                1 => why.to_string(),
                many => format!("{many} files among the requests were refused, the first one because: {why}"),
            };
            let named: Vec<_> = refused.iter().filter_map(|one| Some((one.id.as_ref()?, one))).collect();
            for (id, one) in &named[named.len().saturating_sub(TOLD)..] {
                let why = one.request.as_ref().err().cloned().unwrap_or_else(|| No(String::new()));
                book.add(&outcome(id, &one.letter, Err(why), &one.login, ""));
            }
            self.keep(&mut book, &Outcome { id: String::new(), sum: String::new(), ..told(Err(No(said.clone())), &first.login, "") });
            let told = format!(
                "A request of this page was refused unread. {said} If you did not send it, delete the tokens of the page on GitHub: {TOKENS}"
            );
            trouble::note(self.computer, self.repo, "refused", &told, DAYS)?;
            book.note(named.iter().map(|(id, _)| *id), true)?; // last: a stop before it tells them again
        }
        Ok(handled)
    }

    /// Note the sign of life of the device that the request names. It holds up no request: a fault is only told.
    fn seen(&self, request: &Request, letter: &Letter) {
        let (Some(mark), Came::From(_, pushed)) = (&request.device, &letter.came) else { return };
        if let Err(fault) = devices::note_request(self.computer, mark, *pushed) {
            self.computer.warn(format!("The time of a device's last request is not noted: {fault}"));
        }
    }

    /// What came of a request, and whether GitHub changed. Whatever goes wrong is an answer, also a panic.
    fn run(&self, request: &Request, login: &str) -> (Result<String, No>, bool) {
        let mut actions = Actions::of(self);
        let done = self.computer.hushed(|| catch_unwind(AssertUnwindSafe(|| actions.act(&request.act, login))));
        let end = done
            .unwrap_or_else(|_| No::because("It did not work, because of a fault in pulsar. Look at the state before you send it again."));
        (end, actions.github)
    }

    /// Note what was done. A fault here holds up no request: this one is done, and the next one can be a pause.
    fn keep(&self, book: &mut Book, outcome: &Outcome) {
        if let Err(fault) = book.keep(outcome) {
            let said = format!("A request was done, and its result could not be saved: {}", line_of(&fault.to_string(), 120));
            if let Err(fault) = trouble::news(self.computer, self.repo, "results", &said, NEWS_DAYS) {
                self.computer.warn(format!("{said}. The page cannot tell it: {fault}"));
            }
        }
    }
}

fn outcome(id: &str, letter: &Letter, end: Result<String, No>, login: &str, kind: &str) -> Outcome {
    Outcome { id: id.into(), sum: letter.sum.clone().unwrap_or_else(|| "-".into()), ..told(end, login, kind) }
}

fn told(end: Result<String, No>, login: &str, kind: &str) -> Outcome {
    let (ok, text) = end.map_or_else(|No(why)| (false, why), |said| (true, said));
    let when = time(Timestamp::now());
    Outcome { id: String::new(), ok, text, when, by: login.into(), kind: kind.into(), sum: String::new() }
}
