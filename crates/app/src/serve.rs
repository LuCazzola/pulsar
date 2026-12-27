//! What the app answers, and when it stops.
use std::collections::HashSet;
use std::fs::File;
use std::net::TcpStream;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, Scope};
use std::time::{Duration, Instant};

use base::door::{self, Door, Request, secret};
use base::text::sha256;
use base::{Computer, Fault, Result, files};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::places::{self, Lines};
use crate::{Answers, Phones, Repos, ReposAnswers, accounts, drop_code, folder, name, notes, redeem, young};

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
pub fn serve(
    computer: &Computer,
    version: &str,
    idle: Duration,
    phones: &Answers<'_>,
    repos: &ReposAnswers<'_>,
    linking: &dyn Fn() -> bool,
) -> Result<()> {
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
    let (working, work) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(None)));
    let mut app =
        App { computer, version, phones, repos, host: door.host(), sessions: HashSet::new(), working: working.clone(), work: work.clone() };
    let (used, swept) = (std::cell::Cell::new(Instant::now()), std::cell::Cell::new(Instant::now()));
    // What waits for GitHub and a long act run beside the server, and the app ends only after them.
    thread::scope(|scope| {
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
                // What waits for GitHub, a test that runs and a link are not cut off by the end of the app.
                used.get().elapsed() >= idle && working.load(Ordering::SeqCst) == 0 && !busy(&work) && !linking()
            },
            |asked, stream| {
                if app.answer(scope, asked, stream) {
                    used.set(Instant::now());
                }
            },
        );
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

/// The long act that runs, or the last one that ran.
struct Work {
    title: String,
    lines: Lines,
    /// None while it runs, then whether it went well.
    ok: Option<bool>,
}

type Slot = Arc<Mutex<Option<Work>>>;

fn busy(work: &Slot) -> bool {
    work.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|work| work.ok.is_none())
}

struct App<'a> {
    computer: &'a Computer,
    version: &'a str,
    phones: &'a Answers<'a>,
    repos: &'a ReposAnswers<'a>,
    /// The one name that a request may have in `Host`.
    host: String,
    /// The hashes of the sessions that are open.
    sessions: HashSet<String>,
    /// How many requests are answered beside the server now.
    working: Arc<AtomicUsize>,
    work: Slot,
}

impl<'a> App<'a> {
    /// Answer one request. True when the person made it.
    fn answer<'s>(&mut self, scope: &'s Scope<'s, '_>, asked: Request, stream: TcpStream) -> bool
    where
        'a: 's,
    {
        // Another site may send a request, and its browser then names it here.
        let here = asked.header("host") == Some(&self.host)
            && (!asked.has("origin") || asked.header("origin") == Some(&format!("http://{}", self.host)));
        if here && asked.asks().1.starts_with("/phones") && self.has_session(&asked) {
            return self.answer_phones(scope, asked, stream);
        }
        let address = asked.asks().1;
        if here && (address.starts_with("/repositories") || address.starts_with("/link")) && self.has_session(&asked) {
            return self.answer_repos(scope, &asked, stream);
        }
        match asked.asks() {
            ("GET", "/") if here => {
                start_page(stream);
                false
            }
            ("POST", "/session") if here => match self.open_session(&asked) {
                Some(session) => {
                    send(stream, "application/json", &json!({"session": session}).to_string());
                    true
                }
                None => refuse(stream),
            },
            ("POST", "/act") if here && self.has_session(&asked) => match act_of(&asked) {
                Some(act) => {
                    let done = match act {
                        Asked::Places(act) => self.act(scope, act),
                        Asked::Accounts(act) => accounts::done(self.computer, act),
                    };
                    send(stream, "application/json", &done.to_string());
                    true
                }
                None => refuse(stream),
            },
            ("GET", address @ ("/app.js" | "/app.css" | "/state" | "/places" | "/accounts")) if here && self.has_session(&asked) => {
                match address {
                    "/app.js" => send(stream, "text/javascript", SCRIPT),
                    "/app.css" => send(stream, "text/css", STYLE),
                    "/places" => send(stream, "application/json", &self.places().to_string()),
                    "/accounts" => send(stream, "application/json", &accounts::view(self.computer).to_string()),
                    _ => send(stream, "application/json", &self.state().to_string()),
                }
                true
            }
            _ => refuse(stream),
        }
    }

    /// What waits for GitHub can take minutes, so it runs beside the server, which answers each other request meanwhile.
    fn answer_phones<'s>(&self, scope: &'s Scope<'s, '_>, asked: Request, stream: TcpStream) -> bool
    where
        'a: 's,
    {
        let (method, address) = asked.asks();
        let Some(what) = asked_of_phones(method, address, &asked) else { return refuse(stream) };
        let phones = self.phones;
        if !what.waits_for_github() {
            tell(stream, phones(what));
            return true;
        }
        let working = Working::start(&self.working);
        // Without a thread the connection ends, and the screen says that the app does not answer.
        let _ = thread::Builder::new().spawn_scoped(scope, move || {
            let _working = working;
            let (method, address) = asked.asks();
            if let Some(what) = asked_of_phones(method, address, &asked) {
                tell(stream, phones(what));
            }
        });
        true
    }

    /// The requests of the screens Repositories and Link.
    fn answer_repos<'s>(&self, scope: &'s Scope<'s, '_>, asked: &Request, stream: TcpStream) -> bool
    where
        'a: 's,
    {
        let (method, address) = asked.asks();
        let Some(what) = asked_of_repos(method, address, asked) else { return refuse(stream) };
        let repos = self.repos;
        if !what.waits_for_github() {
            tell(stream, repos(what));
            return true;
        }
        let working = Working::start(&self.working);
        // Without a thread the connection ends, and the screen says that the app does not answer.
        let _ = thread::Builder::new().spawn_scoped(scope, move || {
            let _working = working;
            tell(stream, repos(what));
        });
        true
    }

    /// A quick act is done at once. A long one starts, and the screen asks for its lines with the state.
    fn act<'s>(&mut self, scope: &'s Scope<'s, '_>, act: places::Act) -> Value
    where
        'a: 's,
    {
        let computer = self.computer;
        let lines = Lines::default();
        if !act.is_long() {
            let done = places::act(computer, act, &lines);
            return json!({"ok": done.is_ok(), "lines": ended(&lines, done)});
        }
        if busy(&self.work) {
            return json!({"ok": false, "lines": ["another test runs: wait for its end"]});
        }
        let work = Work { title: act.title(), lines: lines.clone(), ok: None };
        *self.work.lock().unwrap_or_else(PoisonError::into_inner) = Some(work);
        let slot = self.work.clone();
        scope.spawn(move || {
            let done = places::act(computer, act, &lines);
            let ok = done.is_ok();
            ended(&lines, done);
            if let Some(work) = slot.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
                work.ok = Some(ok);
            }
        });
        json!({"ok": true, "started": true})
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

    /// The screen Places, with the lines of the act that runs or ran last.
    fn places(&self) -> Value {
        let mut shown = places::view(self.computer);
        let work = self.work.lock().unwrap_or_else(PoisonError::into_inner);
        shown["work"] = json!(work.as_ref().map(|work| json!({"title": work.title, "lines": places::said(&work.lines), "ok": work.ok})));
        shown
    }
}

/// The lines of an act that ended, with its fault at the end.
fn ended(lines: &Lines, done: Result<()>) -> Vec<String> {
    if let Err(fault) = done {
        lines.lock().unwrap_or_else(PoisonError::into_inner).push(fault.to_string());
    }
    places::said(lines)
}

/// What `POST /act` can ask: an act of one of these screens. Each list refuses another word, and one key more.
#[derive(Deserialize)]
#[serde(untagged)]
enum Asked {
    Places(places::Act),
    Accounts(accounts::Act),
}

/// The act of a request. It comes in a header, percent-encoded, because this server reads no body.
fn act_of(asked: &Request) -> Option<Asked> {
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

/// One request that is answered beside the server. It is counted until it is dropped.
struct Working(Arc<AtomicUsize>);

impl Working {
    fn start(count: &Arc<AtomicUsize>) -> Working {
        count.fetch_add(1, Ordering::SeqCst);
        Working(count.clone())
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The answer of the program's part, or its fault in words.
fn tell(stream: TcpStream, answer: Result<Value>) {
    let answer = answer.unwrap_or_else(|fault| json!({"fault": fault.to_string()}));
    send(stream, "application/json", &answer.to_string());
}

/// What a request of the screen of the phones asks. None for any other method or address, or without one of its words.
fn asked_of_phones<'a>(method: &str, address: &str, asked: &'a Request) -> Option<Phones<'a>> {
    let name = || asked.header("x-name");
    Some(match (method, address) {
        ("GET", "/phones") => Phones::List,
        ("GET", "/phones/computers") => Phones::Computers,
        ("GET", "/phones/what-follows") => Phones::WhatFollows { name: name()? },
        // What changes something, or takes a token, is never a plain look.
        ("POST", "/phones/form") => Phones::Form { name: name()? },
        ("POST", "/phones/add") => Phones::Add { name: name()?, token: asked.header("x-token")?, letters: asked.header("x-letters")? },
        ("POST", "/phones/lock-out") => Phones::LockOut { name: name()? },
        _ => return None,
    })
}

/// A header that the page sent percent-encoded, because it can hold any text. None without it, or when it is no text.
fn words(asked: &Request, name: &str) -> Option<String> {
    let mut left = asked.header(name)?.bytes();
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
    String::from_utf8(bytes).ok()
}

/// What a request of the screens Repositories and Link asks. None for any other method or address, or without one of
/// its words.
fn asked_of_repos(method: &str, address: &str, asked: &Request) -> Option<Repos> {
    let word = |name: &str| words(asked, name);
    let repo = || word("x-repo");
    Some(match (method, address) {
        ("GET", "/repositories") => Repos::List,
        ("GET", "/link") => Repos::Progress,
        // What changes something, or asks GitHub for the person, is never a plain look.
        ("POST", "/repositories/pause") => Repos::Pause { repo: repo()? },
        ("POST", "/repositories/resume") => Repos::Resume { repo: repo()?, reason: word("x-reason")? },
        ("POST", "/repositories/look") => Repos::Look { repo: repo()? },
        ("POST", "/repositories/open") => Repos::Open { look: word("x-look")?, change: word("x-change")?.parse().ok()? },
        ("POST", "/repositories/accept") => Repos::Accept { look: word("x-look")?, branch: word("x-branch")? },
        ("POST", "/repositories/what-goes") => Repos::WhatGoes { repo: repo()? },
        ("POST", "/repositories/remove") => Repos::Remove { repo: repo()?, seen: word("x-seen")? },
        ("POST", "/link/start") => Repos::Link { folder: word("x-folder")? },
        ("POST", "/link/answer") => {
            let yes = match word("x-yes")?.as_str() {
                "yes" => true,
                "no" => false,
                _ => return None,
            };
            Repos::Answer { question: word("x-question")?, yes }
        }
        ("POST", "/link/stop") => Repos::StopLink,
        _ => return None,
    })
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
