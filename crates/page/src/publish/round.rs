//! One look of the page's loop: the requests come in, what was asked for goes on, and the state of each repository goes out in
//! one commit. What a request does and how a talk goes on is not known here: [`Work`] says it.
use std::collections::BTreeSet;

use base::computer::seconds_now;
use base::routines::{self, full_name};
use base::{Computer, Fault, Result, tables, trouble};
use serde_json::{Value, json};

use super::{Draft, Look, PageLock, STRANGE_DAYS, places_of};
use crate::setup::Setup;
use crate::statebox::{StateBox, Tree};
use crate::{known, state};

/// The state is written again after this time, changed or not: the page shows the last sign of life.
const ALIVE_SECONDS: f64 = 8.0 * 60.0;
/// So long a request that waits makes the loop look each few seconds; then each minute.
const SOON_SECONDS: f64 = 10.0 * 60.0;

/// What the loop has done for each repository, beside the state.
pub trait Work {
    /// Do the requests in `folder` of the state repository. The files that were answered, and whether GitHub changed.
    fn requests(&mut self, repo: &str, state: &StateBox, tree: &Tree, folder: &str) -> Result<(Vec<String>, bool)>;

    /// What each look does besides, such as the talks. True when the next look shall come soon.
    fn tend(&mut self, repo: &str) -> bool;
}

/// The page's loop on this computer, for one state repository.
pub struct PageLoop<'a> {
    look: Look<'a>,
}

impl<'a> PageLoop<'a> {
    /// The lock is the caller's for as long as this lives, so no other look reads or writes the memory.
    pub fn of(computer: &'a Computer, setup: &Setup, _alone: &'a PageLock) -> Result<PageLoop<'a>> {
        Ok(PageLoop { look: Look::of(computer, setup)? })
    }

    /// Requests in, then state out. True when the next look shall come soon: somebody waits.
    pub fn once(&mut self, setup: &Setup, work: &mut dyn Work) -> Result<bool> {
        let look = &mut self.look;
        look.places = places_of(look.computer, setup)?;
        let (head, etag) = look.here.head(tables::text(&look.memory, "etag"))?;
        let again = tables::says(look.memory.get("again"));
        let asked = head.as_ref().is_some_and(|head| head != tables::text(&look.memory, "head")) || again;
        let mut fresh = BTreeSet::new();
        if asked {
            look.come(work, &mut fresh)?;
        }
        let mut near = false;
        for repo in look.places.keys() {
            near |= work.tend(repo);
        }
        look.write_all(&fresh)?;
        if head.is_some() {
            // The mark of a commit that was replaced meanwhile says nothing.
            let is_there = look.memory.get("head").and_then(Value::as_str) == head.as_deref();
            look.memory.insert("etag".into(), if is_there { etag } else { String::new() }.into());
        }
        look.keep()?;
        let since = look.memory.get("waits_since").and_then(Value::as_f64).unwrap_or(0.0);
        let young = seconds_now() - since < SOON_SECONDS;
        let waits = tables::says(look.memory.get("again")) && young;
        Ok(near || waits || tables::says(look.memory.get("more")))
    }
}

impl Look<'_> {
    /// The repository changed, or a request waits: read it, tell what is strange there, and have the requests done.
    fn come(&mut self, work: &mut dyn Work, fresh: &mut BTreeSet<String>) -> Result<()> {
        let tree = self.here.fetch(&self.blobs())?;
        self.tell(&tree)?;
        for (repo, place) in self.places.clone() {
            let folder = format!("{place}/requests/");
            if !tree.files.keys().any(|path| path.starts_with(&folder)) {
                continue;
            }
            // A fault of one repository becomes a line on its page, and the others go on.
            match work.requests(&repo, &self.here, &tree, &folder) {
                Ok((gone, github)) => {
                    trouble::note(self.computer, &repo, "requests", "", None)?;
                    let mut delete: BTreeSet<String> = tables::get(&self.memory, "delete");
                    delete.extend(gone);
                    self.memory.insert("delete".into(), json!(delete));
                    if github {
                        fresh.insert(repo);
                    }
                    self.keep()?;
                }
                Err(fault) => {
                    let full = full_name(&routines::address_of(self.computer, &repo)?);
                    let said = format!("Your requests for {full} wait: {}", fault.first_line());
                    trouble::note(self.computer, &repo, "requests", &said, None)?;
                }
            }
        }
        self.memory.insert("head".into(), json!(tree.head));
        self.memory.insert("blobs_at".into(), json!(tree.head));
        self.waits(self.left(&tree));
        Ok(())
    }

    /// Whether a request still waits: it came during the write, or GitHub does not name its sender yet.
    fn left(&self, tree: &Tree) -> bool {
        let done: BTreeSet<String> = tables::get(&self.memory, "delete");
        let ours: Vec<String> = self.places.values().map(|place| format!("{place}/requests/")).collect();
        tree.files.keys().any(|path| !done.contains(path) && ours.iter().any(|folder| path.starts_with(folder)))
    }

    fn waits(&mut self, again: bool) {
        if again && !tables::says(self.memory.get("again")) {
            self.memory.insert("waits_since".into(), json!(seconds_now()));
        }
        self.memory.insert("again".into(), again.into());
    }

    /// `state.json` of each repository that changed, in one commit, with the answered requests gone.
    fn write_all(&mut self, fresh: &BTreeSet<String>) -> Result<()> {
        let written = self.memory.get("written").and_then(Value::as_f64).unwrap_or(0.0);
        let more = tables::says(self.memory.remove("more").as_ref());
        let due = more || seconds_now() - written > ALIVE_SECONDS;
        let mut marks = tables::table(&self.memory, "marks").clone();
        let mut drafts = Vec::new();
        let mut failed = None;
        for repo in self.places.keys() {
            match self.drafted(repo, due, fresh.contains(repo)) {
                Ok(draft) => {
                    if due || marks.get(repo).and_then(Value::as_str) != Some(&draft.mark) {
                        marks.insert(repo.clone(), draft.mark.clone().into());
                        drafts.push(draft);
                    }
                }
                // Not even the small state: the others still go out, and then the look ends with this.
                Err(fault) => failed = Some(Fault::new(format!("{repo}: the page cannot be told of a fault: {}", fault.first_line()))),
            }
        }
        let gone: BTreeSet<String> = tables::get(&self.memory, "delete");
        if drafts.is_empty() && gone.is_empty() {
            return failed.map_or(Ok(()), Err);
        }
        let sent = self.push(drafts, &gone, true)?;
        self.waits(self.left(&sent.tree));
        self.set_blobs_all(&sent.blobs);
        let news = json!({
            "head": sent.commit, "blobs_at": sent.commit, "written": seconds_now(), "marks": marks, "delete": [], "more": sent.left,
        });
        if let Some(news) = news.as_object() {
            self.memory.extend(news.clone());
        }
        self.keep()?;
        failed.map_or(Ok(()), Err)
    }

    /// The state of one repository. When it cannot be built, a small one that says why, so that the page does not just get old.
    fn drafted(&self, repo: &str, due: bool, fresh: bool) -> Result<Draft> {
        if due {
            self.prune(repo)?;
        }
        let url = routines::address_of(self.computer, repo)?;
        let whole = || self.draft(repo, self.build(repo, &known::kept(self.computer, repo, &url, fresh)?)?);
        whole().or_else(|fault| {
            let said = format!("This page is not brought up to date: {}", fault.first_line());
            // A record of troubles that cannot be written leaves the line in the small state all the same.
            let noted = trouble::note(self.computer, repo, "build", &said, Some(STRANGE_DAYS));
            let said = noted.err().map_or(said.clone(), |second| format!("{said}. And {}", second.first_line()));
            self.draft(repo, state::small(self.computer, repo, &full_name(&url), &said)?)
        })
    }
}
