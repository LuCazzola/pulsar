//! What the app answers, and when it stops.
use std::collections::HashSet;
use std::fs::File;
use std::net::TcpStream;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, Scope};
use std::time::{Duration, Instant};

use base::computer::Hear;
use base::door::{self, Door, Request, secret};
use base::text::sha256;
use base::{Computer, Fault, Result, files};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::places::{self, Lines};
use crate::{Act, Item, Phones, Repos, accounts, drop_code, folder, itself, name, notes, redeem, young};

/// The one page that each may see. It does not name pulsar, and holds no data.
const START: &str = include_str!("../web/start.html");
/// The script of the app: one file for the frame, and one for each screen.
const SCRIPT: &str = concat!(
    include_str!("../web/app.js"),
    include_str!("../web/screens/needs.js"),
    include_str!("../web/screens/repositories.js"),
    include_str!("../web/screens/phones.js"),
    include_str!("../web/screens/board.js"),
    include_str!("../web/screens/places.js"),
    include_str!("../web/screens/accounts.js"),
    include_str!("../web/screens/pulsar.js"),
    "start();\n",
);
/// The look of the phone page: the colours, letters, cards and buttons of the app come from the same file.
const PAGE_STYLE: &str = include_str!("../../../web/page.css");
/// The layout of the app, after the look of the page.
const LAYOUT: &str = include_str!("../web/app.css");
/// How often codes that nobody used are taken away.
const SWEEP: Duration = Duration::from_secs(1);

/// What the app needs of the rest of pulsar. What can wait for GitHub is asked on a thread of its own.
pub trait Pulsar: Sync {
    /// What the start screen shows. `fresh`: GitHub is asked first, which takes a while. Without it the answer is what
    /// this computer knows now.
    fn start(&self, fresh: bool) -> Value;
    /// Look at each repository for what pulsar can repair alone, for [`Pulsar::start`] to show. It changes nothing, here
    /// or on GitHub.
    fn look_for_repairs(&self);
    /// What the screens Repositories and Link ask. What it returns goes to the browser, so it holds no token and no
    /// secret.
    fn repos(&self, asked: Repos) -> Result<Value>;
    /// Whether a link runs. The app does not stop by itself then, also with its tab closed.
    fn linking(&self) -> bool;
    /// What the screen of the phones asks. What it returns goes to the browser, so it holds no token and no secret.
    fn phones(&self, asked: Phones<'_>) -> Result<Value>;
    /// The linked repositories: the full name of each, and its short one.
    fn repositories(&self) -> Vec<(String, String)>;
    /// The whole of one repository, as `pulsar board` reads it, with the squads that a task can go to. It asks GitHub.
    fn board(&self, repo: &str) -> Result<Value>;
    /// Give a task to the builder of another squad, as `pulsar handover` does. The answer is its lines.
    fn hand_over(&self, repo: &str, task: u64, squad: &str, why: &str) -> Result<Vec<String>>;
    /// Tell a squad one line about a task, as `pulsar tell` does. The answer is its lines.
    fn tell(&self, repo: &str, task: u64, squad: &str, text: &str) -> Result<Vec<String>>;
    /// `task` waits for `first`, as `pulsar order` says it. The answer is its lines.
    fn order(&self, repo: &str, task: u64, first: u64) -> Result<Vec<String>>;
    /// The last runs of one squad of a repository, the newest first. None for a name that is no squad of it.
    fn runs(&self, repo: &str, squad: &str) -> Option<Value>;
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
    /// The versions of the program, and what the last look for an update found. It asks nobody.
    fn versions(&self) -> Value;
    /// Look for an update, install it, or go back. It can take minutes. Each line goes to `hear` as soon as it is known.
    fn change_version(&self, act: Act, hear: &Hear) -> Result<()>;
    /// The health check of each linked repository. Each item goes to `hear` as soon as it is known.
    fn health(&self, hear: &mut dyn FnMut(Item));
}

/// The longest body of a request: that of the longest request of the page.
const BODY_MOST: usize = 20_000;

/// The style of the app. Its lines with a font of the page go: a file comes only with the session, so the script of the
/// app loads the letters itself.
fn style() -> String {
    let page = PAGE_STYLE.lines().filter(|line| !line.starts_with("@font-face"));
    page.chain(LAYOUT.lines()).collect::<Vec<_>>().join("\n")
}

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
    let (working, work) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(None)));
    let own = itself::Screen::default();
    let mut app = App {
        computer,
        version,
        pulsar,
        host: door.host(),
        sessions: HashSet::new(),
        working: working.clone(),
        work: work.clone(),
        own: own.clone(),
    };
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
                // What waits for GitHub, a test that runs, a link and an act on pulsar are not cut off by the end of the app.
                used.get().elapsed() >= idle && working.load(Ordering::SeqCst) == 0 && !busy(&work) && !own.busy() && !pulsar.linking()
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
    pulsar: &'a dyn Pulsar,
    /// The one name that a request may have in `Host`.
    host: String,
    /// The hashes of the sessions that are open.
    sessions: HashSet<String>,
    /// How many requests are answered beside the server now.
    working: Arc<AtomicUsize>,
    work: Slot,
    /// The acts of the screen Pulsar.
    own: itself::Screen,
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
        let (method, address) = asked.asks();
        // The addresses that take no value are exact: one with a `?` is none of them.
        let path = address.split('?').next().unwrap_or_default();
        if here && path.starts_with("/phones") && self.has_session(&asked) {
            return self.answer_phones(scope, asked, stream);
        }
        if here && (path.starts_with("/repositories/") || path.starts_with("/link")) && self.has_session(&asked) {
            return self.answer_repos(scope, asked, stream);
        }
        match (method, address) {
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
                        Asked::Pulsar(act) => self.own.act(scope, self.pulsar, act),
                    };
                    send(stream, "application/json", &done.to_string());
                    true
                }
                None => refuse(stream),
            },
            ("GET", address @ ("/app.js" | "/app.css" | "/places" | "/accounts" | "/pulsar")) if here && self.has_session(&asked) => {
                match address {
                    "/app.js" => send(stream, "text/javascript", SCRIPT),
                    "/app.css" => send(stream, "text/css", &style()),
                    "/accounts" => send(stream, "application/json", &accounts::view(self.computer).to_string()),
                    "/pulsar" => send(stream, "application/json", &self.own.view(self.pulsar).to_string()),
                    _ => send(stream, "application/json", &self.places().to_string()),
                }
                true
            }
            ("GET", "/state") if here && self.has_session(&asked) => {
                send(stream, "application/json", &json!({"version": self.version}).to_string());
                true
            }
            _ if here
                && self.has_session(&asked)
                && matches!(
                    (method, path),
                    ("GET", "/start" | "/repositories" | "/board" | "/look" | "/runs" | "/media" | "/web" | "/repairs")
                        | ("POST", "/request" | "/repair" | "/refresh" | "/handover" | "/tell" | "/order")
                ) =>
            {
                self.beside(scope, asked, stream, work);
                true
            }
            _ => refuse(stream),
        }
    }

    /// What waits for GitHub can take minutes, so it runs beside the server, which answers each other request meanwhile.
    fn beside<'s>(&self, scope: &'s Scope<'s, '_>, asked: Request, stream: TcpStream, answer: fn(&dyn Pulsar, &Request, TcpStream))
    where
        'a: 's,
    {
        let (pulsar, working) = (self.pulsar, Working::start(&self.working));
        // Without a thread the connection ends, and the screen says that the app does not answer.
        let _ = thread::Builder::new().spawn_scoped(scope, move || {
            let _working = working;
            answer(pulsar, &asked, stream);
        });
    }

    fn answer_phones<'s>(&self, scope: &'s Scope<'s, '_>, asked: Request, stream: TcpStream) -> bool
    where
        'a: 's,
    {
        let (method, address) = asked.asks();
        let Some(what) = asked_of_phones(method, address, &asked) else { return refuse(stream) };
        if what.waits_for_github() {
            self.beside(scope, asked, stream, |pulsar, asked, stream| {
                let (method, address) = asked.asks();
                if let Some(what) = asked_of_phones(method, address, asked) {
                    tell(stream, pulsar.phones(what));
                }
            });
        } else {
            tell(stream, self.pulsar.phones(what));
        }
        true
    }

    /// The requests of the screens Repositories and Link.
    fn answer_repos<'s>(&self, scope: &'s Scope<'s, '_>, asked: Request, stream: TcpStream) -> bool
    where
        'a: 's,
    {
        let (method, address) = asked.asks();
        let Some(what) = asked_of_repos(method, address, &asked) else { return refuse(stream) };
        if what.waits_for_github() {
            self.beside(scope, asked, stream, |pulsar, asked, stream| {
                let (method, address) = asked.asks();
                if let Some(what) = asked_of_repos(method, address, asked) {
                    tell(stream, pulsar.repos(what));
                }
            });
        } else {
            tell(stream, self.pulsar.repos(what));
        }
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

    /// The screen Places, with the lines of the act that runs or ran last.
    fn places(&self) -> Value {
        let mut shown = places::view(self.computer);
        let work = self.work.lock().unwrap_or_else(PoisonError::into_inner);
        shown["work"] = json!(work.as_ref().map(|work| json!({"title": work.title, "lines": places::said(&work.lines), "ok": work.ok})));
        shown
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
        ("/repairs", _) => {
            pulsar.look_for_repairs();
            json_of(stream, json!({}));
        }
        ("/web", _) => match value("file").and_then(|file| pulsar.page_file(&file)) {
            Some(bytes) => send_bytes(stream, "text/plain; charset=utf-8", &bytes),
            None => {
                refuse(stream);
            }
        },
        ("/board", Some(repo)) => tell(stream, pulsar.board(&repo)),
        ("/handover", Some(repo)) => {
            let task = number(asked, "x-task");
            let (Some(task), Some(squad), Some(why)) = (task, words(asked, "x-squad"), words(asked, "x-why")) else {
                refuse(stream);
                return;
            };
            done(stream, pulsar.hand_over(&repo, task, &squad, &why));
        }
        ("/tell", Some(repo)) => {
            // The text is the body: a header holds less than a long text.
            let text = std::str::from_utf8(asked.body()).ok();
            let (Some(task), Some(squad), Some(text)) = (number(asked, "x-task"), words(asked, "x-squad"), text) else {
                refuse(stream);
                return;
            };
            done(stream, pulsar.tell(&repo, task, &squad, text));
        }
        ("/order", Some(repo)) => {
            let (Some(task), Some(first)) = (number(asked, "x-task"), number(asked, "x-first")) else {
                refuse(stream);
                return;
            };
            done(stream, pulsar.order(&repo, task, first));
        }
        ("/look", Some(repo)) => match pulsar.state(&repo) {
            Ok(state) => json_of(stream, state),
            Err(_) => {
                refuse(stream);
            }
        },
        ("/runs", Some(repo)) => match value("squad").and_then(|squad| pulsar.runs(&repo, &squad)) {
            Some(runs) => json_of(stream, runs),
            None => {
                refuse(stream);
            }
        },
        ("/media", Some(repo)) => match value("name").and_then(|name| pulsar.media(&repo, &name)) {
            Some(bytes) => send_bytes(stream, "application/octet-stream", &bytes),
            None => {
                refuse(stream);
            }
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
        _ => {
            refuse(stream);
        }
    }
}

/// The number that a header names, such as that of a task.
fn number(asked: &Request, name: &str) -> Option<u64> {
    asked.header(name)?.parse().ok()
}

/// Whether an act of the screen Board was done, with its lines or its fault in words.
fn done(stream: TcpStream, end: Result<Vec<String>>) {
    let (ok, lines) = match end {
        Ok(lines) => (true, lines),
        Err(fault) => (false, vec![fault.to_string()]),
    };
    send(stream, "application/json", &json!({"ok": ok, "lines": lines}).to_string());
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
    Pulsar(Act),
}

/// The act of a request. It comes in a header, percent-encoded.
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
        ("POST", "/phones/form") => Phones::Form { name: name()?, open: false },
        ("POST", "/phones/add") => Phones::Add { name: name()?, token: asked.header("x-token")?, letters: asked.header("x-letters")? },
        ("POST", "/phones/lock-out") => Phones::LockOut { name: name()? },
        ("GET", "/phones/page") => Phones::Page,
        ("POST", "/phones/page/on") => Phones::PutOn {
            repo: words(asked, "x-repo")?,
            name: words(asked, "x-name").unwrap_or_default(),
            create: words(asked, "x-create").unwrap_or_default(),
            code: words(asked, "x-page-code").unwrap_or_default(),
        },
        ("POST", "/phones/page/off") => Phones::TakeOff { repo: words(asked, "x-repo")? },
        _ => return None,
    })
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

/// A header that the page sent percent-encoded, because it can hold any text. None without it, or when it is no text.
fn words(asked: &Request, name: &str) -> Option<String> {
    decoded(asked.header(name)?)
}

/// What a request of the screens Repositories and Link asks. None for any other method or address, or without one of
/// its words.
fn asked_of_repos(method: &str, address: &str, asked: &Request) -> Option<Repos> {
    let word = |name: &str| words(asked, name);
    let repo = || word("x-repo");
    Some(match (method, address) {
        ("GET", "/repositories/list") => Repos::List,
        ("GET", "/link") => Repos::Progress,
        // What changes something, or asks GitHub for the person, is never a plain look.
        ("POST", "/repositories/pause") => Repos::Pause { repo: repo()? },
        ("POST", "/repositories/resume") => Repos::Resume { repo: repo()?, reason: word("x-reason")? },
        ("POST", "/repositories/look") => Repos::Look { repo: repo()? },
        ("POST", "/repositories/open") => Repos::Open { look: word("x-look")?, change: word("x-change")?.parse().ok()? },
        ("POST", "/repositories/accept") => Repos::Accept { look: word("x-look")?, branch: word("x-branch")? },
        ("POST", "/repositories/supervise") => Repos::Supervise { repo: repo()?, hours: word("x-hours")?.parse().ok()? },
        ("POST", "/repositories/supervise-off") => Repos::SuperviseOff { repo: repo()?, started: word("x-started")? },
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
        ("POST", "/link/found") => Repos::Found,
        ("POST", "/link/from-github") => Repos::FromGithub,
        ("POST", "/link/where") => Repos::Where { repo: repo()? },
        ("POST", "/link/clone") => Repos::Clone { repo: repo()? },
        _ => return None,
    })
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
fn refuse(stream: TcpStream) -> bool {
    let _ = door::answer(stream, "404 Not Found", "Content-Type: text/plain\r\n", b"Not found.\n");
    false
}
