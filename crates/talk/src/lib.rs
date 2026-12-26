//! A talk with the person on the control page. An interview ends in a milestone, and a question about a job in an answer.
//!
//! Each talk is one file, a [`Talk`], and one conversation with a coding agent that goes on for each answer. The session only
//! reads: it has no login, and a guard holds it to its own folder. What it says is data, which is checked here. So only the
//! program writes a milestone, after the person's yes, and only it stops a job, when the person's own words ask for that.
//!
//! - [`Talks`] is what the person can ask for: `start`, `answer`, `create`, `cancel` and `ask_about`.
//! - [`Talks::look`] starts the turns that wait, each in a thread, and ends the talks that nobody answers.
//! - [`Talks::shown`] and [`Talks::shown_jobs`] are what the page shows.
mod draft;
mod interview;
mod job;
mod look;
mod question;
mod record;
mod turn;

use std::collections::BTreeMap;
use std::sync::Arc;

use base::repository::Clone;
use base::{Computer, Result, consent, fail, pause};
use run::disk::{Limits, has_room};
use run::spend::{Budget, Ledger};
use serde_json::Value;

pub use job::{Job, Jobs};
pub use look::Turns;
pub use record::{About, Id};
use record::{Status, Store, Talk};

/// Talks at the same time, for one repository.
const OPEN_MOST: usize = 3;

/// The talks about one repository on this computer.
#[derive(Clone)]
pub struct Talks {
    /// The turns are threads, and each of them has it too.
    computer: Arc<Computer>,
    repo: String,
    url: String,
    store: Store,
}

impl Talks {
    pub fn of(computer: &Arc<Computer>, repo: &str, url: &str) -> Talks {
        Talks { computer: Arc::clone(computer), repo: repo.into(), url: url.into(), store: Store::of(computer, repo) }
    }

    /// Take the talk away, with its copy of the project.
    pub fn cancel(&self, id: &Id) -> Result<String> {
        self.store.load(id)?;
        self.store.drop(id)?;
        Ok("The talk is cancelled.".into())
    }

    /// The interviews, as `state.json` has them.
    pub fn shown(&self) -> Vec<Value> {
        self.every().iter().filter_map(interview::shown).collect()
    }

    /// What was said about each job, by the id of the job.
    pub fn shown_jobs(&self) -> BTreeMap<String, Value> {
        self.every().iter().filter_map(job::shown).collect()
    }

    /// Each talk, the oldest first. A damaged record holds up no other one.
    fn every(&self) -> Vec<Talk> {
        let (talks, damaged) = self.store.every();
        damaged.iter().for_each(|fault| self.computer.warn(format!("pulsar: a talk was left out: {fault}")));
        talks
    }

    /// Whether a session may start for a talk: it is paid work like any other. The fault is the reason why not, else the
    /// `[budget]` that holds it.
    fn may_pay(&self) -> Result<Budget> {
        if pause::on(&self.computer, &self.repo) {
            return fail("Pulsar is paused here. Resume it first.");
        }
        let settings = consent::accepted_config(&self.computer, &Clone::as_fetched(&self.computer, &self.repo)?)?;
        let allowed = Budget::of(&settings).and_then(|budget| {
            budget.allows(&Ledger::of(&self.computer, &self.repo), None)?;
            Ok(budget)
        });
        let holds = allowed.and_then(|budget| {
            has_room(&self.computer, Limits::of(&settings)?)?;
            Ok(budget)
        });
        holds.or_else(|why| fail(format!("No session starts now: {why}.")))
    }

    /// Whether one talk more may begin.
    fn has_place(&self) -> Result<()> {
        self.may_pay()?;
        if self.every().iter().filter(|talk| talk.status.is_open()).count() >= OPEN_MOST {
            return fail(format!("{OPEN_MOST} talks are open. End one of them first."));
        }
        Ok(())
    }

    fn fail(&self, id: &Id, why: &str) -> Result<()> {
        self.store.change(id, |talk| {
            talk.fails(why);
            Ok(())
        })
    }
}

impl Status {
    /// Whether the person or the coding agent still has something to say.
    fn is_open(self) -> bool {
        matches!(self, Status::Thinking | Status::Asking | Status::Draft)
    }
}
