//! A request to the runner, and its answer: what a session may not do on GitHub itself.
//!
//! A request is a file in `.pulsar-run/asks` of the working copy, and commits lie beside it as a git bundle. The answer comes
//! in `answers`, beside the working copy, where the session cannot write. The session's commands ask here, and so does its
//! guard. That one runs outside the sandbox while programs of the session run: so each folder is opened without following a
//! link, and every write goes through the open folder.
use std::fmt;
use std::fs::File;
use std::io::Write;
use std::os::fd::OwnedFd;
use std::path::Path;
use std::time::{Duration, Instant};

use base::{Fault, Result, files};
use ring::rand::{SecureRandom, SystemRandom};
use rustix::fs::{AtFlags, CWD, Mode, OFlags, mkdirat, openat, renameat, unlinkat};
use rustix::io::Errno;
use serde::Deserialize;
use serde_json::Value;

/// The session's own folder in the working copy. Git ignores it.
pub const SCRATCH: &str = ".pulsar-run";
pub const ASKS: &str = "asks";
pub const ANSWERS: &str = "answers";

/// Why a request has no yes. Who counts what the runner gave must know the three apart.
#[derive(Debug, PartialEq, Eq)]
pub enum No {
    /// The runner never heard of it.
    NotAsked(Fault),
    /// The runner said no, in these words.
    Refused(String),
    /// No answer that can be read came in the time: it may be done.
    Unknown(Fault),
}

impl fmt::Display for No {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            No::NotAsked(fault) | No::Unknown(fault) => fault.fmt(to),
            No::Refused(why) => to.write_str(why),
        }
    }
}

impl From<No> for Fault {
    fn from(no: No) -> Fault {
        Fault::new(no.to_string())
    }
}

/// Writes the commits that go with a request into this file.
pub type Bundle<'a> = &'a dyn Fn(File) -> Result<()>;

/// Whether a runner answers the session whose working copy lies in the folder `beside`.
pub fn is_served(beside: &Path) -> bool {
    beside.join(ANSWERS).is_dir()
}

/// Leave the request `what` with the words `given`, and wait for the runner's sentence, `wait` at most. Nothing of the
/// request stays behind, whatever the answer is.
pub fn ask(beside: &Path, what: &str, mut given: Value, bundle: Option<Bundle>, wait: Duration) -> Result<String, No> {
    given["do"] = what.into();
    let name = new_name().map_err(No::NotAsked)?;
    let asks = folder_in(&beside.join("work")).map_err(|error| {
        No::NotAsked(Fault::new(format!("`{SCRATCH}` is a link or no folder ({error}): remove it, and make the folder again")))
    })?;
    let [commits, part, whole] = ["bundle", "part", "json"].map(|ending| format!("{name}.{ending}"));
    let unwritten = |error: &dyn fmt::Display| Fault::new(format!("the request to the runner was not written: {error}"));
    let left = bundle
        .map_or(Ok(()), |pack| new_file(&asks, &commits).map_err(|error| unwritten(&error)).and_then(pack))
        .and_then(|()| {
            let written = new_file(&asks, &part).and_then(|mut file| file.write_all(given.to_string().as_bytes()));
            written.map_err(|error| unwritten(&error))
        })
        .and_then(|()| renameat(&asks, &part, &asks, &whole).map_err(|error| unwritten(&error)));
    let answer = left.map_err(No::NotAsked).and_then(|()| wait_for(&beside.join(ANSWERS).join(&whole), wait));
    for name in [&commits, &part, &whole] {
        let _ = unlinkat(&asks, name, AtFlags::empty()); // the runner takes a request away when it reads it
    }
    answer
}

/// The folder for requests in the working copy `work`, open.
fn folder_in(work: &Path) -> rustix::io::Result<OwnedFd> {
    let folder = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let mut at = openat(CWD, work, folder, Mode::empty())?;
    for name in [SCRATCH, ASKS] {
        match mkdirat(&at, name, Mode::from_raw_mode(0o777)) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(error) => return Err(error),
        }
        at = openat(&at, name, folder | OFlags::NOFOLLOW, Mode::empty())?;
    }
    Ok(at)
}

fn new_file(folder: &OwnedFd, name: &str) -> std::io::Result<File> {
    let new = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(openat(folder, name, new, Mode::from_raw_mode(0o600))?.into())
}

fn wait_for(answer: &Path, wait: Duration) -> Result<String, No> {
    #[derive(Deserialize)]
    struct Said {
        ok: bool,
        text: String,
    }
    let end = Instant::now() + wait;
    while Instant::now() < end {
        if let Some(text) = files::text(answer).map_err(No::Unknown)? {
            let said: Said =
                serde_json::from_str(&text).map_err(|error| No::Unknown(Fault::at(answer, format!("is no answer: {error}"))))?;
            return if said.ok { Ok(said.text) } else { Err(No::Refused(said.text)) };
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(No::Unknown(Fault::new("the runner did not answer. Look at GitHub before you try again: it may be done")))
}

/// The most bytes of the words of a request.
const WORDS: u64 = 1_000_000;

/// The runner's side. It runs outside the sandbox while the session can change each folder of its working copy, so it opens
/// each one without following a link, and takes a plain file with one name only.
pub mod runner {
    use std::io::Read;

    use base::fail;
    use rustix::fs::{Dir, FileType, fstat};
    use serde_json::json;

    use super::*;

    const FOLDER: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

    fn asks(work: &Path) -> rustix::io::Result<OwnedFd> {
        let mut at = openat(CWD, work, FOLDER, Mode::empty())?;
        for name in [SCRATCH, ASKS] {
            at = openat(&at, name, FOLDER, Mode::empty())?;
        }
        Ok(at)
    }

    /// Serve the session whose working copy lies in the folder `beside`: its commands see it by this folder.
    pub fn open(beside: &Path) -> Result<()> {
        let at = beside.join(ANSWERS);
        match std::fs::create_dir(&at) {
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => Err(Fault::at(&at, error)),
            _ if std::fs::symlink_metadata(&at).is_ok_and(|about| about.is_dir()) => Ok(()),
            _ => fail(format!("{} is no folder", at.display())),
        }
    }

    /// The names of the requests that lie in the working copy now.
    pub fn waiting(work: &Path) -> Vec<String> {
        let entries = asks(work).and_then(Dir::new).into_iter().flatten().flatten();
        let name = |entry: rustix::fs::DirEntry| {
            let name = entry.file_name().to_str().ok()?.strip_suffix(".json")?.to_string();
            let plain = name.len() == 36 && name.bytes().all(|sign| matches!(sign, b'0'..=b'9' | b'a'..=b'f' | b'-'));
            plain.then_some(name)
        };
        let mut found: Vec<String> = entries.filter_map(name).collect();
        found.sort();
        found
    }

    /// A file of a request, when it is a plain one with `most` bytes at most.
    fn file(work: &Path, name: &str, most: u64) -> Option<File> {
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file = openat(asks(work).ok()?, name, flags, Mode::empty()).ok()?;
        let about = fstat(&file).ok()?;
        let plain = FileType::from_raw_mode(about.st_mode) == FileType::RegularFile && about.st_nlink == 1;
        (plain && u64::try_from(about.st_size).is_ok_and(|size| size <= most)).then(|| file.into())
    }

    /// The words of a request. None when no plain file has them.
    pub fn words(work: &Path, name: &str) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        file(work, &format!("{name}.json"), WORDS)?.take(WORDS).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    /// The commits that came with a request, copied to the runner's own file `to`. False when no plain file has them, or they
    /// have more than `most` bytes: also when the file grows while it is read.
    pub fn commits(work: &Path, name: &str, most: u64, to: &mut File) -> Result<bool> {
        let Some(from) = file(work, &format!("{name}.bundle"), most) else { return Ok(false) };
        let took = std::io::copy(&mut from.take(most + 1), to);
        took.map(|bytes| bytes <= most).map_err(|error| Fault::new(format!("the commits could not be copied: {error}")))
    }

    /// Answer a request.
    pub fn answer(beside: &Path, name: &str, ok: bool, text: &str) -> Result<()> {
        let write = || -> std::io::Result<()> {
            let answers = openat(CWD, beside.join(ANSWERS), FOLDER, Mode::empty())?;
            let [part, whole] = ["part", "json"].map(|ending| format!("{name}.{ending}"));
            let _ = unlinkat(&answers, &part, AtFlags::empty()); // of a write that was cut
            let written = new_file(&answers, &part)
                .and_then(|mut file| file.write_all(json!({"ok": ok, "text": text}).to_string().as_bytes()))
                .and_then(|()| Ok(renameat(&answers, &part, &answers, &whole)?));
            if written.is_err() {
                let _ = unlinkat(&answers, &part, AtFlags::empty());
            }
            written
        };
        write().map_err(|error| Fault::at(&beside.join(ANSWERS), format!("the answer could not be written: {error}")))
    }
}

/// A name that nobody can guess, for a request or a conversation, in the form of a UUID.
pub fn new_name() -> Result<String> {
    let mut bytes = [0u8; 16];
    SystemRandom::new().fill(&mut bytes).map_err(|_| Fault::new("this computer gives no random numbers"))?;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok([&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-"))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use base::fail;
    use serde_json::json;

    use super::*;

    /// Longer than any test needs, for a request that gets its answer.
    const LONG: Duration = Duration::from_secs(60);
    const SHORT: Duration = Duration::from_millis(60);

    /// The folder of a session that a runner serves.
    fn served() -> tempfile::TempDir {
        let folder = tempfile::tempdir().expect("a folder");
        for name in ["work", ANSWERS] {
            fs::create_dir(folder.path().join(name)).expect("a folder");
        }
        folder
    }

    /// The runner's side of one request: its words, and its commits when it has some.
    fn answers(beside: &Path, answer: &str) -> (Value, Option<String>) {
        let asks = beside.join("work").join(SCRATCH).join(ASKS);
        let request = loop {
            if let Some(whole) = files::with_ending(&asks, "json").pop() {
                break whole;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let said = serde_json::from_slice(&fs::read(&request).expect("the request")).expect("JSON");
        let commits = files::text(&request.with_extension("bundle")).expect("a file or none");
        fs::remove_file(&request).expect("the runner takes it");
        files::write_whole(&beside.join(ANSWERS).join(request.file_name().expect("its name")), answer).expect("the answer");
        (said, commits)
    }

    fn left(beside: &Path) -> usize {
        fs::read_dir(beside.join("work").join(SCRATCH).join(ASKS)).expect("the folder").count()
    }

    #[test]
    fn a_request_brings_its_commits_and_leaves_nothing_behind() {
        let folder = served();
        let beside = folder.path();
        let pack = |mut file: File| file.write_all(b"commits").map_err(|error| Fault::new(error.to_string()));
        for (answer, wanted) in [
            (json!({"ok": true, "text": "done"}).to_string(), Ok("done".to_string())),
            (json!({"ok": false, "text": "refused: no"}).to_string(), Err(No::Refused("refused: no".into()))),
        ] {
            let (said, runner) = std::thread::scope(|scope| {
                let runner = scope.spawn(|| answers(beside, &answer));
                (ask(beside, "push", json!({"sha": "1"}), Some(&pack), LONG), runner.join().expect("the runner"))
            });
            assert_eq!(said, wanted);
            assert_eq!(runner, (json!({"do": "push", "sha": "1"}), Some("commits".into())));
            assert_eq!(left(beside), 0);
        }
        // The end of the time, and an answer that nobody can read: both may be done.
        assert!(matches!(ask(beside, "push", json!({}), Some(&pack), SHORT), Err(No::Unknown(_))));
        assert_eq!(left(beside), 0);
        std::thread::scope(|scope| {
            scope.spawn(|| answers(beside, "{"));
            assert!(matches!(ask(beside, "push", json!({}), Some(&pack), LONG), Err(No::Unknown(_))));
        });
        // Git could not pack them, so the runner hears nothing.
        let said = ask(beside, "push", json!({}), Some(&|_| fail("no pack")), LONG);
        assert_eq!((said, left(beside)), (Err(No::NotAsked(Fault::new("no pack"))), 0));
    }

    #[test]
    fn a_request_follows_no_link() {
        for link in [SCRATCH.to_string(), format!("{SCRATCH}/{ASKS}")] {
            let folder = served();
            let (work, theirs) = (folder.path().join("work"), folder.path().join("theirs"));
            fs::create_dir(&theirs).expect("a folder");
            let link = work.join(link);
            fs::create_dir_all(link.parent().expect("a folder above it")).expect("a folder");
            symlink(&theirs, &link).expect("a link");
            let said = ask(folder.path(), "held", json!({}), Some(&|_| panic!("nothing is packed")), LONG);
            assert!(matches!(&said, Err(No::NotAsked(why)) if why.to_string().contains("is a link")), "{said:?}");
            assert_eq!(fs::read_dir(&theirs).expect("the folder").count(), 0);
        }
    }
}
