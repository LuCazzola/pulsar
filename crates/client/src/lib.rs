//! The Pulsar client: a small window of its own that sets up this computer, and an icon beside the clock.
//!
//! ## Decisions
//!
//! - **A program of its own.** The web view is a part of the system, so it cannot be in `pulsar`, which is one static file.
//! - **No port.** The window gets its files from this program through the scheme `pulsar:`, and says one of a few [`Word`]s.
//!   So no web page, no job and no other user can speak with it.
//! - **Pulsar does the acts.** The window asks the installed `pulsar`, its child, through pipes ([`Door`]). So each act is
//!   the function that the command calls, and nobody else holds the pipes.
//! - **One window.** A second start says `show` to the first one through a socket that only this person can open. The first
//!   one takes no other word there, so whoever gets past that brings a window to the front and nothing more.
//! - **No graphics card.** Some drivers leave the web view blank, with no fault to see. This small page needs none.
//! - **What decides is here, and is tested without a window.** `main.rs` only joins it to the system, behind the feature
//!   `window`, so the usual checks need no package of the system.
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::Duration;

mod door;

pub use door::{Door, Heard};

/// All that the window, its icon or a second start can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    /// The icon was clicked.
    Toggle,
    Show,
    Hide,
    /// The person holds the head of the window.
    Drag,
    /// Another version of `pulsar` is installed: the next question goes to it.
    Renew,
    /// The new version is whole: it opens its own window in the place of this one.
    Again,
    Quit,
}

/// What the page said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Word(Word),
    /// A question for `pulsar`, on one line. `pulsar` alone knows which ones there are.
    Ask(String),
}

/// The longest question, as in `crates/app/src/pipe.rs`.
const ASK_MOST: usize = 20_000;

/// Reads what the page said. None when it is not exactly one of the words, or one JSON object of a fair length.
#[must_use]
pub fn from_page(said: &str) -> Option<Said> {
    match said {
        "hide" => Some(Said::Word(Word::Hide)),
        "drag" => Some(Said::Word(Word::Drag)),
        "renew" => Some(Said::Word(Word::Renew)),
        "again" => Some(Said::Word(Word::Again)),
        _ => {
            let ask: serde_json::Value = serde_json::from_str(said).ok().filter(serde_json::Value::is_object)?;
            // Written anew, so it has no end of a line in it.
            Some(ask.to_string()).filter(|line| line.len() < ASK_MOST).map(Said::Ask)
        }
    }
}

/// The address of the page. Only this program answers it, and only in its own window.
pub const PAGE: &str = "pulsar://client/";

/// What the page may load and do: its own files, and nothing of an address outside.
pub const POLICY: &str = "default-src 'none'; style-src 'self'; script-src 'self'; font-src 'self'; img-src 'self'; \
                          base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Whether the window may go to this address. It has one page.
#[must_use]
pub fn may_open(address: &str) -> bool {
    address == PAGE
}

/// The file of this program behind a path, with its kind. There are no others: no path reads the disk.
#[must_use]
pub fn file(path: &str) -> Option<(&'static str, &'static [u8])> {
    Some(match path {
        "/" => ("text/html; charset=utf-8", include_bytes!("../ui/index.html")),
        "/client.css" => ("text/css; charset=utf-8", include_bytes!("../ui/client.css")),
        "/client.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/client.js")),
        "/text.woff2" => ("font/woff2", include_bytes!("../../../web/fonts/red-hat-text-latin.woff2")),
        "/display.woff2" => ("font/woff2", include_bytes!("../../../web/fonts/red-hat-display-latin.woff2")),
        _ => return None,
    })
}

/// How this start goes on.
#[derive(Debug)]
pub enum Start {
    /// This is the first one. It listens for the next.
    First(UnixListener),
    /// Another one has the window, and shows it now.
    Shown,
}

/// The one word on the socket between two starts.
const SHOW: [u8; 4] = *b"show";

/// Takes the place of the one window in `folder`, the person's own folder for running programs, or shows the window that is
/// there. A lock says who is first, so two starts at one moment give one window.
///
/// # Errors
/// When the folder is not this person's alone, or the system gives no lock or socket there.
pub fn start(folder: &Path) -> io::Result<Start> {
    let about = fs::symlink_metadata(folder)?;
    if !about.is_dir() || about.uid() != rustix::process::getuid().as_raw() || about.permissions().mode() & 0o077 != 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the folder for running programs is open to others"));
    }
    let lock = fs::File::options().write(true).create(true).truncate(false).open(folder.join("pulsar-client.lock"))?;
    let socket = folder.join("pulsar-client.sock");
    if rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive).is_err() {
        // The first one can still be on its way to its socket.
        for _ in 0..50 {
            if let Ok(mut first) = UnixStream::connect(&socket) {
                first.write_all(&SHOW)?;
                return Ok(Start::Shown);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        return Err(io::Error::new(io::ErrorKind::TimedOut, "Pulsar runs already, and does not answer"));
    }
    // Until this program ends, however it ends.
    std::mem::forget(lock);
    match fs::remove_file(&socket) {
        Err(fault) if fault.kind() != io::ErrorKind::NotFound => return Err(fault),
        _ => {}
    }
    UnixListener::bind(&socket).map(Start::First)
}

/// Waits for the next starts, and gives [`Word::Show`] for each. It ends when `say` returns false.
pub fn listen(listener: &UnixListener, say: impl Fn(Word) -> bool) {
    for mut other in listener.incoming().flatten() {
        let mut said = [0; SHOW.len()];
        // Who sends nothing does not keep the next one waiting.
        let word = other.set_read_timeout(Some(Duration::from_secs(1))).and_then(|()| other.read_exact(&mut said));
        if word.is_ok() && said == SHOW && !say(Word::Show) {
            return;
        }
    }
}

#[cfg(test)]
mod tests;
