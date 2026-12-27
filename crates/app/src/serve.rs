//! What the app answers, and when it stops.
use std::collections::HashSet;
use std::fs::File;
use std::net::TcpStream;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use base::door::{self, Door, Request, secret};
use base::text::sha256;
use base::{Computer, Fault, Result, files};
use serde_json::{Value, json};

use crate::accounts::{self, Act};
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

/// Serve the app until no request of the person came for `idle`. When another one serves already, end at once.
pub fn serve(computer: &Computer, version: &str, idle: Duration) -> Result<()> {
    let folder = folder(computer);
    let Some(_alone) = alone(&folder.join(name("lock")))? else { return Ok(()) };
    let port = folder.join(name("port"));
    files::remove(&port)?;
    // A code of an app that is gone opens nothing.
    for note in notes(computer) {
        drop_code(&note)?;
    }
    let door = Door::open().map_err(|error| Fault::new(format!("this computer opens no page: {error}")))?;
    files::write_private(&port, &door.port().to_string())?;
    let mut app = App { computer, version, host: door.host(), sessions: HashSet::new() };
    let (used, swept) = (std::cell::Cell::new(Instant::now()), std::cell::Cell::new(Instant::now()));
    door.serve(
        || {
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
            if app.answer(&asked, stream) {
                used.set(Instant::now());
            }
        },
    );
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
    /// Answer one request. True when the person made it.
    fn answer(&mut self, asked: &Request, stream: TcpStream) -> bool {
        // Another site may send a request, and its browser then names it here.
        let here = asked.header("host") == Some(&self.host)
            && (!asked.has("origin") || asked.header("origin") == Some(&format!("http://{}", self.host)));
        match asked.asks() {
            ("GET", "/") if here => {
                start_page(stream);
                false
            }
            ("POST", "/session") if here => match self.open_session(asked) {
                Some(session) => {
                    send(stream, "application/json", &json!({"session": session}).to_string());
                    true
                }
                None => refuse(stream),
            },
            ("POST", "/act") if here && self.has_session(asked) => match act_of(asked) {
                Some(act) => {
                    send(stream, "application/json", &accounts::done(self.computer, act).to_string());
                    true
                }
                None => refuse(stream),
            },
            ("GET", address @ ("/app.js" | "/app.css" | "/state" | "/accounts")) if here && self.has_session(asked) => {
                match address {
                    "/app.js" => send(stream, "text/javascript", SCRIPT),
                    "/app.css" => send(stream, "text/css", STYLE),
                    "/accounts" => send(stream, "application/json", &accounts::view(self.computer).to_string()),
                    _ => send(stream, "application/json", &self.state().to_string()),
                }
                true
            }
            _ => refuse(stream),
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

    /// What the app shows. Only what is written here leaves this computer's files.
    fn state(&self) -> Value {
        json!({"version": self.version})
    }
}

/// The act of a request. It comes in a header, percent-encoded, because this server reads no body.
fn act_of(asked: &Request) -> Option<Act> {
    let mut left = asked.header("x-act")?.bytes();
    let mut bytes = Vec::new();
    while let Some(byte) = left.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let digit = |one: Option<u8>| char::from(one?).to_digit(16);
        let (high, low) = (digit(left.next())?, digit(left.next())?);
        bytes.push(u8::try_from(16 * high + low).ok()?);
    }
    serde_json::from_slice(&bytes).ok()
}

/// What each answer says about who may use it: no other site, in no frame.
fn headers(kind: &str, policy: &str) -> String {
    format!(
        "Content-Type: {kind}; charset=utf-8\r\nContent-Security-Policy: default-src 'none'; {policy}frame-ancestors 'none'\r\n\
         X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nCross-Origin-Resource-Policy: same-origin\r\n\
         Cross-Origin-Opener-Policy: same-origin\r\n"
    )
}

fn start_page(stream: TcpStream) {
    // Without a random number there is no page.
    let Ok(nonce) = secret() else { return };
    let policy = format!(
        "script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'; "
    );
    let page = START.replace("NONCE", &nonce);
    // A browser that went away needs no answer.
    let _ = door::answer(stream, "200 OK", &headers("text/html", &policy), page.as_bytes());
}

fn send(stream: TcpStream, kind: &str, body: &str) {
    let _ = door::answer(stream, "200 OK", &headers(kind, ""), body.as_bytes());
}

/// The one refusal, the same for each stranger and for each fault. It does not say what is here.
fn refuse(stream: TcpStream) -> bool {
    let _ = door::answer(stream, "404 Not Found", "Content-Type: text/plain\r\n", b"Not found.\n");
    false
}
