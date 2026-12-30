//! What each request does, on a computer in a folder of its own and with a stand-in for `gh`, that of the crate `github`.
//!
//! Programs come from the PATH of a process, so a look is this test program once more, with the variable `CHILD`.
#[path = "../../base/tests/shared/mod.rs"]
mod shared;

use shared::{account, computer, owner, stand_in};
use std::fs::{self, File};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use base::repository::Clone as Cached;
use base::{Computer, Fault, files, sync};
use github::{Gh, Policy};
use guard::trust::Account;
use jiff::{SignedDuration, Timestamp};
use page::secret::{Keys, Secret};
use requests::inbox::{Came, Letter, StateFiles};
use requests::{Desk, Offer, PageLock};
use serde_json::{Value, json};
use talk::Talks;

const URL: &str = "https://github.com/acme/demo.git";
const CHILD: &str = "PULSAR_TEST_REQUESTS";
/// The person's secret of the page, as `page.key` holds it.
const SECRET: &str = "82SM6ETN8NV5GG3TE7K88T57ESMYHP";
const FOLDER: &str = "acme/demo/requests/";
const CONFIG: &str = "version = \"0.3.22\"\n[identity]\ngithub_app = \"pulsar-acme-demo\"\n[sandbox]\nbash_sandbox = true\n\
                      allowed_domains = [\"github.com\"]\ndeny_read = [\"~\"]\nverified = \"2026-12-24\"\n[schedule]\ntimezone = \"Europe/Rome\"\n\
                      [trust]\npeople = [\"bob:2\"]\ncontrol = [\"carol:3\"]\n[budget]\ndaily_usd = 5\n";

fn hours(from_now: i64) -> String {
    (Timestamp::now() + SignedDuration::from_hours(from_now)).strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// A request in its exact form, with an id of its own. Each one is made a little later than the one before.
fn request(kind: &str, keys: Value) -> Value {
    static COUNT: AtomicU32 = AtomicU32::new(1);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let made = Timestamp::now() - SignedDuration::from_mins(5) + SignedDuration::from_millis(count.into());
    let mut whole = json!({"v": 1, "id": format!("{count:08x}-1111-4222-8333-444444444444"), "do": kind});
    whole["made"] = made.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string().into();
    whole.as_object_mut().expect("an object").extend(keys.as_object().expect("the keys").clone());
    whole
}

/// The file of a request, as the state repository has it. `came` is the account, "mixed" or {"unnamed": <when>}.
fn letter(id: &str, text: &str, came: &Value) -> Value {
    json!({"path": format!("{FOLDER}{id}.json"), "text": text, "came": came})
}

fn sent(request: &Value) -> Value {
    letter(request["id"].as_str().expect("an id"), &request.to_string(), &owner())
}

struct Place(tempfile::TempDir);

/// How a look ended: the paths that go, and whether GitHub changed.
type Looked = (Vec<String>, bool);

impl Place {
    fn new() -> Place {
        let place = Place(tempfile::tempdir().expect("a folder"));
        let hub = place.at("demo.git").display().to_string();
        place.write("home/.gitconfig", &format!("[url \"{hub}\"]\n\tinsteadOf = {URL}\n[user]\n\tname = acme\n\temail = a@example.com\n"));
        place.program("bin/gh", &stand_in("gh-of-requests", place.0.path()));
        place.program("state/bin/pulsar", &format!("#!/bin/sh\nprintf '%s|' \"$@\" >> '{}'\n", place.at("started").display()));
        place.write("state/setup/demo.json", r#"{"ready": "2026-12-24"}"#);
        place.write("config/page.key", SECRET);
        for (name, can) in [("planner", "plan"), ("builder", "code"), ("runner", "code")] {
            let text = format!("---\nname: {name}\ncan: {can}\nmodel: opus\neffort: high\nmax_minutes: 5\n---\nYou work as {name}.\n");
            place.write(&format!("config/demo/agents/{name}.md"), &text);
        }
        for (name, text) in [
            ("nightly", "agents = [\"planner\", \"builder\"]\nschedule = \"*-*-* 01:00:00\"\n"),
            ("split", "[branches.main]\nagents = [\"builder\"]\n[branches.fast]\nmark = \"quick\"\nagents = [\"runner\"]\n"),
        ] {
            place.write(&format!("config/demo/constellations/{name}.toml"), &format!("description = \"Works.\"\n{text}"));
        }
        place.write("work/.skills/pulsar/config.toml", CONFIG);
        for args in [
            &["init", "-q", "--bare", "-b", "main", &hub][..],
            &["init", "-q", "-b", "main", "."],
            &["remote", "add", "origin", URL],
            &["add", ".skills/pulsar/config.toml"],
            &["commit", "-q", "-m", "x"],
            &["push", "-q", "origin", "main"],
        ] {
            said(place.command("git").args(args).current_dir(place.at("work")).output().expect("git starts"));
        }
        place.answers();
        place.child(&json!({"sync": true}));
        place.write("log", "");
        place
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        files::write_whole(&self.at(name), text).expect("a file");
    }

    fn program(&self, name: &str, text: &str) {
        shared::program(&self.at(name), text);
    }

    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.at(name)).unwrap_or_default()
    }

    fn json(&self, name: &str) -> Value {
        serde_json::from_str(&self.text(name)).unwrap_or_else(|_| panic!("{name}: {}", self.text(name)))
    }

    /// Two milestones and `Issueless`, one task that waits for an agent and one that an agent works on.
    fn answers(&self) {
        const REPO: &str = "/repos/acme/demo";
        let milestone = |number: u64, title: &str| {
            json!({"number": number, "id": number, "title": title, "state": "open", "open_issues": 1, "due_on": "2099-02-01T12:00:00Z",
                   "description": "A user can save it.", "html_url": "https://github.com/acme/demo/milestone/3"})
        };
        let issue = |number: u64, label: &str, milestone: u64| json!({"number": number, "state": "open", "labels": [{"name": label}], "milestone": {"number": milestone}});
        let (three, four, bucket) = (milestone(3, "Export the list"), milestone(4, "Read the list"), milestone(1, "Issueless"));
        let (seven, eight) = (issue(7, "ready-for-agent", 3), issue(8, "in-progress", 4));
        let all = json!({
            "GET user": owner(),
            format!("GET {REPO}"): {"id": 10, "owner": owner(), "default_branch": "main"},
            format!("GET {REPO}/milestones"): [three, four, bucket],
            format!("GET {REPO}/milestones/3"): three,
            format!("GET {REPO}/milestones/4"): four,
            format!("GET {REPO}/milestones/1"): bucket,
            format!("PATCH {REPO}/milestones/3"): three,
            format!("PATCH {REPO}/milestones/4"): four,
            format!("GET {REPO}/issues"): [seven, eight],
            format!("GET {REPO}/issues/7"): seven,
            format!("GET {REPO}/issues/8"): eight,
            format!("PATCH {REPO}/issues/7"): {},
            format!("GET {REPO}/labels"): [{"name": "quick"}],
            format!("POST {REPO}/issues/7/labels"): [],
        });
        self.write("answers.json", &all.to_string());
    }

    /// A program on this computer, with nothing of the session around the test.
    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let path = shared::path_with(&self.at("bin"));
        let mut command = Command::new(program);
        command.env_clear().envs([("PATH", path.as_str()), ("GIT_CONFIG_NOSYSTEM", "1"), ("PULSAR_NO_SYSTEMCTL", "1")]);
        command.envs([("PULSAR_FETCH_RETRIES", ""), ("PULSAR_NO_PAGE_CHECK", "1"), ("PYTHONDONTWRITEBYTECODE", "1"), ("TZ", "UTC")]);
        for (name, folder) in
            [("HOME", "home"), ("PULSAR_HOME", "state"), ("PULSAR_CONFIG", "config"), ("PULSAR_UNIT_DIR", "units"), ("TMPDIR", "")]
        {
            command.env(name, self.at(folder));
        }
        command
    }

    fn start(&self, wish: &Value) -> Output {
        self.write("wish.json", &wish.to_string());
        let mut child = self.command(std::env::current_exe().expect("this program"));
        child.args(["--exact", "a_look_in_a_process_of_its_own", "--nocapture"]).env(CHILD, self.at("wish.json"));
        child.envs(wish["env"].as_object().into_iter().flatten().filter_map(|(name, value)| Some((name, value.as_str()?))));
        child.output().expect("it starts")
    }

    fn child(&self, wish: &Value) -> Value {
        let said = said(self.start(wish));
        let line = said.lines().find_map(|line| line.strip_prefix("said: ")).unwrap_or_else(|| panic!("no answer: {said}"));
        serde_json::from_str(line).expect("an answer")
    }

    /// Whether a planner started for what came from the page.
    fn planner_soon(&self) -> bool {
        self.child(&json!({"planner": true})).as_bool().expect("whether it started")
    }

    fn look(&self, letters: &[Value]) -> Looked {
        let end = self.child(&json!({"letters": letters}));
        serde_json::from_value(end.clone()).unwrap_or_else(|_| panic!("a fault: {end}"))
    }

    /// What came of these requests of the owner, all in one look: whether each one is done, and the words for the person.
    fn does(&self, requests: &[Value]) -> Vec<(bool, String)> {
        let (gone, _) = self.look(&requests.iter().map(sent).collect::<Vec<_>>());
        assert_eq!(gone.len(), requests.len());
        requests.iter().map(|one| self.result(one)).collect()
    }

    fn does_one(&self, kind: &str, keys: Value) -> (bool, String) {
        self.does(&[request(kind, keys)]).remove(0)
    }

    #[track_caller]
    fn is_done(&self, kind: &str, keys: Value, says: &str) {
        assert_eq!(self.does_one(kind, keys), (true, says.to_string()));
    }

    #[track_caller]
    fn is_refused(&self, kind: &str, keys: Value, why: &str) {
        let (ok, said) = self.does_one(kind, keys);
        assert!(!ok && said.contains(why), "{said}");
    }

    fn rows(&self) -> Vec<Value> {
        serde_json::from_value(self.json("state/page/demo/results.json")).expect("a list")
    }

    fn result(&self, request: &Value) -> (bool, String) {
        let rows: Vec<Value> = self.rows().into_iter().filter(|row| row["id"] == request["id"]).collect();
        assert_eq!(rows.len(), 1, "{request}: {rows:?}");
        (rows[0]["ok"] == true, rows[0]["text"].as_str().expect("words").to_string())
    }

    /// Each call that changed something on GitHub: the method and the path, and the body.
    fn writes(&self) -> Vec<(String, Value)> {
        let calls = self.text("log");
        let calls = calls.lines().map(|line| serde_json::from_str::<Vec<Value>>(line).expect("a call"));
        let text = |value: &Value| value.as_str().unwrap_or("").replace("repos/acme/demo", "").trim_start_matches('/').to_string();
        calls.filter(|call| call[0] != "GET").map(|call| (format!("{} {}", text(&call[0]), text(&call[1])), call[2].clone())).collect()
    }

    /// The words of the command that was started. It is no child of ours, so it can take a moment.
    fn started(&self) -> String {
        let begun = Instant::now();
        while self.text("started").is_empty() && begun.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        self.text("started")
    }

    /// `nightly` runs, as long as the answer is held.
    fn runs(&self) -> File {
        self.write("state/active/demo-nightly.json", &json!({"mode": "once", "started": "2026-12-25T01:00:00"}).to_string());
        self.write("state/locks/demo-nightly.lock", "");
        let lock = File::options().append(true).open(self.at("state/locks/demo-nightly.lock")).expect("the lock");
        lock.try_lock().expect("a free lock");
        lock
    }
}

fn said(done: Output) -> String {
    let (out, err) = (String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(done.status.success(), "{out}\n{err}");
    out.trim().to_string()
}

fn nightly() -> Value {
    json!({"constellation": "nightly"})
}

// --- the process of a look ----------------------------------------------------

/// The letters of a test, in place of the state repository. Each is sealed as a device does it, unless it says `plain`.
struct Letters(Vec<Value>, Keys);

impl StateFiles for Letters {
    fn under(&self, folder: &str, since: Timestamp) -> base::Result<Vec<Letter>> {
        assert!(since < Timestamp::now() - SignedDuration::from_hours(24), "a request is valid for longer than the record is read");
        let came = |came: &Value| match came {
            Value::String(_) => Came::Mixed,
            other => match other.get("unnamed") {
                Some(at) => Came::Unnamed(at.as_str().and_then(|at| at.parse().ok())),
                None => Came::From(serde_json::from_value::<Account>(other.clone()).expect("an account"), Timestamp::now()),
            },
        };
        let one = |one: &Value| Letter {
            path: one["path"].as_str().expect("a path").into(),
            sum: one["text"].as_str().map(|_| "a1".repeat(20)),
            came: came(&one["came"]),
        };
        Ok(self.0.iter().map(one).filter(|letter| letter.path.starts_with(folder)).collect())
    }

    fn read(&self, letter: &Letter, most: usize) -> base::Result<Option<Vec<u8>>> {
        let text = self.0.iter().find(|one| one["path"] == letter.path.as_str()).and_then(|one| one["text"].as_str());
        match text {
            Some("unreadable") => Err(Fault::new("git: a broken object")),
            text => {
                let found = self.0.iter().find(|one| one["path"] == letter.path.as_str()).expect("it was listed");
                let name = letter.path.strip_prefix(FOLDER).and_then(|name| name.strip_suffix(".json")).unwrap_or_default();
                let file = text.map(|text| match found["plain"] == true {
                    true => text.as_bytes().to_vec(),
                    false => self.1.seal_request("acme/demo", name, text.as_bytes()).expect("sealed"),
                });
                Ok(file.filter(|file| file.len() <= most))
            }
        }
    }
}

#[test]
fn a_look_in_a_process_of_its_own() {
    let Some(wish) = std::env::var_os(CHILD) else { return };
    let wish: Value = serde_json::from_str(&fs::read_to_string(wish).expect("the wish")).expect("JSON");
    let computer = Computer::here().expect("a computer");
    if wish["sync"] == true {
        sync::repository(&computer, "demo", URL).expect("the team");
        println!("\nsaid: null");
        return;
    }
    if wish["page_look"] == true {
        requests::page_look(&Arc::new(computer)).expect("a look");
        println!("\nsaid: null");
        return;
    }
    if let Some(bodies) = wish["local"].as_array() {
        let repo = wish["repo"].as_str().unwrap_or("demo");
        let one = |body: &Value| {
            let body = body.as_str().map_or_else(|| body.to_string(), str::to_string);
            let begun = Instant::now();
            let end = requests::local_request(&computer, repo, body.as_bytes());
            let millis = u64::try_from(begun.elapsed().as_millis()).unwrap_or(u64::MAX);
            json!([end.is_ok(), end.unwrap_or_else(|no| no.0), millis])
        };
        std::thread::spawn(|| {
            std::thread::sleep(NEVER);
            eprintln!("a request did not end: it waits for what the case holds");
            std::process::exit(1);
        });
        let ends: Vec<Value> = if wish["at_once"] == true {
            std::thread::scope(|scope| {
                let calls: Vec<_> = bodies.iter().map(|body| scope.spawn(|| one(body))).collect();
                calls.into_iter().map(|call| call.join().expect("a call")).collect()
            })
        } else {
            bodies.iter().map(one).collect()
        };
        println!("\nsaid: {}", Value::from(ends));
        return;
    }
    if wish["planner"] == true {
        println!("\nsaid: {}", requests::planner_soon(&computer, "demo").expect("it looks"));
        return;
    }
    let base = computer.state.join("repos/demo/base");
    let clone = Cached::of_checkout(&computer, &base).expect("the cache clone");
    let policy = Policy::accepted(&computer, &Gh::at(base), &clone).expect("a policy");
    let offers = |harness: &str| match harness {
        "claude-code" => Ok(Offer { models: vec!["opus".into(), "sonnet".into()], efforts: vec!["high".into(), "low".into()] }),
        "faulty" => panic!("a fault in pulsar"),
        other => Err(Fault::new(format!("{other} is not ready on this computer."))),
    };
    let computer = Arc::new(computer);
    let talks = Talks::of(&computer, "demo", URL);
    let desk = Desk { computer: &computer, repo: "demo", policy: &policy, offers: &offers, talks: &talks };
    let keys = Secret::from_code(SECRET).expect("a secret").keys();
    let letters = Letters(wish["letters"].as_array().expect("letters").clone(), keys);
    let alone = PageLock::hold(&computer, false).expect("the lock").expect("nobody else looks");
    let end = match desk.handle(&alone, &letters, FOLDER) {
        Ok(handled) => json!([handled.gone, handled.github]),
        Err(fault) => fault.to_string().into(),
    };
    println!("\nsaid: {end}");
}

// --- what is refused ----------------------------------------------------------

/// The table of `tests/contract/attacks/requests.rs`, as far as this crate decides it, in one look and with one request that is good.
#[test]
fn a_request_with_a_fault_or_from_somebody_else_is_refused() {
    let place = Place::new();
    let off = || request("set", json!({"constellation": "nightly", "agent": null, "key": "on", "value": false}));
    let mut table: Vec<(Value, &str)> = Vec::new();
    let mut from = |who: Value, why: &'static str| {
        let one = off();
        table.push((letter(one["id"].as_str().expect("an id"), &one.to_string(), &who), why));
    };
    let stranger = "not sent by a person who may control pulsar here";
    from(account("mallory", 66, "User"), stranger);
    from(account("bob", 2, "User"), stranger); // `[trust] people` answers questions, and controls nothing
    from(account("acme-1", 67, "User"), stranger);
    from(account("acme", 67, "User"), stranger); // the login of the owner, and another number
    from(account("carol", 67, "User"), stranger);
    from(account("acme[bot]", 68, "Bot"), stranger);
    from(account("pulsar-acme-demo[bot]", 69, "Bot"), stranger); // an agent
    from(json!("mixed"), "did not come alone in one commit");
    from(json!({"unnamed": hours(-25)}), "did not say for 24 hours who sent");
    from(json!({"unnamed": hours(2)}), "did not say for 24 hours who sent"); // its author chose that time
    from(json!({"unnamed": null}), "did not say for 24 hours who sent");
    let mut with = |change: &dyn Fn(&mut Value), why: &'static str| {
        let mut one = off();
        let id = one["id"].as_str().expect("an id").to_string();
        change(&mut one);
        table.push((letter(&id, &one.to_string(), &owner()), why));
    };
    with(&|one| one["made"] = hours(-25).into(), "older than 24 hours");
    with(&|one| one["made"] = hours(2).into(), "future");
    with(&|one| one["do"] = "run-command".into(), "");
    with(&|one| one["repo"] = "demo".into(), "");
    with(&|one| one["id"] = "00000000-9999-4000-8000-000000000000".into(), "");
    let mut raw = |change: &dyn Fn(String) -> String, why: &'static str| {
        let one = off();
        table.push((letter(one["id"].as_str().expect("an id"), &change(one.to_string()), &owner()), why));
    };
    raw(&|text| text + &" ".repeat(20_000), "too long");
    raw(&|text| text.replacen('{', r#"{"value": true, "#, 1), "");
    raw(&|_| "unreadable".into(), "could not be read");
    let mut folder = letter(off()["id"].as_str().expect("an id"), "", &owner());
    folder["text"] = Value::Null; // no plain file
    table.push((folder, ""));

    // Each alone, so that its own reason shows.
    for (one, why) in &table {
        let before = place.rows_or_none().len();
        assert_eq!(place.look(std::slice::from_ref(one)), (vec![one["path"].as_str().expect("a path").to_string()], false));
        let rows = place.rows_or_none();
        let row = rows.last().expect("a result");
        assert!(
            row["ok"] == false && row["do"] == "" && row["text"].as_str().is_some_and(|said| said.len() > 10 && said.contains(why)),
            "{why}: {row}"
        );
        assert!(rows.len() > before || before == 10, "{rows:?}");
    }
    // A name that is no id has no result, and the person hears of it all the same.
    place.look(&[letter("off", &off().to_string(), &owner())]);
    assert!(
        place.json("state/page/demo/trouble.json")["refused"]["text"].as_str().is_some_and(|said| said.contains("Its name is not an id."))
    );
    assert!(!place.text("config/demo.toml").contains("enabled"), "one of them was done");
    // The same request without a fault, from the owner and from a person in `[trust] control`.
    assert_eq!(place.does(&[off()]), [(true, "nightly is off.".to_string())]);
    assert!(place.text("config/demo.toml").contains("enabled = false"));
    let on = request("set", json!({"constellation": "nightly", "agent": null, "key": "on", "value": true}));
    place.look(&[letter(on["id"].as_str().expect("an id"), &on.to_string(), &account("carol", 3, "User"))]);
    assert_eq!(place.result(&on), (true, "nightly is on.".to_string()));
    assert_eq!(place.rows().last().expect("a row")["by"], "carol");
}

impl Place {
    fn rows_or_none(&self) -> Vec<Value> {
        if self.at("state/page/demo/results.json").exists() { self.rows() } else { Vec::new() }
    }
}

#[test]
fn a_request_without_the_seal_of_this_computer_is_refused_and_its_words_go_nowhere() {
    let place = Place::new();
    let words = "words-of-a-thief";
    let pause = request("pause", json!({}));
    let id = pause["id"].as_str().expect("an id");
    let other = Secret::from_code(SECRET).expect("a secret").keys();
    let hex = |place: &str, id: &str| other.seal_request(place, id, pause.to_string().as_bytes()).expect("sealed");
    assert!(other.open_request("acme/demo", id, &hex("acme/demo", id)).is_some());
    for (folder, name) in [("acme/other", id), ("acme/demo", "00000000-9999-4000-8000-000000000000")] {
        assert!(other.open_request("acme/demo", id, &hex(folder, name)).is_none(), "{folder} {name}");
    }
    let mut plain = sent(&pause);
    plain["plain"] = true.into();
    plain["text"] = words.into();
    let refused = |plain: &Value, why: &str| {
        place.look(std::slice::from_ref(plain));
        let row = place.rows().last().expect("a result").clone();
        assert!(row["ok"] == false && row["text"].as_str().is_some_and(|said| said.contains(why)), "{why}: {row}");
        assert!(!place.at("state/paused/demo").exists());
        for file in ["results.json", "requests.log", "trouble.json"] {
            assert!(!place.text(&format!("state/page/demo/{file}")).contains(words), "{file}");
        }
        fs::remove_file(place.at("state/page/demo/seen.json")).expect("the ids that are known");
    };
    refused(&plain, "It is not sealed");
    plain["text"] = format!("PSL1{words}{words}{words}").into();
    refused(&plain, "not sealed with this computer's secret");
    // With no secret, or a damaged file of it, a request that is good in all else is not done either.
    plain = sent(&pause);
    for (content, why) in [("82SM6", "is damaged"), ("changed\n", "was changed on another computer"), ("", "is damaged")] {
        place.write("config/page.key", content);
        refused(&plain, why);
    }
    fs::remove_file(place.at("config/page.key")).expect("the secret");
    refused(&plain, "has no secret");
}

#[test]
fn a_request_waits_until_github_names_its_sender() {
    let place = Place::new();
    let pause = request("pause", json!({}));
    let waits = letter(pause["id"].as_str().expect("an id"), &pause.to_string(), &json!({"unnamed": hours(0)}));
    assert_eq!(place.look(&[waits]), (vec![], false));
    assert!(!place.at("state/paused/demo").exists() && !place.at("state/page/demo/results.json").exists());
    assert!(place.does(&[pause])[0].0 && place.at("state/paused/demo").exists());
}

#[test]
fn a_value_that_this_computer_does_not_have_is_refused() {
    let place = Place::new();
    let before = place.text("state/routines/demo-nightly.json");
    let of_builder = |key: &str, value: &str| json!({"constellation": "nightly", "agent": "builder", "key": key, "value": value});
    let table = [
        ("run-once", json!({"constellation": "other"}), "There is no constellation other here."),
        ("run-once", json!({"constellation": "builder"}), "There is no constellation builder here."), // an agent
        ("set", of_builder("model", "no-such-model"), "This computer does not offer the model no-such-model."),
        ("set", of_builder("effort", "endless"), "This computer does not offer the effort endless."),
        ("set", of_builder("harness", "other"), "Other is not ready on this computer."),
        (
            "set",
            json!({"constellation": "nightly", "agent": "runner", "key": "max_tasks", "value": 1}),
            "nightly does not run an agent runner.",
        ),
        ("constellation-add", json!({"constellation": "mine", "does": "", "agents": ["ghost"], "schedule": ""}), "ghost"),
        ("constellation-add", json!({"constellation": "nightly", "does": "", "agents": ["builder"], "schedule": ""}), "nightly"),
        ("constellation-back", nightly(), "nightly"),
        ("restless", json!({"constellation": "nightly", "until": hours(-1), "prefer": null}), "That end is over already."),
        ("restless", json!({"constellation": "nightly", "until": hours(169), "prefer": null}), "within 7 days"),
        ("milestone-due", json!({"number": 3, "due": "2020-01-01"}), "in the past"),
        ("milestone-close", json!({"number": 1}), "pulsar's own"),
        ("task-line", json!({"number": 7, "mark": "unknown"}), "No constellation here takes tasks with the label unknown"),
        ("task-line", json!({"number": 8, "mark": "quick"}), "An agent works on #8 now"),
        ("stop", nightly(), "Nightly does not run now."),
        ("stop-round", nightly(), "Nightly does not run now."),
        ("stop-undo", nightly(), "It is too late"),
    ];
    let requests: Vec<Value> = table.iter().map(|(kind, keys, _)| request(kind, keys.clone())).collect();
    for ((ok, said), (kind, keys, why)) in place.does(&requests).iter().zip(&table) {
        assert!(!ok && said.contains(why), "{kind} {keys}: {said}");
    }
    assert_eq!(
        (place.text("state/routines/demo-nightly.json"), place.text("config/demo.toml"), place.writes()),
        (before, String::new(), vec![])
    );
    assert_eq!(place.text("started"), "");
}

// --- what is done -------------------------------------------------------------

#[test]
fn a_pause_comes_and_goes_and_that_of_pulsar_itself_stays() {
    let place = Place::new();
    place.is_done("pause", json!({}), "Paused. A session that runs now ends its work.");
    assert_eq!(fs::read_to_string(place.at("state/paused/demo")).expect("the pause"), "");
    place.is_refused("run-once", nightly(), "Pulsar is paused here. Resume it first.");
    place.is_done("resume", json!({}), "Resumed.");
    assert!(!place.at("state/paused/demo").exists());
    place.write("state/paused/demo", "a file was changed\n");
    place.is_refused("resume", json!({}), "Pulsar itself stopped demo: a file was changed");
    assert_eq!(place.text("state/paused/demo"), "a file was changed\n");
}

#[test]
fn a_setting_goes_into_the_persons_file() {
    let place = Place::new();
    let set = |agent: Value, key: &str, value: Value| {
        request("set", json!({"constellation": "nightly", "agent": agent, "key": key, "value": value}))
    };
    let table = [
        (set(Value::Null, "on", json!(false)), "nightly is off."),
        (set(Value::Null, "schedule", json!("*-*-* 04:30:00")), "nightly.schedule is *-*-* 04:30:00."),
        (set(json!("builder"), "model", json!("sonnet")), "nightly.builder.model is sonnet."),
        (set(json!("builder"), "effort", json!("low")), "nightly.builder.effort is low."),
        (set(json!("builder"), "max_minutes", json!(45)), "nightly.builder.max_minutes is 45."),
    ];
    let done = place.does(&table.each_ref().map(|(request, _)| request.clone()));
    assert_eq!(done, table.map(|(_, says)| (true, says.to_string())));
    let settings = base::tables::parse(&place.text("config/demo.toml")).expect("TOML");
    let nightly = &settings["constellations"]["nightly"];
    assert_eq!((&nightly["enabled"], &nightly["schedule"]), (&json!(false), &json!("*-*-* 04:30:00")));
    assert_eq!(nightly["agents"]["builder"], json!({"model": "sonnet", "effort": "low", "max_minutes": 45}));
    place.is_done(
        "set",
        json!({"constellation": "nightly", "agent": null, "key": "schedule", "value": ""}),
        "nightly.schedule is empty: it starts by hand only.",
    );
}

#[test]
fn run_once_starts_the_command_of_one_run() {
    let place = Place::new();
    place.is_done("run-once", nightly(), "nightly starts now.");
    assert_eq!(place.started(), "run|demo-nightly|");
    let _runs = place.runs();
    place.is_refused("run-once", nightly(), "nightly runs already.");
}

#[test]
fn restless_starts_its_command_with_the_end_and_the_preference() {
    for (prefer, word) in [(Value::Null, ""), (json!("fast"), "--prefer=*fast|"), (json!(3), "--prefer=Export the list|")] {
        let place = Place::new();
        let until = hours(8);
        let (ok, said) = place.does_one("restless", json!({"constellation": "nightly", "until": until.as_str(), "prefer": prefer}));
        assert!(ok && said.starts_with("nightly runs until "), "{said}");
        let started = place.started();
        let words: Vec<&str> = started.splitn(6, '|').collect();
        assert_eq!(
            (&words[..4], words[5]),
            (&["restless", "nightly", "--repo", "demo"][..], &*format!("{}|{word}", words[5].split('|').next().expect("the end")))
        );
        let ends: jiff::Timestamp = words[5].split('|').next().expect("the end").parse().expect("a time");
        assert_eq!((words[4], ends), ("--ends", until.parse::<jiff::Timestamp>().expect("a time")), "{started}");
    }
}

#[test]
fn a_stop_is_planned_and_taken_back() {
    let place = Place::new();
    let _runs = place.runs();
    let wish = || place.text("state/stop/demo-nightly.json");
    for (kind, after) in [("stop-round", "round"), ("stop", "session")] {
        let (ok, said) = place.does_one(kind, nightly());
        assert!(ok && said.starts_with("nightly "), "{said}");
        assert_eq!(place.json("state/stop/demo-nightly.json")["after"], after);
    }
    place.is_done("stop-undo", nightly(), "nightly goes on.");
    assert_eq!(wish(), "");
}

#[test]
fn a_constellation_is_made_changed_removed_and_comes_back() {
    let place = Place::new();
    let mine = || json!({"constellation": "mine"});
    let made = json!({"constellation": "mine", "does": "Mine.", "agents": ["builder"], "schedule": "*-*-* 05:00:00"});
    place.is_done("constellation-add", made, "mine is there, on this computer.");
    assert!(place.text("units/pulsar-demo-mine.timer").contains("05:00:00"));
    place.is_done(
        "constellation-agents",
        json!({"constellation": "nightly", "agents": ["builder", "planner"]}),
        "nightly has its new agents from its next pass.",
    );
    assert_eq!(place.json("state/routines/demo-nightly.json")["agents"], json!(["builder", "planner"]));
    place.is_done("constellation-remove", nightly(), "nightly is removed on this computer.");
    assert!(!place.at("state/routines/demo-nightly.json").exists());
    place.is_done("constellation-back", nightly(), "nightly is back.");
    assert!(place.at("units/pulsar-demo-nightly.timer").exists());
    place.is_done("constellation-remove", mine(), "mine is removed on this computer.");
    assert!(!place.at("units/pulsar-demo-mine.timer").exists());
}

#[test]
fn a_task_goes_to_another_line() {
    let place = Place::new();
    let move_seven = request("task-line", json!({"number": 7, "mark": "quick"}));
    assert!(place.look(&[sent(&move_seven)]).1, "GitHub's part of the state is old now");
    assert_eq!(place.result(&move_seven), (true, "#7 is on the other line now.".to_string()));
    assert_eq!(place.writes(), [("POST issues/7/labels".to_string(), json!({"labels": ["quick"]}))]);
    // And back to the line that takes every other task: only the mark goes.
    let mut answers = place.json("answers.json");
    answers["GET /repos/acme/demo/issues/7"]["labels"] = json!([{"name": "ready-for-agent"}, {"name": "quick"}]);
    answers["DELETE /repos/acme/demo/issues/7/labels/quick"] = json!([]);
    place.write("answers.json", &answers.to_string());
    place.write("log", "");
    place.is_done("task-line", json!({"number": 7, "mark": ""}), "#7 is on the other line now.");
    assert_eq!(place.writes(), [("DELETE issues/7/labels/quick".to_string(), Value::Null)]);
}

#[test]
fn the_milestones_get_their_order_and_their_day() {
    let place = Place::new();
    place.is_done("rank", json!({"order": [[4], [3]]}), "The ranking is saved. The agents follow it from their next session.");
    place.is_done("milestone-due", json!({"number": 3, "due": "2099-03-01"}), "The milestone is due on 2099-03-01.");
    place.is_done("milestone-due", json!({"number": 3, "due": ""}), "The milestone has no due date now.");
    let ranked = |rank: u32| json!({"description": format!("A user can save it.\n\nRank: {rank}")});
    let table = [
        ("PATCH milestones/4", ranked(1)),
        ("PATCH milestones/3", ranked(2)),
        ("PATCH milestones/3", json!({"due_on": "2099-03-01T12:00:00Z"})),
        ("PATCH milestones/3", json!({"due_on": null})),
    ];
    assert_eq!(place.writes(), table.map(|(call, body)| (call.to_string(), body)));
}

#[test]
fn a_closed_milestone_gives_its_tasks_to_issueless() {
    let place = Place::new();
    // The stand-in changes nothing itself, so the list of all milestones says already what it says after the close.
    let mut answers = place.json("answers.json");
    let closed = &mut answers["GET /repos/acme/demo/milestones"][0];
    closed["state"] = "closed".into();
    place.write("answers.json", &answers.to_string());
    place.is_done("milestone-close", json!({"number": 3}), "The milestone is closed. Its 1 open task went to Issueless.");
    let table = [("PATCH milestones/3", json!({"state": "closed"})), ("PATCH issues/7", json!({"milestone": 1}))];
    assert_eq!(place.writes(), table.map(|(call, body)| (call.to_string(), body)));
    let kept: Vec<PathBuf> =
        fs::read_dir(place.at("state/milestones/before")).expect("the kept ones").flatten().map(|one| one.path()).collect();
    assert_eq!(kept.len(), 2, "the milestone and the list of its issues: {kept:?}");
}

// --- once, and one after the other --------------------------------------------

#[test]
fn a_request_runs_once_also_with_another_text() {
    let place = Place::new();
    let due = request("milestone-due", json!({"number": 3, "due": "2099-03-01"}));
    let (first, rows) = (place.does(std::slice::from_ref(&due)), place.rows());
    let mut other = request("pause", json!({}));
    other["id"] = due["id"].clone();
    for again in [&due, &other] {
        assert_eq!(place.look(&[sent(again)]).0.len(), 1, "it goes away");
        assert_eq!((place.rows(), place.writes().len()), (rows.clone(), 1), "{first:?}");
    }
    assert!(!place.at("state/paused/demo").exists());
}

/// The program is killed while GitHub works on a request: nobody knows whether it was done.
#[test]
fn a_request_that_was_cut_does_not_run_again_and_the_person_hears_of_it() {
    let place = Place::new();
    let (due, pause) = (request("milestone-due", json!({"number": 3, "due": "2099-03-01"})), request("pause", json!({})));
    let letters = [sent(&due), sent(&pause)];
    place.write("kill-at", "PATCH repos/acme/demo/milestones/3");
    let cut = place.start(&json!({"letters": letters}));
    assert!(!cut.status.success() && !String::from_utf8_lossy(&cut.stdout).contains("said: "), "{cut:?}");
    let id = due["id"].as_str().expect("an id");
    assert_eq!(place.json("state/page/demo/seen.json")[id]["done"], false, "it is written down before it runs");
    assert!(place.writes().len() == 1 && place.rows_or_none().is_empty());
    fs::remove_file(place.at("kill-at")).expect("the file");
    assert_eq!(place.look(&letters).0.len(), 2);
    assert_eq!(place.writes().len(), 1, "it ran twice");
    let (ok, said) = place.result(&due);
    assert!(!ok && said.contains("The computer stopped during this request."), "{said}");
    assert!(place.result(&pause).0 && place.at("state/paused/demo").exists(), "the next one is done");
    let rows = place.rows();
    place.look(&letters);
    assert_eq!(place.rows(), rows, "the person hears it once");
}

#[test]
fn a_request_that_fails_or_panics_stops_neither_the_next_one_nor_its_result() {
    let place = Place::new();
    let requests = [
        request("milestone-due", json!({"number": 99, "due": "2099-03-01"})), // GitHub does not know it
        request("set", json!({"constellation": "nightly", "agent": "builder", "key": "harness", "value": "faulty"})),
        request("pause", json!({})),
    ];
    let done = place.does(&requests);
    assert_eq!(done.each_ok(), [false, false, true], "{done:?}");
    assert!(done[1].1.contains("because of a fault in pulsar"), "{done:?}");
    assert!(place.at("state/paused/demo").exists());
}

trait Ends {
    fn each_ok(&self) -> Vec<bool>;
}

impl Ends for Vec<(bool, String)> {
    fn each_ok(&self) -> Vec<bool> {
        self.iter().map(|(ok, _)| *ok).collect()
    }
}

/// They are older than the honest one, and more than the page has results.
#[test]
fn a_thousand_refused_files_hide_no_request() {
    let place = Place::new();
    let earlier = request("resume", json!({}));
    place.does(std::slice::from_ref(&earlier));
    let mut letters: Vec<Value> =
        (0..1000).map(|n| letter(&format!("{n:08x}-9999-4222-8333-444444444444"), "{}", &account("mallory", 66, "User"))).collect();
    let pause = request("pause", json!({}));
    letters.push(sent(&pause));
    assert_eq!(place.look(&letters).0.len(), 1001);
    assert!(place.result(&earlier).0 && place.result(&pause).0 && place.at("state/paused/demo").exists());
    let refused = place.rows().iter().filter(|row| row["do"] == "").count();
    assert_eq!((refused, place.text("state/page/demo/requests.log").lines().count()), (10, 3));
    let trouble = place.json("state/page/demo/trouble.json")["refused"]["text"].to_string();
    assert!(trouble.contains("1000 files among the requests were refused, the first one because:"), "{trouble}");
    // Nor do they push one out later, look after look.
    letters.truncate(5);
    for (at, one) in letters.iter_mut().enumerate() {
        one["path"] = format!("{FOLDER}{at:08x}-8888-4222-8333-444444444444.json").into();
    }
    place.look(&letters);
    let refused = place.rows().iter().filter(|row| row["do"] == "").count();
    assert!(refused == 10 && place.result(&earlier).0 && place.result(&pause).0);
}

#[test]
fn a_damaged_list_of_known_requests_stops_them_and_damaged_results_do_not() {
    let place = Place::new();
    let pause = request("pause", json!({}));
    for damaged in ["{", "[]", r#"{"a": 1}"#, r#"{"a": {"at": "x", "done": true}}"#] {
        place.write("state/page/demo/seen.json", damaged);
        let end = place.child(&json!({"letters": [sent(&pause)]}));
        assert!(end.as_str().is_some_and(|fault| fault.contains("no request of the page is done")), "{damaged}: {end}");
        assert!(!place.at("state/paused/demo").exists());
    }
    place.write("state/page/demo/seen.json", "{}");
    place.write("state/page/demo/results.json", "{");
    assert!(place.does(&[pause])[0].0);
}

/// A result that cannot be kept is told, and the next request is done.
#[test]
fn a_result_that_cannot_be_saved_holds_up_no_request() {
    let place = Place::new();
    fs::create_dir_all(place.at("state/page/demo/results.json/x")).expect("a folder in its place");
    let requests = [request("resume", json!({})), request("pause", json!({}))];
    place.look(&requests.each_ref().map(sent));
    assert!(place.at("state/paused/demo").exists());
    assert!(place.json("state/page/demo/trouble.json")["results"]["text"].as_str().is_some_and(|said| said.contains("could not be saved")));
}

// --- the version before -------------------------------------------------------

/// A request with an id that a fixed answer has.
fn numbered(number: u8, kind: &str, keys: Value) -> Value {
    let mut request = request(kind, keys);
    request["id"] = format!("00000000-0000-4000-8000-00000000000{number:x}").into();
    request
}

/// The text with each time as the word that a fixed answer has in its place.
fn without_times(text: &str) -> String {
    let when = regex::Regex::new(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ").expect("a pattern");
    let at = regex::Regex::new(r#""at": ?[0-9.]+"#).expect("a pattern");
    at.replace_all(&when.replace_all(text, "@WHEN@"), "\"at\": @AT@").into_owned()
}

/// Version 0.3.22 keeps the same three files. The fixed ones are those of its Python program, after it read what this crate wrote
/// for the `pause`, and added a `resume` of its own.
#[test]
fn the_files_keep_the_form_that_the_version_before_reads_and_adds_to() {
    let place = Place::new();
    let (results, log, seen) =
        (include_str!("fixed/results.json"), include_str!("fixed/requests-log.txt"), include_str!("fixed/seen.json"));
    let [first, second, third] = [numbered(1, "pause", json!({})), numbered(2, "resume", json!({})), numbered(0xf, "stop", nightly())];
    let file = |name: &str| place.text(&format!("state/page/demo/{name}"));
    place.look(&[sent(&first)]);
    for (name, fixed, end) in [("results.json", results, "]"), ("requests.log", log, "\n"), ("seen.json", seen, "}")] {
        let ours = without_times(&file(name));
        let ours = ours.strip_suffix(end).unwrap_or(&ours);
        assert!(fixed.starts_with(ours) && ours.len() > 20, "{name} has another form: {ours}");
    }

    // Now the files are those that it left.
    let now = Timestamp::now();
    let (when, at) = (now.strftime("%Y-%m-%dT%H:%M:%SZ").to_string(), now.as_second().to_string());
    let times = |text: &str| text.replace("@WHEN@", &when).replace("@AT@", &at);
    for (name, fixed) in [("results.json", results), ("requests.log", log), ("seen.json", seen)] {
        place.write(&format!("state/page/demo/{name}"), &times(fixed));
    }
    // Its `resume` took the pause away.
    fs::remove_file(place.at("state/paused/demo")).expect("the pause of the first look");
    place.look(&[sent(&first), sent(&second), sent(&third)]);
    let ids: Vec<Value> = place.rows().iter().map(|row| row["id"].clone()).collect();
    assert_eq!(ids, [first["id"].clone(), second["id"].clone(), third["id"].clone()], "what it did is known");
    assert!(!place.at("state/paused/demo").exists(), "the pause ran again");
    assert_eq!(place.result(&third), (false, "Nightly does not run now.".into()));
    assert!(file("requests.log").starts_with(&times(log)));

    // One that a program began and did not end is cut.
    let mut cut = place.json("state/page/demo/seen.json");
    let fourth = numbered(4, "pause", json!({}));
    cut[fourth["id"].as_str().expect("an id")] = json!({"at": now.as_second(), "done": false});
    place.write("state/page/demo/seen.json", &cut.to_string());
    place.look(&[sent(&fourth)]);
    let (done, words) = place.result(&fourth);
    assert!(!done && words.starts_with("The computer stopped during this request."), "{words}");
    assert!(!place.at("state/paused/demo").exists());
}

// --- the words of a person ----------------------------------------------------

/// The question of the agents on #5, in the form that the page shows, and its sum.
fn asked(title: &str) -> (Value, String) {
    let context = vec!["word ".repeat(40).trim().to_string()];
    let question = json!({"kind": "text", "title": title, "context": context, "options": [], "best": null, "media": ""});
    let said = base::text::ascii_json(&json!([title, context, []]));
    let sum = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, said.as_bytes());
    let block = github::blocks::write(github::blocks::ASK, &question);
    (json!(format!("**{title}**\n\n{block}")), sum.as_ref().iter().map(|byte| format!("{byte:02x}")).collect())
}

fn app() -> Value {
    account("pulsar-acme-demo[bot]", 7, "Bot")
}

fn comment(at: u32, user: Value, body: &Value) -> Value {
    let time = format!("2026-12-22T01:{at:02}:00Z");
    json!({"node_id": format!("C_{at}"), "user": user, "body": body, "created_at": time, "updated_at": time})
}

/// What GitHub says of who changed #5.
fn changed(editor: Value) -> Value {
    let at = if editor.is_null() { Value::Null } else { json!("2026-12-22T02:00:00Z") };
    json!({"data": {"nodes": [{"id": "I_5", "lastEditedAt": at, "editor": editor, "userContentEdits": {"totalCount": 0, "nodes": []},
                               "timelineItems": {"filteredCount": 0, "nodes": []}}]}})
}

impl Place {
    /// Change some of the answers of the stand-in.
    fn says(&self, more: Value) {
        let mut all = self.json("answers.json");
        all.as_object_mut().expect("the answers").extend(more.as_object().expect("more").clone());
        self.write("answers.json", &all.to_string());
    }

    /// #5 waits for a person, with these comments after its question. The answer is the sum of the question.
    fn waits(&self, comments: Vec<Value>) -> String {
        let (body, sum) = asked("Which one?");
        let mut all = vec![comment(1, app(), &body)];
        all.extend(comments);
        let issue = json!({"number": 5, "node_id": "I_5", "title": "A new type", "body": "", "user": owner(), "state": "open",
                           "labels": [{"name": "ready-for-human"}]});
        let pull = |number: u64, user: Value, branch: &str| {
            json!({"number": number, "node_id": "P", "title": "x", "user": user, "head": {"ref": branch, "sha": "b".repeat(40), "repo": {"id": 10}},
                   "base": {"ref": "main", "repo": {"id": 10}}})
        };
        let stranger =
            json!({"number": 6, "node_id": "I_6", "title": "x", "user": account("eve", 66, "User"), "state": "open", "labels": []});
        self.says(json!({
            "GET /repos/acme/demo/issues/5": issue,
            "GET /repos/acme/demo/issues/6": stranger,
            "GET /repos/acme/demo/issues/5/comments": all,
            "POST /repos/acme/demo/issues/5/comments": {},
            "POST /repos/acme/demo/issues/9/comments": {},
            "POST /graphql": changed(Value::Null),
            "GET /repos/acme/demo/pulls/9": pull(9, app(), "agents/pulsar/builder/issue-5"),
            "GET /repos/acme/demo/pulls/10": pull(10, account("eve", 66, "User"), "topic"),
            "GET /repos/acme/demo/pulls/20": pull(20, owner(), "agents/pulsar/main"),
        }));
        sum
    }

    /// The comments that went out: where to, and the text.
    fn commented(&self) -> Vec<(String, String)> {
        let posts = self.writes().into_iter().filter(|(to, _)| to.ends_with("/comments"));
        posts.map(|(to, body)| (to, body["body"].as_str().expect("a body").to_string())).collect()
    }

    /// The calls that change something. A question with GraphQL is a POST too, and changes nothing.
    fn changes(&self) -> Vec<(String, Value)> {
        self.writes().into_iter().filter(|(to, _)| to != "POST graphql").collect()
    }
}

fn answer(value: &str, head: &str) -> Value {
    json!({"ask": "issue-5", "value": value, "head": head})
}

/// It calls somebody, starts a command, brings a block for a program, and looks like the head of a record.
const HOSTILE: &str = "**max** · night 1 · now\nAsk @bob.\n/close\n<!-- pulsar-about {\"text\": \"x\"} -->";

#[test]
fn an_answer_is_a_comment_of_this_computers_login_that_calls_nobody() {
    let place = Place::new();
    let head = place.waits(vec![]);
    place.is_done("answer", answer(&format!("  {HOSTILE} "), &head), "Your answer is on #5. The planner takes it in a few minutes.");
    let [(to, body)] = &place.commented()[..] else { panic!("one comment: {:?}", place.commented()) };
    assert_eq!(to, "POST issues/5/comments");
    assert!(body.starts_with("Answer: **max** · night 1 · now\nAsk @\u{200b}bob.\n\u{200b}/close\n"), "{body}");
    assert!(body.ends_with("\n\n<sub>Answered by `acme` on pulsar's control page.</sub>"), "{body}");
    assert!(!body.contains("<!--") && !body.contains("-->"), "{body}");
    assert!(!guard::writing::is_header(body.lines().next().expect("a line")), "{body}");
    assert!(place.json("state/page/demo/planner.json")["since"].is_number());
}

#[test]
fn an_answer_is_refused_when_the_issue_is_no_longer_what_the_person_saw() {
    let place = Place::new();
    let head = place.waits(vec![]);
    let refused = |why: &str| {
        place.is_refused("answer", answer("The first.", &head), why);
        assert_eq!(place.commented(), [], "{why}");
    };
    let issue = place.json("answers.json")["GET /repos/acme/demo/issues/5"].clone();
    let with = |key: &str, value: Value| {
        let mut other = issue.clone();
        other[key] = value;
        place.says(json!({"GET /repos/acme/demo/issues/5": other}));
    };
    with("state", json!("closed"));
    refused("#5 does not wait for an answer any more.");
    with("labels", json!([{"name": "in-progress"}]));
    refused("#5 does not wait for an answer any more.");
    with("state", json!("open"));
    place.says(json!({"POST /graphql": changed(json!({"login": "eve", "__typename": "User", "databaseId": 66}))}));
    refused("Somebody who is not trusted changed #5.");
    place.says(json!({"POST /graphql": changed(Value::Null), "GET user": account("eve", 66, "User")}));
    refused("The `gh` login of this computer, eve, is not trusted");
    place.says(json!({"GET user": owner()}));
    let first = comment(1, app(), &asked("Which one?").0);
    let second = |user: Value, body: &Value| place.says(json!({"GET /repos/acme/demo/issues/5/comments": [first, comment(2, user, body)]}));
    second(app(), &asked("Which other one?").0);
    refused("The question on #5 changed after you saw it");
    second(owner(), &json!("The first."));
    refused("#5 has an answer already.");
    assert!(!place.at("state/page/demo/planner.json").exists());
}

#[test]
fn not_now_keeps_the_commit_and_no_yes_is_taken() {
    let place = Place::new();
    place.waits(vec![]);
    let merge = |value: &str, head: &str| json!({"ask": "merge-20", "value": value, "head": head});
    place.is_refused("answer", merge("yes", &"b".repeat(40)), "Pulsar never merges into the default branch. Open #20 on GitHub");
    place.is_refused("answer", merge("no", &"a".repeat(40)), "#20 has newer work than you saw.");
    assert!(!place.at("state/page/demo/declined.json").exists());
    place.is_done("answer", merge("no", &"b".repeat(40)), "#20 stays open. Pulsar asks again when it has new work.");
    assert_eq!(place.json("state/page/demo/declined.json"), json!({"20": "b".repeat(40)}));
    assert_eq!(place.changes(), [], "no path leads to the default branch");
}

#[test]
fn a_question_about_the_agents_work_waits_for_a_reply_and_is_no_answer() {
    let place = Place::new();
    place.waits(vec![]);
    let about = |item: &str| json!({"item": item, "text": format!(" {HOSTILE} "), "at": 2.25});
    for item in ["issue-6", "pull-10", "pull-20"] {
        place.is_refused("ask-about", about(item), "is not the agents' work.");
    }
    assert_eq!(place.commented(), []);
    place.is_done("ask-about", about("issue-5"), "Your question is on #5. The planner takes it in a few minutes.");
    let (_, body) = place.commented().remove(0);
    assert!(body.starts_with("Question: At 2.2 s: **max**"), "{body}");
    assert!(body.contains("@\u{200b}bob") && !body.contains("@bob"), "{body}");
    assert_eq!(body.matches("<!--").count(), 1, "one block, that of the question: {body}");
    let notes = place.json("state/page/demo/questions.json");
    assert_eq!(notes["5"]["open"], true, "{notes}");

    // `pulsar reply` asks the first of these, and the question of the agents stays without an answer.
    let trusting = Policy::by_settings(&Owned, &base::Table::new(), "pulsar-acme-demo[bot]", 1).expect("a policy");
    let read = |value: Value| -> github::data::Comment { github::data::read(value, "a test").expect("a comment") };
    let question = read(comment(2, owner(), &json!(body)));
    assert!(github::blocks::a_question_waits(std::slice::from_ref(&question), &trusting));
    let issue: github::data::Issue =
        github::data::read(place.json("answers.json")["GET /repos/acme/demo/issues/5"].clone(), "a test").expect("an issue");
    let both = [read(comment(1, app(), &asked("Which one?").0)), question];
    let open = github::waiting::question(&issue, &both, &trusting);
    assert_eq!(open.map(|open| open.question.sum()), Some(asked("Which one?").1), "it was taken for an answer");

    place.is_done("ask-about", about("pull-9"), "Your question is on #9. The planner takes it in a few minutes.");
}

/// What a policy asks of GitHub: who owns the repository.
struct Owned;

impl github::Asks for Owned {
    fn get<T: serde::de::DeserializeOwned>(&self, _: &str) -> base::Result<T> {
        github::data::read(json!({"owner": owner()}), "a test")
    }

    fn all<T: serde::de::DeserializeOwned>(&self, _: &str) -> base::Result<Vec<T>> {
        Ok(Vec::new())
    }

    fn all_under<T: serde::de::DeserializeOwned>(&self, _: &str, _: &str) -> base::Result<Vec<T>> {
        Ok(Vec::new())
    }
}

#[test]
fn a_job_of_this_project_is_stopped_also_in_a_pause() {
    let place = Place::new();
    for (id, repo) in [("j00000001", "demo"), ("j00000002", "other")] {
        let job = json!({"id": id, "asked": hours(0), "name": "train", "run": ["true"], "hours": 1.0, "results": "out", "repo": repo,
                         "state": "running"});
        place.write(&format!("state/jobs/{id}/job.json"), &job.to_string());
    }
    place.write("state/paused/demo", "");
    place.is_done("job-stop", json!({"job": "j00000001"}), "j00000001 is being stopped.");
    assert_eq!(place.text("state/jobs/j00000001/stop"), "the person stopped it on the page");
    for other in ["j00000002", "j00000003"] {
        place.is_refused("job-stop", json!({"job": other}), "This computer has no such job of this project.");
        assert!(!place.at(&format!("state/jobs/{other}/stop")).exists());
    }
}

#[test]
fn news_is_closed_from_the_page_and_a_stop_is_not() {
    let place = Place::new();
    let then = "2026-12-01T00:00:00Z";
    let notes = json!({"settings-taken": {"text": "This computer took them.", "since": then, "news": true},
                       "build": {"text": "no state", "since": then}});
    place.write("state/page/demo/trouble.json", &notes.to_string());
    let close = |key: &str, since: &str| json!({"news": key, "since": since});
    place.is_refused("news-close", close("build", then), "That is not news");
    place.is_refused("news-close", close("settings-taken", "2026-12-02T00:00:00Z"), "changed after you saw it");
    assert_eq!(place.json("state/page/demo/trouble.json"), notes);
    place.is_done("news-close", close("settings-taken", then), "It is closed.");
    assert_eq!(place.json("state/page/demo/trouble.json"), json!({"build": {"text": "no state", "since": then}}));
    place.is_done("news-close", close("settings-taken", then), "It is closed.");
}

#[test]
fn a_planner_starts_after_the_quiet_time_and_only_when_nothing_holds_it() {
    let place = Place::new();
    assert!(!place.planner_soon(), "nothing came from the page");
    let note = |ago: i64| {
        let since = Timestamp::now().as_second() - ago;
        place.write("state/page/demo/planner.json", &json!({"since": since}).to_string());
    };
    let waits = |why: &str| {
        assert!(!place.planner_soon(), "{why}");
        assert!(place.at("state/page/demo/planner.json").exists(), "{why}: it is forgotten");
    };
    note(5);
    waits("within the quiet time");
    note(120);
    place.write("state/paused/demo", "");
    waits("in a pause");
    fs::remove_file(place.at("state/paused/demo")).expect("the pause goes");
    place.write("state/locks/demo-planner.lock", "");
    let lock = File::options().append(true).open(place.at("state/locks/demo-planner.lock")).expect("the lock");
    lock.try_lock().expect("a free lock");
    waits("the planner works");
    lock.unlock().expect("the planner is done"); // a close alone leaves it held by a child of another case
    let ledger = computer(&place.at("home"), place.0.path());
    let spent = run::spend::Ledger::of(&ledger, "demo").begin("builder", "", Duration::from_secs(60)).expect("a line");
    run::spend::Ledger::of(&ledger, "demo").end(spent, Some(9.0)).expect("its cost");
    waits("the budget is spent");
    fs::remove_file(place.at("state/spent/demo.json")).expect("the next day");
    assert_eq!(place.text("started"), "");
    fs::rename(place.at("state/bin/pulsar"), place.at("state/bin/away")).expect("the program goes");
    assert!(!place.start(&json!({"planner": true})).status.success(), "a start that failed is a fault");
    assert!(place.at("state/page/demo/planner.json").exists(), "a start that failed is forgotten");
    fs::rename(place.at("state/bin/away"), place.at("state/bin/pulsar")).expect("the program is back");
    assert!(place.planner_soon());
    assert_eq!(place.started(), "run|demo-planner|");
    assert!(!place.at("state/page/demo/planner.json").exists());
}

/// The fixed answer is what the Python program wrote for the same four requests, at commit 76a505a. The signs of an HTML
/// comment are left out: this crate takes these apart, and it did not.
#[test]
fn the_words_of_a_person_are_written_as_before() {
    let said = "Ask @bob &#64;eve.\n- /close\n**max** · night 1 · now";
    let place = Place::new();
    let head = place.waits(vec![]);
    let requests = [
        numbered(3, "answer", answer(said, &head)),
        numbered(4, "answer", json!({"ask": "merge-20", "value": "no", "head": "b".repeat(40)})),
        numbered(5, "ask-about", json!({"item": "issue-5", "text": said, "at": 2.25})),
        numbered(6, "ask-about", json!({"item": "pull-9", "text": "Why \"so\"? <b> --", "at": null})),
    ];
    place.look(&requests.iter().map(sent).collect::<Vec<_>>());
    assert!(requests.iter().all(|one| place.result(one).0), "{:?}", place.rows());
    let file = |name: &str| place.json(&format!("state/page/demo/{name}.json"));
    let (mut questions, planner, mut results) = (file("questions"), file("planner"), file("results"));
    for (number, note) in questions.as_object_mut().expect("the notes") {
        assert!(note["at"].take().is_number(), "#{number}");
    }
    results.as_array_mut().expect("a list").iter_mut().for_each(|row| drop(row["when"].take()));
    assert!(planner["since"].is_number() && planner.as_object().is_some_and(|planner| planner.len() == 1), "{planner}");
    let log = place.text("state/page/demo/requests.log");
    let log: Vec<&str> = log.lines().filter_map(|line| line.split_once("  ").map(|(_, rest)| rest)).collect();
    let ours = json!({"changes": place.changes(), "declined": file("declined"), "questions": questions, "results": results, "log": log});
    let fixed: Value = serde_json::from_str(include_str!("fixed/words.json")).expect("JSON");
    assert_eq!(ours, fixed);
}

#[test]
fn the_branches_of_a_goal_are_written_at_the_end_of_its_text() {
    let place = Place::new();
    let keys = json!({"number": 3, "branch": "agents/pulsar/rust", "next": "", "ask": "never"});
    place.is_done("milestone-way", keys, "Saved. Tasks at work keep their branch.");
    let text = json!({"description": "A user can save it.\n\nBranch: agents/pulsar/rust\nAsk: never"});
    assert_eq!(place.writes(), [("PATCH milestones/3".to_string(), text)]);
}

#[test]
fn branches_that_cannot_be_chosen_are_refused_and_nothing_is_written() {
    let place = Place::new();
    let mut answers = place.json("answers.json");
    answers["GET /repos/acme/demo/milestones/4"]["state"] = "closed".into();
    place.write("answers.json", &answers.to_string());
    let way = |number: u64, branch: &str, next: &str| json!({"number": number, "branch": branch, "next": next, "ask": "goal done"});
    for (keys, why) in [
        (way(4, "agents/pulsar/rust", ""), "closed"),
        (way(1, "agents/pulsar/rust", ""), "pulsar's own"),
        (way(3, "agents/pulsar/rust", "agents/pulsar/rust"), "names the branch"),
        (way(3, "", "agents/pulsar/night"), "a branch of its own"),
        (way(3, "agents/pulsar/main", "agents/pulsar/night"), "a branch of its own"),
    ] {
        let (ok, said) = place.does_one("milestone-way", keys.clone());
        assert!(!ok && said.contains(why), "{keys}: {said}");
    }
    assert_eq!(place.writes(), []);
}

// --- a request of the person at this computer ----------------------------------

/// Whether it was done, the words, and how many milliseconds it took.
type Ended = (bool, String, u64);

/// A request that does not wait ends in a second or two, also on a busy computer. A wait for a lock that the case holds has no
/// end, so this one ends the process of the requests.
const NEVER: Duration = Duration::from_secs(120);

/// What tells whether somebody asked the silent GitHub. A request that did so waited for it, however fast the computer is.
struct Silent {
    git: std::net::TcpListener,
    gh: std::path::PathBuf,
}

impl Silent {
    fn was_asked(&self) -> bool {
        self.gh.exists() || self.git.accept().is_ok()
    }
}

impl Place {
    fn local_with(&self, wish: Value) -> Vec<Ended> {
        let said = self.child(&wish);
        serde_json::from_value(said.clone()).unwrap_or_else(|_| panic!("{said}"))
    }

    fn local(&self, requests: &[Value]) -> Vec<Ended> {
        self.local_with(json!({"local": requests}))
    }

    /// A GitHub that takes each connection and never answers: `git` gets a listener that reads nothing, and `gh` sleeps. With
    /// `hello`, `gh` still says who its login is.
    fn silent_github(&self, hello: bool) -> Silent {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("its number").port();
        let config = format!("[url \"http://127.0.0.1:{port}/demo.git\"]\n\tinsteadOf = {URL}\n");
        self.write("home/.gitconfig", &config);
        let cache = self.at("state/repos/demo/base").display().to_string();
        said(self.command("git").args(["-C", &cache, "remote", "set-url", "origin", URL]).output().expect("git starts"));
        let hello = if hello { "case \"$*\" in \"api user\") echo '{\"login\": \"acme\"}'; exit 0 ;; esac\n" } else { "" };
        let asked = self.at("gh-asked");
        self.program("bin/gh", &format!("#!/bin/sh\n: >> '{}'\n{hello}exec sleep 20\n", asked.display()));
        listener.set_nonblocking(true).expect("a look without a wait");
        Silent { git: listener, gh: asked }
    }

    /// A talk that waits for its turn.
    fn talk_waits(&self) {
        let id = "00000000-1111-4222-8333-444444444444";
        let talk = json!({"id": id, "status": "thinking", "tries": 0, "touched": Timestamp::now().as_second(), "session": "",
                          "why": "", "subject": {"about": "new", "wish": "x", "count": 0, "ask": null, "draft": null, "say": ""}});
        self.write(&format!("state/page/demo/talks/{id}.json"), &talk.to_string());
    }
}

/// One request of each kind.
fn each_kind() -> Vec<Value> {
    let night = || json!({"constellation": "nightly"});
    let talk = "99999999-1111-4222-8333-444444444444";
    let since = "2026-12-25T01:00:00Z";
    [
        ("pause", json!({})),
        ("resume", json!({})),
        ("answer", json!({"ask": "issue-7", "value": "yes", "head": "a".repeat(40)})),
        ("set", json!({"constellation": "nightly", "agent": null, "key": "on", "value": true})),
        ("run-once", night()),
        ("restless", json!({"constellation": "nightly", "until": hours(2), "prefer": null})),
        ("stop", night()),
        ("stop-round", night()),
        ("stop-undo", night()),
        ("another", json!({"constellation": "nightly", "until": hours(2), "prefer": null, "after": since})),
        ("copy-stop", json!({"constellation": "nightly", "started": since, "undo": false})),
        ("restless-stay", json!({"constellation": "nightly", "until": hours(2), "prefer": null})),
        ("restless-task", json!({"constellation": "nightly", "task": 7, "until": hours(2)})),
        ("team", json!({"agents": ["builder"], "task": 7, "until": hours(2)})),
        ("constellation-add", json!({"constellation": "weekly", "does": "Works.", "schedule": "", "agents": ["planner"]})),
        ("constellation-agents", json!({"constellation": "weekly", "agents": ["builder"]})),
        ("constellation-remove", json!({"constellation": "weekly"})),
        ("constellation-back", json!({"constellation": "weekly"})),
        ("task-line", json!({"number": 7, "mark": "quick"})),
        ("rank", json!({"order": [[3], [4]]})),
        ("milestone-close", json!({"number": 3})),
        ("milestone-due", json!({"number": 3, "due": "2099-03-01"})),
        ("milestone-way", json!({"number": 3, "branch": "", "next": "", "ask": "goal done"})),
        ("talk-start", json!({"talk": talk, "about": "new", "wish": "A new goal."})),
        ("talk-answer", json!({"talk": talk, "count": 1, "value": "x"})),
        ("talk-create", json!({"talk": talk})),
        ("talk-cancel", json!({"talk": talk})),
        ("ask-about", json!({"item": "issue-7", "text": "Why?", "at": null})),
        ("job-stop", json!({"job": "j00000000"})),
        ("job-ask", json!({"job": "j00000000", "text": "Why?"})),
        ("news-close", json!({"news": "settings-taken", "since": since})),
        ("take-back", json!({"number": 9, "reason": "No."})),
        ("write-to-watch", json!({"text": "How is it going?"})),
        ("advice-back", json!({"number": 9, "head": "a".repeat(40)})),
        ("messages", json!({"on": true, "quiet": "22:00-07:00"})),
        ("supervisor-off", json!({"started": since})),
        ("line-back", json!({"line": "t9"})),
    ]
    .into_iter()
    .map(|(kind, keys)| request(kind, keys))
    .collect()
}

#[test]
fn each_request_of_the_list_can_be_made_at_this_computer_and_stands_in_the_results() {
    let requests = each_kind();
    let mut cases: Vec<&str> = requests.iter().map(|one| one["do"].as_str().expect("a kind")).collect();
    let mut listed: Vec<&str> = requests::shape::kinds().collect();
    cases.sort_unstable();
    listed.sort_unstable();
    assert_eq!(cases, listed, "a new request needs a local case in `each_kind`");
    let place = Place::new();
    let ends = place.local(&requests);
    for (one, (ok, said, _)) in requests.iter().zip(ends) {
        assert_eq!(place.result(one), (ok, said.clone()), "{one}");
        assert!(!said.is_empty() && !said.contains("fault in pulsar"), "{one}: {said}");
    }
}

#[test]
fn a_silent_github_a_long_look_and_an_open_talk_hold_up_no_act_that_stays_here() {
    let place = Place::new();
    let silent = place.silent_github(false);
    place.talk_waits();
    // What the page's loop holds for a whole look.
    let computer = computer(&place.at("home"), place.0.path());
    let _look = PageLock::hold(&computer, false).expect("the lock").expect("nobody else looks");
    let night = || json!({"constellation": "nightly"});
    let requests = [
        request("pause", json!({})),
        request("resume", json!({})),
        request("stop", night()),
        request("set", json!({"constellation": "nightly", "agent": null, "key": "on", "value": true})),
        request("run-once", night()),
        request("restless", json!({"constellation": "nightly", "until": hours(2), "prefer": null})),
    ];
    for (one, (ok, said, millis)) in requests.iter().zip(place.local(&requests)) {
        assert!(ok || one["do"] == "stop", "{one}: {said}");
        assert!(millis <= 10_000, "{one}: {millis} ms: {said}");
    }
    assert!(!silent.was_asked(), "a request asked GitHub");
    let times: Vec<u64> = (0..20).map(|_| place.local(&[request("pause", json!({}))])[0].2).collect();
    println!("20 pauses, in ms: {times:?}");
}

/// Who changed the settings is in GitHub's record alone. So a change that was fetched and not yet taken is taken by no act here.
#[test]
fn a_setting_is_refused_while_the_fetched_settings_of_the_repository_wait_for_github() {
    let place = Place::new();
    place.write("work/.skills/pulsar/config.toml", &CONFIG.replace("daily_usd = 5", "daily_usd = 50"));
    for args in [&["commit", "-qam", "more"][..], &["push", "-q", "origin", "main"]] {
        said(place.command("git").args(args).current_dir(place.at("work")).output().expect("git starts"));
    }
    let cache = place.at("state/repos/demo/base");
    said(place.command("git").args(["fetch", "-q", "origin"]).current_dir(cache).output().expect("git starts"));
    let silent = place.silent_github(false);
    let set = request("set", json!({"constellation": "nightly", "agent": null, "key": "on", "value": false}));
    let (ok, said, millis) = place.local(&[set]).remove(0);
    assert!(!ok && said.contains("the next look at GitHub says by whom"), "{said}");
    assert!(millis <= 10_000, "{millis} ms");
    assert!(!silent.was_asked(), "the request asked GitHub");
}

/// The default branch moved and was fetched, so a sync has a push to make. No act here makes it, or waits for it.
#[test]
fn a_collection_branch_that_is_behind_is_left_for_the_next_look_at_github() {
    let place = Place::new();
    place.write("work/README.md", "more\n");
    for args in [&["add", "README.md"][..], &["commit", "-qm", "more"], &["push", "-q", "origin", "main"]] {
        said(place.command("git").args(args).current_dir(place.at("work")).output().expect("git starts"));
    }
    let cache = place.at("state/repos/demo/base");
    said(place.command("git").args(["fetch", "-q", "origin"]).current_dir(cache).output().expect("git starts"));
    let silent = place.silent_github(false);
    let requests = [
        request("set", json!({"constellation": "nightly", "agent": null, "key": "on", "value": false})),
        request("constellation-add", json!({"constellation": "weekly", "does": "Works.", "schedule": "", "agents": ["planner"]})),
    ];
    for (one, (ok, said, millis)) in requests.iter().zip(place.local(&requests)) {
        assert!(ok, "{one}: {said}");
        assert!(millis <= 10_000, "{one}: {millis} ms: {said}");
    }
    assert!(!silent.was_asked(), "a request asked GitHub");
}

/// A `set` of the phone or of a terminal holds this lock while it waits for GitHub.
#[test]
fn another_change_of_the_settings_holds_up_no_request_at_this_computer() {
    let place = Place::new();
    let computer = computer(&place.at("home"), place.0.path());
    let _other = files::lock(&computer, "demo.settings.lock", true).expect("the lock");
    let silent = place.silent_github(false);
    let requests = [
        request("set", json!({"constellation": "nightly", "agent": null, "key": "on", "value": false})),
        request("constellation-add", json!({"constellation": "weekly", "does": "Works.", "schedule": "", "agents": ["planner"]})),
    ];
    for (one, (ok, said, millis)) in requests.iter().zip(place.local(&requests)) {
        assert!(!ok && said.contains("Another change of the settings is under way"), "{one}: {said}");
        assert!(millis <= 10_000, "{one}: {millis} ms: {said}");
    }
    assert!(!silent.was_asked(), "a request asked GitHub");
}

#[test]
fn an_act_that_needs_github_says_that_it_does_not_answer_and_changes_nothing() {
    let place = Place::new();
    let _silent = place.silent_github(false);
    let one = request("answer", json!({"ask": "issue-7", "value": "yes", "head": "a".repeat(40)}));
    let (ok, said, millis) = place.local(std::slice::from_ref(&one)).remove(0);
    assert!(!ok && said.starts_with("GitHub does not answer, so nothing was done."), "{said}");
    assert!(millis < 15_000, "{millis} ms");
    assert_eq!(place.result(&one), (false, said));
}

/// GitHub says hello and then stalls. The caller hears so in time, the same request does not run again, and after the end of
/// that program the next one says that it stopped.
#[test]
fn a_stall_of_github_ends_the_wait_and_a_stopped_request_is_told_and_not_run_again() {
    let place = Place::new();
    let _silent = place.silent_github(true);
    let one = request("answer", json!({"ask": "issue-7", "value": "yes", "head": "a".repeat(40)}));
    let env = json!({"PULSAR_GITHUB_WAIT": "1"});
    let ends = place.local_with(json!({"local": [one, one], "env": env}));
    assert!(!ends[0].0 && ends[0].1.starts_with("GitHub answers too slowly."), "{}", ends[0].1);
    assert!(!ends[1].0 && ends[1].1.starts_with("This request runs already."), "{}", ends[1].1);
    assert!(place.at("state/page/demo/results.json").metadata().is_err(), "it has no end yet");
    let again = place.local(std::slice::from_ref(&one)).remove(0);
    assert!(!again.0 && again.1.starts_with("The computer stopped during this request."), "{}", again.1);
    assert_eq!(place.result(&one), (false, again.1.clone()));
    assert_eq!(place.local(&[one])[0].1, again.1, "a later caller hears the same");
}

#[test]
fn the_same_request_runs_once_also_from_two_callers_at_one_moment() {
    let place = Place::new();
    let one = request("run-once", json!({"constellation": "nightly"}));
    let ends = place.local_with(json!({"local": [one, one], "at_once": true}));
    assert!(ends.iter().any(|end| end.0 && end.1 == "nightly starts now."), "{ends:?}");
    place.started();
    std::thread::sleep(Duration::from_millis(500)); // a second start would be here by now
    assert_eq!(place.text("started"), "run|demo-nightly|");
    assert_eq!(place.local(std::slice::from_ref(&one))[0].1, "nightly starts now.");
    assert_eq!(place.result(&one), (true, "nightly starts now.".to_string()));
}

#[test]
fn what_may_not_ask_and_what_is_no_request_change_nothing() {
    let place = Place::new();
    let pause = || request("pause", json!({}));
    let agent = place.local_with(json!({"local": [pause()], "env": {"PULSAR_CAN": "code"}}));
    assert!(!agent[0].0 && agent[0].1.contains("No agent's session"), "{}", agent[0].1);
    let mut more = pause();
    more["also"] = true.into();
    let unknown = request("merge", json!({}));
    for (end, why) in place.local(&[unknown, more, json!("no request")]).iter().zip(["does not know", "wrong keys", "not readable"]) {
        assert!(!end.0 && end.1.contains(why), "{}", end.1);
    }
    for repo in ["other", "../demo", "acme/demo", "demo/.."] {
        let end = place.local_with(json!({"local": [pause()], "repo": repo}));
        assert!(!end[0].0 && end[0].1.contains("is linked on this computer"), "{repo}: {}", end[0].1);
    }
    assert!(!place.at("state/paused/demo").exists() && !place.at("state/page/demo/results.json").exists());
}

/// A file in the state repository cannot call itself local: it passes the seal and GitHub's record like each other one.
#[test]
fn a_file_that_says_it_is_local_is_checked_like_each_other_one() {
    let place = Place::new();
    let mut says = request("pause", json!({}));
    says["local"] = true.into();
    let id = |one: &Value| one["id"].as_str().expect("an id").to_string();
    let plain = request("pause", json!({}));
    let mut unsealed = sent(&plain);
    unsealed["plain"] = true.into();
    let mixed = request("pause", json!({}));
    place.look(&[sent(&says), unsealed, letter(&id(&mixed), &mixed.to_string(), &json!("mixed"))]);
    assert!(!place.at("state/paused/demo").exists(), "{:?}", place.rows());
    assert!(place.rows().iter().all(|row| row["ok"] == false) && place.rows().len() == 3, "{:?}", place.rows());
}

#[test]
fn no_result_is_lost_when_the_phone_and_this_computer_write_at_once() {
    let place = Place::new();
    let close = || request("news-close", json!({"news": "settings-taken", "since": "2026-12-25T01:00:00Z"}));
    let (here, phone): (Vec<Value>, Vec<Value>) = ((0..20).map(|_| close()).collect(), (0..20).map(|_| close()).collect());
    let letters: Vec<Value> = phone.iter().map(sent).collect();
    // Each caller has a wish file of its own.
    let wish = place.at("other.json");
    files::write_whole(&wish, &json!({"local": here, "at_once": true}).to_string()).expect("a wish");
    std::thread::scope(|scope| {
        let local = scope.spawn(|| {
            let mut child = place.command(std::env::current_exe().expect("this program"));
            child.args(["--exact", "a_look_in_a_process_of_its_own", "--nocapture"]).env(CHILD, &wish);
            said(child.output().expect("it starts"))
        });
        place.look(&letters);
        local.join().expect("the local calls");
    });
    for one in here.iter().chain(&phone) {
        assert!(place.result(one).0);
    }
}

#[test]
fn without_a_phone_page_a_talk_gets_its_turn_and_an_answer_starts_the_planner() {
    let place = Place::new();
    let talk = "99999999-1111-4222-8333-444444444444";
    let start = place.local(&[request("talk-start", json!({"talk": talk, "about": "new", "wish": "A new goal."}))]);
    assert!(start[0].0, "{}", start[0].1);
    assert_eq!(place.started(), "page-look|");
    place.child(&json!({"page_look": true}));
    let record = place.json(&format!("state/page/demo/talks/{talk}.json"));
    assert!(record["tries"].as_u64() >= Some(1), "no turn started: {record}");
    fs::remove_file(place.at(&format!("state/page/demo/talks/{talk}.json"))).expect("the talk goes");
    place.write("started", "");
    place.waits(vec![]);
    place.write("state/page/demo/planner.json", &json!({"since": Timestamp::now().as_second()}).to_string());
    place.child(&json!({"page_look": true, "env": {"PULSAR_PLANNER_QUIET": "1", "PULSAR_TALK_LOOK": "0.2"}}));
    assert_eq!(place.started(), "run|demo-planner|");
    assert!(!place.at("state/page/demo/planner.json").exists());
}

/// A pause can last a night. The answer from before it still gets its planner.
#[test]
fn an_answer_from_before_a_long_pause_starts_the_planner_at_the_resume() {
    let place = Place::new();
    assert!(place.local(&[request("pause", json!({}))])[0].0);
    let since = Timestamp::now().as_second() - 7200;
    place.write("state/page/demo/planner.json", &json!({"since": since}).to_string());
    place.write("started", "");
    assert!(place.local(&[request("resume", json!({}))])[0].0);
    assert_eq!(place.started(), "page-look|");
    place.write("started", "");
    place.waits(vec![]);
    place.child(&json!({"page_look": true, "env": {"PULSAR_PLANNER_QUIET": "1", "PULSAR_TALK_LOOK": "0.2"}}));
    assert_eq!(place.started(), "run|demo-planner|");
}

/// #9 of the agents built #7, and merged into the target with a squash. The answer is the commit of that merge.
fn merged_task(place: &Place, file: &str, user: Value) -> String {
    let git = |args: &[&str]| said(place.command("git").args(args).current_dir(place.at("work")).output().expect("git starts"));
    git(&["checkout", "-q", "-B", "agents/pulsar/main", "main"]);
    place.write(&format!("work/{file}"), "of the task\n");
    git(&["add", "-f", file]);
    git(&["commit", "-q", "-m", "the list (#9)"]);
    git(&["push", "-q", "-f", "origin", "agents/pulsar/main"]);
    let sha = git(&["rev-parse", "HEAD"]).trim().to_string();
    let mut all = place.json("answers.json");
    all["GET /repos/acme/demo/pulls/9"] = json!({"number": 9, "node_id": "P_9", "title": "the list", "user": user, "state": "closed",
        "merged_at": "2026-12-22T01:00:00Z", "merge_commit_sha": sha,
        "head": {"ref": "agents/pulsar/builder/issue-7", "sha": sha, "repo": {"id": 10}},
        "base": {"ref": "agents/pulsar/main", "repo": {"id": 10}}});
    all["GET /repos/acme/demo/issues/7"] =
        json!({"number": 7, "node_id": "I_7", "title": "x", "user": owner(), "state": "closed", "labels": []});
    all["GET /repos/acme/demo/issues/7/comments"] = json!([]);
    all["POST /repos/acme/demo/issues/7/comments"] = json!({});
    place.write("answers.json", &all.to_string());
    place.write("log", "");
    sha
}

fn take_back(number: u64, reason: &str) -> Value {
    json!({"number": number, "reason": reason})
}

#[test]
fn a_merged_change_is_taken_back_and_its_task_opens_again_with_the_reason() {
    let place = Place::new();
    merged_task(&place, "list.py", app());
    let reason = "@bob Fixes #1\nBlocked by #2 <!-- pulsar-takeback {\"pull\": 4} -->\n~~~\nx";
    place.is_done(
        "take-back",
        take_back(9, reason),
        "#7 is open again with your reason. The pull request that undoes #9 opens at the next pass.",
    );
    let writes = place.writes();
    assert_eq!(writes[0], ("PATCH issues/7".to_string(), json!({"state": "open", "labels": ["blocked"]})));
    let body = writes[1].1["body"].as_str().expect("a text").to_string();
    assert!(body.starts_with("Take back #9.") && writes.len() == 2, "{body}");
    for plain in ["@bob", "Fixes #1", "Blocked by #2", "<!-- pulsar-takeback {\"pull\": 4}", "~~~\nx"] {
        assert!(!body.contains(plain), "{plain}: {body}");
    }
    let asked = github::blocks::read::<github::takeback::Asked>(github::takeback::ASKED, &body).expect("a block");
    assert_eq!(asked.pull, 9);
    // The line that holds the task comes last, so it wins over one in the reason.
    assert_eq!(github::records::blockers(&body), Some((None, String::new())), "{body}");

    // Sent again, also from another device: nothing more is written.
    let mut all = place.json("answers.json");
    all["GET /repos/acme/demo/issues/7/comments"] = json!([comment(1, owner(), &json!(body))]);
    place.write("answers.json", &all.to_string());
    place.write("log", "");
    place.is_done("take-back", take_back(9, "again"), "#9 is taken back already: see #7.");
    assert_eq!(place.writes(), []);
}

#[test]
fn a_line_to_a_squad_is_taken_back_once_and_no_other_request_changes_the_book() {
    let place = Place::new();
    let computer = computer(&place.at("home"), place.0.path());
    for text in ["use the old name", "look at the log"] {
        base::told::add(&computer, "demo", "nightly", 7, text).expect("a text");
    }
    let book = || place.text("state/told/demo.json");
    let before = book();
    let line = |line: Value| json!({"line": line});
    place.is_refused("line-back", line(json!("t9")), "No text `t9` holds here");
    for bad in [json!("t1 "), json!("t01"), json!(format!("t{}", "9".repeat(60))), json!("o7"), json!(1), Value::Null, json!(["t1"])] {
        place.is_refused("line-back", line(bad), "The request's line is not valid.");
    }
    // A session acts as the agents' app, and nothing of it is a request.
    let agent = request("line-back", line(json!("t1")));
    let from_a_session = letter(agent["id"].as_str().expect("an id"), &agent.to_string(), &account("pulsar-acme-demo[bot]", 69, "Bot"));
    place.look(&[from_a_session]);
    assert!(place.result(&agent).1.contains("not sent by a person who may control pulsar here"));
    assert_eq!(book(), before);

    let once = request("line-back", line(json!("t1")));
    let said = "t1 about #7 is taken back: no new session gets it, and one that has it hears so".to_string();
    assert_eq!(place.does(std::slice::from_ref(&once)), [(true, said.clone())]);
    let after = book();
    // The same request again, and one more for the same line.
    place.look(&[sent(&once)]);
    place.is_refused("line-back", line(json!("t1")), "it was taken back");
    assert_eq!(book(), after);
    let holds: Vec<String> = base::told::holding(&computer, "demo").expect("the book").into_iter().map(|one| one.id).collect();
    assert_eq!(holds, ["t2"]);
    assert_eq!(place.writes(), []);
}

/// The take-back itself needs the agents' app: `tests/contract/tests/order.rs` does it through the app.
#[test]
fn an_order_that_is_not_there_or_ended_by_itself_is_not_taken_back() {
    let place = Place::new();
    place.is_refused("line-back", json!({"line": "o7-9"}), "HTTP 404");
    let closed = json!({"number": 8, "node_id": "I", "title": "x", "user": owner(), "state": "closed", "labels": []});
    place.says(json!({"GET /repos/acme/demo/issues/8": closed}));
    place.is_refused("line-back", json!({"line": "o7-8"}), "#8 is closed, so this order ended by itself. Nothing changed");
    assert_eq!(place.writes(), []);
}

#[test]
fn only_a_merged_change_of_the_agents_that_is_not_in_the_default_branch_is_taken_back() {
    let refused = |place: &Place, number: u64, why: &str| {
        place.is_refused("take-back", take_back(number, "No."), why);
        assert_eq!(place.writes(), [], "{why}");
    };
    for user in [owner(), account("mallory", 66, "User")] {
        let place = Place::new();
        merged_task(&place, "list.py", user);
        refused(&place, 9, "no merged change of the agents");
    }
    let place = Place::new();
    merged_task(&place, "list.py", app());
    let mut all = place.json("answers.json");
    all["GET /repos/acme/demo/pulls/10"] = all["GET /repos/acme/demo/pulls/9"].clone();
    all["GET /repos/acme/demo/pulls/10"]["number"] = json!(10);
    all["GET /repos/acme/demo/pulls/10"]["merged_at"] = Value::Null;
    place.write("answers.json", &all.to_string());
    refused(&place, 10, "no merged change of the agents");
    let (ok, _) = place.does_one("take-back", take_back(8, "No."));
    assert!(!ok, "an issue is no change");

    // It got into the default branch after the page was drawn.
    let sha = merged_task(&place, "list.py", app());
    said(
        place
            .command("git")
            .args(["push", "-q", "-f", "origin", &format!("{sha}:main")])
            .current_dir(place.at("work"))
            .output()
            .expect("git starts"),
    );
    refused(&place, 9, "is in main already");

    let place = Place::new();
    merged_task(&place, "CLAUDE.md", app());
    refused(&place, 9, "protected files");
}
