//! Write what the control page shows into the state repository. The page's loop, which is Python's, writes there too: both
//! keep one memory, `look.json`, and hold `page.lock` while they do.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::File;
use std::sync::LazyLock;

use base::routines::{self, full_name, github_name};
use base::text::{ascii_json, json, pattern, plain_text};
use base::{Computer, Fault, Result, Table, fail, files, tables, trouble};
use desk::identity::Identity;
use jiff::Timestamp;
use regex::Regex;
use serde_json::{Value, json};

use crate::medium::FileName;
use crate::remote::NotWritten;
use crate::setup::Setup;
use crate::state::{self, Depth};
use crate::statebox::{Changes, StateBox, Tree};
use crate::store::Store;
use crate::times::utc;
use crate::token::TOKENS;
use crate::{known, sha256};

/// New pictures in one commit: a slow line does not hold the state up.
const SEND_BYTES: u64 = 24_000_000;
const TRIES: usize = 6;
const MOVES: &str = "the state repository moves all the time: try again in a minute";
/// So long the page says that somebody changed its state.
const STRANGE_DAYS: i64 = 3;
const NEW_DAYS: i64 = 1;

/// What came of it. Nobody has to stop for a state that was not written.
#[derive(Debug)]
pub enum Outcome {
    /// The page does not show this repository.
    Off,
    /// Into this repository.
    Written(String),
    /// The page's loop is at work, and writes the state itself.
    Busy,
    Failed(Fault),
}

impl fmt::Display for Outcome {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Outcome::Off => to.write_str("off"),
            Outcome::Written(full) => write!(to, "written to {full}"),
            Outcome::Busy => to.write_str("the page's loop writes it"),
            Outcome::Failed(fault) => write!(to, "failed: {fault}"),
        }
    }
}

/// This computer's one right to work on the page: who holds it is alone with the state repositories, the requests and the notes.
pub struct PageLock(#[allow(dead_code, reason = "held until it is dropped")] File);

impl PageLock {
    /// None when another process has it and `wait` is off.
    pub fn hold(computer: &Computer, wait: bool) -> Result<Option<PageLock>> {
        Ok(files::lock(computer, "page.lock", wait)?.map(PageLock))
    }
}

/// Write the state of a repository now.
pub fn publish(computer: &Computer, repo: &str) -> Outcome {
    let write = || {
        let Some(setup) = Setup::read(computer)?.filter(|setup| setup.shows(repo)) else { return Ok(Outcome::Off) };
        let Some(_alone) = PageLock::hold(computer, false)? else { return Ok(Outcome::Busy) };
        Look::of(computer, &setup)?.write(repo)?;
        Ok(Outcome::Written(setup.state_repo().into()))
    };
    write().unwrap_or_else(Outcome::Failed)
}

/// The same, once the page's loop has ended its look: for the setup of the page.
pub(crate) fn publish_after_the_loop(computer: &Computer, setup: &Setup, repo: &str) -> Result<()> {
    let _alone = PageLock::hold(computer, true)?;
    Look::of(computer, setup)?.write(repo)
}

/// The blobs that this computer wrote there.
pub(crate) fn written_blobs(state: &StateBox) -> BTreeSet<String> {
    blobs_in(&files::note(&state.memory()))
}

fn blobs_in(memory: &Table) -> BTreeSet<String> {
    tables::get::<BTreeMap<String, Vec<String>>>(memory, "blobs").into_values().flatten().collect()
}

/// Take this computer's own folder for the project at this address out of the state repository.
pub(crate) fn release(computer: &Computer, setup: &Setup, url: &str) -> Result<()> {
    let _alone = PageLock::hold(computer, true)?;
    let (mut look, place) = (Look::of(computer, setup)?, place_of(computer, url)?);
    for _ in 0..TRIES {
        let tree = look.here.fetch(&look.blobs())?;
        let ours = tree.files.keys().filter(|path| path.starts_with(&format!("{place}/")));
        let gone: Changes = ours.map(|path| (path.clone(), None)).collect();
        // It goes by our own hand, so its absence is nothing strange.
        if let Some(blobs) = look.memory.get_mut("blobs").and_then(Value::as_object_mut)
            && blobs.remove(&place).is_some()
        {
            look.keep()?;
        }
        if gone.is_empty() {
            return Ok(());
        }
        match look.here.replace(&tree, &gone) {
            Ok(_) => return Ok(()),
            Err(NotWritten::Moved) => {}
            Err(NotWritten::Failed(fault)) => return Err(fault),
        }
    }
    fail(MOVES)
}

/// The folder of this computer in the state repository, for the project at this address: `<owner>.<id of the computer>/<name>`.
/// Nobody else writes there but the page, with a request for this computer. A login has no dot.
pub fn place_of(computer: &Computer, url: &str) -> Result<String> {
    let (owner, name) = github_name(url).ok_or_else(|| Fault::new(format!("{url} is not on GitHub")))?;
    Ok(format!("{owner}.{}/{name}", Identity::here(computer)?.id))
}

/// One look at the state repository.
struct Look<'a> {
    computer: &'a Computer,
    here: StateBox,
    /// What the last look knew. Keys that this version does not know stay.
    memory: Table,
    /// The place of each repository of this computer that is on the page.
    places: BTreeMap<String, String>,
}

impl Look<'_> {
    fn of<'a>(computer: &'a Computer, setup: &Setup) -> Result<Look<'a>> {
        let here = StateBox::of(computer, setup.state_repo());
        let mut places = BTreeMap::new();
        for repo in setup.repos() {
            let url = routines::address_of(computer, &repo).unwrap_or_default();
            if !full_name(&url).is_empty() {
                places.insert(repo, place_of(computer, &url)?);
            }
        }
        Ok(Look { computer, memory: files::note(&here.memory()), here, places })
    }

    fn write(&mut self, repo: &str) -> Result<()> {
        let place = self.places.get(repo).cloned().ok_or_else(|| Fault::new(format!("{repo} has no address on GitHub")))?;
        self.here.private()?; // before the work, and again at each push
        let store = Store::of(self.computer, repo);
        store.prune()?;
        let tree = self.here.fetch(&self.blobs())?;
        self.tell(&tree)?; // first, so that the state itself says it
        let mut state = self.build(repo)?;
        let mark = sha256(ascii_json(&state).as_bytes());
        let named = pictures_of(&state);
        let now = utc(Timestamp::now());
        state["written"] = json!(now);
        for computer in state["computers"].as_array_mut().into_iter().flatten() {
            computer["seen"] = json!(now);
        }
        let state = json(&state).into_bytes();
        let blob = self.here.store(&state)?;
        let files: BTreeMap<String, &FileName> = named.iter().map(|name| (format!("{place}/media/{name}"), name)).collect();

        let mut with_pictures = true;
        for _ in 0..TRIES {
            let tree = self.here.fetch(&self.blobs())?;
            self.tell(&tree)?;
            // Before the push, the one that is there and the one that goes out. A push that fails, a lost answer or a stop in
            // between then makes neither a strange one.
            let before = tree.files.get(&format!("{place}/state.json"));
            if let Some(known) = self.blobs_of(&place).last().cloned() {
                let there = before.filter(|before| self.blobs_of(&place).contains(before)).cloned().unwrap_or(known);
                self.set_blobs(&place, &[&there, &blob]);
                self.keep()?;
            }
            let (new, left) = if with_pictures { self.new_pictures(&store, &tree, &files)? } else { (Changes::new(), false) };
            let sent_pictures = !new.is_empty();
            let mut changes = Changes::from([(format!("{place}/state.json"), Some(state.clone()))]);
            changes.extend(new);
            changes.extend(self.gone(&tree, &place, &files).into_iter().map(|path| (path, None)));
            match self.here.replace(&tree, &changes) {
                Ok(commit) => {
                    self.set_blobs(&place, &[&blob]);
                    return self.wrote(repo, &tree, &commit, mark, left);
                }
                Err(NotWritten::Moved) => {} // a request came in between: read again, and keep it
                // The state is worth more than its pictures: they go with a later one.
                Err(NotWritten::Failed(_)) if sent_pictures => with_pictures = false,
                Err(NotWritten::Failed(fault)) => return Err(fault),
            }
        }
        fail(MOVES)
    }

    /// The state without its times. One part with a form that nobody knows does not take the rest away.
    fn build(&self, repo: &str) -> Result<Value> {
        let url = routines::address_of(self.computer, repo)?;
        let known = known::now(self.computer, repo, &url)?;
        let build = |depth| state::build(self.computer, repo, &full_name(&url), &known, depth);
        match build(Depth::Whole) {
            Ok(state) => {
                trouble::note(self.computer, repo, "build", "", None)?;
                Ok(state)
            }
            Err(fault) => {
                let said = format!("A part of this page is missing: {}", fault.first_line());
                trouble::note(self.computer, repo, "build", &said, None)?;
                build(Depth::Bare)
            }
        }
    }

    // --- the memory ---------------------------------------------------------------

    /// The blobs of `state.json` that this computer wrote at this place, the last one at the end. None when a pulsar from
    /// before 0.3.17 wrote since: it notes the commit alone.
    fn blobs_of(&self, place: &str) -> Vec<String> {
        if self.memory.get("blobs_at") != self.memory.get("head") {
            return Vec::new();
        }
        tables::get(tables::table(&self.memory, "blobs"), place)
    }

    /// All of them, wherever: one of them in the repository says that it is pulsar's.
    fn blobs(&self) -> BTreeSet<String> {
        blobs_in(&self.memory)
    }

    fn set_blobs(&mut self, place: &str, blobs: &[&String]) {
        // Those of the other places count only while the memory is of the last commit.
        let is_known = self.memory.get("blobs_at") == self.memory.get("head");
        let mut all = if is_known { tables::table(&self.memory, "blobs").clone() } else { Table::new() };
        all.insert(place.into(), json!(blobs));
        self.memory.insert("blobs".into(), all.into());
        let head = self.memory.get("head").cloned().unwrap_or_default();
        self.memory.insert("blobs_at".into(), head);
    }

    fn keep(&self) -> Result<()> {
        files::write_whole(&self.here.memory(), &json(&self.memory))
    }

    /// Note a commit of this computer. The page's loop goes on from here, with the requests that came meanwhile.
    ///
    /// `written` and `more` are about all repositories of this computer, and this wrote one. So `written` stays, and `more`
    /// never goes: the loop then writes the others when they are due.
    fn wrote(&mut self, repo: &str, tree: &Tree, commit: &str, mark: String, left: bool) -> Result<()> {
        let waits = tree.files.keys().any(|path| self.places.values().any(|place| path.starts_with(&format!("{place}/requests/"))));
        if waits && self.memory.get("again") != Some(&Value::Bool(true)) {
            self.memory.insert("waits_since".into(), json!(known::seconds()));
        }
        let mut marks = tables::table(&self.memory, "marks").clone();
        marks.insert(repo.into(), mark.into());
        let news = json!({
            "head": commit, "blobs_at": commit, "marks": marks, "more": left || tables::says(self.memory.get("more")), "again": waits,
            "etag": "", // it was of the commit that is gone
        });
        self.memory.extend(news.as_object().cloned().unwrap_or_default());
        self.keep()
    }

    // --- what somebody else did there ------------------------------------------------

    /// Tell on the page what is in the repository and is not from this computer, as far as it was not there before.
    fn tell(&mut self, tree: &Tree) -> Result<()> {
        static ID: LazyLock<Regex> = LazyLock::new(|| pattern(r"\.[0-9a-f]{32}/"));
        let delete = format!("delete the tokens of the page on GitHub: {TOKENS}");
        let odd = tree.odd();
        let short = |text: &str, most: usize| plain_text(text).chars().take(most).collect::<String>();
        let odd = odd.first().map_or_else(String::new, |first| {
            format!(
                "{} holds {} file{} that pulsar did not write, such as `{}`. Pulsar leaves them alone. If you did not put them there, {delete}",
                self.here.full,
                odd.len(),
                if odd.len() == 1 { "" } else { "s" },
                short(first, 60)
            )
        });
        let new = self.newcomers(tree);
        let list = |mut all: Vec<String>| {
            all.retain(|one| !one.is_empty());
            all.sort();
            all.dedup();
            all.truncate(3);
            all.join(", ")
        };
        let of_new = |place: &String| self.here.computers_in(tree, &format!("{place}/state.json"));
        let names = list(new.iter().flat_map(of_new).map(|one| short(one["name"].as_str().unwrap_or(""), 40)).collect());
        let names = if names.is_empty() { names } else { format!(": {names}") };
        let projects = list(new.iter().map(|place| short(&ID.replace(place, "/"), 60)).collect());
        for (repo, place) in &self.places {
            trouble::note(self.computer, repo, "odd", &odd, None)?;
            if !new.is_empty() {
                let said = format!(
                    "A computer that was not there before writes to this page{names}, for {projects}. If it is not yours, {delete}"
                );
                trouble::note(self.computer, repo, "computer", &said, Some(NEW_DAYS))?;
            }
            if self.is_strange(tree, place) {
                let said =
                    format!("Somebody else changed what this page showed, and this computer wrote it again. If it was not you, {delete}");
                trouble::note(self.computer, repo, "strange", &said, Some(STRANGE_DAYS))?;
                if let Some(marks) = self.memory.get_mut("marks").and_then(Value::as_object_mut) {
                    marks.remove(repo); // so the loop writes that one again
                }
            }
        }
        Ok(())
    }

    /// Whether the state at this place is not the one that this computer wrote, or a picture there is another one. The token of
    /// the page may write in the repository, so who has it can change what the person reads.
    fn is_strange(&self, tree: &Tree, place: &str) -> bool {
        let known = self.blobs_of(place);
        let pictures = tables::table(&self.memory, "pictures");
        let is_other = |(path, blob): (&String, &String)| {
            path.starts_with(&format!("{place}/media/")) && pictures.get(path).is_some_and(|known| known != blob.as_str())
        };
        let there = tree.files.get(&format!("{place}/state.json"));
        !known.is_empty() && (!there.is_some_and(|blob| known.contains(blob)) || tree.files.iter().any(is_other))
    }

    /// The places of a state that were not there at the last look and are not this computer's.
    fn newcomers(&mut self, tree: &Tree) -> Vec<String> {
        let of_state = |path: &String| path.strip_suffix("/state.json").filter(|place| place.matches('/').count() == 1).map(str::to_string);
        let there: BTreeSet<String> = tree.files.keys().filter_map(of_state).collect();
        let before = self.memory.get("all_places").map(|_| tables::get::<BTreeSet<String>>(&self.memory, "all_places"));
        let all: BTreeSet<&String> = there.iter().chain(before.iter().flatten()).collect();
        self.memory.insert("all_places".into(), json!(all));
        let Some(before) = before else { return Vec::new() }; // the first look knows nobody
        there.into_iter().filter(|place| !before.contains(place) && !self.places.values().any(|ours| ours == place)).collect()
    }

    // --- the pictures ------------------------------------------------------------------

    /// The pictures that the state names and the repository lacks or holds changed, and whether more are left for a later commit.
    fn new_pictures(&mut self, store: &Store, tree: &Tree, named: &BTreeMap<String, &FileName>) -> Result<(Changes, bool)> {
        let mut known = tables::table(&self.memory, "pictures").clone();
        let (mut new, mut room, mut left) = (Changes::new(), SEND_BYTES, false);
        for (path, name) in named {
            let Ok(bytes) = std::fs::read(store.place_of(name)) else { continue }; // the page says that it is gone
            // Its name is the hash of what it holds, so its blob never changes.
            if !known.contains_key(path) {
                known.insert(path.clone(), self.here.store(&bytes)?.into());
            }
            if tree.files.get(path).is_some_and(|blob| known[path] == blob.as_str()) {
                continue;
            }
            if !new.is_empty() && bytes.len() as u64 > room {
                left = true;
                break;
            }
            room = room.saturating_sub(bytes.len() as u64);
            new.insert(path.clone(), Some(bytes));
        }
        let place = named.keys().next().and_then(|path| path.split_once("/media/")).map(|(place, _)| format!("{place}/"));
        known.retain(|path, _| named.contains_key(path) || !place.as_ref().is_some_and(|place| path.starts_with(place)));
        self.memory.insert("pictures".into(), known.into());
        Ok((new, left))
    }

    /// The pictures of this place that the state does not name any more.
    fn gone(&self, tree: &Tree, place: &str, named: &BTreeMap<String, &FileName>) -> Vec<String> {
        let media = format!("{place}/media/");
        tree.files.keys().filter(|path| path.starts_with(&media) && !named.contains_key(*path)).cloned().collect()
    }
}

/// The files that a state names.
fn pictures_of(state: &Value) -> Vec<FileName> {
    let list = |of: &Value| of.as_array().cloned().unwrap_or_default();
    let asks = list(&state["asks"]);
    let items = list(&state["report"]).iter().flat_map(|part| list(&part["items"])).collect::<Vec<_>>();
    let files = asks.iter().chain(&items).flat_map(|one| ["file", "before", "after"].map(|key| &one["media"][key]));
    files.filter_map(|name| FileName::read(name.as_str()?)).collect()
}
