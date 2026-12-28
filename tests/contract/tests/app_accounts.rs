//! The screen Accounts of the local app, asked as its page asks it: over HTTP, with a session that `pulsar open` gave.
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;

use contract::world::CONFIG;
use contract::{World, world};
use serde_json::{Value, json};

pub(crate) struct App {
    port: String,
    pub(crate) session: String,
}

impl App {
    pub(crate) fn open(world: &mut World) -> App {
        let told = world.path("told");
        world.program("browser", &format!("echo \"$1\" >'{}'", told.display()));
        for (name, value) in [("DISPLAY", ":0"), ("BROWSER", "browser"), ("PULSAR_APP_IDLE_SECONDS", "10")] {
            world.set(name, value);
        }
        let opened = world.pulsar(&["open"]);
        assert_eq!(opened.code, Some(0), "{opened:?}");
        let page = fs::read_to_string(told).expect("the browser was told");
        let page = fs::read_to_string(page.trim()).expect("the page that leads to the app");
        let address = page.split("http://127.0.0.1:").nth(1).expect("its address");
        let (port, code) = address.split('"').next().and_then(|one| one.split_once("/#")).expect("a port and a code");
        let mut app = App { port: port.into(), session: String::new() };
        let (status, body) = app.request("POST", "/session", &[("X-Code", code)]);
        assert_eq!(status, 200, "{body}");
        app.session = serde_json::from_str::<Value>(&body).expect("a session")["session"].as_str().expect("its text").into();
        app
    }

    pub(crate) fn post(&self, address: &str, headers: &[(&str, &str)], body: &str) -> String {
        let mut stream = TcpStream::connect(format!("127.0.0.1:{}", self.port)).expect("the app listens");
        let mut asked = format!("POST {address} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n", self.port);
        for (name, value) in headers {
            asked += &format!("{name}: {value}\r\n");
        }
        stream.write_all(format!("{asked}\r\n{body}").as_bytes()).expect("the request goes");
        let mut answer = String::new();
        stream.read_to_string(&mut answer).expect("an answer");
        answer.split_once("\r\n\r\n").map_or_else(String::new, |(_, body)| body.into())
    }

    pub(crate) fn request(&self, method: &str, address: &str, headers: &[(&str, &str)]) -> (u16, String) {
        self.exchange(method, address, headers, "")
    }

    fn exchange(&self, method: &str, address: &str, headers: &[(&str, &str)], body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(format!("127.0.0.1:{}", self.port)).expect("the app listens");
        let mut asked = format!("{method} {address} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n", self.port);
        for (name, value) in headers {
            asked += &format!("{name}: {value}\r\n");
        }
        stream.write_all(format!("{asked}\r\n{body}").as_bytes()).expect("the request goes");
        let mut answer = String::new();
        stream.read_to_string(&mut answer).expect("an answer");
        let status = answer.split(' ').nth(1).and_then(|status| status.parse().ok()).expect("a status");
        (status, answer.split_once("\r\n\r\n").map_or_else(String::new, |(_, body)| body.into()))
    }

    fn view(&self) -> Value {
        let (status, body) = self.request("GET", "/accounts", &[("X-Session", &self.session)]);
        assert_eq!(status, 200, "{body}");
        assert!(!body.contains("PLANTED"), "a part of a login file left the computer: {body}");
        serde_json::from_str(&body).expect("the view")
    }

    fn repo(&self, name: &str) -> Value {
        let view = self.view();
        let found = view["repos"].as_array().expect("the repositories").iter().find(|one| one["repo"] == name);
        found.unwrap_or_else(|| panic!("no repository {name}: {view}")).clone()
    }

    pub(crate) fn send(&self, act: &Value) -> (u16, String) {
        let encoded: String = act.to_string().bytes().map(|byte| format!("%{byte:02X}")).collect();
        self.request("POST", "/act", &[("X-Session", &self.session), ("X-Act", &encoded)])
    }

    /// A request of the squads, with its body.
    pub(crate) fn send_body(&self, address: &str, body: &str) -> (u16, String) {
        let length = body.len().to_string();
        self.exchange("POST", address, &[("X-Session", &self.session), ("Content-Length", &length)], body)
    }

    /// Whether the act went well, and what it said.
    pub(crate) fn act(&self, act: &Value) -> (bool, String) {
        let (status, body) = self.send(act);
        assert_eq!(status, 200, "{act}: {body}");
        assert!(!body.contains("PLANTED"), "{body}");
        let answer: Value = serde_json::from_str(&body).expect("an answer");
        (answer["ok"] == json!(true), answer["lines"][0].as_str().expect("a line").into())
    }
}

/// The constellation `squad` of one agent, a second account, and a token in the folder of each.
fn linked(config: &str) -> World {
    let world = world!(config);
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    for folder in ["home/.claude", "home/.claude-two"] {
        let token = json!({"claudeAiOauth": {"accessToken": "sk-ant-oat01-PLANTED0123456789"}});
        world.write(&format!("{folder}/.credentials.json"), &token.to_string());
    }
    world
}

fn note_of_wait(world: &World, folder: &str) -> String {
    let account = world.path(folder).display().to_string();
    format!("state/limits/{}", account.replace('%', "%25").replace('/', "%2F"))
}

fn in_an_hour(world: &World) -> String {
    let seconds = world.command("date".as_ref()).args(["+%s"]).output().expect("date starts").stdout;
    let now: i64 = String::from_utf8_lossy(&seconds).trim().parse().expect("seconds");
    json!({"until": now + 3600}).to_string()
}

#[test]
fn the_screen_shows_each_account_and_moves_a_repository_to_another_one() {
    let mut world = linked(&format!("{CONFIG}[budget]\ndaily_usd = 60\n"));
    world.pulsar(&["run", "demo-squad"]);
    let app = App::open(&mut world);
    let demo = app.repo("demo");
    let two = world.path("home/.claude-two").display().to_string();
    assert_eq!((&demo["logged_in"], &demo["usual"], &demo["others"]), (&json!(true), &json!(true), &json!([two])), "{demo}");
    let rows = &demo["spending"]["rows"];
    assert_eq!(rows[0], json!({"name": "All of it", "today": "$0.50", "week": "$0.50"}), "{demo}");
    let squad = json!({"name": "squad", "today": "$0.50", "week": "$0.50"});
    assert!(rows.as_array().is_some_and(|rows| rows.contains(&squad)), "{demo}");
    assert_eq!(demo["spending"]["budget"], "The budget of a day is $60.00.", "{demo}");
    assert!(demo["meaning"].as_str().is_some_and(|words| words.contains("subscription")), "{demo}");

    let (ok, said) = app.act(&json!({"act": "account", "repo": "demo", "folder": two}));
    assert!(ok && said.contains("the next session"), "{said}");
    assert_eq!(app.repo("demo")["folder"], json!(two));
    let units = fs::read_dir(world.path("units")).expect("the timers");
    let named = units.flatten().filter_map(|unit| fs::read_to_string(unit.path()).ok()).any(|unit| unit.contains(&two));
    assert!(named, "no timer names {two}");
}

#[test]
fn an_account_without_a_login_shows_the_command_and_a_cost_that_nobody_knows_is_not_0() {
    let mut world = linked(CONFIG);
    let none = world.path("home/nobody");
    fs::create_dir_all(&none).expect("a folder");
    world.write("state/accounts/demo", &format!("{}\n", none.display()));
    let line = json!({"agent": "zoe", "by": "", "at": "2999-01-01T00:00:00", "usd": null, "ended": true});
    world.write("state/spent/demo.json", &json!({"x": line}).to_string());
    let app = App::open(&mut world);
    let demo = app.repo("demo");
    assert_eq!(demo["logged_in"], json!(false), "{demo}");
    assert!(demo["login_step"].as_str().is_some_and(|step| step.starts_with("Run in a terminal")), "{demo}");
    assert_eq!(demo["spending"]["rows"][0]["today"], "not known", "{demo}");
}

#[test]
fn a_usage_limit_shows_who_waits_and_the_person_ends_it() {
    let mut world = linked(CONFIG);
    let note = note_of_wait(&world, "home/.claude");
    world.write(&note, &in_an_hour(&world));
    let app = App::open(&mut world);
    let demo = app.repo("demo");
    assert_eq!(demo["wait"]["repos"], json!(["demo"]), "{demo}");
    assert!(demo["wait"]["until"].as_str().is_some_and(|until| until.contains(':')), "{demo}");
    let (ok, said) = app.act(&json!({"act": "wait", "repo": "demo"}));
    assert!(ok && said.contains("no more"), "{said}");
    assert!(!world.path(&note).exists());
    assert_eq!(app.repo("demo")["wait"], Value::Null);
}

#[test]
fn a_damaged_note_or_ledger_shows_its_fault_and_the_rest_stays() {
    let mut world = linked(CONFIG);
    world.write("state/spent/demo.json", "{");
    world.write(&note_of_wait(&world, "home/.claude"), "soon");
    let app = App::open(&mut world);
    let demo = app.repo("demo");
    assert_eq!(demo["logged_in"], json!(true), "{demo}");
    let fault = |part: &str| demo[part]["fault"].as_str().unwrap_or_default().to_string();
    assert!(fault("spending").contains("Delete the file to start at 0"), "{demo}");
    assert!(fault("wait").contains("`pulsar resume`"), "{demo}");
}

#[test]
fn an_act_takes_only_what_the_screen_offered() {
    let mut world = linked(CONFIG);
    let app = App::open(&mut world);
    let elsewhere = world.path("home/elsewhere");
    fs::create_dir_all(&elsewhere).expect("a folder");
    fs::write(elsewhere.join(".credentials.json"), "{}").expect("a file");
    let elsewhere = elsewhere.display().to_string();
    let (ok, said) = app.act(&json!({"act": "account", "repo": "demo", "folder": elsewhere}));
    assert!(!ok && said.contains("not one that this screen offers"), "{said}");
    for repo in ["other", "", "../demo"] {
        let (ok, said) = app.act(&json!({"act": "wait", "repo": repo}));
        assert!(!ok && said.contains("not linked"), "{repo}: {said}");
    }
    let (status, _) = app.send(&json!({"act": "account", "repo": "demo", "folder": elsewhere, "harness": "x"}));
    assert_eq!(status, 404);
    let (status, _) = app.request("POST", "/act", &[("X-Act", "%7B%7D")]);
    assert_eq!(status, 404);
    assert!(!world.path("state/accounts/demo").exists());
}

/// The acts are done by the app's process alone, and no session of an agent starts or opens one.
#[test]
fn a_session_of_an_agent_gets_no_app_that_could_change_an_account_or_end_a_wait() {
    let mut world = linked(CONFIG);
    let note = note_of_wait(&world, "home/.claude");
    world.write(&note, &in_an_hour(&world));
    world.set("PULSAR_CAN", "code");
    for words in [&["open"][..], &["open", "--serve"]] {
        let ran = world.pulsar(words);
        assert!(ran.code != Some(0) && ran.err.contains("an agent session does not run it"), "{ran:?}");
    }
    world.pulsar(&["resume", "demo"]);
    assert!(world.path(&note).exists(), "an agent session ended the wait");
}
