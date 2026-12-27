//! The disk: when no session starts, how large one run may get, and what goes after it.
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

use base::programs::{command, end_of};
use base::{Computer, Fault, Result, Table, fail, files};
use serde_json::Value;
use session::WorkingCopy;

/// A folder of a finished run that git ignores goes at once when it is larger than this, in kB.
const BIG_FOLDER: u64 = 200_000;
/// A session's own folder in its working copy. Git ignores it, and it can hold copies that the session made.
const SCRATCH: &str = ".pulsar-run";
/// More commits of its own than this, and a repository in such a folder stays without a further question.
const MANY_COMMITS: usize = 500;

/// `[limits]`, in GB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// The room on the disk below which no session starts.
    pub free: f64,
    /// The most that the folder of one run may hold. 0 is no limit.
    pub run: f64,
    /// The most that the scratch folder of one task may hold.
    pub scratch: f64,
}

impl Limits {
    /// Out of `config.toml`. What is no number is a fault: the person set a limit, and it would not hold.
    pub fn of(config: &Table) -> Result<Limits> {
        let limits = match config.get("limits") {
            None => None,
            Some(Value::Object(limits)) => Some(limits),
            Some(_) => return fail("`[limits]` in config.toml must be a table"),
        };
        let number = |key: &str, usual: f64| match limits.and_then(|limits| limits.get(key)) {
            None => Ok(usual),
            Some(given) => match given.as_f64() {
                Some(number) => Ok(number.max(0.0)),
                None => fail(format!("`[limits] {key}` in config.toml must be a number of GB")),
            },
        };
        Ok(Limits { free: number("free_gb", 5.0)?, run: number("run_gb", 0.0)?, scratch: number("scratch_gb", 2.0)? })
    }
}

/// Whether the disk has room for a session. The fault is the reason why not. When there is too little, the package caches of the
/// setups go first: they are made again.
pub fn has_room(computer: &Computer, limits: Limits) -> Result<()> {
    let folder = computer.state.ancestors().find(|folder| folder.is_dir()).unwrap_or(&computer.home);
    let free = || -> Result<f64> {
        let disk = rustix::fs::statvfs(folder).map_err(|error| Fault::at(folder, format!("its free room cannot be read: {error}")))?;
        Ok(disk.f_bavail as f64 * disk.f_frsize as f64 / 1e9)
    };
    if free()? >= limits.free {
        return Ok(());
    }
    let _ = fs::remove_dir_all(computer.state.join("caches")); // what stays of them shows in the room
    let room = free()?;
    if room >= limits.free {
        return Ok(());
    }
    fail(format!(
        "the disk has {room:.1} GB free, and `[limits] free_gb` is {}: make room, such as old working copies in {}",
        limits.free,
        computer.state.join("runs").display()
    ))
}

/// What a folder takes on the disk, in kB. It follows no link. A file that goes meanwhile is no fault.
fn size(folder: &Path) -> Result<u64> {
    let mut du = command("du", &["-sk", "--"], None);
    du.arg(folder);
    let said = end_of(du, None);
    let number = said.text().split_whitespace().next().and_then(|number| number.parse().ok());
    number.ok_or_else(|| Fault::at(folder, format!("its size cannot be measured: {}", said.err)))
}

/// Measures the folder of a run while its session works, and ends when it is dropped.
#[must_use = "it measures as long as it is there"]
pub struct Measuring(Option<Sender<()>>);

impl Measuring {
    /// Write the size of the run's folder, in GB, into its file `size`, where the session guard reads it: now, and each time
    /// that `every` is over. The first one is there before this returns. When it cannot be had, the limit would not hold, and
    /// that is a fault. Without a limit nothing is measured.
    pub fn of(run: &Path, limits: Limits, every: Duration) -> Result<Measuring> {
        if limits.run == 0.0 {
            return Ok(Measuring(None));
        }
        let run = run.to_path_buf();
        let measure = move || files::write_whole(&run.join("size"), &format!("{:.2}", size(&run)? as f64 / 1e6));
        measure()?;
        let (end, ended) = mpsc::channel();
        std::thread::spawn(move || {
            while ended.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
                let _ = measure(); // the last size stays, and the next look comes
            }
        });
        Ok(Measuring(Some(end)))
    }

    /// Whether the run has a limit, so that it is measured.
    pub fn is_on(&self) -> bool {
        self.0.is_some()
    }
}

/// Whether each git repository in `folder` has nothing uncommitted, stashed or unpushed. What cannot be read could hold work.
fn all_pushed(work: &WorkingCopy, folder: &Path) -> bool {
    let mut left = vec![folder.to_path_buf()];
    while let Some(folder) = left.pop() {
        if fs::symlink_metadata(folder.join(".git")).is_ok() && !is_pushed(work, &folder) {
            return false;
        }
        let Ok(entries) = fs::read_dir(&folder) else { return false };
        for entry in entries {
            let Ok((name, kind, path)) = entry.and_then(|entry| Ok((entry.file_name(), entry.file_type()?, entry.path()))) else {
                return false;
            };
            if kind.is_dir() && name != ".git" {
                left.push(path);
            }
        }
    }
    true
}

fn is_pushed(work: &WorkingCopy, repository: &Path) -> bool {
    let Ok(copy) = WorkingCopy::at(repository) else { return false };
    let second = fs::symlink_metadata(repository.join(".git")).is_ok_and(|about| about.is_file());
    let ask = |question: &[&str]| if second { work.git_in_tree(&copy, question) } else { copy.git(question) };
    let unchanged = [["status", "--porcelain"], ["stash", "list"]].iter().all(|question| {
        let said = ask(question);
        said.ok && said.text().is_empty()
    });
    let own = ask(&["log", "--format=%H", "HEAD", "--branches", "--not", "--remotes"]);
    unchanged && own.ok && is_on_a_remote(work, &own.text())
}

/// Whether the working copy has each of these commits, and a remote of it too. A shared clone knows the local branches of the
/// copy only: what the copy has from its remote alone looks new there.
fn is_on_a_remote(work: &WorkingCopy, commits: &str) -> bool {
    let commits: Vec<&str> = commits.split_whitespace().collect();
    if commits.is_empty() {
        return true;
    }
    if commits.len() > MANY_COMMITS {
        return false;
    }
    let said = work.git(&[&["log", "-1", "--format=%h"], &commits[..], &["--not", "--remotes"]].concat());
    said.ok && said.text().is_empty()
}

/// Delete the large folders that git ignores, such as an environment or a second working tree, from a finished run. Tracked and
/// new files stay, and so does a folder that holds a repository with work that is not pushed. Returns the names of what went.
pub fn drop_big_folders(work: &WorkingCopy) -> Result<Vec<String>> {
    drop_folders(work, BIG_FOLDER)
}

fn drop_folders(work: &WorkingCopy, larger_than: u64) -> Result<Vec<String>> {
    let listed = work.git(&["status", "--porcelain", "-z", "--ignored"]);
    if !listed.ok {
        return Err(Fault::at(work.folder(), format!("git cannot say what it ignores there: {}", listed.err)));
    }
    let mut gone = Vec::new();
    for name in listed.out.split(|byte| *byte == 0).filter_map(|entry| entry.strip_prefix(b"!! ")?.strip_suffix(b"/")) {
        let name = PathBuf::from(OsStr::from_bytes(name));
        let parts = if name.file_name() == Some(OsStr::new(SCRATCH)) { folders_in(work, &name) } else { vec![name] };
        for part in parts {
            let folder = work.folder().join(&part);
            let large = size(&folder).is_ok_and(|size| size > larger_than);
            if large && all_pushed(work, &folder) && work.remove_folder(&part).is_ok() {
                gone.push(part.display().to_string());
            }
        }
    }
    Ok(gone)
}

/// The folders in a folder of the working copy, by their names from its top, and no link.
fn folders_in(work: &WorkingCopy, name: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(work.folder().join(name)).into_iter().flatten().flatten();
    entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| name.join(entry.file_name())).collect()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use base::systemd::Systemd;
    use serde_json::json;

    use super::*;

    fn git(folder: &Path, args: &[&str]) {
        let who = ["-c", "user.name=x", "-c", "user.email=x@example.com"];
        let said = end_of(command("git", &[&who, args].concat(), Some(folder)), None);
        assert!(said.ok, "git {args:?}: {}", said.err);
    }

    fn big(folder: &Path) {
        fs::create_dir_all(folder).expect("a folder");
        fs::write(folder.join("big"), vec![b'x'; 2_000_000]).expect("a large file");
    }

    /// A working copy whose commit is pushed, with the folders that git ignores in it.
    fn made() -> (tempfile::TempDir, WorkingCopy) {
        let folder = tempfile::tempdir().expect("a folder");
        let (work, remote) = (folder.path().join("work"), folder.path().join("remote"));
        for at in [&work, &remote] {
            fs::create_dir(at).expect("a folder");
        }
        git(&remote, &["init", "-q", "--bare"]);
        git(&work, &["init", "-q"]);
        fs::write(work.join(".gitignore"), ".venv/\n.pulsar-run/\nsmall/\nlinked\n").expect("a file");
        git(&work, &["add", ".gitignore"]);
        git(&work, &["commit", "-q", "-m", "x"]);
        git(&work, &["remote", "add", "origin", &remote.display().to_string()]);
        git(&work, &["push", "-q", "origin", "HEAD"]);
        let work = WorkingCopy::at(&work).expect("a working copy");
        (folder, work)
    }

    fn drop_from(work: &WorkingCopy) -> Vec<String> {
        let mut gone = drop_folders(work, 1000).expect("git answers");
        gone.sort();
        gone
    }

    #[test]
    fn only_large_ignored_folders_go_and_nothing_outside() {
        let (folder, work) = made();
        let (at, data) = (work.folder(), folder.path().join("data"));
        big(&data);
        for name in [".venv", "new-work", ".pulsar-run/copy"] {
            big(&at.join(name));
        }
        fs::create_dir(at.join("small")).expect("a folder");
        fs::write(at.join(".pulsar-run/report.md"), "report").expect("a file");
        symlink(&data, at.join("linked")).expect("a link in the place of a folder");
        symlink(&data, at.join(".pulsar-run/linked")).expect("a link beside the copies");
        symlink(&data, at.join(".venv/inside")).expect("a link inside");
        assert_eq!(drop_from(&work), [".pulsar-run/copy", ".venv"]);
        for name in ["new-work/big", "small", "linked/big", ".pulsar-run/linked/big", ".pulsar-run/report.md"] {
            assert!(at.join(name).exists(), "{name} is gone");
        }
        assert_eq!(fs::metadata(data.join("big")).expect("it is there").len(), 2_000_000);
        // The whole folder of the session's notes is a link.
        fs::remove_dir_all(at.join(".pulsar-run")).expect("it was there");
        big(&data.join("copy"));
        symlink(&data, at.join(".pulsar-run")).expect("a link");
        assert_eq!(drop_from(&work), [""; 0]);
        assert!(data.join("copy/big").exists());
    }

    #[test]
    fn a_folder_with_work_that_is_not_pushed_stays() {
        let (folder, work) = made();
        let copy = work.folder().join(".pulsar-run/deep/copy");
        big(&copy);
        git(&copy, &["init", "-q"]);
        fs::write(copy.join(".gitignore"), "*").expect("a file");
        git(&copy, &["commit", "-q", "--allow-empty", "-m", "not pushed"]);
        assert_eq!(drop_from(&work), [""; 0], "a commit that is nowhere else");
        git(&copy, &["remote", "add", "origin", &folder.path().join("remote").display().to_string()]);
        git(&copy, &["push", "-q", "origin", "HEAD:refs/heads/other"]);
        fs::write(copy.join(".gitignore"), "big\n").expect("a file");
        assert_eq!(drop_from(&work), [""; 0], "a new file");
        fs::remove_file(copy.join(".gitignore")).expect("it was there");
        fs::rename(copy.join(".git/HEAD"), copy.join(".git/other")).expect("moved");
        assert_eq!(drop_from(&work), [""; 0], "a repository that cannot be read");
        fs::rename(copy.join(".git/other"), copy.join(".git/HEAD")).expect("moved");
        fs::write(copy.join(".git/info/exclude"), "big\n").expect("a file");
        assert_eq!(drop_from(&work), [".pulsar-run/deep"]);
    }

    #[test]
    fn a_second_working_tree_goes_when_its_work_is_pushed() {
        let (_folder, work) = made();
        git(work.folder(), &["worktree", "add", "-q", "--detach", ".pulsar-run/before"]);
        let tree = work.folder().join(".pulsar-run/before");
        big(&tree.join(".venv"));
        fs::write(tree.join("new"), "work").expect("a file");
        assert_eq!(drop_from(&work), [""; 0], "a new file");
        fs::remove_file(tree.join("new")).expect("it was there");
        assert_eq!(drop_from(&work), [".pulsar-run/before"]);
    }

    /// The command of the protocol for the "before" copy.
    #[test]
    fn a_shared_clone_goes_when_it_holds_nothing_new() {
        let (_folder, work) = made();
        let at = work.folder();
        // The commit of "before" is often one that only a branch of the remote holds here.
        git(at, &["checkout", "-q", "--detach"]);
        git(at, &["commit", "-q", "--allow-empty", "-m", "theirs"]);
        git(at, &["push", "-q", "origin", "HEAD:refs/heads/theirs"]);
        git(at, &["clone", "-q", "--shared", "--no-checkout", ".", ".pulsar-run/before"]);
        let copy = at.join(".pulsar-run/before");
        let theirs = work.git(&["rev-parse", "refs/remotes/origin/theirs"]).text();
        git(&copy, &["checkout", "-q", "--detach", &theirs]);
        git(at, &["checkout", "-q", "-"]);
        big(&copy.join(".venv"));
        fs::write(copy.join(".git/info/exclude"), ".venv/\n").expect("a file");
        fs::write(copy.join("new"), "work").expect("a file");
        assert_eq!(drop_from(&work), [""; 0], "a new file");
        fs::remove_file(copy.join("new")).expect("it was there");
        git(&copy, &["commit", "-q", "--allow-empty", "-m", "only here"]);
        assert_eq!(drop_from(&work), [""; 0], "a commit of its own");
        git(&copy, &["reset", "-q", "--hard", &theirs]);
        assert_eq!(drop_from(&work), [".pulsar-run/before"]);
    }

    #[test]
    fn a_folder_that_git_cannot_read_loses_nothing() {
        let (_folder, work) = made();
        big(&work.folder().join(".venv"));
        fs::remove_file(work.folder().join(".git/HEAD")).expect("it was there");
        let fault = drop_folders(&work, 1000).expect_err("no answer");
        assert!(fault.to_string().contains("cannot say what it ignores") && work.folder().join(".venv/big").exists(), "{fault}");
    }

    #[test]
    fn below_the_floor_the_caches_go_and_the_reason_says_how_to_make_room() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = |name: &str| folder.path().join(name);
        let timer = Systemd { units: at("units"), live: false };
        let computer = Computer::at(&at("home"), at("state"), at("config"), timer, Vec::new());
        big(&at("state/caches/pip"));
        let limits = |free: serde_json::Value| Limits::of(json!({"limits": {"free_gb": free}}).as_object().expect("a table"));
        has_room(&computer, limits(json!(0)).expect("a limit")).expect("there is room");
        assert!(at("state/caches/pip/big").exists(), "the caches went with enough room");
        let fault = has_room(&computer, limits(json!(1_000_000)).expect("a limit")).expect_err("no disk is so large").to_string();
        assert!(!at("state/caches").exists() && fault.contains("`[limits] free_gb` is 1000000: make room"), "{fault}");
        assert!(fault.ends_with(&at("state/runs").display().to_string()), "{fault}");

        assert_eq!(Limits::of(&Table::new()), Ok(Limits { free: 5.0, run: 0.0, scratch: 2.0 }));
        assert_eq!(limits(json!(-3)).map(|limits| limits.free), Ok(0.0));
        for wrong in [json!("5"), json!(true), json!([5]), json!("nan")] {
            assert!(limits(wrong.clone()).is_err_and(|fault| fault.to_string().contains("free_gb")), "{wrong}");
        }
        assert!(Limits::of(json!({"limits": 5}).as_object().expect("a table")).is_err());
    }

    #[test]
    fn the_size_of_a_run_is_there_from_its_start_and_follows_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let run = folder.path().join("run");
        big(&run.join("work"));
        let every = Duration::from_millis(20);
        let limits = |run| Limits { free: 0.0, run, scratch: 0.0 };
        assert!(!Measuring::of(&run, limits(0.0), every).expect("no limit").is_on() && !run.join("size").exists());
        let size = || fs::read_to_string(run.join("size")).expect("a size").parse::<f64>().expect("a number");
        let measuring = Measuring::of(&run, limits(1.0), every).expect("a size");
        assert!(size() < 0.01 && measuring.is_on(), "{}", size());
        fs::write(run.join("work/more"), vec![b'x'; 20_000_000]).expect("a file");
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while size() < 0.02 {
            assert!(std::time::Instant::now() < end, "the size stays at {}", size());
            std::thread::sleep(every);
        }
        assert!(Measuring::of(&folder.path().join("none"), limits(1.0), every).is_err(), "a folder that is not there");
    }
}
