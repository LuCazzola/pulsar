//! The guards of a session as commands: a tool call on standard input, and exit code 2 when it may not run.
//!
//! The crate `guard` decides. Here is what it has no way to do: read the environment, ask GitHub, and speak with the runner.
//! For the coding agent every exit code but 2 lets the call run, so each fault here ends with 2, a panic too.
use std::fs::File;
use std::io::{Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use base::programs::{ASK, answer_to, command};
use base::{claude_code, computer, github};
use guard::note::{Note, beside};
use guard::paths::Places;
use guard::session::{self, Given};
use guard::{GitHub, Refused, Result, login, role};
use ring::rand::{SecureRandom, SystemRandom};
use rustix::fs::{AtFlags, Mode, OFlags, mkdirat, openat, renameat, unlinkat};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub enum Which {
    Role,
    Login,
    Session,
}

/// How long the runner may take to lock an issue, with GitHub's answers in it.
const LOCK: Duration = Duration::from_secs(90);

pub fn answer(which: Which, work: &Path) -> ExitCode {
    std::panic::set_hook(Box::new(|_| {})); // the refusal says it
    ExitCode::from(code(|| check(which, work)))
}

fn code(check: impl FnOnce() -> Result) -> u8 {
    let answer = catch_unwind(AssertUnwindSafe(check)).unwrap_or_else(|_| Err(Refused::unchecked("the guard has a fault")));
    let Err(why) = answer else { return 0 };
    let _ = writeln!(std::io::stderr(), "pulsar: {}.", why.to_string().trim_end_matches('.')); // the code holds without the words
    2
}

fn check(which: Which, work: &Path) -> Result {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).map_err(Refused::unchecked)?;
    let asked = guard::claude_code::read(&text)?;
    let work = std::path::absolute(work).map_err(Refused::unchecked)?;
    let places = places()?;
    match which {
        Which::Role => role::check(&asked, &work, &places),
        Which::Login => login::check(&asked, &work, &places),
        Which::Session => {
            let github = Gh { folder: beside(&work, ""), repository: Note::of(&work)?.repository };
            let next = session::check(&asked, &Given { work: &work, places: &places, github: &github, efforts: &claude_code::EFFORTS })?;
            // The memory is free again here: the runner reads it for its answer.
            for what in &next.starts {
                take(&work, what)?;
            }
            if next.read.is_empty() { Ok(()) } else { session::remember(&work, next.read) }
        }
    }
}

fn places() -> Result<Places> {
    let home = std::env::home_dir().filter(|home| home.is_absolute()).ok_or_else(|| Refused::unchecked("HOME names no folder"))?;
    let state = computer::variable("PULSAR_HOME").map_or_else(|| home.join(".local/share/pulsar"), PathBuf::from);
    Ok(Places { state, temporary: computer::variable("TMPDIR").map_or_else(|| "/tmp".into(), PathBuf::from), home })
}

/// The `gh` of the session. It starts beside the working copy and is told the repository, so no git setting of the session leads it.
struct Gh {
    folder: PathBuf,
    repository: String,
}

impl Gh {
    fn ask(&self, args: &[&str], input: &str, what: &str) -> Result<Value, String> {
        let mut gh = command("gh", args, Some(&self.folder));
        gh.env("GH_REPO", &self.repository);
        github::read(answer_to(gh, input, Some(ASK)), what).map_err(|fault| fault.to_string())
    }
}

impl GitHub for Gh {
    fn get(&self, path: &str) -> Result<Value, String> {
        self.ask(&["api", "-X", "GET", path], "", path)
    }

    fn about(&self, query: &str, ids: &[&str]) -> Result<Value, String> {
        let input = json!({"query": query, "variables": {"ids": ids}}).to_string();
        self.ask(&["api", "-X", "POST", "graphql", "--input", "-"], &input, "a question about who wrote")
    }
}

/// Let the runner lock what the session starts on, so that no other session of this computer or another one takes it too.
/// Without the folder of its answers no runner serves this copy.
fn take(work: &Path, what: &str) -> Result {
    let answers = beside(work, "answers");
    if !answers.is_dir() {
        return Ok(());
    }
    // This runs outside the sandbox while programs of the session run. So no folder is reached through a link, and each write
    // goes through the open folder.
    let folder = asks(work).map_err(|_| Refused::new("`.pulsar-run` is a link or no folder: remove it, and make the folder again"))?;
    let name = name()?;
    let (part, whole) = (format!("{name}.part"), format!("{name}.json"));
    let asked = (|| {
        let new = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let file = openat(&folder, &part, new, Mode::RUSR | Mode::WUSR)?;
        File::from(file).write_all(json!({"what": what, "do": "take"}).to_string().as_bytes())?;
        renameat(&folder, &part, &folder, &whole)?;
        Ok::<_, std::io::Error>(())
    })();
    let answer = asked.map_err(Refused::unchecked).and_then(|()| wait_for(&answers.join(&whole), LOCK));
    for left in [&part, &whole] {
        let _ = unlinkat(&folder, left, AtFlags::empty()); // the runner took it away already, or it was never there
    }
    answer
}

/// The folder in which a session leaves its requests, open.
fn asks(work: &Path) -> rustix::io::Result<rustix::fd::OwnedFd> {
    let way = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let mut at = rustix::fs::open(work, way, Mode::empty())?;
    for part in [".pulsar-run", "asks"] {
        match mkdirat(&at, part, Mode::RWXU | Mode::RWXG | Mode::RWXO) {
            Ok(()) | Err(rustix::io::Errno::EXIST) => {}
            Err(error) => return Err(error),
        }
        at = openat(&at, part, way | OFlags::NOFOLLOW, Mode::empty())?;
    }
    Ok(at)
}

/// A new name for a request or a conversation, in the form of a UUID.
pub fn name() -> Result<String> {
    let mut bytes = [0; 16];
    SystemRandom::new().fill(&mut bytes).map_err(Refused::unchecked)?;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok([&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-"))
}

fn wait_for(answer: &Path, most: Duration) -> Result {
    let end = Instant::now() + most;
    while Instant::now() < end {
        if answer.exists() {
            let said: Value = serde_json::from_slice(&std::fs::read(answer).map_err(Refused::unchecked)?).map_err(Refused::unchecked)?;
            if said["ok"] == true {
                return Ok(());
            }
            return Err(Refused::new(said["text"].as_str().unwrap_or("the runner said no, without a reason")));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(Refused::new("the runner did not answer. Look at GitHub before you try again: it may be done"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_yes_lets_a_call_run() {
        assert_eq!(code(|| Ok(())), 0);
        assert_eq!(code(|| Err(Refused::new("no"))), 2);
        assert_eq!(code(|| panic!("a fault of the guard")), 2);
    }

    #[test]
    fn the_runner_is_asked_and_its_no_holds() {
        let made = tempfile::tempdir().expect("a folder");
        let work = made.path().join("work");
        std::fs::create_dir(&work).expect("a folder");
        assert_eq!(take(&work, "5"), Ok(()), "no runner serves this copy");
        let answers = made.path().join("answers");
        std::fs::create_dir(&answers).expect("a folder");
        let runner = |ok: bool| {
            let (asks, answers) = (work.join(".pulsar-run/asks"), answers.clone());
            std::thread::spawn(move || {
                loop {
                    let found = std::fs::read_dir(&asks).into_iter().flatten().flatten().map(|entry| entry.path());
                    if let Some(request) = found.into_iter().find(|path| path.extension().is_some_and(|kind| kind == "json")) {
                        let text = std::fs::read_to_string(&request).expect("a whole request");
                        assert_eq!(serde_json::from_str::<Value>(&text).ok(), Some(json!({"what": "5", "do": "take"})));
                        let to = answers.join(request.file_name().expect("its name"));
                        std::fs::write(to.with_extension("part"), json!({"ok": ok, "text": "#5 is taken"}).to_string()).expect("an answer");
                        return std::fs::rename(to.with_extension("part"), to).expect("an answer");
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
        };
        let yes = runner(true);
        assert_eq!(take(&work, "5"), Ok(()));
        yes.join().expect("the runner's side");
        let no = runner(false);
        assert_eq!(take(&work, "5"), Err(Refused::new("#5 is taken")));
        no.join().expect("the runner's side");
        assert_eq!(std::fs::read_dir(work.join(".pulsar-run/asks")).expect("the folder").count(), 0, "nothing stays behind");

        std::fs::remove_dir_all(work.join(".pulsar-run")).expect("the folder goes");
        std::os::unix::fs::symlink(made.path(), work.join(".pulsar-run")).expect("a link");
        assert!(take(&work, "5").is_err_and(|why| why.to_string().contains("is a link")));
        assert!(!made.path().join("asks").exists(), "nothing was made behind the link");
    }
}
