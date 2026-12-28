//! The switch of the supervisor in the local app, and its "off" as the phone page sends it, from outside.
use std::thread;
use std::time::Duration;

use contract::page::{now, time};
use contract::stage::{Stage, config};
use contract::{World, world};
use serde_json::{Value, json};

use crate::app_repositories::{App, opened, request};

/// Starts the unit's command, as systemd does, but with the PATH of the case: pulsar leaves each temporary folder out of a
/// unit's PATH, and the stand-ins of a case are in one.
const SYSTEMD_RUN: &str = r#"echo "$*" >> "$(dirname "$0")/../started"
while case "$1" in --*) true ;; *) false ;; esac; do shift; done
"$@" >/dev/null 2>&1 </dev/null &"#;

/// A linked repository with the app open. What the app starts apart runs for real.
fn linked() -> (Stage, App) {
    let mut world: World = world!(&config());
    std::fs::remove_file(world.path("bin/systemd-run")).expect("the stand-in");
    world.program("systemd-run", SYSTEMD_RUN);
    world.set("PULSAR_OFF_GRACE", "30");
    let mut stage = Stage::new(world);
    stage.world.sync();
    std::fs::create_dir_all(stage.world.path("state/bin")).expect("the folder of the program");
    stage.world.replace_installed(); // the app starts the installed program
    stage.world.plays("supervisor", json!([{"until": "go", "report": "Done."}]));
    let app = opened(&mut stage.world);
    (stage, app)
}

fn on(app: &App, repo: &str, hours: &str) -> Value {
    app.post("/repositories/supervise", &[("Repo", repo), ("Hours", hours)])
}

fn off(app: &App, started: &str) -> Value {
    app.post("/repositories/supervise-off", &[("Repo", "demo"), ("Started", started)])
}

fn card(app: &App) -> Value {
    app.ask("GET", "/repositories/list", &[])["repos"][0]["supervisor"].clone()
}

fn supervisors(world: &World) -> usize {
    world.sessions().iter().filter(|one| one["agent"] == "supervisor").count()
}

/// Let the session end, and wait until the program let go of its lock.
fn over(world: &World) {
    world.write("go", "");
    world.wait_for("the end of the program", || {
        let status = world.pulsar(&["supervisor", "off"]);
        format!("{status:?}").contains("no supervisor of demo is on")
    });
}

fn fault(answer: &Value) -> &str {
    answer["fault"].as_str().unwrap_or_else(|| panic!("no fault: {answer}"))
}

/// A request of the page, as the app's own copy of the page sends it.
fn ask_page(app: &App, id: u32, started: &str) -> Value {
    let body = json!({
        "v": 1, "id": format!("00000000-0000-0000-0000-{id:012}"), "made": time(now()),
        "do": "supervisor-off", "started": started,
    })
    .to_string();
    let head = format!("X-Session: {}\r\nContent-Length: {}\r\n", app.session, body.len());
    // `request` ends the head with an empty line, so the body follows it.
    let answer = request_with_body(app.port, "/request?repo=demo", &head, &body);
    serde_json::from_str(answer.split_once("\r\n\r\n").expect("a body").1).expect("JSON")
}

fn request_with_body(port: u16, address: &str, head: &str, body: &str) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("the app listens");
    write!(stream, "POST {address} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{head}\r\n{body}").expect("the app takes it");
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

/// Covers: supervisor
#[test]
fn the_switch_starts_one_supervisor_and_off_ends_only_the_time_that_was_seen() {
    let (stage, app) = linked();
    let world = &stage.world;
    assert_eq!(card(&app)["on"], false);
    // Two presses at once.
    let answers: Vec<Value> = thread::scope(|scope| {
        let presses = [scope.spawn(|| on(&app, "demo", "8")), scope.spawn(|| on(&app, "demo", "8"))];
        presses.into_iter().map(|press| press.join().expect("an answer")).collect()
    });
    assert!(answers.iter().any(|answer| answer["done"].is_string()), "{answers:?}");
    world.wait_for("the session", || supervisors(world) == 1);
    let shown = card(&app);
    assert_eq!((&shown["on"], &shown["failed"]), (&json!(true), &Value::Null), "{shown}");
    assert!(shown["until"].is_string(), "{shown}");
    let started = shown["started"].as_str().expect("its start").to_string();
    assert!(fault(&on(&app, "demo", "4")).contains("is on already"));
    // The page of the squads and the phone read this.
    let state = app.ask("GET", "/look?repo=demo", &[])["supervisor"].clone();
    assert_eq!((&state["on"], &state["started"]), (&json!(true), &json!(started)), "{state}");

    // An "off" of another time ends nothing.
    assert!(fault(&off(&app, "2026-01-01T00:00:00Z")).contains("has ended"));
    let refused = ask_page(&app, 1, "2026-01-01T00:00:00Z");
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(card(&app)["on"], true);

    let done = ask_page(&app, 2, &started);
    assert_eq!(done["ok"], true, "{done}");
    let ending = card(&app);
    assert_eq!((&ending["on"], &ending["ending"]), (&json!(false), &json!(true)), "{ending}");
    // The session still has some time, and "on" says so.
    assert!(fault(&on(&app, "demo", "4")).contains("still ends its last time"));
    let again = ask_page(&app, 3, &started);
    assert!(again["ok"] == false && again["text"].as_str().is_some_and(|text| text.contains("nothing changed")), "{again}");
    assert!(fault(&off(&app, &started)).contains("nothing changed"));
    over(world);
    assert_eq!(supervisors(world), 1, "two presses, and one supervisor");
    // It runs in a unit of its own, so it goes on after the app has stopped.
    assert!(
        std::fs::read_to_string(world.path("started")).unwrap_or_default().contains("--unit=pulsar-supervisor-demo "),
        "{}",
        std::fs::read_to_string(world.path("started")).unwrap_or_default()
    );

    // A later time goes on after the "off" of the earlier one. A time is named by the second of its start, so the later
    // one starts in another second.
    thread::sleep(Duration::from_millis(1100));
    std::fs::remove_file(world.path("go")).expect("the sign of the first session");
    assert!(on(&app, "demo", "4")["done"].is_string());
    assert!(fault(&off(&app, &started)).contains("has ended"));
    let later = card(&app);
    assert_eq!(later["on"], true, "{later}");
    assert!(off(&app, later["started"].as_str().expect("its start"))["done"].is_string());
    over(world);
}

/// Covers: supervisor
#[test]
fn a_start_that_cannot_run_shows_the_reason_of_the_command() {
    let (stage, app) = linked();
    stage.world.lock_elsewhere("supervisor");
    let asked = std::time::Instant::now();
    let answer = on(&app, "demo", "4");
    // The answer has the reason, or the card gets it: the screen reads it for some seconds.
    stage.world.wait_for("the reason", || card(&app)["failed"].is_string());
    assert!(asked.elapsed().as_secs() < 10, "{answer}");
    let shown = card(&app);
    assert!(shown["failed"].as_str().is_some_and(|why| why.contains("is taken")), "{shown}");
    assert_eq!(supervisors(&stage.world), 0);
}

/// Covers: supervisor
#[test]
fn nothing_starts_without_a_length_a_linked_repository_and_a_session() {
    let (mut stage, app) = linked();
    for hours in ["0", "5", "48", "-4", "four"] {
        let answer = request(
            app.port,
            "POST",
            "/repositories/supervise",
            &format!("X-Session: {}\r\nX-Repo: demo\r\nX-Hours: {hours}\r\n", app.session),
        );
        assert!(answer.contains("404 ") || answer.contains("\"fault\""), "{hours}: {answer}");
    }
    assert!(fault(&on(&app, "other", "4")).contains("other"));
    let words = "X-Repo: demo\r\nX-Hours: 4\r\nX-Started: 2026-01-01T00%3A00%3A00Z\r\n";
    let strange = format!("X-Session: {}\r\nOrigin: http://evil.example\r\n{words}", app.session);
    for address in ["/repositories/supervise", "/repositories/supervise-off"] {
        for head in [words, &strange] {
            let answer = request(app.port, "POST", address, head);
            assert!(answer.starts_with("HTTP/1.1 404 "), "{address}: {answer}");
        }
    }
    assert!(!stage.world.path("state/supervisor/demo.json").exists());
    // An agent's session gets no app.
    stage.world.set("PULSAR_CAN", "code");
    let opened = stage.world.pulsar(&["open"]);
    assert_ne!(opened.code, Some(0), "{opened:?}");
}

/// What systemd says of a unit that is there already, as when two presses meet.
///
/// Covers: supervisor
#[test]
fn a_unit_that_is_there_already_is_said_as_on_already() {
    let world: World = world!(&config());
    std::fs::remove_file(world.path("bin/systemd-run")).expect("the stand-in");
    world.program("systemd-run", "echo 'Unit pulsar-supervisor-demo.service was already loaded' >&2; exit 1");
    let mut stage = Stage::new(world);
    stage.world.sync();
    let app = opened(&mut stage.world);
    assert!(fault(&on(&app, "demo", "4")).contains("is on already"));
}
