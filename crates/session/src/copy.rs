//! The working copy of a session. The setup and the session write in it, so a link in it can lead anywhere, and git's own
//! folder in it can name programs. The runner reads it, writes in it and asks git about it in the ways of this file only.
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use base::programs::{ASK, Said, command, end_of};
use base::{Fault, Result, fail};
use rustix::fs::{CWD, Mode, OFlags, openat, renameat};

/// The most bytes of a file that names something, such as git's `HEAD`, and of git's list of files.
const SMALL: u64 = 10_000;
const INDEX: u64 = 500_000_000;

pub struct WorkingCopy(PathBuf);

impl WorkingCopy {
    /// The folder with its whole path, and no link on it.
    pub fn at(folder: &Path) -> Result<WorkingCopy> {
        let real = folder.canonicalize().map_err(|error| Fault::at(folder, error))?;
        if real.is_dir() { Ok(WorkingCopy(real)) } else { fail(format!("{} is no folder", folder.display())) }
    }

    pub fn folder(&self) -> &Path {
        &self.0
    }

    /// Open the folder above `name`, one name after the other, and give it with the last name. A link on the way is an error.
    fn above<'a>(&self, name: &'a Path) -> io::Result<(OwnedFd, &'a Path)> {
        let folder = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut at = openat(CWD, &self.0, folder, Mode::empty())?;
        let mut parts = name.components().peekable();
        while let Some(part) = parts.next() {
            let Component::Normal(part) = part else { break };
            if parts.peek().is_none() {
                return Ok((at, Path::new(part)));
            }
            at = openat(&at, part, folder, Mode::empty())?;
        }
        Err(io::Error::new(io::ErrorKind::InvalidInput, "no path inside the working copy"))
    }

    /// Open a file to read it, and follow no link.
    pub(crate) fn open(&self, name: &Path) -> io::Result<File> {
        let (above, last) = self.above(name)?;
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        Ok(openat(&above, last, flags, Mode::empty())?.into())
    }

    /// The bytes of a plain file, None when there is none, it is larger than `most`, or a link is on the way. A file with a
    /// second name counts as none: that name could be the one of a file of the person.
    pub fn read(&self, name: &str, most: u64) -> Option<Vec<u8>> {
        let mut file = self.open(Path::new(name)).ok()?;
        let about = file.metadata().ok().filter(|about| about.is_file() && about.nlink() == 1 && about.len() <= most)?;
        let mut bytes = Vec::with_capacity(about.len().try_into().ok()?);
        (&mut file).take(most).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    /// Write a file, and follow no link. It writes into the file that is there: the sandbox of a program that is left over
    /// holds this very file, and a new one under the name would be free of that. What is no plain file is replaced.
    pub fn write(&self, name: &str, content: &[u8]) -> Result<()> {
        let full = self.0.join(name);
        self.put(Path::new(name), content).map_err(|error| Fault::at(&full, error))
    }

    fn put(&self, name: &Path, content: &[u8]) -> io::Result<()> {
        let (above, last) = self.above(name)?;
        let quiet = OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        if let Ok(there) = openat(&above, last, quiet | OFlags::NONBLOCK, Mode::empty()) {
            let mut there = File::from(there);
            let about = there.metadata()?;
            if about.is_file() && about.nlink() == 1 {
                there.set_len(0)?;
                return there.write_all(content);
            }
        }
        let part = format!(".pulsar-{}", std::process::id());
        let new = openat(&above, &part, quiet | OFlags::CREATE | OFlags::EXCL, Mode::from_raw_mode(0o600))?;
        File::from(new).write_all(content)?;
        Ok(renameat(&above, &part, &above, last)?)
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
        self.ask_git(args).unwrap_or_else(|| Said { err: "no git repository that can be read safely".into(), ..Said::default() })
    }

    fn ask_git(&self, args: &[&str]) -> Option<Said> {
        let own = self.0.join(".git");
        let common = self.read(".git/commondir", SMALL);
        if fs::symlink_metadata(own.join("commondir")).is_ok() && common.as_deref() != Some(b".\n") {
            return None;
        }
        let made = tempfile::Builder::new().prefix("pulsar-git-").tempdir().ok()?;
        let at = made.path();
        fs::write(at.join("config"), "[core]\n\trepositoryformatversion = 0\n\tbare = false\n").ok()?;
        fs::write(at.join("HEAD"), self.read(".git/HEAD", SMALL)?).ok()?;
        for name in ["objects", "refs", "packed-refs", "logs", "shallow"] {
            match fs::symlink_metadata(own.join(name)) {
                Ok(about) if about.is_symlink() => return None,
                Ok(_) => symlink(own.join(name), at.join(name)).ok()?,
                Err(_) => {}
            }
        }
        fs::create_dir(at.join("info")).ok()?;
        fs::write(at.join("info/exclude"), self.read(".git/info/exclude", SMALL * 100).unwrap_or_default()).ok()?;
        if let Some(index) = self.read(".git/index", INDEX) {
            // Git trusts the size and the time of a file that is older than its list. A new list would hide a change made in
            // the same moment, and with one this old git reads each file.
            fs::write(at.join("index"), index).ok()?;
            File::options().write(true).open(at.join("index")).ok()?.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1)).ok()?;
        }
        let (first, rest) = args.split_first()?;
        // A repository inside the folder has settings of its own, which git would read there.
        let quiet: &[&str] = if ["status", "diff"].contains(first) { &["--ignore-submodules=all"] } else { &[] };
        let mut git = command("git", &[&[*first], quiet, rest].concat(), Some(&self.0));
        for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().starts_with("GIT_")) {
            git.env_remove(name);
        }
        git.env("GIT_DIR", at).env("GIT_WORK_TREE", &self.0).env("GIT_CONFIG_GLOBAL", "/dev/null");
        let on = ["GIT_CONFIG_NOSYSTEM", "GIT_ATTR_NOSYSTEM", "GIT_NO_LAZY_FETCH"].map(|name| (name, "1"));
        git.envs(on).envs([("GIT_OPTIONAL_LOCKS", "0"), ("GIT_TERMINAL_PROMPT", "0"), ("GIT_PAGER", "cat")]);
        Some(end_of(git, Some(ASK)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
