//! The local app: a page in the browser of the person at this computer, served by a small program that stops by itself.
//!
//! ## Decisions
//!
//! - **The code comes in a file.** `pulsar open` writes a page that leads to the app with a code behind `#`. An address
//!   on a command line is read by each user of the computer. The code opens one session, within 60 seconds.
//! - **No cookie.** A browser sends a cookie of `127.0.0.1` to each port, so a server of another user would get it. The
//!   page keeps its session in `sessionStorage` and sends it in a header.
//! - **A stranger learns nothing.** The start page does not name pulsar. The script and each word of the app come only
//!   to a session, and each other request gets one fixed refusal.
//! - **The squads are the phone page.** The app serves the page's own files, and gives them a client that asks this
//!   program instead of GitHub. So there is one set of views, and each request of the page is one of the app.
//! - **The start screen, the squads, the phones, the repositories, the board and the screen Pulsar reach pulsar through [`Pulsar`]
//!   alone.** So a test gives them its own.
//!   The screens Places and Accounts call `jobs` and
//!   `setup::account` themselves.
mod accounts;
mod commands;
mod itself;
mod pipe;
mod places;
mod serve;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use base::computer::PersonsUmask;
use base::door::secret;
use base::text::sha256;
use base::{Computer, Fault, Result, fail, files};

pub use commands::{Steps, mentioned, quoted, steps};
pub use itself::{Act, Item};
pub use pipe::pipe;
pub use serve::{Pulsar, serve};

/// What the screen of the phones asks of this computer. It has no `Debug`: one of them holds a token.
pub enum Phones<'a> {
    /// The devices that signed in from here.
    List,
    /// The computers on the page. GitHub is asked for them.
    Computers,
    /// GitHub's form for the token of a new device. `open`: the program opens it, for a window that opens no address.
    Form { name: &'a str, open: bool },
    /// Sign a device in: the token that the person pasted, and the characters that the browser made.
    Add { name: &'a str, token: &'a str, letters: &'a str },
    /// What a lock-out of this device would end.
    WhatFollows { name: &'a str },
    /// Shut this device out. The person has said yes.
    LockOut { name: &'a str },
    /// The linked repositories, and which of them are on the page.
    Page,
    /// Put a repository on the page, and set the page up where none is.
    PutOn {
        repo: String,
        /// The name of this computer on the page, "" for the one that is offered.
        name: String,
        /// The private repository that the person said yes to, "" before they were asked.
        create: String,
        /// The code of another computer of theirs, "" before they were asked. Like a token, no answer holds it.
        code: String,
    },
    /// Take a repository off the page. The person has said yes.
    TakeOff { repo: String },
}

impl Phones<'_> {
    /// Whether the answer needs GitHub, which can be slow or silent.
    fn waits_for_github(&self) -> bool {
        matches!(self, Phones::Computers | Phones::Add { .. } | Phones::LockOut { .. } | Phones::PutOn { .. } | Phones::TakeOff { .. })
    }
}

/// What the screens Repositories and Link ask of this computer. Each word in it came from the browser.
pub enum Repos {
    /// Each linked repository.
    List,
    Pause {
        repo: String,
    },
    /// `reason`: pulsar's own reason that the screen showed, "" for a person's pause.
    Resume {
        repo: String,
        reason: String,
    },
    /// Look at the settings that wait for a yes.
    Look {
        repo: String,
    },
    /// Open one change of the look with this number.
    Open {
        look: String,
        change: usize,
    },
    /// Use the settings of the look. `branch`: the new default branch that the person saw, "" without one.
    Accept {
        look: String,
        branch: String,
    },
    /// Switch the supervisor on for some hours. Only this app has it: the phone page has no such request.
    Supervise {
        repo: String,
        hours: u32,
    },
    /// End the time of the supervisor that began at `started`, which the screen showed.
    SuperviseOff {
        repo: String,
        started: String,
    },
    /// What goes and what stays when the repository is taken off this computer. It changes nothing.
    WhatGoes {
        repo: String,
    },
    /// Take it off. `seen`: the hash of the text that the person said yes to.
    Remove {
        repo: String,
        seen: String,
    },
    /// Start a link of the repository in this folder.
    Link {
        folder: String,
    },
    /// The steps of the link, and the question that waits.
    Progress,
    /// The person's answer to the question with this number.
    Answer {
        question: String,
        yes: bool,
    },
    /// End the wait for the merge, or the question.
    StopLink,
    /// Open the last pull request that the link names in the browser. A screen in a browser has a link of its own for it.
    OpenMerge,
    /// The git projects in the home folder that are not linked.
    Found,
    /// The repositories on GitHub that the person may administer, without those that are linked or found.
    FromGithub,
    /// Which folder a clone of `owner/name` would make, and what is there.
    Where {
        repo: String,
    },
    /// Clone `owner/name` into that folder, and link it.
    Clone {
        repo: String,
    },
}

impl Repos {
    /// Whether the answer needs GitHub or git, which can be slow or silent.
    fn waits_for_github(&self) -> bool {
        matches!(
            self,
            Repos::Look { .. }
                | Repos::Accept { .. }
                | Repos::Supervise { .. }
                | Repos::WhatGoes { .. }
                | Repos::Remove { .. }
                | Repos::Found
                | Repos::FromGithub
                | Repos::Where { .. }
                | Repos::Clone { .. }
        )
    }
}

/// Without a request for this long, the app stops.
pub const IDLE: Duration = Duration::from_secs(30 * 60);
/// How long a code opens a session.
const CODE_TIME: Duration = Duration::from_secs(60);
/// How long a start waits for the app to answer.
const START_TIME: Duration = Duration::from_millis(1500);
/// The start of the name of a file that leads a browser to the app.
const PAGE: &str = "pulsar-open-";

/// The folder that only this person reads, with the port of the app and the codes that wait.
fn folder(computer: &Computer) -> PathBuf {
    computer.state.join("local-app")
}

/// One app for each version: an update starts its own, and an old one stops by itself.
fn name(ending: &str) -> String {
    format!("{}.{ending}", env!("CARGO_PKG_VERSION"))
}

/// The port of the app that runs. None when none does: who serves holds a lock, which ends with its process. This look
/// takes that lock for a moment, so two looks at once would each take the other for an app: only [`start`] looks.
fn running(computer: &Computer) -> Result<Option<u16>> {
    if files::lock_at(&folder(computer).join(name("lock")), false)?.is_some() {
        return Ok(None);
    }
    Ok(files::text(&folder(computer).join(name("port")))?.and_then(|port| port.parse().ok()))
}

/// The port of the app. One that does not run is started: `program` with `words`, which calls [`serve`].
pub fn start(computer: &Computer, program: &Path, words: &[&str]) -> Result<u16> {
    // One start at a time, so only an app can hold the lock of the app while a start looks at it.
    let _one = files::lock_at(&folder(computer).join(name("start")), true)?;
    if let Some(port) = running(computer)? {
        return Ok(port);
    }
    forget_port(computer)?;
    let mut command = Command::new(program);
    // In a group of its own, so it goes on when this program or its terminal ends.
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.args(words).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // The app reads the person's umask for its own, such as for the checkout of a link. It closes it before it writes.
    let started = PersonsUmask::of_this_start().lend(|| command.spawn());
    started.map_err(|error| Fault::at(program, format!("the app did not start: {error}")))?;
    let end = Instant::now() + START_TIME;
    while Instant::now() < end {
        // The new app writes its port after it has its lock. Only then is the lock looked at, so no look takes it first.
        if fs::exists(folder(computer).join(name("port"))).is_ok_and(|there| there)
            && let Some(port) = running(computer)?
        {
            return Ok(port);
        }
        thread::sleep(Duration::from_millis(10));
    }
    fail("the app did not start: run `pulsar open` again")
}

/// The port of an app that was killed can be somebody else's now, so its file goes. Another app can have come up since
/// the look, and without its file nobody would find it again. So only who holds the lock of the app removes it.
fn forget_port(computer: &Computer) -> Result<()> {
    if let Some(_alone) = files::lock_at(&folder(computer).join(name("lock")), false)? {
        files::remove(&folder(computer).join(name("port")))?;
    }
    Ok(())
}

/// A new code: the file that leads a browser to the app with it. The file is for this person alone.
///
/// It is in the home folder itself, because a browser in a snap reads no hidden folder.
pub fn ticket(computer: &Computer, port: u16) -> Result<PathBuf> {
    let code = secret()?;
    let page = computer.home.join(format!("{PAGE}{}.html", &secret()?[..16]));
    let address = format!("http://127.0.0.1:{port}/#{code}");
    files::write_private(
        &page,
        &format!(
            "<!DOCTYPE html><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"0;url={address}\">\
             <title>Pulsar</title><a href=\"{address}\">Open the app</a>\n"
        ),
    )?;
    let note = code_note(computer, &code);
    let codes = note.parent().unwrap_or(&computer.state);
    fs::create_dir_all(codes).map_err(|error| Fault::at(codes, error))?;
    files::write_private(&note, &page.display().to_string())?;
    Ok(page)
}

/// The note of a code that waits. Its name is the hash, so the folder holds no code.
fn code_note(computer: &Computer, code: &str) -> PathBuf {
    folder(computer).join("codes").join(sha256(code.as_bytes()))
}

/// Take a code away, with its page.
fn drop_code(note: &Path) -> Result<()> {
    if let Some(page) = files::text(note)?.map(PathBuf::from) {
        let ours = page.file_name().is_some_and(|name| name.to_string_lossy().starts_with(PAGE));
        if ours {
            files::remove(&page)?;
        }
    }
    files::remove(note)
}

/// Take a code that was not used away, such as one that no browser got.
pub fn forget(computer: &Computer, page: &Path) -> Result<()> {
    for note in notes(computer) {
        if files::text(&note)?.is_some_and(|there| Path::new(&there) == page) {
            drop_code(&note)?;
        }
    }
    Ok(())
}

fn notes(computer: &Computer) -> Vec<PathBuf> {
    let there = fs::read_dir(folder(computer).join("codes")).into_iter().flatten().flatten();
    there.map(|entry| entry.path()).collect()
}

/// Whether the code of this note is young enough. A clock that went back makes it old.
fn young(note: &Path) -> bool {
    let age = fs::metadata(note).and_then(|about| about.modified()).ok().and_then(|made| made.elapsed().ok());
    age.is_some_and(|age| age <= CODE_TIME)
}

/// Use a code: true once, for a code that waits and is young.
fn redeem(computer: &Computer, code: &str) -> bool {
    let note = code_note(computer, code);
    let good = young(&note);
    // Only who takes the note away has used the code.
    let taken = note.is_file() && drop_code(&note).is_ok();
    good && taken
}

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;

    use super::*;

    /// The order that locks the person out: a start sees no app, one comes up, and then the start cleans up.
    #[test]
    fn a_start_keeps_the_port_of_an_app_that_came_up_after_its_look() {
        let made = tempfile::tempdir().expect("a folder");
        let at = |name: &str| made.path().join(name);
        let computer = Computer::at(&at("home"), at("state"), at("config"), Systemd { units: at("units"), live: false }, Vec::new());
        let port = folder(&computer).join(name("port"));
        assert_eq!(running(&computer).expect("a look"), None);
        let app = files::lock_at(&folder(&computer).join(name("lock")), false).expect("the lock").expect("it is free");
        files::write_private(&port, "4711").expect("its port");
        forget_port(&computer).expect("the clean-up");
        assert_eq!(running(&computer).expect("a look"), Some(4711));
        // Once that app is gone, its port is nobody's.
        drop(app);
        forget_port(&computer).expect("the clean-up");
        assert!(!port.exists());
    }
}
