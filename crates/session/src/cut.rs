//! A session that was cut: what the runner notes at its start, and whether it may go on in its working copy.
//!
//! The session could write in that copy, and the coding agent starts git there outside the sandbox. So all in the copy is
//! material of an attacker. [`Cut::take_up`] looks at it through open folders only, starts nothing that the copy names, and
//! makes git's folder safe. It alone makes a [`GoesOn`]. Each other end is a fault with the reason for a new session.
//!
//! The files have the form of 0.3.22, because the Python program works on the same ones.
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt::Display;
use std::fs::{self, File};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, symlink};
use std::path::{Component, Path, PathBuf};

use base::programs::must;
use base::repository::Clone;
use base::text::{ascii_json, pattern, plain_line};
use base::{Computer, Fault, Result, Table, fail, files};
use serde_json::{Value, json};

use crate::WorkingCopy;
use crate::agent::Conversation;
use crate::copy;
use crate::folder::{Folder, Stands};
use crate::held::{Budget, GIT_WORK, Look, blob, protects};
use crate::reach::{once, one_place};

/// So many times a cut session goes on, before its work starts anew.
const MOST_TIMES: u64 = 3;
/// Beside the working copy: what no session may change in it, git's settings, and git's hooks.
const GUARDED: &str = "guarded.json";
const CONFIG: &str = "git-config";
const HOOKS: &str = "git-hooks";
/// The most bytes of git's settings, and of the names that it ignores.
const SETTINGS: u64 = 1_000_000;
/// The list of a rebase can hold commands, and `git rebase --continue` starts them.
const REBASE: [&str; 2] = ["rebase-merge", "rebase-apply"];

/// Write down, beside the working copy, what the session may not change in it. The session starts after this. `protected` are
/// the patterns of the files that only a person changes, from [`crate::reach::protected`].
pub fn note_start(work: &WorkingCopy, protected: &[String]) -> Result<()> {
    work.hold_git()?;
    let around = around(work)?;
    let broken = |error: io::Error| Fault::at(work.folder(), format!("its start cannot be noted: {error}"));
    let top = work.top().map_err(broken)?;
    let git = top.inner(OsStr::new(".git")).map_err(broken)?;

    let config = git.read(OsStr::new("config"), SETTINGS);
    let config = config.ok_or_else(|| Fault::at(&work.folder().join(".git/config"), "is no plain file"))?;
    files::write_bytes(&around.join(CONFIG), &config)?;

    let beside = Folder::at(around).map_err(broken)?;
    beside.remove(OsStr::new(HOOKS)).map_err(broken)?;
    if git.stands(OsStr::new("hooks")).map_err(broken)? == Stands::Folder {
        copy_folder(&git.inner(OsStr::new("hooks")).map_err(broken)?, &around.join(HOOKS)).map_err(broken)?;
    }

    let names = in_one_place(protected);
    let state = state_of(&top, work.folder(), &names, &Budget::new())?;
    let start = must(work.git(&["rev-parse", "HEAD"]), "git rev-parse HEAD")?;
    files::write_whole(&around.join(GUARDED), &ascii_json(&json!({"names": names, "state": state, "start": start})))
}

/// A session that was cut, as `resume/<routine>.json` keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    work: PathBuf,
    /// The conversation: a UUID.
    session: String,
    /// How often it went on before.
    attempts: u64,
    /// The locks that it had, for the caller to ask about.
    locks: Table,
    /// The coding agent, "" for the usual one.
    harness: String,
}

impl Cut {
    /// A session that is cut for the first time.
    pub fn first(work: &WorkingCopy, session: &str, locks: Table, harness: &str) -> Cut {
        Cut { work: work.folder().into(), session: session.into(), attempts: 0, locks, harness: harness.into() }
    }

    /// Where the note of a routine is. Without the file, no session of it was cut.
    pub fn file(computer: &Computer, routine: &str) -> PathBuf {
        computer.state.join("resume").join(format!("{routine}.json"))
    }

    pub fn keep(&self, computer: &Computer, routine: &str) -> Result<()> {
        let mut note = json!({
            "work": self.work, "session_id": self.session, "attempts": self.attempts, "locks": self.locks,
        });
        if !self.harness.is_empty() {
            note["harness"] = json!(self.harness);
        }
        files::write_whole(&Cut::file(computer, routine), &ascii_json(&note))
    }

    /// Its working copy.
    pub fn folder(&self) -> &Path {
        &self.work
    }

    /// The cut session of a routine, None without one. A note with a wrong form is a fault: a new session starts.
    pub fn kept(computer: &Computer, routine: &str) -> Result<Option<Cut>> {
        let file = Cut::file(computer, routine);
        let Some(note) = files::object(&file)? else { return Ok(None) };
        let wrong = |key: &str| Fault::at(&file, format!("`{key}` is missing or has a wrong form"));
        let text = |key: &str| note.get(key).and_then(Value::as_str).ok_or_else(|| wrong(key));
        let session = text("session_id")?;
        // It becomes an option of the coding agent, so it is a UUID and nothing else.
        if !pattern("^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$").is_match(session) {
            return Err(wrong("session_id"));
        }
        let work = PathBuf::from(text("work")?);
        if !work.is_absolute() {
            return Err(wrong("work"));
        }
        let locks = match note.get("locks") {
            None => Table::new(),
            Some(locks) => locks.as_object().ok_or_else(|| wrong("locks"))?.clone(),
        };
        Ok(Some(Cut {
            work,
            session: session.into(),
            attempts: note.get("attempts").and_then(Value::as_u64).ok_or_else(|| wrong("attempts"))?,
            locks,
            harness: if note.contains_key("harness") { text("harness")?.into() } else { String::new() },
        }))
    }

    /// Make the working copy safe to start in again. A fault says why a new session starts instead. `base` is the runner's own
    /// clone, just fetched, which no session reaches. `still` says whether this computer still has the locks.
    pub fn take_up(self, harness: &str, base: &Clone, protected: &[String], still: impl FnOnce(&Table) -> bool) -> Result<GoesOn> {
        if self.harness != harness {
            return fail("another coding agent works here now, and it cannot go on with that conversation");
        }
        if self.attempts >= MOST_TIMES {
            return fail(format!("it went on {MOST_TIMES} times already"));
        }
        // The folder itself is the runner's, and a link in its place is not.
        if !fs::symlink_metadata(&self.work).is_ok_and(|about| about.is_dir()) {
            return fail("its working copy is gone");
        }
        let copy = WorkingCopy::at(&self.work)?;
        make_safe(&copy, base, protected)?;
        if !still(&self.locks) {
            return fail("another computer took over what it worked on");
        }
        Ok(GoesOn { copy, cut: self })
    }
}

/// A cut session that may go on. Its working copy was checked, and git's folder in it names no program and no other folder.
#[derive(Debug)]
pub struct GoesOn {
    copy: WorkingCopy,
    cut: Cut,
}

impl GoesOn {
    pub fn copy(&self) -> &WorkingCopy {
        &self.copy
    }

    pub fn conversation(&self) -> Conversation {
        Conversation::Again(self.cut.session.clone())
    }

    /// The note for when it is cut again, with the locks that it has now.
    pub fn cut_again(self, locks: Table) -> Cut {
        Cut { attempts: self.cut.attempts + 1, locks, ..self.cut }
    }
}

/// What the runner wrote down at the start.
struct Start {
    names: Vec<String>,
    state: BTreeMap<String, String>,
    commit: String,
}

impl Start {
    fn of(around: &Path) -> Result<Start> {
        let file = around.join(GUARDED);
        let note = files::object(&file)?.ok_or_else(|| Fault::new("the note of its start is missing"))?;
        let start = || {
            let read = |key: &str| note.get(key).cloned();
            let commit = note.get("start")?.as_str().filter(|commit| pattern("^([0-9a-f]{40}|[0-9a-f]{64})$").is_match(commit))?;
            Some(Start {
                names: serde_json::from_value(read("names")?).ok()?,
                state: serde_json::from_value(read("state")?).ok()?,
                commit: commit.into(),
            })
        };
        start().ok_or_else(|| Fault::new("the note of its start has a wrong form"))
    }
}

/// One file of a commit: its mode, and git's name for its content.
type Entry = (String, String);

fn make_safe(work: &WorkingCopy, base: &Clone, protected: &[String]) -> Result<()> {
    let around = around(work)?;
    let start = Start::of(around)?;
    let top = work.top().map_err(unseen("its working copy"))?;
    let own = OsStr::new(".git");
    if top.stands(own).map_err(unseen("git's folder"))? != Stands::Folder {
        return fail("its git folder is not the one it started with");
    }
    let git = top.inner(own).map_err(unseen("git's folder"))?;

    // The owner changed what binds the agents: the session would go on under the old rules.
    let names = in_one_place(protected);
    let set = |names: &[String]| names.iter().cloned().collect::<BTreeSet<_>>();
    if set(&names) != set(&start.names) {
        return fail("the list of the files that bind the agents changed since it started");
    }
    let (then, now) = (tree(base, &start.commit)?, tree(base, &base.main())?);
    let binding = |tree: &BTreeMap<PathBuf, Entry>| {
        let binds = |path: &Path| protected.iter().any(|pattern| protects(pattern, &path.to_string_lossy()));
        tree.iter().filter(|(path, _)| binds(path)).map(|(path, entry)| (path.clone(), entry.clone())).collect::<BTreeMap<_, _>>()
    };
    let (old, new) = (binding(&then), binding(&now));
    if old != new {
        let changed = unlike(&old, &new).into_iter().map(|path| path.to_string_lossy().into_owned());
        return fail(format!("the files that bind the agents changed on the default branch since it started: {}", some(changed)));
    }

    // One for all that is read below: the session made the files, and chose their sizes and their number.
    let budget = Budget::new();
    let state = state_of(&top, work.folder(), &names, &budget)?;
    if state != start.state {
        return fail(changed_files(unlike(&start.state, &state).into_iter().cloned()));
    }
    let Some(listed) = copy::listed(&git) else {
        return fail("git's folder or its list of files is broken");
    };
    let changed = at_any_depth(&top, work.folder(), protected, &then, &listed, &budget)?;
    if !changed.is_empty() {
        return fail(changed_files(changed.into_iter()));
    }
    // `git status` starts git in such a repository too, with the settings there.
    for (_, path) in listed.iter().filter(|(mode, _)| mode == "160000") {
        if leads_on(&top, &path.join(".git")).map_err(unseen("a repository in the copy"))? {
            return fail(format!("it has another repository on git's list of files: {}", plain_line(&path.to_string_lossy())));
        }
    }

    // The sandbox of a program that is left over holds this folder against writes. A new one would be free of that.
    let hooks = |folder: &Folder, at: &Path, name: &str| -> Result<BTreeMap<String, String>> {
        let mut look = Look::new(at, &budget);
        look.caches = true; // a hook in Python would start what lies there
        look.at(folder, OsStr::new(name), Path::new("hooks"))?;
        Ok(look.found)
    };
    let beside = Folder::at(around).map_err(unseen("the notes of its start"))?;
    let (had, has) = (hooks(&beside, around, HOOKS)?, hooks(&git, &work.folder().join(".git"), "hooks")?);
    if had != has {
        return fail(format!("it changed git's hooks: {}", some(unlike(&had, &has).into_iter().cloned())));
    }

    let config = fs::read(around.join(CONFIG)).map_err(|error| Fault::at(&around.join(CONFIG), error))?;
    clean(&git, &config)
}

/// Leave the work of the session in git's folder, and nothing that names a program or another folder.
fn clean(git: &Folder, config: &[u8]) -> Result<()> {
    let name = OsStr::new;
    // First all that refuses, so that a copy which is refused stays as it was.
    let names = git.names().map_err(unseen("git's folder"))?;
    for here in names.iter().filter(|here| GIT_WORK.iter().any(|work| *here == work)) {
        if REBASE.iter().any(|rebase| here == rebase) {
            return fail("it was cut in a rebase, and the list of a rebase can name programs");
        }
        plain(git, here, &Path::new(".git").join(here))?;
    }
    for other in ["objects/info/alternates", "objects/info/http-alternates"] {
        if leads_on(git, Path::new(other)).map_err(unseen("git's folder"))? {
            return fail(format!("git's folder names another folder for its objects, in .git/{other}"));
        }
    }

    let done = || -> io::Result<()> {
        let info = if git.stands(name("info"))? == Stands::Folder { Some(git.inner(name("info"))?) } else { None };
        let ignored = info.and_then(|info| info.read(name("exclude"), SETTINGS)).unwrap_or_default();
        for here in &names {
            let kept = here == "hooks" || GIT_WORK.iter().any(|work| here == work);
            // These two are written in place below, for the same reason as the hooks.
            let in_place = (here == "config" || here == "commondir") && matches!(git.stands(here)?, Stands::File(_, 1));
            if !kept && !in_place {
                git.remove(here)?;
            }
        }
        git.make(name("info"))?;
        git.inner(name("info"))?.write(name("exclude"), &ignored)?;
        git.write(name("commondir"), b".\n")?;
        git.write(name("config"), config)
    };
    done().map_err(|error| Fault::new(format!("git's folder cannot be made safe: {error}")))
}

/// Refuse a link, a device, and a second name of a file, in all that a name in git's folder holds. Git writes into some of
/// these files, and a second name could be the one of a file of the person. The objects have second names after a clone on one
/// disk, and git never changes them.
fn plain(folder: &Folder, name: &OsStr, path: &Path) -> Result<()> {
    let broken = |what: &str| fail(format!("{} is {what}", plain_line(&path.to_string_lossy())));
    match folder.stands(name).map_err(unseen("git's folder"))? {
        Stands::File(_, 1) | Stands::Nothing => Ok(()),
        Stands::File(..) if path.starts_with(".git/objects") => Ok(()),
        Stands::File(..) => broken("a file with a second name"),
        Stands::Link(_) => broken("a link"),
        Stands::Other => broken("no plain file"),
        Stands::Folder if path.components().count() > 100 => broken("too deep"),
        Stands::Folder => {
            let inner = folder.inner(name).map_err(unseen("git's folder"))?;
            let names = inner.names().map_err(unseen("git's folder"))?;
            names.iter().try_for_each(|name| plain(&inner, name, &path.join(name)))
        }
    }
}

/// Whether something stands at a path, or a link or a `..` on the way leads on. The path can be one that the session wrote.
fn leads_on(top: &Folder, path: &Path) -> io::Result<bool> {
    if !path.components().all(|part| matches!(part, Component::Normal(_))) {
        return Ok(true);
    }
    let mut at = top.inner(OsStr::new("."))?;
    let mut parts = path.iter().peekable();
    while let Some(part) = parts.next() {
        match at.stands(part)? {
            Stands::Folder if parts.peek().is_some() => at = at.inner(part)?,
            Stands::Folder | Stands::Link(_) => return Ok(true),
            Stands::Nothing => return Ok(false),
            Stands::File(..) | Stands::Other => return Ok(parts.peek().is_none()),
        }
    }
    Ok(false)
}

/// The changed files under the patterns that name no place, such as `CLAUDE.md`. `guarded.json` has the one at the top of a
/// folder pattern and leaves the others out, so the commit of the start says what was there. A new one counts in each folder of that commit, and wherever git lists it. In a folder that
/// the setup made, such as `node_modules`, nobody can say who wrote it.
fn at_any_depth(
    top: &Folder,
    at: &Path,
    protected: &[String],
    commit: &BTreeMap<PathBuf, Entry>,
    listed: &[(String, PathBuf)],
    budget: &Budget,
) -> Result<Vec<String>> {
    let patterns: Vec<&String> = protected.iter().filter(|name| !name.trim_end_matches('/').contains('/')).collect();
    let names = in_one_place(protected);
    let noted = |path: &Path| names.iter().any(|name| path.starts_with(name));
    let binds = |path: &Path| !noted(path) && patterns.iter().any(|pattern| protects(pattern, &path.to_string_lossy()));
    let mut changed = BTreeSet::new();
    let mut folders = BTreeSet::from([Path::new("")]);
    for (path, (mode, content)) in commit {
        folders.extend(path.ancestors().skip(1));
        if binds(path) && !same(top, path, mode, content, budget)? {
            changed.insert(path.clone());
        }
    }
    changed.extend(listed.iter().map(|(_, path)| path).filter(|path| binds(path) && !commit.contains_key(*path)).cloned());
    for folder in &folders {
        // A folder that is gone, or a link in its place, holds nothing new. What it held is looked at above.
        let Ok(open) = open(top, folder) else { continue };
        for name in open.names().map_err(unseen("a folder of the copy"))? {
            let path = folder.join(&name);
            if name == "__pycache__" || commit.contains_key(&path) || folders.contains(path.as_path()) || !binds(&path) {
                continue;
            }
            let mut look = Look::new(at, budget);
            look.at(&open, &name, &path)?;
            changed.extend(look.found.into_keys().map(PathBuf::from));
        }
    }
    Ok(changed.into_iter().map(|path| path.to_string_lossy().into_owned()).collect())
}

fn open(top: &Folder, path: &Path) -> io::Result<Folder> {
    path.iter().try_fold(top.inner(OsStr::new("."))?, |at, part| at.inner(part))
}

/// Whether a file of the copy is the one of the commit. An empty file and none are the same, as in `guarded.json`.
/// A file that is too large to read is a fault, and not only another one.
fn same(top: &Folder, path: &Path, mode: &str, content: &str, budget: &Budget) -> Result<bool> {
    let Ok((above, name)) = top.above(path) else { return Ok(false) };
    let link = match above.stands(name) {
        Ok(Stands::Link(_)) => true,
        Ok(Stands::File(..)) => false,
        Ok(Stands::Nothing) => return Ok(EMPTY.contains(&content)),
        _ => return Ok(false),
    };
    if link != (mode == "120000") {
        return Ok(false);
    }
    match blob(&above, name, content, budget) {
        Ok(now) => Ok(now == content),
        Err(error) if budget.spent() => Err(unseen(&plain_line(&path.to_string_lossy()))(error)),
        Err(_) => Ok(false),
    }
}

/// Git's name for an empty file, in SHA-1 and in SHA-256.
const EMPTY: [&str; 2] = ["e69de29bb2d1d6434b8b29ae775ad8c2e48c5391", "473a0f4c3be8a93681a267e3b1e9a7dcda1185436fe141f7749120a303721813"];

/// All files of a commit in the runner's own clone.
fn tree(base: &Clone, commit: &str) -> Result<BTreeMap<PathBuf, Entry>> {
    let said = base.git(&["ls-tree", "-r", "-z", "--full-tree", commit]);
    if !said.ok {
        return fail(format!("the commit {commit} is not in the clone of this computer: {}", said.err));
    }
    let entry = |line: &[u8]| {
        let tab = line.iter().position(|byte| *byte == b'\t')?;
        let about = String::from_utf8_lossy(&line[..tab]).into_owned();
        let mut words = about.split(' ');
        let (mode, content) = (words.next()?.to_string(), words.nth(1)?.to_string());
        Some((PathBuf::from(OsStr::from_bytes(&line[tab + 1..])), (mode, content)))
    };
    Ok(said.out.split(|byte| *byte == 0).filter_map(entry).collect())
}

/// The protected files that have one place, from the top of the copy.
fn in_one_place(protected: &[String]) -> Vec<String> {
    once(protected.iter().filter(|name| one_place(name)).map(|name| name.trim_end_matches('/').to_string()).collect())
}

fn state_of(top: &Folder, at: &Path, names: &[String], budget: &Budget) -> Result<BTreeMap<String, String>> {
    let mut look = Look::new(at, budget);
    names.iter().try_for_each(|name| look.follow(top, name))?;
    Ok(look.found)
}

/// A copy of a folder with its links as links. It goes where no session writes.
fn copy_folder(from: &Folder, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for name in from.names()? {
        let to = to.join(&name);
        match from.stands(&name)? {
            Stands::Folder => copy_folder(&from.inner(&name)?, &to)?,
            Stands::Link(leads) => symlink(leads, to)?,
            _ => {
                let mut new = File::options().write(true).create_new(true).mode(0o600).open(to)?;
                io::copy(&mut from.open(&name)?, &mut new)?;
            }
        }
    }
    Ok(())
}

fn around(work: &WorkingCopy) -> Result<&Path> {
    work.folder().parent().ok_or_else(|| Fault::at(work.folder(), "has no folder above it"))
}

/// The names where the two are not the same.
fn unlike<'a, K: Ord, V: PartialEq>(one: &'a BTreeMap<K, V>, other: &'a BTreeMap<K, V>) -> BTreeSet<&'a K> {
    one.keys().chain(other.keys()).filter(|name| one.get(name) != other.get(name)).collect()
}

fn changed_files(names: impl ExactSizeIterator<Item = String>) -> String {
    format!("it changed protected files in its working copy: {}", some(names))
}

/// The first names of a list that a session can make long, and put any sign in.
fn some(names: impl ExactSizeIterator<Item = String>) -> String {
    let more = names.len().saturating_sub(3);
    let shown = names.take(3).map(|name| plain_line(&name)).collect::<Vec<_>>().join(", ");
    if more > 0 { format!("{shown} and {more} more") } else { shown }
}

fn unseen<E: Display>(what: &str) -> impl Fn(E) -> Fault + '_ {
    move |error| Fault::new(format!("{what} cannot be looked at ({error})"))
}
