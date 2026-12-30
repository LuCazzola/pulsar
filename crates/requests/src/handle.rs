//! One look at the requests that wait.
use std::fs::{self, File};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use base::text::line_of;
use base::trouble::time;
use base::{Computer, Fault, Result, files, trouble};
use github::Policy;
use jiff::Timestamp;
use page::PageLock;
use page::devices;
use page::secret::Secret;
use talk::Talks;

use crate::acts::{Actions, Offer};
use crate::book::{Book, Known, Outcome};
use crate::inbox::{self, Came, Letter, StateFiles};
use crate::shape::Id;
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

/// What a person hears of a request that began and has no end.
pub(crate) const STOPPED: &str = "The computer stopped during this request. Look at the state before you send it again.";
/// Who sent a request at this computer, where GitHub is not asked for the name.
pub(crate) const HERE: &str = "this computer";

/// What one caller may do with a request. The file is its claim: a lock that ends with the process.
pub(crate) enum Claim {
    /// Run it.
    New(File),
    /// It was done before.
    Done,
    /// Somebody runs it now.
    Running,
    /// It began, and the program that ran it is gone.
    Stopped(File),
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
    /// The caller holds `page.lock`, as Python's loop does. A request of the person at this computer does not take that lock, so
    /// each write of the notes takes a short one of its own, and reads them again.
    pub fn handle(&self, _alone: &PageLock, state: &dyn StateFiles, folder: &str) -> Result<Handled> {
        self.sweep()?; // also the first look at the notes: when they cannot be read, no request is done
        let (mut handled, mut refused) = (Handled::default(), Vec::new());
        // A computer without its secret does no request: each one is refused, and says why.
        let keys = Secret::need(self.computer).map(|secret| secret.keys()).map_err(|fault| fault.first_line().to_string());
        for one in inbox::open(state, folder, self.policy, keys.as_ref().map_err(String::as_str), Timestamp::now())? {
            let known = match &one.id {
                Some(id) => self.notes(|book| Ok(book.known(id)))?,
                None => Known::New,
            };
            let (Some(id), true) = (&one.id, known != Known::New || one.request.is_ok()) else {
                handled.gone.push(one.letter.path.clone());
                refused.push(one);
                continue;
            };
            let kind = one.request.as_ref().map_or("", |request| request.kind);
            let (end, claim) = match self.claim(id, "")? {
                Claim::Running => continue, // the file stays, and the next look finds it done
                Claim::Done => (None, None),
                Claim::Stopped(claim) => (Some(No::because(STOPPED)), Some(claim)),
                Claim::New(claim) => {
                    let end = match &one.request {
                        Ok(request) => {
                            self.seen(request, &one.letter);
                            let (end, github) = self.run(request, &one.login);
                            handled.github |= github;
                            end
                        }
                        Err(why) => Err(why.clone()),
                    };
                    (Some(end), Some(claim))
                }
            };
            handled.gone.push(one.letter.path.clone());
            let sum = one.letter.sum.as_deref();
            self.finish(id, end.map(|end| outcome(id, sum, end, &one.login, kind)), claim)?;
        }
        if let Some(first) = refused.first() {
            // One line for all of them: a thousand files hide no request.
            let why = first.request.as_ref().err().map_or("", |No(why)| why);
            let said = match refused.len() {
                1 => why.to_string(),
                many => format!("{many} files among the requests were refused, the first one because: {why}"),
            };
            let named: Vec<_> = refused.iter().filter_map(|one| Some((one.id.as_ref()?, one))).collect();
            self.notes(|book| {
                for (id, one) in &named[named.len().saturating_sub(TOLD)..] {
                    let why = one.request.as_ref().err().cloned().unwrap_or_else(|| No(String::new()));
                    book.add(&outcome(id, one.letter.sum.as_deref(), Err(why), &one.login, ""));
                }
                self.keep(book, &Outcome { id: String::new(), sum: String::new(), ..told(Err(No(said.clone())), &first.login, "") });
                Ok(())
            })?;
            let told = format!(
                "A request of this page was refused unread. {said} If you did not send it, delete the tokens of the page on GitHub: {TOKENS}"
            );
            trouble::note(self.computer, self.repo, "refused", &told, DAYS)?;
            self.notes(|book| book.note(named.iter().map(|(id, _)| *id), true))?; // last: a stop before it tells them again
        }
        Ok(handled)
    }

    /// Read the notes anew and work on them, with nobody else at them.
    fn notes<T>(&self, work: impl FnOnce(&mut Book) -> Result<T>) -> Result<T> {
        let _alone = files::lock(self.computer, &format!("requests-{}.lock", self.repo), true)?;
        work(&mut Book::open(self.computer, self.repo)?)
    }

    fn running(&self) -> PathBuf {
        self.computer.state.join("page").join(self.repo).join("running")
    }

    /// Take a request, and write its id down when it is new. `here` is the kind of a request at this computer, which no file
    /// keeps: [`Desk::sweep`] tells of it when its program stops. It is "" for a request of the phone.
    pub(crate) fn claim(&self, id: &Id, here: &str) -> Result<Claim> {
        self.notes(|book| {
            let path = self.running().join(&**id);
            let known = book.known(id);
            if known == Known::Done {
                return Ok(Claim::Done);
            }
            let Some(mut claim) = files::lock_at(&path, false)? else { return Ok(Claim::Running) };
            if known == Known::Begun {
                return Ok(Claim::Stopped(claim));
            }
            claim.set_len(0).and_then(|()| claim.write_all(here.as_bytes())).map_err(|error| Fault::at(&path, error))?;
            book.note([id], false)?;
            Ok(Claim::New(claim))
        })
    }

    /// Keep what came of a request, when something did, and let its claim go.
    pub(crate) fn finish(&self, id: &Id, outcome: Option<Outcome>, claim: Option<File>) -> Result<()> {
        self.notes(|book| {
            if let Some(outcome) = &outcome {
                book.add(outcome);
                self.keep(book, outcome);
            }
            book.note([id], true)?;
            if claim.is_some() {
                files::remove(&self.running().join(&**id))?;
            }
            Ok(())
        })
    }

    /// Say of each request at this computer that its program stopped before the end. None of them runs again.
    pub(crate) fn sweep(&self) -> Result<()> {
        self.notes(|book| {
            let Ok(there) = fs::read_dir(self.running()) else { return Ok(()) };
            for file in there.flatten() {
                let Some(id) = file.file_name().to_str().and_then(Id::of) else { continue };
                let kind = files::text(&file.path())?.unwrap_or_default();
                // An empty one is of the phone, whose file is still in the state repository and says so itself.
                if kind.is_empty() {
                    continue;
                }
                let Some(_claim) = files::lock_at(&file.path(), false)? else { continue };
                if book.known(&id) == Known::Begun {
                    let outcome = outcome(&id, None, No::because(STOPPED), HERE, &kind);
                    book.add(&outcome);
                    self.keep(book, &outcome);
                    book.note([&id], true)?;
                }
                files::remove(&file.path())?;
            }
            Ok(())
        })
    }

    /// Note the sign of life of the device that the request names. It holds up no request: a fault is only told.
    fn seen(&self, request: &Request, letter: &Letter) {
        let (Some(mark), Came::From(_, pushed)) = (&request.device, &letter.came) else { return };
        if let Err(fault) = devices::note_request(self.computer, mark, *pushed) {
            self.computer.warn(format!("The time of a device's last request is not noted: {fault}"));
        }
    }

    /// What came of a request, and whether GitHub changed. Whatever goes wrong is an answer, also a panic.
    pub(crate) fn run(&self, request: &Request, login: &str) -> (Result<String, No>, bool) {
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

pub(crate) fn outcome(id: &str, sum: Option<&str>, end: Result<String, No>, login: &str, kind: &str) -> Outcome {
    Outcome { id: id.into(), sum: sum.unwrap_or("-").into(), ..told(end, login, kind) }
}

fn told(end: Result<String, No>, login: &str, kind: &str) -> Outcome {
    let (ok, text) = end.map_or_else(|No(why)| (false, why), |said| (true, said));
    let when = time(Timestamp::now());
    Outcome { id: String::new(), ok, text, when, by: login.into(), kind: kind.into(), sum: String::new() }
}
