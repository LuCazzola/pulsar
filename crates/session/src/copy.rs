//! The working copy of a session. The setup and the session write in it, so a link in it can lead anywhere, and git's own
//! folder in it can name programs. The runner reads it, writes in it and asks git about it in the ways of this file only.
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, symlink};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use base::programs::{ASK, CLONE, Said, command, end_of, ends_by, git, must};
use base::repository::{Clone, far};
use base::{Fault, Result, fail};

use crate::folder::{Folder, Stands};

/// The most bytes of a file that names something, such as git's `HEAD`, and of git's list of files.
const SMALL: u64 = 10_000;
const INDEX: u64 = 500_000_000;

/// The folder of a session's own notes in its working copy, and the file for its report there.
pub const SCRATCH: &str = ".pulsar-run";
pub const REPORT: &str = ".pulsar-run/report.md";

#[derive(Debug)]
pub struct WorkingCopy(PathBuf);

impl WorkingCopy {
    /// The folder with its whole path, and no link on it.
    pub fn at(folder: &Path) -> Result<WorkingCopy> {
        let real = folder.canonicalize().map_err(|error| Fault::at(folder, error))?;
        if real.is_dir() { Ok(WorkingCopy(real)) } else { fail(format!("{} is no folder", folder.display())) }
    }

    /// A copy of a person's checkout as it is now: its last commit, and each file changed or added since that git does not ignore.
    pub fn of_checkout(checkout: &Path, to: &Path) -> Result<WorkingCopy> {
        let mut clone = command("git", &["clone", "--quiet", "--no-hardlinks", "--"], None);
        clone.arg(checkout).arg(to);
        must(end_of(clone, Some(CLONE)), &format!("git clone {}", checkout.display()))?;
        let copy = WorkingCopy::at(to)?;
        for args in [
            // Git would note in the person's index what it saw, with the rights of a file of pulsar.
            &[
                "-c",
                "diff.autoRefreshIndex=false",
                "diff",
                "--name-only",
                "--no-renames",
                "--no-ext-diff",
                "--ignore-submodules=all",
                "-z",
                "HEAD",
            ][..],
            &["ls-files", "--others", "--exclude-standard", "-z"],
        ] {
            let said = git(checkout, args);
            if !said.ok {
                return fail(format!("git cannot list the changes in {}: {}", checkout.display(), said.err));
            }
            for name in said.out.split(|byte| *byte == 0).filter(|name| !name.is_empty()) {
                let name = Path::new(OsStr::from_bytes(name));
                copy.take(checkout, name).map_err(|error| Fault::at(&checkout.join(name), error))?;
            }
        }
        Ok(copy)
    }

    /// A fresh copy of the repository at `url`, on `commit`. It takes its objects from the cache clone and then stands alone: the
    /// sandbox hides that clone, and git could not read what the copy still borrowed. No other commit is checked out on the way.
    pub fn fresh(clone: &Clone, url: &str, commit: &str, to: &Path, waits: &[u64]) -> Result<WorkingCopy> {
        let new = || {
            // A new branch gets no upstream: git would write it into the settings, which the sandbox holds, and leave `HEAD` behind.
            let mut new = command("git", &["clone", "--config", "branch.autoSetupMerge=false", "--quiet", "--no-checkout"], None);
            new.arg("--reference-if-able");
            new.arg(&clone.folder).args(["--dissociate", "--", url]).arg(to);
            end_of(new, Some(CLONE))
        };
        must(far(waits, new), &format!("git clone {url}"))?;
        must(git(to, &["reset", "--quiet", "--hard", commit]), "git reset")?;
        let copy = WorkingCopy::at(to)?;
        copy.make_scratch().map_err(|error| Fault::at(&copy.0.join(SCRATCH), error))?;
        Ok(copy)
    }

    /// The folder for the session's own notes, which git never sees. The repository can hold a link under this name, or a report.
    fn make_scratch(&self) -> io::Result<()> {
        let scratch = self.0.join(SCRATCH);
        if !fs::symlink_metadata(&scratch).is_ok_and(|about| about.is_dir()) {
            clear(&scratch)?;
            fs::create_dir(&scratch)?;
        }
        clear(&self.0.join(REPORT))?;
        fs::create_dir_all(self.0.join(".git/info"))?;
        let mut exclude = File::options().append(true).create(true).open(self.0.join(".git/info/exclude"))?;
        exclude.write_all(format!("\n{SCRATCH}/\n").as_bytes())
    }

    /// Make a copy that a session wrote in ready for its next start: the folder for its notes is one, and has no report.
    pub fn without_report(&self) -> Result<()> {
        let clear = || {
            let (top, scratch) = (self.top()?, OsStr::new(SCRATCH));
            if top.stands(scratch)? != Stands::Folder {
                top.remove(scratch)?;
                top.make(scratch)?;
            }
            let (above, report) = top.above(Path::new(REPORT))?;
            above.remove(report)
        };
        clear().map_err(|error| Fault::at(&self.0.join(REPORT), error))
    }

    /// Bring one path of the checkout into the copy. A link comes as a link, as git would commit it. The last commit can hold
    /// one in the place of a folder that is here now: it goes, so nothing is written through it.
    fn take(&self, checkout: &Path, name: &Path) -> io::Result<()> {
        if !name.components().all(|part| matches!(part, Component::Normal(_))) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "no path inside the checkout"));
        }
        let (from, to) = (checkout.join(name), self.0.join(name));
        let above: Vec<&Path> = name.ancestors().skip(1).filter(|at| !at.as_os_str().is_empty()).collect();
        let is_folder = |path: &Path| fs::symlink_metadata(path).is_ok_and(|about| about.is_dir());
        let plain_way = |top: &Path| above.iter().all(|at| is_folder(&top.join(at)));
        // What git lists below a folder that is a link now is gone.
        let there = if plain_way(checkout) { fs::symlink_metadata(&from).ok() } else { None };
        let Some(there) = there else {
            return if plain_way(&self.0) && !is_folder(&to) { clear(&to) } else { Ok(()) };
        };
        if !there.is_file() && !there.is_symlink() {
            return Ok(()); // a repository of its own, or what git keeps nothing of
        }
        for at in above.iter().rev().map(|at| self.0.join(at)).filter(|at| !is_folder(at)) {
            clear(&at)?;
            fs::create_dir(at)?;
        }
        clear(&to)?;
        if there.is_symlink() {
            return symlink(fs::read_link(from)?, to);
        }
        let mut new = File::options().write(true).create_new(true).mode(there.mode() & 0o777).open(to)?;
        io::copy(&mut File::open(from)?, &mut new).map(drop)
    }

    pub fn folder(&self) -> &Path {
        &self.0
    }

    /// The folder by its handle.
    pub(crate) fn top(&self) -> io::Result<Folder> {
        Folder::at(&self.0)
    }

    /// The bytes of a plain file, None when there is none, it is larger than `most`, or a link is on the way. A file with a
    /// second name counts as none: that name could be the one of a file of the person.
    pub fn read(&self, name: &str, most: u64) -> Option<Vec<u8>> {
        let (above, last) = self.top().ok()?.above(Path::new(name)).ok()?;
        above.read(last, most)
    }

    /// The end of a plain file, `most` bytes of it. None as for [`WorkingCopy::read`], but not for its size.
    pub fn tail(&self, name: &str, most: u64) -> Option<Vec<u8>> {
        let (above, last) = self.top().ok()?.above(Path::new(name)).ok()?;
        let mut file = above.open(last).ok()?;
        let about = file.metadata().ok().filter(|about| about.is_file() && about.nlink() == 1)?;
        file.seek(SeekFrom::Start(about.len().saturating_sub(most))).ok()?;
        let mut bytes = Vec::new();
        file.take(most).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    /// Write a file, and follow no link. It writes into the file that is there: the sandbox of a program that is left over
    /// holds this very file, and a new one under the name would be free of that. What is no plain file is replaced.
    pub fn write(&self, name: &str, content: &[u8]) -> Result<()> {
        let put = || {
            let (above, last) = self.top()?.above(Path::new(name))?;
            above.write(last, content)
        };
        put().map_err(|error| Fault::at(&self.0.join(name), error))
    }

    /// Hold git's folder: `.git/commondir` names the folder that git takes its settings from, and the coding agent runs git
    /// here outside the sandbox. So the file is always there, and it names this very folder. A sandbox can protect a file only
    /// when it is there.
    pub fn hold_git(&self) -> Result<()> {
        let git = self.0.join(".git");
        if !fs::symlink_metadata(&git).is_ok_and(|about| about.is_dir()) {
            return Err(Fault::at(&git, "is no folder"));
        }
        if self.read(".git/commondir", SMALL).as_deref() == Some(b".\n") { Ok(()) } else { self.write(".git/commondir", b".\n") }
    }

    /// What git says about this folder. Its own settings can name programs that git starts, and here they would run as the
    /// person, outside the sandbox. So git gets a folder that is made for this one question, with no settings in it. Only the
    /// objects, the branches and the list of files are those of the copy. It asks, and it never writes, fetches or pushes.
    pub fn git(&self, args: &[&str]) -> Said {
        self.ask_git(".git", &self.0, args, None).unwrap_or_else(unsafe_git)
    }

    /// The same, for an answer whose length the session chooses. Only `most` bytes and one more are read, so a longer
    /// answer shows by its length, and `ok` says nothing then.
    pub(crate) fn git_at_most(&self, args: &[&str], most: usize) -> Said {
        self.ask_git(".git", &self.0, args, Some(most)).unwrap_or_else(unsafe_git)
    }

    /// The same about a second working tree, which `git worktree add` made from this copy. Its list of files and its `HEAD` are
    /// in git's folder of this copy, and the file `.git` in the tree says where.
    pub fn git_in_tree(&self, tree: &WorkingCopy, args: &[&str]) -> Said {
        let ask = || {
            let named = String::from_utf8(tree.read(".git", SMALL)?).ok()?;
            let its = Path::new(named.strip_prefix("gitdir: ")?.trim_end_matches('\n')).strip_prefix(&self.0).ok()?;
            if its.starts_with(".git/worktrees") { self.ask_git(its.to_str()?, &tree.0, args, None) } else { None }
        };
        ask().unwrap_or_else(unsafe_git)
    }

    /// Delete a folder with all that is in it. A link in its place or on the way to it is a fault, and of a link inside it only
    /// the link goes.
    pub fn remove_folder(&self, name: &Path) -> Result<()> {
        let remove = || {
            let (above, last) = self.top()?.above(name)?;
            if above.stands(last)? != Stands::Folder {
                return Err(io::Error::from(io::ErrorKind::NotADirectory));
            }
            above.remove(last)
        };
        remove().map_err(|error| Fault::at(&self.0.join(name), error))
    }

    /// `at` is the folder in this copy that has the `HEAD` and the list of files of the working tree `top`.
    fn ask_git(&self, at: &str, top: &Path, args: &[&str], most: Option<usize>) -> Option<Said> {
        let (head, index) = (self.read(&format!("{at}/HEAD"), SMALL)?, self.read(&format!("{at}/index"), INDEX));
        let own = self.0.join(".git");
        let common = self.read(".git/commondir", SMALL);
        if fs::symlink_metadata(own.join("commondir")).is_ok() && common.as_deref() != Some(b".\n") {
            return None;
        }
        let made = git_folder(&head, index.as_deref())?;
        let at = made.path();
        for name in ["objects", "refs", "packed-refs", "logs", "shallow"] {
            match fs::symlink_metadata(own.join(name)) {
                Ok(about) if about.is_symlink() => return None,
                Ok(_) => symlink(own.join(name), at.join(name)).ok()?,
                Err(_) => {}
            }
        }
        fs::create_dir(at.join("info")).ok()?;
        fs::write(at.join("info/exclude"), self.read(".git/info/exclude", SMALL * 100).unwrap_or_default()).ok()?;
        Some(ask(at, top, args, most))
    }
}

/// Git's list of files, with the mode of each. The question needs nothing else of the copy, so nothing else is looked at. None
/// when git would not take this folder for its own: it would look for another one, such as the copy itself.
pub(crate) fn listed(git: &Folder) -> Option<Vec<(String, PathBuf)>> {
    let name = OsStr::new;
    let folder = |of: &str| git.stands(name(of)).ok() == Some(Stands::Folder);
    let index = git.read(name("index"), INDEX);
    if !folder("objects") || !folder("refs") || index.is_none() && git.stands(name("index")).ok() != Some(Stands::Nothing) {
        return None;
    }
    let made = git_folder(&git.read(name("HEAD"), SMALL)?, index.as_deref())?;
    ["objects", "refs"].iter().try_for_each(|name| fs::create_dir(made.path().join(name))).ok()?;
    let said = ask(made.path(), made.path(), &["ls-files", "-s", "-z"], None);
    let entry = |entry: &[u8]| {
        let tab = entry.iter().position(|byte| *byte == b'\t')?;
        let mode = String::from_utf8_lossy(&entry[..tab]).split(' ').next()?.to_string();
        Some((mode, PathBuf::from(OsStr::from_bytes(&entry[tab + 1..]))))
    };
    if said.ok { said.out.split(|byte| *byte == 0).filter(|line| !line.is_empty()).map(entry).collect() } else { None }
}

/// A folder for one question to git, with no settings of the copy in it.
fn git_folder(head: &[u8], index: Option<&[u8]>) -> Option<tempfile::TempDir> {
    let made = tempfile::Builder::new().prefix("pulsar-git-").tempdir().ok()?;
    let at = made.path();
    fs::write(at.join("config"), "[core]\n\trepositoryformatversion = 0\n\tbare = false\n").ok()?;
    fs::write(at.join("HEAD"), head).ok()?;
    if let Some(index) = index {
        // Git trusts the size and the time of a file that is older than its list. A new list would hide a change made in
        // the same moment, and with one this old git reads each file.
        fs::write(at.join("index"), index).ok()?;
        File::options().write(true).open(at.join("index")).ok()?.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1)).ok()?;
    }
    Some(made)
}

/// Ask git with this folder as its own, and nothing from the environment or the settings of this computer.
fn ask(at: &Path, top: &Path, args: &[&str], most: Option<usize>) -> Said {
    let Some((first, rest)) = args.split_first() else { return unsafe_git() };
    // A repository inside the folder has settings of its own, which git would read there.
    let quiet: &[&str] = if ["status", "diff"].contains(first) { &["--ignore-submodules=all"] } else { &[] };
    let mut git = command("git", &[&[*first], quiet, rest].concat(), Some(top));
    for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().starts_with("GIT_")) {
        git.env_remove(name);
    }
    git.env("GIT_DIR", at).env("GIT_WORK_TREE", top).env("GIT_CONFIG_GLOBAL", "/dev/null");
    let on = ["GIT_CONFIG_NOSYSTEM", "GIT_ATTR_NOSYSTEM", "GIT_NO_LAZY_FETCH", "GIT_NO_REPLACE_OBJECTS"].map(|name| (name, "1"));
    git.envs(on).envs([("GIT_OPTIONAL_LOCKS", "0"), ("GIT_TERMINAL_PROMPT", "0"), ("GIT_PAGER", "cat")]);
    match most {
        None => end_of(git, Some(ASK)),
        Some(most) => first_of(git, most),
    }
}

/// The start of what a program says, `most` bytes and one more. Then its pipe is closed, which ends it.
fn first_of(mut command: Command, most: usize) -> Said {
    let broken = |error: io::Error| Said { err: error.to_string(), ..Said::default() };
    let mut child = match command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(child) => child,
        Err(error) => return broken(error),
    };
    fn reader(from: Option<impl Read + Send + 'static>, most: usize) -> JoinHandle<Vec<u8>> {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            // What came before a fault is kept.
            let _ = from.map(|from| from.take(most as u64 + 1).read_to_end(&mut bytes));
            bytes
        })
    }
    let (out, err) = (reader(child.stdout.take(), most), reader(child.stderr.take(), SMALL as usize));
    let status = ends_by(&mut child, Instant::now() + Duration::from_secs(ASK));
    if !matches!(status, Ok(Some(_))) {
        let _ = child.kill();
        let _ = child.wait();
    }
    let out = out.join().unwrap_or_default();
    let err = String::from_utf8_lossy(&err.join().unwrap_or_default()).trim().to_string();
    Said { ok: status.is_ok_and(|status| status.is_some_and(|status| status.success())), out, err }
}

fn unsafe_git() -> Said {
    Said { err: "no git repository that can be read safely".into(), ..Said::default() }
}

/// Take away what stands at a path. A link goes, and not what it leads to.
fn clear(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
        Ok(about) if about.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_that_a_session_wrote_in_starts_again_with_no_report_and_no_link() {
        let (folder, copy) = made();
        let theirs = folder.path().join("their-notes");
        fs::create_dir(&theirs).expect("a folder");
        fs::write(theirs.join("report.md"), "theirs").expect("a file");
        clear(&copy.folder().join(SCRATCH)).expect("it goes");
        symlink(&theirs, copy.folder().join(SCRATCH)).expect("a link in the place of the notes");
        copy.without_report().expect("a folder for the notes");
        assert_eq!(fs::read_to_string(theirs.join("report.md")).ok().as_deref(), Some("theirs"), "it went through a link");
        for name in ["report.md", "notes.md"] {
            fs::write(copy.folder().join(SCRATCH).join(name), "old").expect("a plain folder");
        }
        copy.without_report().expect("no report");
        assert_eq!(names_in(&copy, SCRATCH), ["notes.md"]);
    }

    /// Under pulsar's umask a new index would be for one user alone, and git would fail for each other one.
    #[test]
    fn a_copy_leaves_the_persons_index_as_it_was() {
        let (folder, checkout) = made();
        let at = checkout.folder();
        fs::write(at.join("file"), "x").expect("a file");
        for args in [&["add", "file"][..], &["commit", "-q", "-m", "y"]] {
            let who = ["-c", "user.name=x", "-c", "user.email=x@example.com"];
            assert!(end_of(command("git", &[&who, args].concat(), Some(at)), None).ok, "{args:?}");
        }
        let file = fs::File::options().write(true).open(at.join("file")).expect("the file");
        file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600)).expect("a new time");
        let before = fs::read(at.join(".git/index")).expect("the index");
        WorkingCopy::of_checkout(at, &folder.path().join("copy")).expect("a copy");
        assert_eq!(fs::read(at.join(".git/index")).expect("the index"), before);
    }

    /// The person's checkout, and the copy that is made of it.
    #[test]
    fn a_copy_is_the_checkout_as_it_is_and_no_link_leads_out() {
        let (folder, checkout) = made();
        let (at, theirs) = (checkout.folder(), folder.path().join("theirs"));
        let put = |name: &str, text: &str| {
            fs::create_dir_all(at.join(name).parent().expect("a folder")).expect("a folder");
            fs::write(at.join(name), text).expect("a file");
        };
        let git = |args: &[&str]| {
            let who = ["-c", "user.name=x", "-c", "user.email=x@example.com"];
            assert!(end_of(command("git", &[&who, args].concat(), Some(at)), None).ok, "{args:?}");
        };
        // The last commit: a link to a folder of the person, a link to their file, two folders and a file that go.
        symlink(folder.path(), at.join("out")).expect("a link");
        symlink(&theirs, at.join("link")).expect("a link");
        ["gone", "same", "swapped/x", "file"].iter().for_each(|name| put(name, "old"));
        put(".gitignore", ".env\n");
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "y"]);
        // The checkout now: plain files where the links were, and a link where a folder was.
        for name in ["out", "link", "gone", "swapped/x", "swapped", "file"] {
            let path = at.join(name);
            clear(&path).expect("it goes");
        }
        put("out/theirs", "mine");
        put("link", "mine");
        put("file/below", "mine");
        symlink(folder.path(), at.join("swapped")).expect("a link");
        put(".env", "a secret");
        put("staged", "added");
        git(&["add", "staged"]);
        put("new file\n", "new");
        fs::set_permissions(at.join("src/a"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("a program");

        let copy = WorkingCopy::of_checkout(at, &folder.path().join("copy")).expect("a copy");
        for (name, text) in
            [("out/theirs", "mine"), ("link", "mine"), ("file/below", "mine"), ("same", "old"), ("staged", "added"), ("new file\n", "new")]
        {
            assert_eq!(copy.read(name, 99).as_deref(), Some(text.as_bytes()), "{name}");
        }
        assert_eq!(fs::read_link(copy.folder().join("swapped")).expect("a link stays one"), folder.path());
        assert!(!copy.folder().join("gone").exists() && !copy.folder().join(".env").exists());
        assert_ne!(fs::metadata(copy.folder().join("src/a")).expect("it").mode() & 0o100, 0, "it can start");
        assert_eq!(fs::read_to_string(&theirs).expect("it"), "theirs");
        assert_eq!(copy.git(&["status", "--porcelain", "gone", "link"]).text(), "D gone\n T link", "it is the change of the checkout");
    }

    #[test]
    fn a_fresh_copy_is_at_its_commit_and_its_notes_stay_in_it() {
        let (folder, source) = made();
        let at = source.folder();
        let git = |args: &[&str]| {
            let who = ["-c", "user.name=x", "-c", "user.email=x@example.com"];
            assert!(end_of(command("git", &[&who, args].concat(), Some(at)), None).ok, "{args:?}");
        };
        let outside = folder.path().join("outside");
        fs::create_dir(&outside).expect("a folder");
        symlink(&outside, at.join(SCRATCH)).expect("a link");
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "a link in the place of the notes"]);
        let accepted = source.git(&["rev-parse", "HEAD"]).text();
        fs::write(at.join("src/a"), "later").expect("a file");
        git(&["commit", "-q", "-a", "-m", "a later merge"]);
        let clone = Clone { repo: "demo".into(), folder: folder.path().join("no-cache"), default: "main".into() };

        let copy = WorkingCopy::fresh(&clone, &at.display().to_string(), &accepted, &folder.path().join("fresh"), &[]).expect("a copy");
        assert_eq!((copy.git(&["rev-parse", "HEAD"]).text(), copy.read("src/a", 9)), (accepted, Some(b"a".to_vec())));
        copy.write(REPORT, b"done").expect("a report");
        assert_eq!(fs::read_dir(&outside).expect("it").count(), 0, "the report went through the link");
        assert!(!copy.git(&["status", "--porcelain"]).text().contains("report"), "git sees the notes");
        assert_eq!(names_in(&copy, SCRATCH), ["report.md"]);
        fs::write(outside.join("theirs"), "theirs").expect("a file");
        assert!(source.read(".pulsar-run/theirs", 9).is_none(), "a link was followed");
    }

    #[test]
    fn the_end_of_a_long_file_is_read_through_no_link() {
        let (folder, copy) = made();
        fs::write(copy.folder().join("long"), "0123456789").expect("a file");
        symlink(folder.path().join("theirs"), copy.folder().join("link")).expect("a link");
        assert_eq!(copy.tail("long", 3).as_deref(), Some(&b"789"[..]));
        assert_eq!(copy.tail("long", 99).map(|bytes| bytes.len()), Some(10));
        assert_eq!(copy.tail("link", 99), None);
    }

    /// The names in a folder of the copy.
    fn names_in(copy: &WorkingCopy, folder: &str) -> Vec<String> {
        let entries = fs::read_dir(copy.folder().join(folder)).expect("a folder").flatten();
        entries.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect()
    }

    /// A working copy with one commit, beside a file of the person.
    fn made() -> (tempfile::TempDir, WorkingCopy) {
        let folder = tempfile::tempdir().expect("a folder");
        let work = folder.path().join("work");
        fs::create_dir_all(work.join("src")).expect("a folder");
        fs::write(folder.path().join("theirs"), "theirs").expect("a file");
        let git = |args: &[&str]| {
            let who = ["-c", "user.name=x", "-c", "user.email=x@example.com"];
            assert!(end_of(command("git", &[&who, args].concat(), Some(&work)), None).ok, "{args:?}");
        };
        git(&["init", "-q"]);
        fs::write(work.join("src/a"), "a").expect("a file");
        git(&["add", "src/a"]);
        git(&["commit", "-q", "-m", "x"]);
        let copy = WorkingCopy::at(&work).expect("a working copy");
        (folder, copy)
    }

    #[test]
    fn no_link_leads_a_read_or_a_write_out() {
        let (folder, copy) = made();
        let theirs = folder.path().join("theirs");
        assert_eq!(copy.read("src/a", 9).as_deref(), Some(&b"a"[..]));
        assert_eq!(copy.read("src/a", 0), None, "more than was asked for");
        symlink(&theirs, copy.folder().join("link")).expect("a link");
        symlink(folder.path(), copy.folder().join("out")).expect("a link");
        fs::hard_link(&theirs, copy.folder().join("second")).expect("a second name");
        for name in ["link", "out/theirs", "second", "../theirs", "src/../../theirs", "src", "none", ""] {
            assert_eq!(copy.read(name, 99), None, "{name}");
        }
        assert_eq!(copy.read(&theirs.display().to_string(), 99), None);
        for name in ["link", "second"] {
            copy.write(name, b"mine").expect("it takes the place of the link");
            assert_eq!(copy.read(name, 99).as_deref(), Some(&b"mine"[..]), "{name}");
        }
        for name in ["out/theirs", "../theirs", "out/new"] {
            assert!(copy.write(name, b"mine").is_err(), "{name}");
        }
        assert_eq!(fs::read_to_string(&theirs).expect("it"), "theirs");
        assert!(!folder.path().join("new").exists());
    }

    #[test]
    fn a_write_keeps_the_file_that_a_sandbox_holds() {
        let (_folder, copy) = made();
        let number = || fs::metadata(copy.folder().join("src/a")).expect("it is there").ino();
        let before = number();
        copy.write("src/a", b"b").expect("it is written");
        assert_eq!((number(), copy.read("src/a", 9)), (before, Some(b"b".to_vec())));
    }

    #[test]
    fn git_in_a_copy_starts_no_program_of_it() {
        let (folder, copy) = made();
        let ran = folder.path().join("ran");
        let config =
            format!("[core]\n\tfsmonitor = \"touch {0}\"\n\tpager = \"touch {0}\"\n[alias]\n\tstatus = \"!touch {0}\"\n", ran.display());
        fs::write(copy.folder().join(".git/config"), config).expect("its settings");
        fs::write(copy.folder().join("src/a"), "b").expect("a change of the same size");
        assert_eq!(copy.git(&["status", "--porcelain"]).text(), "M src/a");
        assert_eq!(copy.git(&["rev-parse", "HEAD"]).text().len(), 40);
        assert!(!ran.exists(), "git started a program that the copy names");
        fs::write(copy.folder().join(".git/commondir"), folder.path().display().to_string()).expect("another folder");
        assert!(!copy.git(&["rev-parse", "HEAD"]).ok, "git's folder is another one");
        copy.hold_git().expect("it is held");
        assert!(copy.git(&["rev-parse", "HEAD"]).ok);
        fs::rename(copy.folder().join(".git/objects"), folder.path().join("objects")).expect("moved");
        symlink(folder.path().join("objects"), copy.folder().join(".git/objects")).expect("a link");
        assert!(!copy.git(&["rev-parse", "HEAD"]).ok, "a link in git's folder");
    }

    #[test]
    fn a_second_working_tree_is_asked_through_the_copy_that_made_it() {
        let (folder, copy) = made();
        let at = copy.folder().join("before");
        let add = command("git", &["worktree", "add", "-q", "-b", "before", "before"], Some(copy.folder()));
        assert!(end_of(add, None).ok);
        let tree = WorkingCopy::at(&at).expect("a working tree");
        assert_eq!(copy.git_in_tree(&tree, &["rev-parse", "--abbrev-ref", "HEAD"]).text(), "before");
        fs::write(at.join("src/a"), "b").expect("a change");
        assert_eq!(copy.git_in_tree(&tree, &["status", "--porcelain"]).text(), "M src/a");
        assert_eq!(copy.git(&["status", "--porcelain", "-uno"]).text(), "", "the copy itself has no change");
        let theirs = folder.path().join("other").display().to_string();
        for named in [".git", ".git/worktrees", ".git/worktrees/../../src", ".git/worktrees/none", &theirs] {
            fs::write(at.join(".git"), format!("gitdir: {}\n", copy.folder().join(named).display())).expect("another folder");
            assert!(!copy.git_in_tree(&tree, &["rev-parse", "HEAD"]).ok, "{named}");
        }
    }

    #[test]
    fn a_folder_goes_and_what_a_link_names_stays() {
        let (folder, copy) = made();
        let theirs = folder.path().join("data");
        fs::create_dir_all(theirs.join("in")).expect("a folder");
        fs::write(theirs.join("in/file"), "theirs").expect("a file");
        fs::create_dir_all(copy.folder().join("big/deep")).expect("a folder");
        symlink(&theirs, copy.folder().join("big/deep/link")).expect("a link inside");
        symlink(&theirs, copy.folder().join("link")).expect("a link in its place");
        for name in ["link", "link/in", "big/deep/link/in", "../data", "src/a", "none", ""] {
            assert!(copy.remove_folder(Path::new(name)).is_err(), "{name}");
        }
        copy.remove_folder(Path::new("big/")).expect("it goes");
        assert!(!copy.folder().join("big").exists() && copy.folder().join("src/a").exists());
        assert_eq!(fs::read_to_string(theirs.join("in/file")).expect("it"), "theirs");
    }

    #[test]
    fn a_link_in_place_of_gits_folder_is_a_fault() {
        let (folder, copy) = made();
        fs::remove_file(copy.folder().join(".git/commondir")).ok();
        symlink(folder.path().join("theirs"), copy.folder().join(".git/commondir")).expect("a link");
        copy.hold_git().expect("the link is replaced");
        assert_eq!(fs::read_to_string(folder.path().join("theirs")).expect("it"), "theirs");
        fs::rename(copy.folder().join(".git"), folder.path().join("git")).expect("moved");
        symlink(folder.path().join("git"), copy.folder().join(".git")).expect("a link");
        assert!(copy.hold_git().is_err_and(|fault| fault.to_string().contains(".git")));
    }
}
