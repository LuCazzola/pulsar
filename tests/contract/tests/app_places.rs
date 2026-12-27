//! The screen Places of the local app, asked as its page asks it: over HTTP, with a session that `pulsar open` gave. The
//! other computer and its container program are the stand-ins of the places.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::time::{Duration, Instant};

use contract::{World, world};
use serde_json::{Value, json};

use crate::places::{ENGINE, with_far};

/// `ssh` to a computer that wants a passphrase: the check of the login and each command without a terminal fail.
const LOCKED: &str = r#"
for last; do case $last in -G) exit 0 ;; -O) exit 1 ;; esac; done
echo 'zofia@big: Permission denied (publickey).' >&2
exit 255"#;

struct App {
    port: String,
    session: String,
}

impl App {
    fn open(world: &mut World) -> App {
        let told = world.path("told");
        world.program("browser", &format!("echo \"$1\" >'{}'", told.display()));
        for (name, value) in [("DISPLAY", ":0"), ("BROWSER", "browser"), ("PULSAR_APP_IDLE_SECONDS", "20")] {
            world.set(name, value);
        }
        let opened = world.pulsar(&["open"]);
        assert_eq!(opened.code, Some(0), "{opened:?}");
        let page = std::fs::read_to_string(told).expect("the browser was told");
        let page = std::fs::read_to_string(page.trim()).expect("the page that leads to the app");
        let address = page.split("http://127.0.0.1:").nth(1).expect("its address");
        let (port, code) = address.split('"').next().and_then(|one| one.split_once("/#")).expect("a port and a code");
        let mut app = App { port: port.into(), session: String::new() };
        let (status, body) = app.request("POST", "/session", &[("X-Code", code)]);
        assert_eq!(status, 200, "{body}");
        app.session = serde_json::from_str::<Value>(&body).expect("a session")["session"].as_str().expect("its text").into();
        app
    }

    fn request(&self, method: &str, address: &str, headers: &[(&str, &str)]) -> (u16, String) {
        let mut stream = TcpStream::connect(format!("127.0.0.1:{}", self.port)).expect("the app listens");
        let host = [("Host", format!("127.0.0.1:{}", self.port))];
        let host = host.iter().filter(|_| !headers.iter().any(|(name, _)| *name == "Host"));
        let mut asked = format!("{method} {address} HTTP/1.1\r\n");
        for (name, value) in headers.iter().copied().chain(host.map(|(name, value)| (*name, value.as_str()))) {
            asked += &format!("{name}: {value}\r\n");
        }
        stream.write_all(format!("{asked}\r\n").as_bytes()).expect("the request goes");
        let mut answer = String::new();
        stream.read_to_string(&mut answer).expect("an answer");
        let status = answer.split(' ').nth(1).and_then(|status| status.parse().ok()).expect("a status");
        (status, answer.split_once("\r\n\r\n").map_or_else(String::new, |(_, body)| body.into()))
    }

    fn state(&self) -> Value {
        let (status, body) = self.request("GET", "/places", &[("X-Session", &self.session)]);
        assert_eq!(status, 200, "{body}");
        serde_json::from_str(&body).expect("the state")
    }

    /// One act, to its end: whether it went well, and all that it said.
    fn act(&self, act: &Value) -> (bool, String) {
        let (status, body) = self.request("POST", "/act", &[("X-Session", &self.session), ("X-Act", &encoded(act))]);
        assert_eq!(status, 200, "{act}: {body}");
        let mut answer: Value = serde_json::from_str(&body).expect("an answer");
        if answer["started"] == json!(true) {
            let end = Instant::now() + Duration::from_secs(40);
            while answer["ok"].is_null() || answer["started"] == json!(true) {
                assert!(Instant::now() < end, "no end of {act}: {}", self.state());
                std::thread::sleep(Duration::from_millis(50));
                answer = self.state()["work"].clone();
            }
        }
        let lines = answer["lines"].as_array().expect("its lines").iter().filter_map(Value::as_str);
        (answer["ok"] == json!(true), lines.collect::<Vec<_>>().join("\n"))
    }

    fn place(&self, name: &str) -> Value {
        let state = self.state();
        let found = state["list"].as_array().expect("the places").iter().find(|one| one["name"] == name);
        found.unwrap_or_else(|| panic!("no place {name}: {state}")).clone()
    }
}

fn encoded(act: &Value) -> String {
    act.to_string().bytes().map(|byte| format!("%{byte:02X}")).collect()
}

fn image() -> String {
    format!("small=busybox@sha256:{}", "0".repeat(64))
}

/// A place at the other computer, as the form of the app sends it.
fn far(name: &str) -> Value {
    json!({"act": "add", "name": name, "ssh": "zofia@big", "folder": "~/jobs", "engine": "podman", "images": [image()],
           "projects": ["acme/demo"]})
}

fn with(mut act: Value, key: &str, value: Value) -> Value {
    act[key] = value;
    act
}

fn limit_of(place: &Value, name: &str) -> Value {
    let found = place["limits"].as_array().expect("its limits").iter().find(|one| one["name"] == name);
    found.expect("the limit")["value"].clone()
}

/// Covers: place
/// A person adds a place on this computer and one over SSH. Each has the careful limits of the terminal, the test shows
/// each line of its verdict, and `pulsar place list` shows the same places.
#[test]
fn a_place_that_the_app_adds_is_the_place_of_the_terminal() {
    let mut world = world!();
    with_far(&world);
    // With no systemd, pulsar starts a job of this computer itself. Its `PATH` has no folder of the stand-ins, so the
    // container program stands in the state of pulsar.
    world.set("PULSAR_NO_SYSTEMCTL", "1");
    world.write("state/bin/podman", &format!("#!/bin/sh\n{ENGINE}\n"));
    std::fs::set_permissions(world.path("state/bin/podman"), std::fs::Permissions::from_mode(0o755)).expect("it can start");
    let app = App::open(&mut world);
    assert_eq!(app.state()["list"], json!([]));
    let here = json!({"act": "add", "name": "near", "engine": "podman", "images": [image()], "projects": ["acme/demo"]});
    for act in [here, far("far")] {
        let (ok, said) = app.act(&act);
        assert!(ok && said.contains("is ready") && said.contains("pass  the job ran to its end"), "{said}");
    }
    let image = image();
    let add = ["place", "add", "typed", "--project", "acme/demo", "--box", "podman", "--image", &image, "--ssh", "zofia@big"];
    let typed = world.at_terminal(&[&add[..], &["--folder", "~/jobs"]].concat(), "");
    assert_eq!(typed.code, Some(0), "{typed:?}");
    let (here, place, typed) = (app.place("near"), app.place("far"), app.place("typed"));
    assert_eq!((here["kind"].as_str(), place["kind"].as_str()), (Some("here"), Some("ssh")));
    for name in ["jobs", "hours", "gpus", "gpu_hours_week", "disk_gb"] {
        assert_eq!(limit_of(&place, name), limit_of(&typed, name), "{name}");
    }
    assert_eq!((&place["state"], &place["tested"], &place["login"]), (&json!("ready"), &json!("passed"), &Value::Null));
    assert_eq!(place["shares"][0]["project"], "acme/demo");
    let verdict = place["verdict"].as_array().expect("its verdict");
    assert!(verdict.len() > 8 && verdict.iter().all(|line| line[0] == json!(true)), "{verdict:?}");
    let listed = world.pulsar(&["place", "list"]);
    assert_eq!(listed.lines_with(&[" ready ", "acme/demo"]).len(), 3, "{listed:?}");

    // A change of the box after its test: the place takes no job until the next one.
    let file = world.path("config/places/far.toml");
    let text = std::fs::read_to_string(&file).expect("the file");
    std::fs::write(&file, text.replace("zofia@big", "zofia@other")).expect("a change");
    let place = app.place("far");
    assert_eq!((&place["state"], &place["tested"]), (&json!("not tested"), &json!("changed")), "{place}");
    assert!(place["why"].as_str().is_some_and(|why| why.contains("did not pass the test")), "{place}");
    let (ok, said) = app.act(&json!({"act": "test", "name": "far"}));
    assert!(ok, "{said}");
    assert_eq!(app.place("far")["state"], "ready");

    // A file with a fault is shown, and is not used.
    world.write("config/places/typed.toml", "kind = \"cloud\"\n");
    let fault = app.state()["faults"][0].clone();
    assert!(fault["name"] == "typed" && fault["why"].as_str().is_some_and(|why| why.contains("kind")), "{fault}");
}

/// Covers: place
/// The limits and a share change, a job is stopped, and a place with a job stays. What is no number changes nothing.
#[test]
fn the_app_changes_limits_and_shares_and_stops_a_job_before_it_removes_a_place() {
    let mut world = world!();
    with_far(&world);
    let app = App::open(&mut world);
    let (ok, said) = app.act(&far("far"));
    assert!(ok, "{said}");
    let job = json!({"id": "j00000001", "asked": "2026-12-27T00:00:00+00:00", "name": "train", "run": ["true"], "hours": 1.0,
                     "results": "out", "repo": "demo", "place": "far", "state": "queued"});
    world.write("state/jobs/j00000001/job.json", &job.to_string());

    let (ok, said) = app.act(&json!({"act": "limit", "name": "far", "limits": ["hours=12", "gpus=2"]}));
    assert!(ok && said.contains("hours: 24 -> 12"), "{said}");
    let share = json!({"act": "share", "name": "far", "project": "acme/other", "jobs": "1", "gpu_hours_week": "5"});
    let (ok, said) = app.act(&share);
    assert!(ok, "{said}");
    let place = app.place("far");
    assert_eq!((limit_of(&place, "hours"), limit_of(&place, "gpus"), &place["tested"]), (json!(12.0), json!(2.0), &json!("passed")));
    assert!(place["shares"].as_array().expect("its shares").iter().any(|one| one["project"] == "acme/other"), "{place}");
    assert_eq!((&place["active"], &place["jobs"][0]["id"]), (&json!(1), &json!("j00000001")), "{place}");

    let file = world.path("config/places/far.toml");
    let before = std::fs::read(&file).expect("the file");
    let wrong = [
        json!({"act": "limit", "name": "far", "limits": ["hours=-1"]}),
        json!({"act": "limit", "name": "far", "limits": ["hours=soon"]}),
        json!({"act": "limit", "name": "far", "limits": ["hours="]}),
        json!({"act": "limit", "name": "far", "limits": []}),
        with(share.clone(), "jobs", json!("")),
        with(share.clone(), "gpu_hours_week", json!("-1")),
        with(share, "project", json!("--all")),
    ];
    for act in wrong {
        let (ok, said) = app.act(&act);
        assert!(!ok, "{act}: {said}");
        assert_eq!(std::fs::read(&file).expect("the file"), before, "{act}");
    }

    let (ok, said) = app.act(&json!({"act": "remove", "name": "far"}));
    assert!(!ok && said.contains("j00000001"), "{said}");
    assert!(file.exists());
    let (ok, said) = app.act(&json!({"act": "stop", "job": "j00000001"}));
    assert!(ok && said.contains("is being stopped"), "{said}");
    assert_eq!(app.place("far")["jobs"][0]["stopping"], true);
    let (ok, said) = app.act(&json!({"act": "stop", "job": "../../x"}));
    assert!(!ok, "{said}");
    world.write("state/jobs/j00000001/job.json", &with(job, "state", json!("stopped")).to_string());
    let (ok, said) = app.act(&json!({"act": "remove", "name": "far"}));
    assert!(ok && !file.exists(), "{said}");
}

/// Covers: place
/// The network needs the typed nickname, no option of `ssh` or `sbatch` gets into a file, a folder that leads to a login
/// makes no place ready, and a new place needs each number.
#[test]
fn the_app_refuses_what_the_terminal_refuses() {
    let mut world = world!();
    with_far(&world);
    let app = App::open(&mut world);
    for (name, key, value) in [
        ("a", "ssh", json!("-oProxyCommand=true")),
        ("b", "account", json!("x --wrap=true")),
        ("c", "folder", json!("~/jobs --x")),
        ("d", "jobs", json!("")),
        ("e", "hours", json!("-1")),
        ("f", "hours", json!("NaN")),
        ("g", "gpus", json!("-1")),
    ] {
        let (ok, said) = app.act(&with(far(name), key, value.clone()));
        assert!(!ok, "{key} {value}: {said}");
        assert!(!world.path(&format!("config/places/{name}.toml")).exists(), "{key} {value}");
    }

    for typed in ["", "yes"] {
        let name = format!("open{typed}");
        let (ok, said) = app.act(&with(with(far(&name), "network", json!(true)), "typed", json!(typed)));
        assert!(!ok && said.contains("network is not allowed"), "{said}");
        assert_eq!(app.place(&name)["state"], "not tested");
    }
    let (ok, said) = app.act(&json!({"act": "test", "name": "open", "typed": "openyes"}));
    assert!(!ok, "{said}");

    std::fs::create_dir(world.path("far/.ssh")).expect("the keys there");
    symlink(world.path("far/.ssh"), world.path("far/corpus")).expect("a link to them");
    let (ok, said) = app.act(&with(far("keys"), "data", json!(["corpus=~/corpus"])));
    assert!(!ok && said.contains("opens a home folder or a login"), "{said}");
    assert_eq!(app.place("keys")["state"], "not tested");

    world.program("ssh", LOCKED);
    let (ok, said) = app.act(&far("locked"));
    assert!(!ok && said.contains("pulsar place login locked"), "{said}");
    let place = app.place("locked");
    assert_eq!((&place["state"], &place["login"]), (&json!("needs a login"), &json!("pulsar place login locked")), "{place}");
}

/// Only the page of the person asks: no request without its session, from another site or with a word too many does a
/// thing, and an agent's session neither opens the app nor serves it.
#[test]
fn only_the_person_asks_the_app_to_act() {
    let mut world = world!();
    with_far(&world);
    let app = App::open(&mut world);
    let act = encoded(&far("far"));
    let origin = "http://example.com";
    for headers in [
        &[("X-Act", act.as_str())][..],
        &[("X-Act", &act), ("X-Session", "guessed")],
        &[("X-Act", &act), ("X-Session", &app.session), ("Origin", origin)],
        &[("X-Act", &act), ("X-Session", &app.session), ("Host", "example.com")],
        &[("X-Session", &app.session)],
        &[("X-Act", &encoded(&with(far("far"), "extra", json!(1)))), ("X-Session", &app.session)],
        &[("X-Act", &encoded(&json!({"act": "trust", "name": "far"}))), ("X-Session", &app.session)],
        &[("X-Act", "%zz"), ("X-Session", &app.session)],
    ] {
        let (status, body) = app.request("POST", "/act", headers);
        assert_eq!(status, 404, "{headers:?}: {body}");
    }
    assert_eq!(app.request("GET", "/places", &[]).0, 404);
    assert!(!world.path("config/places").exists(), "a refused request wrote a place");

    world.set("PULSAR_CAN", "code");
    for args in [&["open"][..], &["open", "--serve"]] {
        let ran = world.pulsar(args);
        assert!(ran.code == Some(1) && ran.err.contains("an agent session does not run it"), "{ran:?}");
    }
}
