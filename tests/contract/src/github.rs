//! A stand-in for GitHub's API, on a port of this computer.
//!
//! It knows one repository, `acme/demo`, its owner `acme`, and one app. A token has the permissions that it was made
//! with, and a call beyond them is refused with 403, as GitHub does. A case sets any other answer with
//! [`GitHub::answer`], and reads each request with [`GitHub::requests`].
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::kept::Kept;
use crate::page::Hosted;

/// The login of the owner, whose own `gh` this computer has.
pub const OWNER: &str = "gho_owner";
pub const REPOSITORY: &str = "acme/demo";
pub const APP: &str = "pulsar-acme-demo";
pub const CLIENT_ID: &str = "Iv23contract";
/// A commit that is not there: a program asks with it whether it may write.
const NO_COMMIT: &str = "0000000000000000000000000000000000000000";

/// One request, as it came.
#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    /// Without the query, such as `/repos/acme/demo/pulls`.
    pub path: String,
    pub query: String,
    /// `owner`, `app` (a JWT that the app's key signed), `session` or `runner` (a token of the app that may not, or
    /// may, write code), `phone` (a token that the person made for the control page), `nobody`, or `unknown`.
    pub who: &'static str,
    pub token: String,
    pub body: Value,
    /// The status that it got.
    pub status: u16,
}

#[derive(Default)]
struct State {
    /// `<METHOD> <path>`, with or without its query, to what a case wants as the answer.
    answers: HashMap<String, (u16, Value)>,
    requests: Vec<Request>,
    /// Token to its permissions.
    tokens: BTreeMap<String, Value>,
    /// Commit to the statuses that were posted on it, the newest first.
    statuses: HashMap<String, Vec<Value>>,
    made: usize,
    /// Whether GitHub gives the sessions of the role `challenge` a token that writes code.
    loose: bool,
    kept: Option<Kept>,
    /// The state repository of the control page.
    page: Hosted,
}

pub struct GitHub {
    address: SocketAddr,
    state: Arc<Mutex<State>>,
    over: Arc<AtomicBool>,
}

/// The app's key: the private one as a file has it, and the public one as `ring` reads it. Each run of the tests
/// makes its own, so no key is in the repository.
pub fn key() -> &'static (String, Vec<u8>) {
    static KEY: OnceLock<(String, Vec<u8>)> = OnceLock::new();
    KEY.get_or_init(|| {
        let private = openssl(&["genrsa", "2048"], b"");
        let public = openssl(&["rsa", "-RSAPublicKey_out", "-outform", "DER"], &private);
        (String::from_utf8(private).expect("a key in PEM"), public)
    })
}

fn openssl(args: &[&str], input: &[u8]) -> Vec<u8> {
    let mut child = Command::new("openssl")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("openssl is on the PATH");
    child.stdin.take().expect("a pipe").write_all(input).expect("openssl reads the key");
    let done = child.wait_with_output().expect("openssl ends");
    assert!(done.status.success() && !done.stdout.is_empty(), "openssl {args:?} failed");
    done.stdout
}

impl GitHub {
    pub fn start() -> GitHub {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port of this computer");
        let github = GitHub { address: listener.local_addr().expect("its address"), state: Arc::default(), over: Arc::default() };
        let (state, over) = (github.state.clone(), github.over.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if over.load(Ordering::Relaxed) {
                    return;
                }
                let state = state.clone();
                std::thread::spawn(move || stream.map(|stream| serve(stream, &state)));
            }
        });
        github
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.state)
    }

    /// From now on, `call` gets this answer: `"GET /repos/acme/demo/pulls"`, or the same with one exact query. A
    /// list is one page long, but for an `activity`, which has a cursor. What a token may not write stays refused.
    pub fn answer(&self, call: &str, status: u16, body: Value) {
        self.state().answers.insert(call.to_string(), (status, body));
    }

    /// Take back what [`GitHub::answer`] set for `call`.
    pub fn answer_as_before(&self, call: &str) {
        self.state().answers.remove(call);
    }

    /// From now on the repository keeps what is written to it: its lists, its policies, the protection of its branches.
    pub fn keep(&self) {
        self.state().kept = Some(Kept::default());
    }

    /// Look at what the repository keeps, or change it.
    pub fn kept<T>(&self, look: impl FnOnce(&mut Kept) -> T) -> T {
        look(self.state().kept.as_mut().expect("GitHub::keep comes first"))
    }

    /// Every request so far.
    pub fn requests(&self) -> Vec<Request> {
        self.state().requests.clone()
    }

    /// Change what GitHub has of the control page.
    pub fn hosted(&self, change: impl FnOnce(&mut Hosted)) {
        change(&mut self.state().page);
    }

    /// From now on, a token for the role `challenge` writes code, which nobody asked for. It alone may not write issues, so
    /// GitHub can tell it from the tokens of the other roles.
    pub fn lets_a_challenge_write_code(&self) {
        self.state().loose = true;
    }

    /// The permissions of each token of the app that still opens something: made, and not given back.
    pub fn open_tokens(&self) -> Vec<Value> {
        self.state().tokens.values().cloned().collect()
    }

    /// A token of the app with these permissions, as if a program had asked for it.
    pub fn token(&self, permissions: Value) -> String {
        self.state().new_token(permissions)
    }
}

impl Drop for GitHub {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.address); // it wakes the listener, which then ends
    }
}

/// A case that failed while it held the lock spoils no other answer.
fn locked(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn serve(stream: TcpStream, state: &Mutex<State>) -> Option<()> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split_whitespace();
    let (method, target) = (words.next()?.to_string(), words.next()?.to_string());
    let (mut token, mut length) = (String::new(), 0);
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let Some((name, value)) = header.trim_end().split_once(':') else { break };
        match name.to_ascii_lowercase().as_str() {
            "authorization" => token = value.trim().trim_start_matches("Bearer ").trim_start_matches("token ").to_string(),
            "content-length" => length = value.trim().parse().ok()?,
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let mut request = Request {
        method,
        path: path.to_string(),
        query: query.to_string(),
        who: "nobody",
        token,
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        status: 0,
    };
    let (status, answer) = {
        let mut state = locked(state);
        request.who = state.who(&request.token);
        let (status, answer) = state.reply(&request);
        request.status = status;
        state.requests.push(request);
        (status, answer)
    };
    let (answer, link) = if is_activity(path) { by_cursor(answer, path, query) } else { (answer, String::new()) };
    let text = if status == 204 { String::new() } else { answer.to_string() };
    let head = format!(
        "HTTP/1.1 {status} x\r\nContent-Type: application/json\r\n{link}Content-Length: {}\r\nConnection: close\r\n\r\n",
        text.len()
    );
    reader.into_inner().write_all((head + &text).as_bytes()).ok()
}

fn refused(status: u16, message: &str) -> (u16, Value) {
    (status, json!({ "message": message }))
}

/// The permission that a write needs, by GitHub's rules. `administration` is one that no app of pulsar has.
fn needs(rest: &str) -> &'static str {
    let mut parts = rest.trim_start_matches('/').split('/');
    match (parts.next().unwrap_or(""), parts.nth(1).unwrap_or("")) {
        ("git" | "contents" | "merges" | "releases", _) | ("pulls", "merge") => "contents",
        ("pulls", _) => "pull_requests",
        ("statuses", _) => "statuses",
        ("check-runs", _) => "checks",
        ("issues" | "labels" | "milestones", _) => "issues",
        _ => "administration",
    }
}

impl State {
    fn new_token(&mut self, permissions: Value) -> String {
        self.made += 1;
        let token = format!("ghs_{}", self.made);
        self.tokens.insert(token.clone(), permissions);
        token
    }

    fn who(&self, token: &str) -> &'static str {
        match self.tokens.get(token) {
            Some(may) if may["contents"] == "write" => "runner",
            Some(_) => "session",
            None if token.is_empty() => "nobody",
            None if token == OWNER => "owner",
            None if self.page.phones.iter().any(|phone| phone.token == token) => "phone",
            None if signed(token) => "app",
            None => "unknown",
        }
    }

    fn reply(&mut self, request: &Request) -> (u16, Value) {
        let (method, path) = (request.method.as_str(), request.path.as_str());
        let write = method != "GET";
        if let Some(answer) = self.page.reply(request) {
            return answer;
        }
        let rest = path.strip_prefix("/repos/").and_then(|path| path.strip_prefix(REPOSITORY));
        match request.who {
            "unknown" => return refused(401, "Bad credentials"),
            "app" if !path.starts_with("/app") && !path.ends_with("/installation") => {
                return refused(401, "A JSON web token opens this app only");
            }
            // The code of a new app is its own proof, as at GitHub: only a case that wants one answers it.
            "nobody" if (write && !path.starts_with("/app-manifests/")) || rest.is_some() => {
                return refused(401, "Requires authentication");
            }
            "session" | "runner" if path == "/user" => return refused(403, "Resource not accessible by integration"),
            "session" | "runner" if write => {
                let may = &self.tokens[&request.token];
                let mutation = request.body["query"].as_str().is_some_and(|query| query.trim_start().starts_with("mutation"));
                if mutation || rest.is_some_and(|rest| may[needs(rest)] != "write") {
                    return refused(403, "Resource not accessible by integration");
                }
            }
            _ => {}
        }
        let page = value_in(&request.query, "page").filter(|_| !is_activity(path)).and_then(|page| page.parse().ok()).unwrap_or(1);
        let whole = format!("{method} {path}?{}", request.query);
        if let Some((status, answer)) = self.answers.get(&whole).or_else(|| self.answers.get(&format!("{method} {path}"))) {
            return (*status, one_page(answer, page, value_in(&request.query, "state")));
        }
        let kept = self.kept.as_mut().zip(rest).and_then(|(kept, rest)| kept.reply(request, rest));
        if let Some((status, answer)) = kept {
            return (status, one_page(&answer, page, value_in(&request.query, "state")));
        }
        match (method, path) {
            ("GET", "/user") => (200, owner()),
            ("GET", "/app") if request.who == "app" => {
                (200, json!({"id": 6001, "slug": APP, "permissions": {"contents": "write", "statuses": "write"}}))
            }
            ("POST", "/app/installations/7/access_tokens") if request.who == "app" => {
                let ours = request.body["repositories"].as_array().is_none_or(|names| names.iter().all(|name| name == "demo"));
                if !ours {
                    return refused(
                        422,
                        "There is at least one repository that does not exist or is not accessible to the parent installation.",
                    );
                }
                let mut permissions = request.body["permissions"].clone();
                if self.loose && permissions["issues"] == "read" {
                    permissions["contents"] = json!("write");
                }
                let token = self.new_token(permissions);
                (201, json!({"token": token, "expires_at": "2099-01-01T00:00:00Z"}))
            }
            ("DELETE", "/installation/token") => {
                self.tokens.remove(&request.token);
                (204, Value::Null)
            }
            ("POST", "/graphql") => {
                let ids = request.body["variables"]["ids"].as_array().cloned().unwrap_or_default();
                (200, json!({"data": {"nodes": ids.iter().map(untouched).collect::<Vec<_>>()}}))
            }
            ("GET", _) if path.starts_with("/users/") && path.trim_start_matches("/users/").starts_with(APP) => (200, bot()),
            _ => rest.map_or_else(|| refused(404, "Not Found"), |rest| self.repository(request, rest)),
        }
    }

    /// The repository itself: an empty one, on which nobody worked yet. It keeps the statuses that are posted.
    fn repository(&mut self, request: &Request, rest: &str) -> (u16, Value) {
        let last = rest.rsplit('/').next().unwrap_or("");
        match request.method.as_str() {
            "GET" => match last {
                "" => (
                    200,
                    json!({"id": 10, "name": "demo", "full_name": REPOSITORY, "private": false, "owner": owner(), "default_branch": "main"}),
                ),
                "installation" if request.who == "app" => (200, json!({"id": 7, "app_slug": APP, "repository_selection": "selected"})),
                "workflow" => (200, json!({"default_workflow_permissions": "read", "can_approve_pull_request_reviews": false})),
                "status" => (200, json!({"state": "pending", "statuses": self.posted(rest)})),
                "statuses" => (200, json!(self.posted(rest))),
                "check-runs" => (200, json!({"total_count": 0, "check_runs": []})),
                "activity" | "labels" | "milestones" | "issues" | "pulls" | "comments" | "reviews" => (200, json!([])),
                _ => refused(404, "Not Found"),
            },
            "PUT" if last == "merge" => {
                let pull = self.answers.get(&format!("GET /repos/{REPOSITORY}{}", rest.trim_end_matches("/merge")));
                match pull {
                    None => refused(404, "Not Found"),
                    Some((_, pull)) if pull["head"]["sha"] == request.body["sha"] => (200, json!({"merged": true})),
                    Some(_) => refused(409, "Head branch was modified. Review and try the merge again."),
                }
            }
            _ if rest.ends_with(NO_COMMIT) || request.body["sha"] == NO_COMMIT => refused(422, "No commit found for SHA"),
            "DELETE" => (204, Value::Null),
            "POST" if rest.starts_with("/statuses/") => {
                let mut status = request.body.clone();
                status["creator"] = if request.who == "owner" { owner() } else { bot() };
                self.statuses.entry(last.to_string()).or_default().insert(0, status.clone());
                (201, status)
            }
            "POST" => (201, json!({"id": 1, "number": 1, "html_url": format!("https://github.com/{REPOSITORY}{rest}")})),
            _ => (200, json!({})),
        }
    }

    /// The statuses of the commit in `/commits/<sha>/status` or `/commits/<sha>/statuses`.
    fn posted(&self, rest: &str) -> Vec<Value> {
        rest.split('/').nth(2).and_then(|sha| self.statuses.get(sha)).cloned().unwrap_or_default()
    }
}

/// The owner of the repository, as GitHub names a person.
pub fn owner() -> Value {
    json!({"login": "acme", "id": 1, "type": "User"})
}

/// The agents' app, as GitHub names who wrote something.
pub fn bot() -> Value {
    json!({"login": format!("{APP}[bot]"), "id": 4242, "type": "Bot"})
}

/// Somebody whom nobody trusts.
pub fn stranger() -> Value {
    json!({"login": "mallory", "id": 66, "type": "User"})
}

/// What GraphQL says of an issue or a comment that nobody changed after its author.
fn untouched(id: &Value) -> Value {
    json!({"id": id, "lastEditedAt": null, "editor": null, "userContentEdits": {"totalCount": 0, "nodes": []},
           "timelineItems": {"totalCount": 0, "filteredCount": 0, "nodes": []}})
}

fn value_in<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split('&').find_map(|part| part.strip_prefix(name)?.strip_prefix('='))
}

/// GitHub's record of who changed a branch. It takes no notice of `page` there.
fn is_activity(path: &str) -> bool {
    path.starts_with("/repos/") && path.ends_with("/activity")
}

/// The part of a list that the cursor in the query asks for, and the header with the cursor of the next part.
fn by_cursor(answer: Value, path: &str, query: &str) -> (Value, String) {
    let Value::Array(all) = answer else { return (answer, String::new()) };
    let size = value_in(query, "per_page").and_then(|size| size.parse().ok()).unwrap_or(30);
    let start: usize = value_in(query, "after").and_then(|cursor| cursor.strip_prefix('Y')?.parse().ok()).unwrap_or(0);
    let link = format!("Link: <https://github.example{path}?per_page={size}&after=Y{}>; rel=\"next\"\r\n", start + size);
    let link = if all.len() > start + size { link } else { String::new() };
    (all.into_iter().skip(start).take(size).collect(), link)
}

/// A list as GitHub gives it: only what has the state that was asked for, and nothing after the first page.
fn one_page(answer: &Value, page: usize, state: Option<&str>) -> Value {
    let Value::Array(all) = answer else { return answer.clone() };
    let asked = |one: &&Value| state.is_none_or(|state| state == "all" || one["state"].as_str().is_none_or(|is| is == state));
    all.iter().filter(asked).filter(|_| page == 1).cloned().collect()
}

/// Whether a token is a JWT as GitHub takes it: RS256, signed with the app's key, from its client ID, and ten minutes
/// long at most.
fn signed(token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    let [head, claims, signature] = parts[..] else { return false };
    let read = |part: &str| serde_json::from_slice::<Value>(&unbase64(part)?).ok();
    let (Some(about), Some(said), Some(signature)) = (read(head), read(claims), unbase64(signature)) else { return false };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |past| past.as_secs());
    let (Some(from), Some(to)) = (said["iat"].as_u64(), said["exp"].as_u64()) else { return false };
    let public = ring::signature::UnparsedPublicKey::new(&ring::signature::RSA_PKCS1_2048_8192_SHA256, &key().1);
    about["alg"] == "RS256"
        && said["iss"] == CLIENT_ID
        && (from..=to).contains(&now)
        && to - from <= 600
        && public.verify(format!("{head}.{claims}").as_bytes(), &signature).is_ok()
}

/// The bytes of base64 in the form that a URL can hold, without `=` at its end.
fn unbase64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut held, mut bits) = (Vec::new(), 0u32, 0);
    for sign in text.bytes() {
        let six = match sign {
            b'A'..=b'Z' => sign - b'A',
            b'a'..=b'z' => sign - b'a' + 26,
            b'0'..=b'9' => sign - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        held = held << 6 | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    Some(out)
}
