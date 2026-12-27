//! What the app answers, and when it stops.
use std::collections::HashSet;
use std::fs::File;
use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use base::door::{self, Door, Request, secret};
use base::text::sha256;
use base::{Computer, Fault, Result, files};
use serde_json::{Value, json};

use crate::{drop_code, folder, name, notes, redeem, young};

/// The one page that each may see. It does not name pulsar, and holds no data.
const START: &str = include_str!("../web/start.html");
/// The script of the app: one file for the frame, and one for each screen.
const SCRIPT: &str = concat!(
    include_str!("../web/app.js"),
    include_str!("../web/screens/needs.js"),
    include_str!("../web/screens/repositories.js"),
    include_str!("../web/screens/phones.js"),
    include_str!("../web/screens/places.js"),
    include_str!("../web/screens/accounts.js"),
    include_str!("../web/screens/pulsar.js"),
    "start();\n",
);
const STYLE: &str = include_str!("../web/app.css");
/// How often codes that nobody used are taken away.
const SWEEP: Duration = Duration::from_secs(1);

/// What the app needs of the rest of pulsar. Each answer is made on a thread of its own.
pub trait Pulsar: Sync {
    /// What the start screen shows. `fresh`: GitHub is asked first, and each repository is looked at for repairs, which
    /// takes a while. Without it the answer is what this computer knows now.
    fn start(&self, fresh: bool) -> Value;
    /// The linked repositories: the full name of each, and its short one.
    fn repositories(&self) -> Vec<(String, String)>;
    /// The state of one repository, in the form of the phone page.
    fn state(&self, repo: &str) -> Result<Value>;
    /// A picture or clip of it, by the name that the state gives.
    fn media(&self, repo: &str, name: &str) -> Option<Vec<u8>>;
    /// Do a request of the person at this computer. Err is why it was not done.
    fn request(&self, repo: &str, body: &[u8]) -> std::result::Result<String, String>;
    /// Do one repair of the list. Err is why it did not work.
    fn repair(&self, repo: &str, act: &str) -> std::result::Result<(), String>;
    /// Ask GitHub about one repository again, after a request changed something there.
    fn refresh(&self, repo: &str);
    /// A file of the phone page, such as `js/main.js`.
    fn page_file(&self, name: &str) -> Option<Vec<u8>>;
}

/// The longest body of a request: that of the longest request of the page.
const BODY_MOST: usize = 20_000;

/// Serve the app until no request of the person came for `idle`. When another one serves already, end at once.
pub fn serve(computer: &Computer, pulsar: &dyn Pulsar, version: &str, idle: Duration) -> Result<()> {
    let folder = folder(computer);
    let Some(_alone) = alone(&folder.join(name("lock")))? else { return Ok(()) };
    let port = folder.join(name("port"));
    files::remove(&port)?;
    // A code of an app that is gone opens nothing.
    for note in notes(computer) {
        drop_code(&note)?;
    }
    let door = Door::open().map_err(|error| Fault::new(format!("this computer opens no page: {error}")))?.with_bodies(BODY_MOST);
    files::write_private(&port, &door.port().to_string())?;
    let mut app = App { computer, version, host: door.host(), sessions: HashSet::new() };
    let (used, swept) = (std::cell::Cell::new(Instant::now()), std::cell::Cell::new(Instant::now()));
    let busy = Arc::new(());
    thread::scope(|threads| {
        door.serve(
            || {
                if Arc::strong_count(&busy) > 1 {
                    used.set(Instant::now()); // an answer is still being made
                }
                if swept.get().elapsed() >= SWEEP {
                    swept.set(Instant::now());
                    for note in notes(computer) {
                        if young(&note) {
                            used.set(Instant::now()); // a browser is on its way
                        } else {
                            let _ = drop_code(&note); // the next sweep tries again
                        }
                    }
                }
                used.get().elapsed() >= idle
            },
            |asked, stream| {
                if let Some(later) = app.answer(asked, stream) {
                    used.set(Instant::now());
                    if let Some((asked, stream)) = later {
                        let busy = Arc::clone(&busy);
                        // A thread that does not start drops the connection, and the page says that nothing answered.
                        let _ = thread::Builder::new().spawn_scoped(threads, move || {
                            work(pulsar, &asked, stream);
                            drop(busy);
                        });
                    }
                }
            },
        )
    });
    files::remove(&port)
}

/// The lock of the one app. A look of `pulsar open` holds it for a moment, so it is asked for a few times.
fn alone(lock: &Path) -> Result<Option<File>> {
    for _ in 0..10 {
        if let Some(held) = files::lock_at(lock, false)? {
            return Ok(Some(held));
        }
        thread::sleep(Duration::from_millis(10));
    }
    Ok(None)
}

struct App<'a> {
    computer: &'a Computer,
    version: &'a str,
    /// The one name that a request may have in `Host`.
    host: String,
    /// The hashes of the sessions that are open.
    sessions: HashSet<String>,
}

impl App<'_> {
    /// Answer one request. None when the person did not make it. What takes time comes back, to be done on a thread.
    fn answer(&mut self, asked: Request, stream: TcpStream) -> Option<Option<(Request, TcpStream)>> {
        // Another site may send a request, and its browser then names it here.
        let here = asked.header("host") == Some(&self.host)
            && (!asked.has("origin") || asked.header("origin") == Some(&format!("http://{}", self.host)));
        let (method, address) = asked.asks();
        // The addresses that take no value are exact: one with a `?` is none of them.
        let path = address.split('?').next().unwrap_or_default();
        match (method, address) {
            ("GET", "/") if here => {
                start_page(stream);
                None
            }
            ("POST", "/session") if here => match self.open_session(&asked) {
                Some(session) => {
                    send(stream, "application/json", &json!({"session": session}).to_string());
                    Some(None)
                }
                None => {
                    refuse(stream);
                    None
                }
            },
            ("GET", "/app.js" | "/app.css") if here && self.has_session(&asked) => {
                match address {
                    "/app.js" => send(stream, "text/javascript", SCRIPT),
                    _ => send(stream, "text/css", STYLE),
                }
                Some(None)
            }
            ("GET", "/state") if here && self.has_session(&asked) => {
                send(stream, "application/json", &json!({"version": self.version}).to_string());
                Some(None)
            }
            _ if here
                && self.has_session(&asked)
                && matches!(
                    (method, path),
                    ("GET", "/start" | "/repositories" | "/look" | "/media" | "/web") | ("POST", "/request" | "/repair" | "/refresh")
                ) =>
            {
                Some(Some((asked, stream)))
            }
            _ => {
                refuse(stream);
                None
            }
        }
    }

    fn open_session(&mut self, asked: &Request) -> Option<String> {
        if !redeem(self.computer, asked.header("x-code")?) {
            return None;
        }
        let session = secret().ok()?;
        self.sessions.insert(sha256(session.as_bytes()));
        Some(session)
    }

    fn has_session(&self, asked: &Request) -> bool {
        asked.header("x-session").is_some_and(|session| self.sessions.contains(&sha256(session.as_bytes())))
    }
}

/// Make the answer of a request that passed: the host and the session were looked at.
fn work(pulsar: &dyn Pulsar, asked: &Request, stream: TcpStream) {
    let (_, address) = asked.asks();
    let (path, query) = address.split_once('?').unwrap_or((address, ""));
    let value = |key: &str| query.split('&').find_map(|pair| pair.strip_prefix(key)?.strip_prefix('=')).and_then(decoded);
    // A repository is named by one that is linked: a name from a request reaches no file before that.
    let repo = value("repo").and_then(|name| pulsar.repositories().into_iter().map(|(_, short)| short).find(|short| *short == name));
    let json_of = |stream, value: Value| send(stream, "application/json", &value.to_string());
    match (path, repo) {
        ("/start", _) => json_of(stream, pulsar.start(value("fresh").is_some())),
        ("/refresh", Some(repo)) => {
            pulsar.refresh(&repo);
            json_of(stream, json!({}));
        }
        ("/repositories", _) => json_of(stream, json!(pulsar.repositories())),
        ("/web", _) => match value("file").and_then(|file| pulsar.page_file(&file)) {
            Some(bytes) => send_bytes(stream, "text/plain; charset=utf-8", &bytes),
            None => refuse(stream),
        },
        ("/look", Some(repo)) => match pulsar.state(&repo) {
            Ok(state) => json_of(stream, state),
            Err(_) => refuse(stream),
        },
        ("/media", Some(repo)) => match value("name").and_then(|name| pulsar.media(&repo, &name)) {
            Some(bytes) => send_bytes(stream, "application/octet-stream", &bytes),
            None => refuse(stream),
        },
        ("/request", Some(repo)) => {
            let end = pulsar.request(&repo, asked.body());
            let (ok, text) = end.map_or_else(|why| (false, why), |said| (true, said));
            json_of(stream, json!({"ok": ok, "text": text}));
        }
        ("/repair", Some(repo)) => {
            let end = pulsar.repair(&repo, &value("act").unwrap_or_default());
            json_of(stream, json!({"ok": end.is_ok(), "text": end.err().unwrap_or_default()}));
        }
        _ => refuse(stream),
    }
}

/// A value of an address, as `encodeURIComponent` writes it. None for another form.
fn decoded(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let two = [rest.next()?, rest.next()?];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&two).ok()?, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

/// What each answer says about who may use it: no other site, in no frame.
fn headers(kind: &str, policy: &str) -> String {
    format!(
        "Content-Type: {kind}\r\nContent-Security-Policy: default-src 'none'; {policy}frame-ancestors 'none'\r\n\
         X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nCross-Origin-Resource-Policy: same-origin\r\n\
         Cross-Origin-Opener-Policy: same-origin\r\n"
    )
}

fn start_page(stream: TcpStream) {
    // Without a random number there is no page.
    let Ok(nonce) = secret() else { return };
    let policy = format!(
        "script-src 'nonce-{nonce}' blob:; style-src 'nonce-{nonce}'; connect-src 'self'; img-src data: blob:; media-src blob:; base-uri 'none'; form-action 'none'; "
    );
    let page = START.replace("NONCE", &nonce);
    // A browser that went away needs no answer.
    let _ = door::answer(stream, "200 OK", &headers("text/html; charset=utf-8", &policy), page.as_bytes());
}

fn send(stream: TcpStream, kind: &str, body: &str) {
    send_bytes(stream, &format!("{kind}; charset=utf-8"), body.as_bytes());
}

fn send_bytes(stream: TcpStream, kind: &str, body: &[u8]) {
    let _ = door::answer(stream, "200 OK", &headers(kind, ""), body);
}

/// The one refusal, the same for each stranger and for each fault. It does not say what is here.
fn refuse(stream: TcpStream) {
    let _ = door::answer(stream, "404 Not Found", "Content-Type: text/plain\r\n", b"Not found.\n");
}
