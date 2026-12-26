//! The scratch folder of a task: what a session on it puts there, the next one on the same task finds again.
//!
//! The runner keeps it in its own state, which no session reaches. A claim brings a copy to the session, into a folder beside
//! the working copy that the sandbox opens from the start. At the end of the session the runner keeps what is there then.
//! All that a session wrote is material of an attacker: both copies go through open folders only, follow no link, and take
//! plain files with one name and folders, and nothing else.
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use base::text::{ascii_json, hex, plain_line};
use base::{Computer, Fault, Result, files};
use ring::digest::{Context, SHA256};
use serde_json::{Value, json};

use crate::folder::{Folder, Stands};

/// Beside the working copy: the folders of the tasks of the session, one for each, by its number.
pub const TASKS: &str = "tasks";
/// Also there, where no session writes: which of them the runner brought in, each with the digest of what it held then.
const BROUGHT: &str = "scratch.json";
/// The most files and folders of one task, and how deep they go.
const ENTRIES: u64 = 100_000;
const DEPTH: usize = 50;

/// The scratch folders of one repository, for one session.
#[derive(Debug, Clone)]
pub struct Scratch {
    /// In the runner's state.
    store: PathBuf,
    /// The folder of the run, which holds the working copy.
    around: PathBuf,
    /// The most bytes of one task.
    limit: u64,
}

impl Scratch {
    pub fn of(computer: &Computer, repo: &str, around: &Path, limit_gb: f64) -> Scratch {
        let store = computer.state.join("scratch").join(repo);
        Scratch { store, around: around.into(), limit: (limit_gb.max(0.0) * 1e9) as u64 }
    }

    /// The folder that the sandbox opens. It is there before the session starts.
    pub fn make(around: &Path) -> Result<PathBuf> {
        let tasks = around.join(TASKS);
        let put = || {
            let beside = Folder::at(around)?;
            if beside.stands(OsStr::new(TASKS))? != Stands::Folder {
                beside.remove(OsStr::new(TASKS))?;
                beside.make(OsStr::new(TASKS))?;
            }
            Ok(())
        };
        put().map_err(|error: io::Error| Fault::at(&tasks, error))?;
        Ok(tasks)
    }

    /// Bring the folder of a claimed task to the session, and say where it is and how full. `reopened` is how often the task was
    /// opened again: one that was closed and opened again starts empty. A folder that the session has already stays.
    pub fn bring(&self, task: u64, reopened: u64) -> Result<String> {
        let name = OsString::from(task.to_string());
        let there = self.around.join(TASKS).join(&name);
        let broken = |error: io::Error| Fault::at(&there, error);
        let tasks = Folder::at(&Scratch::make(&self.around)?).map_err(broken)?;
        let mut brought = self.brought();
        if let Entry::Vacant(first) = brought.entry(task) {
            let _alone = self.alone()?;
            tasks.remove(&name).map_err(broken)?;
            tasks.make(&name).map_err(broken)?;
            if self.reopened(task) != Some(reopened) {
                self.forget(task)?;
            }
            files::write_whole(&self.note_of(task), &ascii_json(&json!({"reopened": reopened})))?;
            match Folder::at(&self.store).and_then(|store| store.inner(&name)) {
                Ok(kept) => copy(&kept, &tasks.inner(&name).map_err(broken)?, &mut Seen::new(u64::MAX)).map_err(broken)?,
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(Fault::at(&self.store, error)),
            }
            first.insert(tasks.inner(&name).and_then(|folder| digest(&folder)).map_err(broken)?);
            self.note_brought(&brought)?;
        }
        let seen = measure(&tasks.inner(&name).map_err(broken)?).map_err(broken)?;
        let full = format!("{} of {}", size(seen.bytes), size(self.limit));
        let over = if seen.bytes > self.limit { format!(" {}", self.too_much(&seen)) } else { String::new() };
        let empty = if seen.entries == 0 { " It is empty: nothing is kept for this task on this computer." } else { "" };
        Ok(format!("The scratch folder of #{task} is {}: {full}.{empty}{over}", there.display()))
    }

    /// Keep what the session changed, of each task that it was brought. One line for each that was not kept, and for each
    /// that replaced what another session kept meanwhile.
    pub fn keep(&self) -> Vec<String> {
        let kept = |task: u64| self.keep_one(task).unwrap_or_else(|fault| Some(format!("not kept: {}", fault.first_line())));
        self.brought().into_keys().filter_map(|task| Some(format!("scratch folder of #{task}: {}", kept(task)?))).collect()
    }

    fn keep_one(&self, task: u64) -> Result<Option<String>> {
        let name = OsString::from(task.to_string());
        let part = OsString::from(format!("{task}.new"));
        let at = self.around.join(TASKS).join(&name);
        let broken = |error: io::Error| Fault::at(&at, error);
        // No link on the way: a session can put one in the place of its folder.
        let beside = Folder::at(&self.around).map_err(broken)?;
        let from = beside.inner(OsStr::new(TASKS)).and_then(|tasks| tasks.inner(&name)).map_err(broken)?;
        let seen = measure(&from).map_err(broken)?;
        if seen.bytes > self.limit {
            return Ok(Some(self.too_much(&seen)));
        }
        let lost = |error: io::Error| Fault::at(&self.store, error);
        let _alone = self.alone()?;
        let store = Folder::at(&self.store).map_err(lost)?;
        store.remove(&part).map_err(lost)?;
        store.make(&part).map_err(lost)?;
        // The session can have left a program that still writes: the copy counts on its own, and stops at the limit.
        let mut copied = Seen::new(self.limit);
        if let Err(error) = copy(&from, &store.inner(&part).map_err(lost)?, &mut copied) {
            store.remove(&part).map_err(lost)?;
            return Err(broken(error));
        }
        // A folder that the session only read is not written back: another one can have kept newer work since.
        let mine = store.inner(&part).and_then(|folder| digest(&folder)).map_err(lost)?;
        let mut brought = self.brought();
        let had = brought.get(&task).cloned().unwrap_or_default();
        if mine == had {
            store.remove(&part).map_err(lost)?;
            return Ok(None);
        }
        let stored = match store.inner(&name) {
            Ok(kept) => digest(&kept).map_err(lost)?,
            Err(error) if error.kind() == ErrorKind::NotFound => nothing(),
            Err(error) => return Err(lost(error)),
        };
        let replaced = stored != had && stored != mine;
        store.remove(&name).map_err(lost)?;
        fs::rename(self.store.join(&part), self.store.join(&name)).map_err(lost)?;
        // A session that goes on after a cut starts from what it kept now.
        brought.insert(task, mine);
        self.note_brought(&brought)?;
        let words = "another session kept something for this task after this one got the folder: this one replaced it";
        Ok(replaced.then(|| words.into()))
    }

    /// One session at a time reads or writes the store: two that end at once would share the part of a copy.
    fn alone(&self) -> Result<Option<File>> {
        files::lock_at(&self.store.join("lock"), true)
    }

    /// Forget the folders of the tasks that are not in `open`.
    pub fn sweep(computer: &Computer, repo: &str, open: &[u64]) -> Vec<String> {
        let all = Scratch::of(computer, repo, Path::new(""), 0.0);
        let entries = fs::read_dir(&all.store).into_iter().flatten().flatten();
        let mut closed: Vec<u64> = entries
            .filter_map(|entry| entry.file_name().to_str()?.split('.').next()?.parse().ok())
            .filter(|task| !open.contains(task))
            .collect();
        closed.sort_unstable();
        closed.dedup();
        let gone = |task: u64| all.forget(task).err().map(|fault| format!("scratch folder of #{task} stays: {}", fault.first_line()));
        closed.into_iter().filter_map(gone).collect()
    }

    fn forget(&self, task: u64) -> Result<()> {
        let lost = |error: io::Error| Fault::at(&self.store, error);
        let store = match Folder::at(&self.store) {
            Ok(store) => store,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(lost(error)),
        };
        for name in [task.to_string(), format!("{task}.new"), format!("{task}.json")] {
            store.remove(OsStr::new(&name)).map_err(lost)?;
        }
        Ok(())
    }

    fn note_of(&self, task: u64) -> PathBuf {
        self.store.join(format!("{task}.json"))
    }

    fn reopened(&self, task: u64) -> Option<u64> {
        files::note(&self.note_of(task)).get("reopened").and_then(Value::as_u64)
    }

    fn brought(&self) -> BTreeMap<u64, String> {
        let note = files::note(&self.around.join(BROUGHT));
        let tasks = note.get("tasks").and_then(Value::as_object).into_iter().flatten();
        tasks.filter_map(|(task, had)| Some((task.parse().ok()?, had.as_str()?.to_string()))).collect()
    }

    fn note_brought(&self, brought: &BTreeMap<u64, String>) -> Result<()> {
        files::write_whole(&self.around.join(BROUGHT), &ascii_json(&json!({"tasks": brought})))
    }

    fn too_much(&self, seen: &Seen) -> String {
        let largest = seen.largest.iter().map(|(bytes, path)| format!("{} {}", plain_line(&path.to_string_lossy()), size(*bytes)));
        format!(
            "It holds {}, and the limit is {}: nothing of it is kept until it is smaller, and what was kept before stays. The \
             largest files: {}",
            size(seen.bytes),
            size(self.limit),
            largest.collect::<Vec<_>>().join(", ")
        )
    }
}

fn size(bytes: u64) -> String {
    match bytes {
        1_000_000_000.. => format!("{:.1} GB", bytes as f64 / 1e9),
        1_000_000.. => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{} kB", bytes.div_ceil(1000)),
    }
}

/// What a walk has seen so far.
struct Seen {
    bytes: u64,
    entries: u64,
    most: u64,
    /// The three largest files.
    largest: Vec<(u64, PathBuf)>,
}

impl Seen {
    fn new(most: u64) -> Seen {
        Seen { bytes: 0, entries: 0, most, largest: Vec::new() }
    }

    fn entry(&mut self, depth: usize) -> io::Result<()> {
        self.entries += 1;
        if self.entries > ENTRIES || depth > DEPTH {
            return Err(io::Error::other(format!("it has more than {ENTRIES} files, or folders deeper than {DEPTH}")));
        }
        Ok(())
    }

    fn file(&mut self, bytes: u64, path: PathBuf) {
        self.bytes = self.bytes.saturating_add(bytes);
        self.largest.push((bytes, path));
        self.largest.sort_by_key(|one| std::cmp::Reverse(one.0));
        self.largest.truncate(3);
    }
}

/// The plain files with one name, by their sizes.
fn measure(folder: &Folder) -> io::Result<Seen> {
    fn walk(folder: &Folder, at: &Path, depth: usize, seen: &mut Seen) -> io::Result<()> {
        for name in folder.names()? {
            seen.entry(depth)?;
            match folder.stands(&name)? {
                Stands::Folder => walk(&folder.inner(&name)?, &at.join(&name), depth + 1, seen)?,
                Stands::File(bytes, 1) => seen.file(bytes, at.join(&name)),
                _ => {}
            }
        }
        Ok(())
    }
    let mut seen = Seen::new(u64::MAX);
    walk(folder, Path::new(""), 0, &mut seen)?;
    Ok(seen)
}

/// The digest of an empty folder.
fn nothing() -> String {
    hex(Context::new(&SHA256).finish().as_ref())
}

/// One word for all that a folder holds: the names, the files and whether each can run. Only a folder that [`copy`] filled,
/// or one in the store, is asked: no session writes there.
fn digest(folder: &Folder) -> io::Result<String> {
    fn walk(folder: &Folder, at: &Path, all: &mut Context) -> io::Result<()> {
        for name in folder.names()? {
            let path = at.join(&name);
            let bytes = path.as_os_str().as_encoded_bytes();
            let stands = folder.stands(&name)?;
            let kind: &[u8] = match stands {
                Stands::Folder => b"d",
                Stands::File(..) => b"f",
                _ => continue,
            };
            all.update(kind);
            all.update(&(bytes.len() as u64).to_le_bytes());
            all.update(bytes);
            if stands == Stands::Folder {
                walk(&folder.inner(&name)?, &path, all)?;
                continue;
            }
            let mut file = folder.open(&name)?;
            let runs = file.metadata()?.mode() & 0o100 != 0;
            let (mut one, mut part) = (Context::new(&SHA256), [0; 1 << 16]);
            loop {
                match file.read(&mut part)? {
                    0 => break,
                    read => one.update(&part[..read]),
                }
            }
            all.update(&[u8::from(runs)]);
            all.update(one.finish().as_ref());
        }
        Ok(())
    }
    let mut all = Context::new(&SHA256);
    walk(folder, Path::new(""), &mut all)?;
    Ok(hex(all.finish().as_ref()))
}

/// Copy into an empty folder. A link, a second name of a file, a device, a pipe and a socket are left out.
fn copy(from: &Folder, to: &Folder, seen: &mut Seen) -> io::Result<()> {
    fn walk(from: &Folder, to: &Folder, depth: usize, seen: &mut Seen) -> io::Result<()> {
        for name in from.names()? {
            seen.entry(depth)?;
            match from.stands(&name)? {
                Stands::Folder => {
                    to.make(&name)?;
                    walk(&from.inner(&name)?, &to.inner(&name)?, depth + 1, seen)?;
                }
                Stands::File(_, 1) => {
                    let file = from.open(&name)?;
                    // It is asked again of the open file: another program can have changed the name since.
                    let about = file.metadata()?;
                    if !about.is_file() || about.nlink() != 1 {
                        continue;
                    }
                    let left = seen.most - seen.bytes;
                    let mut new = to.create(&name, about.mode() & 0o700 | 0o600)?;
                    let bytes = io::copy(&mut file.take(left.saturating_add(1)), &mut new)?;
                    if bytes > left {
                        return Err(io::Error::other("it grew past the limit while it was copied"));
                    }
                    seen.bytes += bytes;
                }
                _ => {}
            }
        }
        Ok(())
    }
    walk(from, to, 0, seen)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use rustix::fs::{CWD, FileType, Mode, mknodat};

    use super::*;

    /// A computer's state, a run, and a file of the person.
    struct Made {
        folder: tempfile::TempDir,
    }

    impl Made {
        fn new() -> Made {
            let made = Made { folder: tempfile::tempdir().expect("a folder") };
            fs::write(made.at("theirs"), "theirs").expect("a file");
            made
        }

        fn at(&self, name: &str) -> PathBuf {
            self.folder.path().join(name)
        }

        /// The scratch folders of a session in the run `run`, with room for `limit` bytes.
        fn run(&self, run: &str, limit: u64) -> Scratch {
            fs::create_dir_all(self.at(run)).expect("a folder");
            Scratch { store: self.at("state/scratch/demo"), around: self.at(run), limit }
        }

        fn read(&self, name: &str) -> Option<String> {
            fs::read_to_string(self.at(name)).ok()
        }
    }

    #[test]
    fn two_sessions_that_end_at_once_each_keep_a_whole_folder() {
        let made = Made::new();
        let runs = ["one", "two"].map(|run| (run, made.run(run, 1_000_000)));
        runs.iter().for_each(|(_, scratch)| drop(scratch.bring(5, 0).expect("it comes")));
        std::thread::scope(|ends| {
            for (run, scratch) in &runs {
                let made = &made;
                ends.spawn(move || {
                    for round in 0..100 {
                        for file in 0..20 {
                            fs::write(made.at(&format!("{run}/tasks/5/{file}")), format!("{run} {round}")).expect("a file");
                        }
                        let lines = scratch.keep();
                        assert!(lines.iter().all(|line| !line.contains("not kept:")), "{lines:?}");
                    }
                });
            }
        });
        made.run("next", 1_000_000).bring(5, 0).expect("it comes");
        let held: std::collections::BTreeSet<_> = (0..20).map(|file| made.read(&format!("next/tasks/5/{file}"))).collect();
        assert_eq!(held.len(), 1, "{held:?}");
    }

    #[test]
    fn the_next_session_on_a_task_finds_what_the_last_one_left() {
        let made = Made::new();
        let first = made.run("one", 1000);
        let said = first.bring(5, 0).expect("it comes");
        assert!(said.contains("one/tasks/5: 0 kB of 1 kB. It is empty"), "{said}");
        fs::create_dir(made.at("one/tasks/5/deep")).expect("a folder");
        fs::write(made.at("one/tasks/5/deep/note"), "measured").expect("a file");
        assert!(first.keep().is_empty());
        assert!(!made.run("two", 1000).bring(5, 0).expect("it comes").contains("empty"));
        assert_eq!(made.read("two/tasks/5/deep/note").as_deref(), Some("measured"));
        assert!(made.run("two", 1000).bring(6, 0).expect("another task").contains("empty"));
        // What the session has already is not brought over it.
        fs::write(made.at("two/tasks/5/deep/note"), "later").expect("a file");
        made.run("two", 1000).bring(5, 0).expect("once more");
        assert_eq!(made.read("two/tasks/5/deep/note").as_deref(), Some("later"));
    }

    #[test]
    fn a_task_that_was_closed_starts_empty() {
        let made = Made::new();
        let first = made.run("one", 1000);
        for task in [5, 6] {
            first.bring(task, 0).expect("it comes");
            fs::write(made.at(&format!("one/tasks/{task}/note")), "old").expect("a file");
        }
        assert!(first.keep().is_empty());
        assert!(made.run("two", 1000).bring(5, 1).expect("opened again").contains("empty"));
        let computer = base::Computer::at(
            made.folder.path(),
            made.at("state"),
            made.at("config"),
            base::systemd::Systemd { units: made.at("units"), live: false },
            Vec::new(),
        );
        assert!(Scratch::sweep(&computer, "demo", &[5]).is_empty());
        assert!(!made.at("state/scratch/demo/6").exists() && !made.at("state/scratch/demo/6.json").exists());
        assert!(made.at("state/scratch/demo/5.json").exists());
    }

    #[test]
    fn nothing_but_plain_files_and_folders_comes_out_or_in() {
        let made = Made::new();
        let first = made.run("one", 1000);
        first.bring(5, 0).expect("it comes");
        first.bring(6, 0).expect("it comes");
        let at = made.at("one/tasks/5");
        symlink(made.at("theirs"), at.join("link")).expect("a link");
        symlink(made.folder.path(), at.join("out")).expect("a link to a folder");
        symlink("../6", at.join("other")).expect("a link to another task");
        fs::hard_link(made.at("theirs"), at.join("second")).expect("a second name");
        for (name, kind) in [("socket", FileType::Socket), ("pipe", FileType::Fifo)] {
            mknodat(CWD, at.join(name), kind, Mode::from_raw_mode(0o600), 0).expect(name);
        }
        fs::write(at.join("plain"), "mine").expect("a file");
        assert!(first.keep().is_empty());
        let names = Folder::at(&made.at("state/scratch/demo/5")).and_then(|kept| kept.names()).expect("it");
        assert_eq!(names, ["plain"]);

        // A link in the store does not come in either.
        symlink(made.at("theirs"), made.at("state/scratch/demo/5/link")).expect("a link");
        let second = made.run("two", 1000);
        // What the session put at a name before the claim goes, and nothing is written through it.
        fs::create_dir_all(made.at("two/tasks")).expect("a folder");
        fs::create_dir(made.at("mine")).expect("a folder");
        symlink(made.at("mine"), made.at("two/tasks/5")).expect("a link");
        second.bring(5, 0).expect("it comes");
        assert!(!made.at("two/tasks/5/link").exists() && !made.at("mine/plain").exists());

        // A link in the place of the folder, or of all of them, keeps nothing and takes nothing.
        fs::remove_dir_all(made.at("two/tasks/5")).expect("it goes");
        symlink(made.folder.path(), made.at("two/tasks/5")).expect("a link");
        assert!(second.keep()[0].starts_with("scratch folder of #5: not kept"));
        fs::remove_dir_all(made.at("two/tasks")).expect("it goes");
        symlink(made.at("one/tasks"), made.at("two/tasks")).expect("a link");
        assert!(second.keep()[0].contains("not kept"));
        assert_eq!(made.read("state/scratch/demo/5/plain").as_deref(), Some("mine"));
        assert_eq!(made.read("theirs").as_deref(), Some("theirs"));
    }

    #[test]
    fn a_folder_that_the_session_made_itself_is_kept_for_no_task() {
        let made = Made::new();
        let first = made.run("one", 1000);
        first.bring(5, 0).expect("it comes");
        fs::create_dir(made.at("one/tasks/6")).expect("a folder");
        fs::write(made.at("one/tasks/6/note"), "not mine").expect("a file");
        assert!(first.keep().is_empty());
        assert!(!made.at("state/scratch/demo/6").exists());
    }

    #[test]
    fn over_the_limit_nothing_new_is_kept_and_the_largest_files_are_named() {
        let made = Made::new();
        let first = made.run("one", 100);
        first.bring(5, 0).expect("it comes");
        fs::write(made.at("one/tasks/5/small"), "kept").expect("a file");
        assert!(first.keep().is_empty());
        fs::write(made.at("one/tasks/5/large"), [b'x'; 200]).expect("a file");
        let said = first.keep();
        assert!(said[0].contains("the limit is 1 kB") && said[0].contains("largest files: large 1 kB, small 1 kB"), "{said:?}");
        assert!(first.bring(5, 0).expect("asked again").contains("nothing of it is kept"));
        assert_eq!(made.read("state/scratch/demo/5/small").as_deref(), Some("kept"));
        assert!(!made.at("state/scratch/demo/5/large").exists());
    }

    #[test]
    fn a_session_that_only_read_takes_nothing_from_a_later_one() {
        let made = Made::new();
        let first = made.run("one", 1000);
        first.bring(5, 0).expect("it comes");
        fs::write(made.at("one/tasks/5/note"), "round 1").expect("a file");
        assert!(first.keep().is_empty());
        let reviewer = made.run("reviewer", 1000);
        reviewer.bring(5, 0).expect("it comes");
        let rework = made.run("rework", 1000);
        rework.bring(5, 0).expect("it comes");
        fs::write(made.at("rework/tasks/5/note"), "round 2").expect("a file");
        assert!(rework.keep().is_empty());
        assert!(reviewer.keep().is_empty());
        made.run("next", 1000).bring(5, 0).expect("it comes");
        assert_eq!(made.read("next/tasks/5/note").as_deref(), Some("round 2"));
    }

    #[test]
    fn a_change_that_replaces_what_another_session_kept_is_said() {
        let made = Made::new();
        let (one, other) = (made.run("one", 1000), made.run("other", 1000));
        one.bring(5, 0).expect("it comes");
        other.bring(5, 0).expect("it comes");
        fs::write(made.at("one/tasks/5/note"), "of one").expect("a file");
        assert!(one.keep().is_empty());
        fs::write(made.at("other/tasks/5/note"), "of two").expect("a file");
        let said = other.keep();
        assert!(said.len() == 1 && said[0].starts_with("scratch folder of #5: ") && said[0].contains("replaced"), "{said:?}");
        assert_eq!(made.read("state/scratch/demo/5/note").as_deref(), Some("of two"));
    }

    /// A cut session goes on in the same run: what it kept at the cut is its own, and no other session's.
    #[test]
    fn a_session_that_goes_on_after_a_cut_replaces_its_own_without_a_word() {
        let made = Made::new();
        let first = made.run("one", 1000);
        first.bring(5, 0).expect("it comes");
        for text in ["before the cut", "after it, same"] {
            fs::write(made.at("one/tasks/5/note"), text).expect("a file");
            assert!(first.keep().is_empty());
            assert_eq!(made.read("state/scratch/demo/5/note").as_deref(), Some(text));
        }
    }
}
