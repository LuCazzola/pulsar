//! The agents' GitHub App, made from a manifest: <https://docs.github.com/apps>, "Registering a GitHub App from a manifest".
//! The person presses two buttons on GitHub, "Create" and "Install", and carries no key by hand.
//!
//! GitHub wants the manifest as a form that a browser sends. It answers with a code, and leads that browser to an address with
//! it. The address is a small page of this program, on this computer only and only during this step. Each program and each
//! user here can ask it. So it gives the form, which holds the `state`, only at an address that nobody can guess.
//!
//! Who came through a remote shell has the browser on another computer. For them the form is an address to paste there, and
//! what comes back is an address to paste here.
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use base::text::{plain_line, slug};
use base::{Computer, Fault, Result, fail, files, routines};
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use serde_json::{Value, json};
use ureq::http::Method;

use crate::api::Api;
use crate::app::{App, base64url, files_of, key_in, permissions};

const GITHUB: &str = "https://github.com";
/// GitHub's limit for the name of an app.
const NAME_LENGTH: usize = 34;
/// How long the page waits for a whole request, and how long one can be.
const REQUEST_TIME: Duration = Duration::from_secs(5);
const REQUEST_BYTES: usize = 16_384;
/// More at one moment get no answer.
const REQUESTS: usize = 16;
const PAUSE: Duration = Duration::from_millis(50);

/// The repository that gets an app.
pub struct Wanted<'a> {
    pub computer: &'a Computer,
    /// Its name here.
    pub repo: &'a str,
    pub url: &'a str,
    pub owner: &'a str,
    pub name: &'a str,
    /// Whether an organization owns it. GitHub has another address for its apps.
    pub organization: bool,
}

/// The two ways to the form.
pub struct Addresses {
    /// The page here, for a browser on this computer.
    pub here: String,
    /// The form itself as an address, for a browser on any computer.
    pub elsewhere: String,
}

/// The page where the person installs the app.
pub fn install_page(app: &str) -> String {
    format!("{GITHUB}/apps/{app}/installations/new")
}

/// Make the app. `show` leads the person to the form, and `pasted` has each address that they paste. Returns the app's short
/// name, or None when no app came in `time`. A fault of `show` ends it: nobody saw the form. `tell` gets each fault meanwhile: the person can try again.
pub fn make(
    wanted: &Wanted,
    api: &Api,
    time: Duration,
    pasted: &Receiver<String>,
    show: impl FnOnce(&Addresses) -> Result<()>,
    mut tell: impl FnMut(&str),
) -> Result<Option<String>> {
    let end = Instant::now() + time;
    let no_page = |error| Fault::new(format!("this computer opens no page for the answer of GitHub: {error}"));
    let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(no_page)?;
    door.set_nonblocking(true).map_err(no_page)?;
    let host = door.local_addr().map_err(no_page)?;
    let (secret_path, state) = (secret()?, secret()?);
    let form = form(wanted, &manifest(wanted, &format!("http://{host}/made")), &state);
    let (answers, came) = channel();
    let page = Page { host: host.to_string(), secret_path, form, answers };
    let over = AtomicBool::new(false);
    thread::scope(|scope| {
        // Both end the page also when `show` or `tell` panics: it closes, and no answer waits for this loop.
        let (_over, came) = (Over(&over), came);
        scope.spawn(|| page.serve(door, &over));
        show(&Addresses {
            here: format!("http://{host}/{}", page.secret_path),
            elsewhere: format!("data:text/html;base64,{}", base64(page.form.as_bytes())),
        })?;
        let mut shown = String::new();
        // This loop alone uses a code, so two answers at one moment use it once.
        while Instant::now() < end {
            let typed = pasted.try_recv().ok().filter(|line| !line.trim().is_empty());
            let (address, browser) = match typed {
                Some(line) => (line.trim().to_string(), None),
                None => match came.recv_timeout(PAUSE) {
                    Ok(Answer { address, reply }) => (address, Some(reply)),
                    Err(_) => continue,
                },
            };
            let done = key_for(wanted, api, &address, &state).map_err(|fault| fault.to_string());
            if let Some(browser) = browser {
                let _ = browser.send(done.clone()); // it can be gone
            }
            match done {
                Ok(app) => {
                    came.try_iter().for_each(|late| drop(late.reply.send(Ok(app.clone()))));
                    return Ok(Some(app));
                }
                Err(fault) if fault != shown => {
                    tell(&fault);
                    shown = fault;
                }
                Err(_) => {}
            }
        }
        Ok(None)
    })
}

struct Over<'a>(&'a AtomicBool);

impl Drop for Over<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// An address to which GitHub led the browser, and the way back to that browser.
struct Answer {
    address: String,
    reply: Sender<Result<String, String>>,
}

/// The page on this computer.
struct Page {
    host: String,
    /// The path of the form. The form holds `state`, so no other program and no other user here may read it.
    secret_path: String,
    form: String,
    answers: Sender<Answer>,
}

impl Page {
    fn serve(&self, door: TcpListener, over: &AtomicBool) {
        let busy = AtomicUsize::new(0);
        thread::scope(|scope| {
            while !over.load(Ordering::Relaxed) {
                match door.accept() {
                    Ok((stream, _)) if busy.load(Ordering::Relaxed) < REQUESTS => {
                        busy.fetch_add(1, Ordering::Relaxed);
                        scope.spawn(|| {
                            // A browser that went away needs no answer.
                            let _ = self.answer(stream);
                            busy.fetch_sub(1, Ordering::Relaxed);
                        });
                    }
                    Ok(_) => {}
                    Err(_) => thread::sleep(PAUSE),
                }
            }
            drop(door);
        });
    }

    fn answer(&self, mut stream: TcpStream) -> std::io::Result<()> {
        stream.set_nonblocking(false)?;
        stream.set_write_timeout(Some(REQUEST_TIME))?;
        let asked = request(&mut stream)?;
        let (code, more, body) = match self.reply(&asked) {
            Reply::Form => ("200 OK", String::new(), self.form.clone()),
            Reply::ToInstall(app) => ("302 Found", format!("Location: {}\r\n", install_page(&app)), String::new()),
            Reply::No(why) => ("400 Bad Request", String::new(), why),
        };
        write!(
            stream,
            "HTTP/1.1 {code}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
             Referrer-Policy: no-referrer\r\nConnection: close\r\n{more}\r\n{body}",
            body.len()
        )
    }

    fn reply(&self, asked: &str) -> Reply {
        let mut lines = asked.split("\r\n");
        let mut first = lines.next().unwrap_or_default().split(' ');
        let (method, address) = (first.next().unwrap_or_default(), first.next().unwrap_or_default());
        let mut hosts = lines.filter_map(|line| line.split_once(':')).filter(|(name, _)| name.eq_ignore_ascii_case("host"));
        // A page of the web can point its own name at this computer. The browser then names that one.
        if !hosts.next().is_some_and(|(_, host)| host.trim() == self.host) || hosts.next().is_some() || method != "GET" {
            return Reply::No("Not here.".into());
        }
        let path = address.split('?').next().unwrap_or_default().trim_start_matches('/');
        if same(path, &self.secret_path) {
            return Reply::Form;
        }
        if path != "made" {
            return Reply::No("Not here.".into());
        }
        let (reply, said) = channel();
        let _ = self.answers.send(Answer { address: address.into(), reply });
        let done = said.recv().unwrap_or_else(|_| Err("The program does not wait any more".into()));
        done.map_or_else(|fault| Reply::No(format!("This did not work. {}. Look at the terminal.", escaped(&fault))), Reply::ToInstall)
    }
}

/// The code in the address to which GitHub led the browser becomes the app's key. Returns the app's short name. No fault names
/// the code: who has it gets the key.
fn key_for(wanted: &Wanted, api: &Api, address: &str, state: &str) -> Result<String> {
    #[derive(Deserialize)]
    struct Owner {
        login: String,
    }
    #[derive(Deserialize)]
    struct Made {
        owner: Owner,
        slug: String,
        client_id: String,
        pem: String,
    }
    let query = address.split_once('?').map_or("", |(_, query)| query).split('#').next().unwrap_or_default();
    let given =
        |name: &str| query.split('&').filter_map(|pair| pair.split_once('=')).find(|(key, _)| *key == name).map_or("", |found| found.1);
    let code = given("code");
    if !(1..=200).contains(&code.len()) || !is_short_name(code) || !same(given("state"), state) {
        return fail("That is not the address that GitHub gave for this app");
    }
    let (status, said) = api.answer(Method::POST, &format!("/app-manifests/{code}/conversions"), "", Some(&json!({})))?;
    if !status.is_success() {
        return fail(format!("GitHub did not give the key: it answered {}", status.as_u16()));
    }
    let Ok(made) = serde_json::from_value::<Made>(said) else {
        return fail("GitHub did not give the key: its answer has a form that pulsar does not know");
    };
    let Wanted { computer, repo, url, owner, .. } = wanted;
    // Who made it holds its key too.
    if !made.owner.login.eq_ignore_ascii_case(owner) {
        return fail(format!("That app belongs to {}, not to {owner}. Its key was not kept", plain_line(&made.owner.login)));
    }
    if !is_short_name(&made.slug) {
        return fail("GitHub did not say the name of the app");
    }
    keep(computer, repo, url, &made.client_id, &made.pem)?;
    Ok(made.slug)
}

fn is_short_name(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|sign| sign.is_ascii_alphanumeric() || b"_-".contains(&sign))
}

enum Reply {
    Form,
    ToInstall(String),
    No(String),
}

/// The head of a request. The time counts for the whole of it, so one that sends a byte now and then ends too.
fn request(stream: &mut TcpStream) -> std::io::Result<String> {
    let (end, mut held, mut part) = (Instant::now() + REQUEST_TIME, Vec::new(), [0; 2048]);
    while !held.windows(4).any(|four| four == b"\r\n\r\n") {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() || held.len() > REQUEST_BYTES {
            return Err(ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(left))?;
        match stream.read(&mut part)? {
            0 => return Err(ErrorKind::UnexpectedEof.into()),
            read => held.extend_from_slice(&part[..read]),
        }
    }
    Ok(String::from_utf8_lossy(&held).split("\r\n\r\n").next().unwrap_or_default().to_string())
}

/// Keep the app's client ID and its key, in two files that only this person reads. What is no such thing is not written.
pub fn keep(computer: &Computer, repo: &str, url: &str, client: &str, pem: &str) -> Result<()> {
    if client.is_empty() || !client.bytes().all(|sign| sign.is_ascii_alphanumeric() || sign == b'.') {
        return fail("a Client ID is letters and digits, such as Iv23li...; nothing was written");
    }
    if key_in(pem).is_none() {
        return fail("that is not a private key of an app (a .pem file from the app's page); nothing was written");
    }
    routines::take_name(computer, repo, url)?;
    let [about, key] = files_of(computer, repo);
    files::write_private(&about, &format!("CLIENT_ID={client}\n"))?;
    files::write_private(&key, pem)?;
    files::remove(&computer.state.join("app").join(format!("{repo}.json"))) // what GitHub said of the app before
}

/// Whether the app is installed on the repository.
pub fn installed(app: &App, api: &Api, owner: &str, name: &str) -> Result<bool> {
    let path = format!("/repos/{owner}/{name}/installation");
    match api.answer(Method::GET, &path, &app.proof()?, None)?.0.as_u16() {
        200 => Ok(true),
        404 => Ok(false),
        other => fail(format!("GitHub answered {other} to GET {path}")),
    }
}

/// Wait until the person installed it. An answer that does not come is asked for again, and is a fault only at the end.
pub fn wait_installed(app: &App, api: &Api, owner: &str, name: &str, time: Duration) -> Result<bool> {
    let end = Instant::now() + time;
    loop {
        let found = installed(app, api, owner, name);
        if found == Ok(true) || Instant::now() >= end {
            return found;
        }
        thread::sleep(Duration::from_secs(3).min(time / 20));
    }
}

/// What the app is: private to the account, with no webhook.
fn manifest(wanted: &Wanted, back: &str) -> Value {
    let Wanted { owner, name, .. } = wanted;
    let home = format!("{GITHUB}/{owner}/{name}");
    let called: String = slug(&format!("pulsar-{owner}-{name}")).chars().take(NAME_LENGTH).collect();
    json!({
        "name": called.trim_end_matches('-'),
        "url": home,
        "description": format!("pulsar agents for {owner}/{name}"),
        "public": false,
        "redirect_url": back,
        "hook_attributes": {"url": home, "active": false},
        "default_events": [],
        "default_permissions": permissions(),
    })
}

/// A page that sends the manifest to GitHub as soon as it opens.
fn form(wanted: &Wanted, manifest: &Value, state: &str) -> String {
    let of = if wanted.organization { format!("organizations/{}/", wanted.owner) } else { String::new() };
    format!(
        "<!DOCTYPE html><meta charset=\"utf-8\"><title>Pulsar</title><body onload=\"document.forms[0].submit()\">\
         <form method=\"post\" action=\"{GITHUB}/{of}settings/apps/new?state={state}\">\
         <input type=\"hidden\" name=\"manifest\" value=\"{}\"><button>Go to GitHub</button></form>",
        escaped(&manifest.to_string())
    )
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#x27;")
}

fn secret() -> Result<String> {
    let mut bytes = [0; 24];
    SystemRandom::new().fill(&mut bytes).map_err(|_| Fault::new("this computer gives no random number"))?;
    Ok(base64url(&bytes))
}

/// Whether two texts are the same. How long it takes says nothing about where they differ.
fn same(given: &str, secret: &str) -> bool {
    digest(&SHA256, given.as_bytes()).as_ref() == digest(&SHA256, secret.as_bytes()).as_ref()
}

/// Base64 as a `data:` address has it.
fn base64(bytes: &[u8]) -> String {
    let short = base64url(bytes).replace('-', "+").replace('_', "/");
    let missing = (4 - short.len() % 4) % 4;
    short + &"=".repeat(missing)
}
