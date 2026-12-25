//! What a session asks about long commands at places. The session gets no way to a place: `jobs` reads its words and does the act.
use base::{Fault, Result, lines};
use github::asking::ANSWERS;
use guard::note::Role;
use jobs::asked::{self, Act, Asker, Wanted};
use serde_json::json;

use crate::Desk;
use crate::project::Now;
use crate::request::Words;

const AZIMUTH: &str = ".skills/azimuth/azimuth.toml";

impl Desk<'_> {
    /// Take a job of the session's own pushed work into the queue. The answer has its name and what follows, as JSON.
    pub(crate) fn job(&mut self, now: &Now, words: &Words) -> Result<String> {
        self.is_for(&[Role::Code, Role::Research])?;
        let wanted = Wanted::read(&words.0)?;
        let mine = self.mine.clone();
        let labels = lines::labels(now.clone.text(AZIMUTH)?.as_deref());
        let asker = Asker { labels, ..self.project.asker(self.can.writes(), &mine) };
        let claim = |issue| {
            let new = self.claim(now, issue)?;
            self.settled(Some((issue, new)), true)
        };
        let queued = asked::start(&asker, wanted, &now.clone, now.hands.github(), claim)?;
        serde_json::to_string(&queued).map_err(|error| Fault::new(format!("the job is in the queue, and its name was lost: {error}")))
    }

    /// The places, and the jobs of this repository.
    pub(crate) fn jobs(&self, act: &str, id: &str) -> Result<String> {
        let act = Act::read(&json!({"act": act, "id": id}))?;
        asked::look(&self.project.asker(self.can.writes(), &self.mine), &act, &self.beside().join(ANSWERS))
    }
}
