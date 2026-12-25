//! An agent's session, as a command that it typed sees it: the note of the runner, and requests that the runner answers.
//!
//! The note `session.json` and the folder `answers` lie beside the working copy, where the session cannot write. A request
//! is a file in the working copy.
use std::collections::BTreeSet;
use std::fs::File;
use std::io::Write;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base::computer::variable;
use base::{Fault, Result, Table, fail, files};
use jiff::Zoned;
use ring::rand::{SecureRandom, SystemRandom};
use rustix::fs::{AtFlags, CWD, Mode, OFlags, mkdirat, openat, renameat, unlinkat};
use rustix::io::Errno;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::Gh;

/// The session's own folder in the working copy. Git ignores it.
pub const SCRATCH: &str = ".pulsar-run";
pub const ASKS: &str = "asks";
pub const ANSWERS: &str = "answers";
/// The longest that the runner may take for an answer.
const WAIT: Duration = Duration::from_secs(240);

pub struct Session {
    /// The folder around the working copy.
    folder: PathBuf,
    note: Value,
}

/// Which tasks a session may take, when its constellation has lines.
pub struct Mark {
    known: Vec<String>,
    own: String,
}

impl Mark {
    /// Whether an issue with these labels is for this session's line.
    pub fn takes(&self, labels: &[&str]) -> bool {
        labels.iter().find(|label| self.known.iter().any(|mark| mark == *label)).copied().unwrap_or("") == self.own
    }
}

impl Session {
    /// The session that this command belongs to, None for a person's.
    pub fn here() -> Result<Option<Session>> {
        let Some(note) = variable("PULSAR_SESSION").map(PathBuf::from) else { return Ok(None) };
        let said = files::object(&note)?.ok_or_else(|| Fault::at(&note, "the note of this session is not there"))?;
        let folder = note.parent().ok_or_else(|| Fault::at(&note, "is no file"))?.to_path_buf();
        Ok(Some(Session { folder, note: said.into() }))
    }

    /// The same for a command that only a session has.
    pub fn needed(command: &str) -> Result<Session> {
        Session::here()?.ok_or_else(|| {
            Fault::new(format!("`pulsar {command}` is for an agent session. In your own session, use GitHub as you always do"))
        })
    }

    /// The part of the runner's note that a command needs.
    pub fn read<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_value(self.note.clone())
            .map_err(|error| Fault::new(format!("the runner's note about this session is damaged: {error}")))
    }

    /// The first line of each comment that the session writes. The agent, the session and the time are the runner's words.
    pub fn header(&self) -> Result<String> {
        #[derive(Deserialize)]
        struct Named {
            agent: String,
            tag: String,
        }
        let Named { agent, tag } = self.read()?;
        Ok(format!("**{agent}** · {tag} · {}", Zoned::now().strftime("%Y-%m-%d %H:%M")))
    }

    /// Which tasks are this session's. None for one that reads all, such as a planner or a reviewer.
    pub fn mark(&self) -> Result<Option<Mark>> {
        #[derive(Deserialize)]
        struct Lines {
            can: String,
            #[serde(default)]
            marks: Vec<String>,
            mark: Option<String>,
        }
        let lines: Lines = self.read()?;
        let takes = matches!(&*lines.can, "code" | "research" | "challenge");
        Ok(lines.mark.filter(|_| takes).map(|own| Mark { known: lines.marks, own }))
    }

    pub fn work(&self) -> PathBuf {
        self.folder.join("work")
    }

    /// What other agents work on, here or on another computer, such as `issue-5`. Nobody answers where no runner is.
    pub fn held(&self) -> Result<BTreeSet<String>> {
        if !self.folder.join(ANSWERS).is_dir() {
            return Ok(BTreeSet::new());
        }
        let said = self.ask("held", json!({}))?;
        let held: Table = serde_json::from_str(&said).map_err(|_| Fault::new("the runner did not say what other agents work on"))?;
        Ok(held.into_iter().map(|(name, _)| name).collect())
    }

    /// Post a comment. GitHub may ask for more on a pull request than a session's token has: then the runner posts it.
    pub fn comment(&self, gh: &Gh, number: u64, text: &str) -> Result<()> {
        match gh.post(&format!("/issues/{number}/comments"), &json!({"body": text})) {
            Err(fault) if ["HTTP 403", "not accessible"].iter().any(|sign| fault.to_string().contains(sign)) => {
                self.ask("comment", json!({"number": number, "body": text})).map(drop)
            }
            done => done.map(drop),
        }
    }

    /// Leave a request for the runner and wait for its answer: its sentence, or its refusal as a fault.
    pub fn ask(&self, what: &str, mut given: Value) -> Result<String> {
        given["do"] = what.into();
        let name = new_name()?;
        let asks = self
            .asks()
            .map_err(|error| Fault::new(format!("`{SCRATCH}` is a link or no folder ({error}): remove it, and make the folder again")))?;
        let (part, whole) = (format!("{name}.part"), format!("{name}.json"));
        let answer = write_new(&asks, &part, &given.to_string())
            .and_then(|()| Ok(renameat(&asks, &part, &asks, &whole)?))
            .map_err(|error| Fault::new(format!("the request to the runner was not written: {error}")))
            .and_then(|()| wait_for(&self.folder.join(ANSWERS).join(&whole)));
        for left in [&part, &whole] {
            let _ = unlinkat(&asks, left, AtFlags::empty()); // the runner takes a request away when it reads it
        }
        answer
    }

    /// The folder for requests. The session guard comes here too, outside the sandbox, while programs of the session run:
    /// each folder is opened without following a link, and every write goes through that handle.
    fn asks(&self) -> rustix::io::Result<OwnedFd> {
        let folder = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let mut at = openat(CWD, self.work(), folder, Mode::empty())?;
        for name in [SCRATCH, ASKS] {
            match mkdirat(&at, name, Mode::from_raw_mode(0o777)) {
                Ok(()) | Err(Errno::EXIST) => {}
                Err(error) => return Err(error),
            }
            at = openat(&at, name, folder | OFlags::NOFOLLOW, Mode::empty())?;
        }
        Ok(at)
    }
}

fn write_new(folder: &OwnedFd, name: &str, text: &str) -> std::io::Result<()> {
    let new = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    File::from(openat(folder, name, new, Mode::from_raw_mode(0o600))?).write_all(text.as_bytes())
}

fn wait_for(answer: &Path) -> Result<String> {
    #[derive(Deserialize)]
    struct Said {
        ok: bool,
        text: String,
    }
    let end = Instant::now() + WAIT;
    while Instant::now() < end {
        if let Some(text) = files::text(answer)? {
            let said: Said = serde_json::from_str(&text).map_err(|error| Fault::at(answer, format!("is no answer: {error}")))?;
            return if said.ok { Ok(said.text) } else { fail(said.text) };
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    fail("the runner did not answer. Look at GitHub before you try again: it may be done")
}

/// A name that nobody can guess, in the form of a UUID.
pub fn new_name() -> Result<String> {
    let mut bytes = [0u8; 16];
    SystemRandom::new().fill(&mut bytes).map_err(|_| Fault::new("this computer gives no random numbers"))?;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok([&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-"))
}

/// The session of a test, in a folder of its own.
#[cfg(test)]
pub(crate) fn sample(folder: &Path) -> Session {
    let note = json!({"agent": "builder", "tag": "night 1", "can": "code", "marks": ["explore"], "mark": ""});
    Session { folder: folder.into(), note }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_request_waits_for_its_answer_and_goes_away() {
        let folder = tempfile::tempdir().expect("a folder");
        let session = sample(folder.path());
        for name in ["work", ANSWERS] {
            fs::create_dir(folder.path().join(name)).expect("a folder");
        }
        let asks = session.work().join(SCRATCH).join(ASKS);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for (ok, text) in [(true, "done"), (false, "refused: no")] {
                    let request = loop {
                        let all = fs::read_dir(&asks).into_iter().flatten().flatten().map(|entry| entry.path());
                        if let Some(whole) = all.filter(|path| path.extension().is_some_and(|its| its == "json")).last() {
                            break whole;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    };
                    let said: Value = serde_json::from_slice(&fs::read(&request).expect("the request")).expect("JSON");
                    assert_eq!(said, json!({"do": "log", "run": 7}));
                    fs::remove_file(&request).expect("the runner takes it");
                    let answer = folder.path().join(ANSWERS).join(request.file_name().expect("its name"));
                    files::write_whole(&answer, &json!({"ok": ok, "text": text}).to_string()).expect("the answer");
                }
            });
            assert_eq!(session.ask("log", json!({"run": 7})), Ok("done".into()));
            assert_eq!(session.ask("log", json!({"run": 7})), Err(Fault::new("refused: no")));
        });
        assert_eq!(fs::read_dir(&asks).expect("the folder").count(), 0);
    }

    #[test]
    fn a_request_follows_no_link() {
        let folder = tempfile::tempdir().expect("a folder");
        let session = sample(folder.path());
        fs::create_dir(session.work()).expect("a folder");
        fs::create_dir(folder.path().join("theirs")).expect("a folder");
        std::os::unix::fs::symlink(folder.path().join("theirs"), session.work().join(SCRATCH)).expect("a link");
        assert!(session.ask("held", json!({})).is_err_and(|fault| fault.to_string().contains("is a link")));
        assert_eq!(fs::read_dir(folder.path().join("theirs")).expect("the folder").count(), 0);
    }

    #[test]
    fn a_task_belongs_to_one_line() {
        let mark = sample(Path::new("/x")).mark().expect("the note").expect("a line");
        assert!(mark.takes(&["bug"]) && mark.takes(&[]) && !mark.takes(&["bug", "explore"]));
    }
}
