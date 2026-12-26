//! The control page as a case plays it: its private state repository, the requests that somebody pushes there, and the
//! token of a phone.
//!
//! ```text
//! state.git/              the state repository on GitHub, `acme/pulsar-state`
//! config/page.json        what `pulsar page` leaves when the page is set up
//! config/page.key         and the secret that seals what the computers write. An older pulsar reads no such file
//! state-<name>/           PULSAR_HOME of another computer of the same person
//! ```
use std::cell::Cell;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use ring::{hkdf, hmac};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use serde_json::{Value, json};

use crate::github::{OWNER, REPOSITORY, Request, bot, owner};
use crate::world::{LIMIT, Running};
use crate::{Ran, World, json_file, program};

pub const STATE_REPOSITORY: &str = "acme/pulsar-state";
/// The person's secret of the page, as `page.key` holds it: the 16 bytes of `SECRET_BYTES` as letters, with their check.
pub const SECRET: &str = "82SM6ETN8NV5GG3TE7K88T57ESMYHP";
const SECRET_BYTES: &[u8; 16] = b"0123456789abcdef";

// --- the seal ------------------------------------------------------------------

/// What the page reads in the `state.json` of the folder `place`: AES-256-GCM, with a key that HKDF makes from the secret.
/// The file begins with `PSL1` and the nonce, and is bound to its kind and its folder. A plain one, of an older pulsar,
/// is read as it is.
pub fn opened(place: &str, file: &[u8]) -> Vec<u8> {
    let Some(sealed) = file.strip_prefix(b"PSL1") else { return file.to_vec() };
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key_for("pulsar page state 1")).expect("a key of AES-256"));
    let (nonce, body) = sealed.split_at(12);
    let mut body = body.to_vec();
    let nonce = Nonce::try_assume_unique_for_key(nonce).expect("a nonce");
    let to = format!("pulsar state\n{place}\n");
    let length = key.open_in_place(nonce, Aad::from(to.as_bytes()), &mut body).expect("the secret of the page opens the state").len();
    body.truncate(length);
    body
}

/// A request as the page sends it: sealed like a state, with a key of its own, and bound to the folder of the computer and
/// to the id of the request.
fn seal_request(place: &str, id: &str, text: &[u8]) -> Vec<u8> {
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key_for("pulsar page requests 1")).expect("a key of AES-256"));
    let mut nonce = [0; 12];
    SystemRandom::new().fill(&mut nonce).expect("random numbers");
    let mut body = text.to_vec();
    let to = format!("pulsar request\n{place}\n{id}");
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(to.as_bytes()), &mut body).expect("it is small");
    [&b"PSL1"[..], &nonce, &body].concat()
}

fn key_for(use_of_it: &str) -> [u8; 32] {
    let mut key = [0; 32];
    let root = hkdf::Salt::new(hkdf::HKDF_SHA256, &[]).extract(SECRET_BYTES);
    let info = [use_of_it.as_bytes()];
    root.expand(&info, hkdf::HKDF_SHA256.hmac_algorithm()).and_then(|okm| okm.fill(&mut key)).expect("a key");
    key
}

// --- GitHub's part ------------------------------------------------------------

/// The state repository on GitHub, and the tokens that the person makes for a phone.
#[derive(Default)]
pub struct Hosted {
    /// The bare repository. Without one, GitHub knows no state repository until somebody makes it.
    pub folder: PathBuf,
    /// What GitHub says of it.
    pub about: Option<Value>,
    /// Who pushed which commit, the newest first.
    pub pushes: Vec<Value>,
    /// The repositories about which GitHub gives no answer now, such as `acme/demo`.
    pub silent: Vec<&'static str>,
    /// Whether the agents' app is installed on the state repository too.
    pub open_to_the_app: bool,
    pub phones: Vec<Phone>,
}

/// A fine-grained token of the person. It reads and writes the contents of the state repository.
#[derive(Clone, Default)]
pub struct Phone {
    pub token: String,
    /// Other repositories that it opens.
    pub also: Vec<Value>,
    /// Paths that one more permission opens.
    pub more: Vec<String>,
}

impl Hosted {
    /// The answer to a call that is about the page, None for any other.
    pub fn reply(&mut self, request: &Request) -> Option<(u16, Value)> {
        let (method, path) = (request.method.as_str(), request.path.as_str());
        let no = |status: u16| Some((status, json!({"message": "Not here"})));
        if request.who == "phone" {
            return Some(self.phone_asks(request));
        }
        if self.silent.iter().any(|name| path.starts_with(&format!("/repos/{name}"))) {
            return no(502);
        }
        if (method, path, request.who) == ("POST", "/user/repos", "owner") {
            self.about = Some(json!({"id": 20, "full_name": STATE_REPOSITORY, "private": request.body["private"]}));
            return Some((201, self.about.clone()?));
        }
        let rest = path.strip_prefix("/repos/")?.strip_prefix(STATE_REPOSITORY)?;
        if request.who != "owner" && !self.open_to_the_app {
            return no(404); // a token of the app opens the project alone
        }
        let Some(about) = &self.about else { return no(404) };
        match (method, rest) {
            ("GET", "") => Some((200, about.clone())),
            ("GET", "/git/ref/heads/main") => match std::fs::read_to_string(self.folder.join("refs/heads/main")) {
                Ok(sha) => Some((200, json!({"object": {"sha": sha.trim()}}))),
                Err(_) => no(409),
            },
            ("GET", "/activity") => Some((200, json!(self.pushes))),
            _ => no(404),
        }
    }

    fn phone_asks(&self, request: &Request) -> (u16, Value) {
        let (method, path) = (request.method.as_str(), request.path.as_str());
        let phone = self.phones.iter().find(|phone| phone.token == request.token).expect("the token was known");
        let home = format!("/repos/{STATE_REPOSITORY}");
        match (method, path.strip_prefix(&home)) {
            _ if phone.more.iter().any(|open| open == path) => (if method == "GET" { 200 } else { 422 }, json!([])),
            ("GET", None) if path == "/user" => (200, json!({"login": "acme", "id": 1, "type": "User"})),
            ("GET", None) if path == "/user/repos" => {
                let mut all = vec![
                    json!({"full_name": STATE_REPOSITORY, "private": true, "owner": {"login": "acme"}}),
                    json!({"full_name": REPOSITORY, "private": false, "owner": {"login": "acme"}}),
                ];
                all.extend(phone.also.clone());
                (200, json!(all))
            }
            ("GET", Some("")) => (200, json!({"id": 20, "full_name": STATE_REPOSITORY, "private": true})),
            ("GET", Some("/git/ref/heads/main")) => (200, json!({})),
            ("POST", Some("/git/blobs")) => (201, json!({})),
            _ => (403, json!({"message": "Resource not accessible by personal access token"})),
        }
    }
}

// --- one computer with the page -----------------------------------------------

/// A computer of the person that shows `acme/demo` on the page.
pub struct Page<'world> {
    pub world: &'world World,
    /// The name of its folder for PULSAR_HOME.
    home: String,
    /// This computer's own folder in the state repository.
    pub place: String,
    sent: Cell<u64>,
}

/// Who pushes a request, as GitHub names them.
pub fn person(login: &str, id: u32) -> Value {
    json!({"login": login, "id": id, "type": "User"})
}

/// Seconds since 1970 as GitHub writes a time.
pub fn time(at: i64) -> String {
    let (days, rest) = (at.div_euclid(86400), at.rem_euclid(86400));
    // The day of the proleptic Gregorian calendar, counted in eras of 400 years that begin in March.
    let shifted = days + 719_468;
    let (era, day) = (shifted.div_euclid(146_097), shifted.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36524 - day / 146_096) / 365;
    let of_year = day - (365 * year + year / 4 - year / 100);
    let part = (5 * of_year + 2) / 153;
    let month = if part < 10 { part + 3 } else { part - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}Z", of_year - (153 * part + 2) / 5 + 1, rest / 3600, rest / 60 % 60, rest % 60)
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |past| past.as_secs() as i64)
}

/// The time so many hours from now.
pub fn hours(from_now: f64) -> String {
    time(now() + (from_now * 3600.0) as i64)
}

impl World {
    /// GitHub gets an empty private state repository. The program finds it through its address.
    pub fn hosts_state(&self) {
        let bare = self.path("state.git");
        self.git(&["init", "-q", "--bare", "-b", "main", &bare.display().to_string()], "");
        let known = std::fs::read_to_string(self.path("home/.gitconfig")).expect("git's configuration");
        let more = format!("[url \"{}\"]\n\tinsteadOf = https://github.com/{STATE_REPOSITORY}.git\n", bare.display());
        self.write("home/.gitconfig", &(known + &more));
        self.github.hosted(|page| page.folder = bare.clone());
    }

    /// The same, with the page set up on this computer.
    pub fn with_page(&mut self) -> Page<'_> {
        for (name, value) in [("PULSAR_TALK_LOOK", "0.1"), ("PULSAR_PLANNER_QUIET", "0")] {
            self.set(name, value);
        }
        self.hosts_state();
        self.github.hosted(|page| page.about = Some(json!({"id": 20, "full_name": STATE_REPOSITORY, "private": true})));
        self.write("config/page.json", &json!({"state_repo": STATE_REPOSITORY, "repos": ["demo"]}).to_string());
        self.write("config/page.key", &format!("{SECRET}\n"));
        self.team();
        Page::on(self, "state", 'a', "Vega")
    }

    /// The person's team: `nightly` with two agents, `split` with two lines, and two that a request can take away.
    fn team(&self) {
        for (name, can, more) in [("planner", "plan", ""), ("builder", "code", "method: lion\n"), ("runner", "code", "")] {
            let text = format!(
                "---\nname: {name}\ncan: {can}\nmodel: opus\neffort: high\n{more}max_minutes: 5\nmax_tasks: 2\n---\nYou work as {name}.\n"
            );
            self.write(&format!("config/demo/agents/{name}.md"), &text);
        }
        for (name, text) in [
            ("nightly", "agents = [\"planner\", \"builder\"]\nloop = [\"builder\"]\nmax_rounds = 1\nschedule = \"*-*-* 01:00:00\"\n"),
            (
                "split",
                "first = [\"planner\"]\n[branches.main]\nagents = [\"builder\"]\n[branches.fast]\nmark = \"quick\"\nagents = [\"runner\"]\n",
            ),
            ("spare", "agents = [\"builder\"]\nschedule = \"*-*-* 02:00:00\"\n"),
            ("gone", "agents = [\"builder\"]\nschedule = \"*-*-* 03:00:00\"\n"),
        ] {
            self.write(&format!("config/demo/constellations/{name}.toml"), &format!("description = \"Works as {name}.\"\n{text}"));
        }
    }

    /// What is on GitHub: #5 waits for the person with a question, #7 is ready for an agent, two milestones, one merged
    /// pull request of the builder for #4, and one that brings the agents' work into the default branch.
    pub fn with_work(&self) {
        let serve = |path: &str, body: Value| self.github.answer(&format!("GET /repos/{REPOSITORY}{path}"), 200, body);
        let five = issue(5, owner(), "A new file type", &["ready-for-human"]);
        let seven = issue(7, bot(), "A shorter list", &["ready-for-agent"]);
        serve("/issues/5", five.clone());
        serve("/issues/5/labels", five["labels"].clone());
        serve("/issues/7", seven.clone());
        serve("/issues/7/labels", seven["labels"].clone());
        let four = issue(4, owner(), "A short list", &["in-review"]);
        serve("/issues/4", four.clone());
        serve("/issues", json!([five, seven, four]));
        serve("/issues/5/comments", comments(&[(bot(), QUESTION)]));
        let milestone = |number: u64, title: &str| {
            json!({"number": number, "id": number, "title": title, "state": "open", "open_issues": 1, "closed_issues": 2, "due_on": "2099-02-01T12:00:00Z",
                   "description": format!("**Short name:** {title}\n\n**In plain words:** A user can save the list.\n\nMore.\n\n## Done when\n- `app export` writes a file\n"),
                   "html_url": format!("https://github.com/acme/demo/milestone/{number}")})
        };
        let bucket = json!({"number": 1, "id": 1, "title": "Issueless", "state": "open", "description": "", "open_issues": 0, "closed_issues": 0, "due_on": null});
        for one in [milestone(3, "Export the list"), milestone(4, "Read the list"), bucket.clone()] {
            serve(&format!("/milestones/{}", one["number"]), one);
        }
        serve("/milestones", json!([milestone(3, "Export the list"), milestone(4, "Read the list"), bucket]));
        let merged = json!({"state": "closed", "merged_at": hours(-1.0), "title": "feat: the list is short", "body": "Fixes #4: x\n\nFor the person: The list opens in one second.",
                            "merge_commit_sha": "1".repeat(40)});
        let merged = pull(30, bot(), "agents/pulsar/builder/issue-4", "agents/pulsar/main", merged);
        let work = pull(20, owner(), "agents/pulsar/main", "main", json!({}));
        for one in [&merged, &work] {
            serve(&format!("/pulls/{}", one["number"]), one.clone());
        }
        serve("/pulls/20/commits", json!([{"sha": "1".repeat(40)}]));
        serve("/pulls", json!([work, merged]));
        serve("/issues/30/comments", json!([]));
    }
}

/// A question of an agent, as `pulsar ask` leaves it on the issue.
pub const QUESTION: &str = concat!(
    "**planner** · nightly 2026-12-22 01:00 · 2026-12-22 01:10\n\n**May I add a package?**\n\n<!-- pulsar-ask ",
    r#"{"kind": "yes-no", "title": "May I add a package?", "context": ["The export must read a new file type. The parser that is here cannot do it, and three tries with it failed.", "#,
    r#""A package does it in one call. It has the same licence as this project. Until you answer, the task waits and the agents take other work."], "#,
    r#""options": [{"text": "Yes", "effect": "The task goes on with the package."}, {"text": "No", "effect": "I write a small parser."}], "best": 0}"#,
    " -->"
);

impl<'world> Page<'world> {
    /// A computer with its own PULSAR_HOME. `id` is the sign that its id is made of.
    fn on(world: &'world World, home: &str, id: char, name: &str) -> Page<'world> {
        let id = id.to_string().repeat(32);
        world.write(&format!("{home}/page/computer.json"), &json!({"id": id, "name": name}).to_string());
        let page = Page { world, home: home.into(), place: format!("acme.{id}/demo"), sent: Cell::new(0) };
        let synced = page.pulsar(&["sync"]);
        assert_eq!(synced.code, Some(0), "{synced:?}");
        page
    }

    /// Another computer of the same person, with the same page.
    pub fn other_computer(&self) -> Page<'world> {
        self.world.write("state-two/setup/demo.json", r#"{"ready": "2026-12-24"}"#);
        Page::on(self.world, "state-two", 'b', "Rigel")
    }

    /// A place in this computer's PULSAR_HOME.
    pub fn home(&self, name: &str) -> PathBuf {
        self.world.path(&self.home).join(name)
    }

    /// Start the program on this computer, and do not wait.
    pub fn start(&self, args: &[&str]) -> Running {
        let (home, units) = (self.home(""), self.world.path(&format!("units-{}", self.home)));
        let env = [("PULSAR_HOME", home.as_path()), ("PULSAR_UNIT_DIR", units.as_path())];
        self.world.start_with(args, if self.home == "state" { &env[..1] } else { &env }, Stdio::null())
    }

    pub fn pulsar(&self, args: &[&str]) -> Ran {
        self.start(args).end()
    }

    /// One look at the state repository, as the timer starts it each minute.
    pub fn look(&self) {
        let ran = self.pulsar(&["page-look"]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
    }

    /// Write the state now, whatever its age.
    pub fn publish(&self) -> Ran {
        self.pulsar(&["publish", "demo"])
    }

    /// Git in the state repository on GitHub.
    pub fn git(&self, args: &[&str], input: &str) -> String {
        let bare = self.world.path("state.git").display().to_string();
        self.world.git(&[&["-C", &bare], args].concat(), input)
    }

    /// The files that are in the state repository.
    pub fn files(&self) -> Vec<String> {
        if self.git(&["for-each-ref"], "").is_empty() {
            return Vec::new();
        }
        self.git(&["ls-tree", "-r", "--name-only", "main"], "").lines().map(str::to_string).collect()
    }

    /// The state of this computer as the page reads it.
    pub fn state(&self) -> Value {
        self.state_at(&self.place)
    }

    /// The state in the folder `place`, of this computer or another one of the person.
    pub fn state_at(&self, place: &str) -> Value {
        let bare = self.world.path("state.git");
        let mut git = self.world.command(Path::new("git"));
        let shown = git.arg("-C").arg(bare).args(["show", &format!("main:{place}/state.json")]).output().expect("git starts");
        assert!(shown.status.success(), "{}", String::from_utf8_lossy(&shown.stderr));
        serde_json::from_slice(&opened(place, &shown.stdout)).expect("state.json is JSON")
    }

    /// The path of the picture that the state calls `name`. Beside a sealed state it has a name that says nothing: the
    /// HMAC of its name.
    pub fn picture(&self, name: &str) -> String {
        let bare = self.world.path("state.git");
        let mut git = self.world.command(Path::new("git"));
        let state = git.arg("-C").arg(bare).args(["show", &format!("main:{}/state.json", self.place)]).output().expect("git starts");
        let there = if state.stdout.starts_with(b"PSL1") {
            let key = hmac::Key::new(hmac::HMAC_SHA256, &key_for("pulsar page names 1"));
            hmac::sign(&key, name.as_bytes()).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
        } else {
            name.to_string()
        };
        format!("{}/media/{there}", self.place)
    }

    /// `who` pushes one commit with these files. GitHub notes who it was.
    pub fn push(&self, who: &Value, files: &[(String, String)]) {
        let files: Vec<_> = files.iter().map(|(path, text)| (path.clone(), text.clone().into_bytes())).collect();
        self.push_bytes(who, &files);
    }

    /// The same, with files that are no text, such as a sealed request.
    pub fn push_bytes(&self, who: &Value, files: &[(String, Vec<u8>)]) {
        let head =
            "commit refs/heads/main\nmark :1\nauthor acme <acme@example.com> now\ncommitter acme <acme@example.com> now\ndata 1\nx\n";
        let changes: Vec<u8> = files
            .iter()
            .flat_map(|(path, data)| [format!("M 100644 inline {path}\ndata {}\n", data.len()).as_bytes(), data, b"\n"].concat())
            .collect();
        // The computer can replace the branch at the same moment. Git then takes nothing, and the page tries again.
        let sha = (0..50).find_map(|_| {
            let from = if self.world.path("state.git/refs/heads/main").is_file() { "from refs/heads/main^0\n" } else { "" };
            let mut git = self.world.command(Path::new("git"));
            git.arg("-C").arg(self.world.path("state.git")).args(["fast-import", "--quiet", "--date-format=now"]);
            let mut child = git.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("git starts");
            let stream = [format!("{head}{from}").as_bytes(), &changes, b"get-mark :1\n"].concat();
            let _ = child.stdin.take().expect("a pipe").write_all(&stream);
            let done = child.wait_with_output().expect("git ends");
            done.status.success().then(|| String::from_utf8_lossy(&done.stdout).trim().to_string())
        });
        let sha = sha.expect("the push arrives");
        self.world.github.hosted(|page| {
            page.pushes.insert(
                0,
                json!({"ref": "refs/heads/main", "after": sha, "activity_type": "push", "timestamp": time(now()), "actor": who}),
            );
        });
    }

    /// A request of the page with its four fixed keys. Each one is made after the one before it.
    pub fn request(&self, kind: &str, keys: Value) -> Value {
        let number = self.sent.replace(self.sent.get() + 1);
        let mut given = json!({"v": 1, "id": format!("{number:08x}-0000-4000-8000-000000000000"), "made": time(now() - 3600 + number as i64), "do": kind});
        for (key, value) in keys.as_object().expect("the keys of the request") {
            given[key] = value.clone();
        }
        given
    }

    /// The place of a request in the state repository.
    pub fn place_of(&self, id: &str) -> String {
        format!("{}/requests/{id}.json", self.place)
    }

    /// The file of the request `id` for the computer of the folder `place`, as the page of the program under test sends it:
    /// sealed for one that has `pulsar page --new-secret`, plain for an older one, which reads no seal.
    pub fn sealed(&self, place: &str, id: &str, text: &str) -> Vec<u8> {
        static SEALS: OnceLock<bool> = OnceLock::new();
        let seals = *SEALS.get_or_init(|| self.pulsar(&["page", "--help"]).out.contains("--new-secret"));
        if seals { seal_request(place, id, text.as_bytes()) } else { text.as_bytes().to_vec() }
    }

    /// `who` sends this request. The answer is its id.
    pub fn send(&self, who: &Value, request: &Value) -> String {
        let id = request["id"].as_str().expect("its id").to_string();
        let file = self.sealed(&self.place, &id, &request.to_string());
        self.push_bytes(who, &[(self.place_of(&id), file)]);
        id
    }

    /// The owner sends a request from the page.
    pub fn asks(&self, kind: &str, keys: Value) -> String {
        self.send(&owner(), &self.request(kind, keys))
    }

    /// What the page shows of a request: whether it was done, and the sentence about it.
    pub fn result(&self, id: &str) -> Option<(bool, String)> {
        let state = self.state();
        let found = state["results"].as_array()?.iter().find(|row| row["id"] == id)?;
        Some((found["ok"] == true, found["text"].as_str().unwrap_or("").to_string()))
    }

    /// The owner sends a request, the computer looks once, and the request is done.
    pub fn does(&self, kind: &str, keys: Value) {
        let id = self.asks(kind, keys);
        self.look();
        let result = self.result(&id);
        assert!(matches!(result, Some((true, _))), "{kind} was not done: {result:?}");
    }

    /// The owner sends a request, the computer looks once, and the request is refused.
    pub fn refuses(&self, kind: &str, keys: Value) {
        let id = self.asks(kind, keys);
        self.look();
        let result = self.result(&id);
        assert!(matches!(result, Some((false, _))), "{kind} was not refused: {result:?}");
    }

    /// The question that the page shows under this id.
    pub fn question(&self, id: &str) -> Option<Value> {
        self.state()["asks"].as_array()?.iter().find(|ask| ask["id"] == id).cloned()
    }

    /// The texts under `troubles`.
    pub fn troubles(&self) -> Vec<String> {
        let state = self.state();
        let all = state["troubles"].as_array().expect("the troubles");
        all.iter().map(|trouble| trouble["text"].as_str().unwrap_or("").to_string()).collect()
    }
}

// --- a person at a terminal ---------------------------------------------------

/// Start the program at a terminal, and answer as a person does: `steps` are a part of each question and the answer to
/// it, in their order. The answer has all that the terminal showed. A question that never comes fails the case.
pub fn at_terminal(world: &World, args: &[&str], steps: &[(&str, &str)]) -> Ran {
    at_terminal_meanwhile(world, args, steps, || {})
}

/// The same, and something happens while each question stands, before its answer.
pub fn at_terminal_meanwhile(world: &World, args: &[&str], steps: &[(&str, &str)], mut meanwhile: impl FnMut()) -> Ran {
    let ours = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a terminal");
    grantpt(&ours).and_then(|()| unlockpt(&ours)).expect("the terminal opens");
    let name = ptsname(&ours, Vec::new()).expect("its name").into_string().expect("a path");
    let theirs = File::options().read(true).write(true).open(name).expect("the other end of the terminal");
    let give = || Stdio::from(theirs.try_clone().expect("the same terminal"));
    // `setsid` makes it the program's own terminal, so a hidden question never reaches the one around the suite.
    let mut command = world.command(Path::new("setsid"));
    command.arg("--ctty").arg("--wait").arg(program::under_test()).args(args);
    command.env("TERM", "xterm-256color").env("COLUMNS", "160").env("LINES", "80");
    let child = command.stdin(give()).stdout(give()).stderr(give()).spawn().expect("the program starts");
    drop((command, theirs)); // the terminal ends when the program has closed it
    let mut writer = File::from(ours);
    let mut reader = writer.try_clone().expect("the same terminal");
    let (tell, hear) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = [0; 4096];
        while let Ok(count @ 1..) = reader.read(&mut bytes) {
            if tell.send(bytes[..count].to_vec()).is_err() {
                return;
            }
        }
    });
    let (mut said, mut read, mut left) = (Vec::new(), 0, steps.iter());
    let mut step = left.next();
    let empty = || tempfile::tempfile().expect("a file");
    let running = Running { child, said: args.join(" "), out: empty(), err: empty(), heard: None };
    while let Ok(more) = hear.recv_timeout(LIMIT) {
        said.extend(more);
        while let Some((question, answer)) = step {
            let Some(at) = said[read..].windows(question.len()).position(|part| part == question.as_bytes()) else { break };
            read += at + question.len();
            meanwhile();
            writer.write_all(format!("{answer}\n").as_bytes()).expect("the person types");
            step = left.next();
        }
    }
    let out = String::from_utf8_lossy(&said).into_owned();
    assert!(step.is_none(), "it did not ask {step:?}: {out}");
    Ran { out, ..running.end() }
}

// --- GitHub's texts -----------------------------------------------------------

/// An issue that `user` opened.
pub fn issue(number: u64, user: Value, title: &str, labels: &[&str]) -> Value {
    let labels: Vec<Value> = labels.iter().map(|name| json!({ "name": name })).collect();
    json!({"number": number, "node_id": format!("I_{number}"), "title": title, "user": user, "state": "open", "labels": labels, "milestone": null,
           "assignees": [], "body": "The body.", "comments": 1, "created_at": hours(-9.0), "updated_at": hours(-1.0),
           "html_url": format!("https://github.com/acme/demo/issues/{number}")})
}

/// The comments of an issue, each an hour after the one before it.
pub fn comments(written: &[(Value, &str)]) -> Value {
    let one = |(at, (user, body)): (usize, &(Value, &str))| {
        let when = hours(-8.0 + at as f64);
        json!({"id": at, "node_id": format!("C_{at}"), "user": user, "body": body, "created_at": when, "updated_at": when,
               "html_url": format!("https://github.com/acme/demo/issues/5#issuecomment-{at}")})
    };
    written.iter().enumerate().map(one).collect()
}

/// A pull request of the repository itself, from `branch` into `base`.
pub fn pull(number: u64, user: Value, branch: &str, base: &str, more: Value) -> Value {
    let mut pull = json!({"number": number, "node_id": format!("P_{number}"), "title": format!("Pull {number}"), "user": user, "state": "open", "draft": false,
        "labels": [], "html_url": format!("https://github.com/acme/demo/pull/{number}"), "mergeable": true, "changed_files": 9, "commits": 4, "body": "",
        "created_at": hours(-5.0), "updated_at": hours(-1.0), "merged_at": null,
        "head": {"ref": branch, "sha": format!("{number:040x}"), "repo": {"id": 10}}, "base": {"ref": base, "repo": {"id": 10}}});
    for (key, value) in more.as_object().expect("the other keys") {
        pull[key] = value.clone();
    }
    pull
}

// --- the shape of a value -----------------------------------------------------

/// What does not fit in `value`, one line for each. In a shape:
///
/// - `"text"`, `"whole"` (a number without a part), `"number"`, `"yes or no"`, `"time"` (UTC, to the second), `"day"`
///   and `"null"` are kinds of a value, and `"day or empty"` allows "" too
/// - `[shape]` is a list of such values
/// - `{"any of": [shape, ...]}` allows each of them
/// - any other object has exactly these keys. One whose name ends in `?` can be missing.
///
/// `seen` gets the path of each list that had a value, so a case can tell that it looked inside.
pub fn misfits(value: &Value, shape: &Value, path: &str, seen: &mut Vec<String>) -> Vec<String> {
    let pattern = |text: &str| regex::Regex::new(text).expect("a pattern");
    match shape {
        Value::String(kind) => {
            let text = value.as_str();
            let fits = match kind.as_str() {
                "text" => text.is_some(),
                "whole" => value.is_i64(),
                "number" => value.is_number(),
                "yes or no" => value.is_boolean(),
                "null" => value.is_null(),
                "time" => text.is_some_and(|text| pattern(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$").is_match(text)),
                "day or empty" => text.is_some_and(|text| pattern(r"^(\d{4}-\d\d-\d\d)?$").is_match(text)),
                other => panic!("no kind `{other}`"),
            };
            if fits { Vec::new() } else { vec![format!("{path} is no {kind}: {value}")] }
        }
        Value::Array(of) => {
            let Some(all) = value.as_array() else { return vec![format!("{path} is no list: {value}")] };
            if !all.is_empty() {
                seen.push(path.to_string());
            }
            all.iter().flat_map(|one| misfits(one, &of[0], &format!("{path}[]"), seen)).collect()
        }
        Value::Object(keys) if keys.contains_key("any of") => {
            let tries: Vec<(Vec<String>, Vec<String>)> = keys["any of"]
                .as_array()
                .expect("shapes")
                .iter()
                .map(|one| {
                    let mut inside = Vec::new();
                    (misfits(value, one, path, &mut inside), inside)
                })
                .collect();
            // The one that comes closest says what is wrong.
            let (wrong, inside) = tries.into_iter().min_by_key(|(wrong, _)| wrong.len()).expect("one shape or more");
            seen.extend(inside);
            wrong
        }
        Value::Object(keys) => {
            let Some(given) = value.as_object() else { return vec![format!("{path} is no object: {value}")] };
            let mut wrong = Vec::new();
            for (key, shape) in keys {
                let name = key.trim_end_matches('?');
                match given.get(name) {
                    Some(value) => wrong.extend(misfits(value, shape, &format!("{path}.{name}"), seen)),
                    None if key.ends_with('?') => {}
                    None => wrong.push(format!("{path} lacks {name}")),
                }
            }
            let known = |name: &str| keys.contains_key(name) || keys.contains_key(&format!("{name}?"));
            wrong.extend(
                given.keys().filter(|name| !known(name)).map(|name| format!("{path} has a key {name} that the contract does not know")),
            );
            wrong
        }
        other => panic!("no shape: {other}"),
    }
}

/// Every file below the folder of the case that holds `word`. A link is not followed.
pub fn files_with(world: &World, word: &str) -> Vec<PathBuf> {
    let (mut found, mut folders) = (Vec::new(), vec![world.path("")]);
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let (path, Ok(kind)) = (entry.path(), entry.file_type()) else { continue };
            if kind.is_dir() {
                folders.push(path);
            } else if kind.is_file() && std::fs::read(&path).is_ok_and(|data| data.windows(word.len()).any(|part| part == word.as_bytes()))
            {
                found.push(path);
            }
        }
    }
    found
}

/// The writes that reached GitHub's repository of the project with `token`'s kind of login, as `<METHOD> <path>` and the
/// body. One that GitHub refused is none.
pub fn written(world: &World) -> Vec<(String, Value)> {
    let ours = format!("/repos/{REPOSITORY}/");
    let all = world.github.requests().into_iter();
    all.filter(|call| call.method != "GET" && call.path.starts_with(&ours) && call.status < 400)
        .map(|call| (format!("{} /{}", call.method, &call.path[ours.len()..]), call.body))
        .collect()
}

/// Whether the owner's own login is what `call` came with.
pub fn is_owners(call: &Request) -> bool {
    call.token == OWNER
}

/// A file of the runner's state that a case reads, Null when it is not there.
pub fn noted(path: &Path) -> Value {
    if path.is_file() { json_file(path) } else { Value::Null }
}
