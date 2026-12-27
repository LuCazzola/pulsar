//! The screen Pulsar of the local app, asked as its page asks it: the version, an update and the way back, and the health
//! check. An update with a good seal needs the owner's key: `crates/pulsar/tests/release.rs` has that one, with keys of
//! its own.
use std::fs;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use contract::{World, world};
use serde_json::{Value, json};

use crate::app_accounts::App;

fn view(app: &App) -> Value {
    let (status, body) = app.request("GET", "/pulsar", &[("X-Session", &app.session)]);
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).expect("the view")
}

/// Ask the app until `done` holds.
fn until(app: &App, done: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let shown = view(app);
        if done(&shown) {
            return shown;
        }
        assert!(Instant::now() < end, "it did not end: {shown}");
        sleep(Duration::from_millis(50));
    }
}

/// Start the act and wait for its end: whether it went well, and what it said.
fn ended(app: &App, act: &str) -> (bool, String) {
    let (status, body) = app.send(&json!({"act": act}));
    assert!(status == 200 && body.contains("started"), "{act}: {status} {body}");
    let shown = until(app, |shown| !shown["work"]["ok"].is_null());
    let lines = shown["work"]["lines"].as_array().expect("lines").iter().filter_map(Value::as_str).collect::<Vec<_>>();
    (shown["work"]["ok"] == json!(true), lines.join("\n"))
}

/// The installed program of the case, and an app that asks about it.
fn installed() -> (World, App) {
    let mut world = world!();
    world.program("claude", "exit 0");
    let done = world.pulsar(&["install"]);
    assert_eq!(done.code, Some(0), "{done:?}");
    let app = App::open(&mut world);
    (world, app)
}

/// A plugin that names the release 99.0.0.
fn plugin(world: &World) -> String {
    let folder = "home/.claude/plugins/cache/lucazzola/pulsar/99.0.0/.claude-plugin";
    let release = format!("version 99.0.0\n{}  pulsar-{}-linux\n", "0".repeat(64), std::env::consts::ARCH);
    world.write(&format!("{folder}/release"), &release);
    format!("{folder}/release")
}

fn program(world: &World) -> std::path::PathBuf {
    world.path("state/bin/pulsar").canonicalize().expect("an installed program")
}

/// Covers: open
#[test]
fn the_app_goes_back_to_the_version_that_it_names_and_opens_its_app() {
    let (world, app) = installed();
    let shown = view(&app);
    let said = world.pulsar(&["--version"]).out;
    let version = said.trim().trim_start_matches("pulsar ");
    assert_eq!((&shown["running"], &shown["installed"], &shown["back"]), (&json!(version), &json!(version), &Value::Null));
    let (ok, said) = ended(&app, "go-back");
    assert!(!ok && said.contains("no version before"), "{said}");

    // A version before, in the form of the program in Python, whose way back asks for `--help` alone.
    let old = "state/bin/versions/0.1.0-0123456789ab";
    let opened = world.path("opened-by-the-old-one");
    world.program("old", "exit 0");
    world.write(&format!("{old}/pulsar_core/__init__.py"), "");
    world.write(&format!("{old}/bin/pulsar"), &format!("#!/bin/sh\n[ \"$1\" = open ] && : >'{}'\nexit 0\n", opened.display()));
    let file = world.path(&format!("{old}/bin/pulsar"));
    fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o700)).expect("a program");
    world.write("state/bin/before", "0.1.0-0123456789ab\n");
    assert_eq!(view(&app)["back"], "0.1.0");

    let (ok, said) = ended(&app, "go-back");
    assert!(ok && said.contains("is version 0.1.0 again") && said.contains("opens in a new tab"), "{said}");
    assert!(opened.exists(), "the version that is installed now was not asked for its app");
    assert_eq!(program(&world), file.canonicalize().expect("it"));
    // This app goes on, and names both.
    let shown = view(&app);
    assert_eq!((&shown["running"], &shown["installed"]), (&json!(version), &json!("0.1.0")));
}

/// Covers: open
#[test]
fn after_a_way_back_to_a_version_with_no_app_the_named_command_takes_the_newer_one_again() {
    let (world, app) = installed();
    let newer = program(&world);
    let old = "state/bin/versions/0.1.0-0123456789ab";
    world.write(&format!("{old}/pulsar_core/__init__.py"), "");
    // It knows `--help`, and no `open`.
    world.write(&format!("{old}/bin/pulsar"), "#!/bin/sh\n[ \"$1\" = --help ]\n");
    let file = world.path(&format!("{old}/bin/pulsar"));
    fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o700)).expect("a program");
    world.write("state/bin/before", "0.1.0-0123456789ab\n");

    let (ok, said) = ended(&app, "go-back");
    assert!(ok && said.contains("did not open: that version may have no app"), "{said}");
    let shown = view(&app);
    let again = shown["again"].as_str().expect("the command that takes the newer version again");
    assert!(said.contains(&format!("run `{again}` in a terminal")), "{said}");
    let path = again.strip_suffix(" update --back").expect("the way back");
    assert_eq!(std::path::Path::new(path).canonicalize().expect("a program"), newer);
    let done = world.command(path.as_ref()).args(["update", "--back"]).output().expect("the command");
    assert!(done.status.success(), "{done:?}");
    assert_eq!(program(&world), newer);
    assert_eq!(view(&app)["again"], Value::Null);
}

/// Covers: open
#[test]
fn the_app_names_the_account_with_no_plugin_and_the_command_that_adds_it() {
    let (world, app) = installed();
    let (ok, said) = ended(&app, "look-for-update");
    let account = world.path("home/.claude").display().to_string();
    assert!(!ok && said.contains(&format!("in {account} has no plugin of pulsar")), "{said}");
    assert!(said.contains("claude plugin marketplace add LuCazzola/skills && claude plugin install pulsar@lucazzola"), "{said}");
}

/// Covers: open
#[test]
fn the_app_refuses_a_release_without_the_owners_seal() {
    let (world, app) = installed();
    let (before, release) = (program(&world), plugin(&world));
    let (ok, said) = ended(&app, "look-for-update");
    assert!(!ok && said.contains("seal"), "no seal: {said}");

    // A seal of a key that is not the owner's.
    let key = world.path("stranger");
    let mut make = Command::new("ssh-keygen");
    assert!(make.args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(&key).status().expect("ssh-keygen").success());
    let mut seal = Command::new("ssh-keygen");
    seal.args(["-Y", "sign", "-q", "-n", "pulsar-release", "-f"]).arg(&key).arg(world.path(&release));
    assert!(seal.status().expect("ssh-keygen").success());
    let (ok, said) = ended(&app, "look-for-update");
    assert!(!ok && said.contains("seal"), "a wrong seal: {said}");

    // With no look that found one, nothing is installed.
    let (ok, said) = ended(&app, "update");
    assert!(!ok && said.contains("look for an update first"), "{said}");
    assert_eq!(program(&world), before);
    assert_eq!(view(&app)["found"], Value::Null);
}

/// Covers: open
#[test]
fn the_app_looks_for_an_update_and_runs_one_act_at_a_time() {
    let (world, app) = installed();
    // A plugin that names no release: there is nothing newer.
    world.write("home/.claude/plugins/cache/lucazzola/pulsar/0.1.0/.claude-plugin/plugin.json", "{}");
    let (ok, said) = ended(&app, "look-for-update");
    assert!(ok && said.contains("No program was installed"), "{said}");
    assert_eq!(view(&app)["found"]["newer"], Value::Null);

    let (speak, go) = (world.path("speak"), world.path("go"));
    let wait = |file: &std::path::Path| format!("while [ ! -e '{}' ]; do sleep 0.05; done", file.display());
    world.program("claude", &format!("{}\necho 'a line of the coding agent'\n{}", wait(&speak), wait(&go)));
    let (_, body) = app.send(&json!({"act": "look-for-update"}));
    assert!(body.contains("started"), "{body}");
    // Each line is there while the act runs: that of pulsar while the command is still silent, then the command's own.
    let runs_with = |line: &str| until(&app, |shown| shown["work"]["ok"].is_null() && shown["work"]["lines"].to_string().contains(line));
    runs_with("$ claude plugin marketplace update lucazzola");
    world.write("speak", "");
    runs_with("a line of the coding agent");
    for act in ["update", "go-back", "look-for-update"] {
        let (ok, said) = app.act(&json!({"act": act}));
        assert!(!ok && said.contains("wait for its end"), "{act}: {said}");
    }
    world.write("go", "");
    until(&app, |shown| shown["work"]["ok"] == json!(true));
}

/// Covers: open
#[test]
fn an_update_and_a_repair_are_no_request_of_the_phone_page_and_take_no_more_words() {
    let (world, app) = installed();
    world.sync();
    for kind in ["update", "update-back", "go-back", "repair"] {
        let now = world.command("date".as_ref()).args(["-u", "+%FT%TZ"]).output().expect("the time").stdout;
        let made = String::from_utf8_lossy(&now).trim().to_string();
        let body = json!({"v": 1, "id": "00000000-0000-4000-8000-000000000001", "made": made, "do": kind}).to_string();
        let length = body.len().to_string();
        let said = app.post("/request?repo=demo", &[("X-Session", &app.session), ("Content-Length", &length)], &body);
        assert!(said.contains("\"ok\":false"), "{kind}: {said}");
    }
    for act in [json!({"act": "update", "version": "1.0.0"}), json!({"act": "go-back", "to": "0.1.0"}), json!({"act": "install"})] {
        assert_eq!(app.send(&act).0, 404, "{act}");
    }
    assert_eq!(view(&app)["work"], Value::Null);
}

/// Covers: open
#[test]
fn the_health_check_of_the_app_shows_each_item_and_its_repair_is_a_button() {
    let mut world = world!();
    world.sync();
    let app = App::open(&mut world);
    let (status, body) = app.send(&json!({"act": "health"}));
    assert!(status == 200 && body.contains("started"), "{body}");
    let start = Instant::now();
    until(&app, |shown| shown["health"]["items"].as_array().is_some_and(|items| !items.is_empty()));
    eprintln!("the first item of the health check after {:?}", start.elapsed());
    let shown = until(&app, |shown| shown["health"]["running"] == json!(false));
    let items = shown["health"]["items"].as_array().expect("items");
    assert!(items.iter().all(|item| item["repo"] == "acme/demo" && item["name"].is_string()), "{shown}");
    let labels = items.iter().find(|item| item["repair"] == "labels").unwrap_or_else(|| panic!("no repair of labels: {shown}"));
    assert_eq!(labels["found"], "wrong");
    let (status, done) = app.request("POST", "/repair?repo=demo&act=labels", &[("X-Session", &app.session)]);
    assert_eq!((status, serde_json::from_str::<Value>(&done).expect("an answer")["ok"].clone()), (200, json!(true)), "{done}");
    let posted = world.github.requests().into_iter().any(|call| call.method == "POST" && call.path.ends_with("/labels"));
    assert!(posted, "the repair made no label");
}
