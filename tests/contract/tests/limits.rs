//! A usage limit that names its end, and the last minutes of a run: what starts no session.
use std::fs;

use contract::world::CONFIG;
use contract::{World, json_file, world};
use serde_json::{Value, json};

fn squad() -> World {
    built(world!())
}

/// The same, where `command` builds the project before each session.
fn squad_with_setup(command: &str) -> World {
    let setup = format!("[environment]\nsetup = \"{command}\"\nsetup_sandbox = false\nsetup_roles = [\"code\"]\n");
    built(world!(&format!("{CONFIG}{setup}")))
}

fn built(world: World) -> World {
    for name in ["zoe", "max", "ann"] {
        world.agent(name, "code");
    }
    world.constellation("squad", "agents = [\"zoe\", \"max\"]\n");
    world.constellation("night", "agents = [\"ann\"]\n");
    world.sync();
    for name in ["max", "ann"] {
        world.plays(name, json!([idle()]));
    }
    world
}

fn idle() -> Value {
    json!({"report": "nothing to do"})
}

/// The message of a limit that ends `seconds` from now.
fn limit(world: &World, seconds: i64) -> String {
    let said = world.command("date".as_ref()).args(["+%s"]).output().expect("date starts");
    let now: i64 = String::from_utf8_lossy(&said.stdout).trim().parse().expect("seconds");
    format!("Claude AI usage limit reached|{}", now + seconds)
}

fn summary(world: &World, id: &str) -> String {
    world.runs(id).pop().expect("a record")["summary"].as_str().unwrap_or_default().to_string()
}

/// `other-zoe`: a second repository on this computer, with its own name, agents and account. The stand-in gives a token for
/// `acme/demo` alone, so both entries lead there.
fn another_repository(world: &World) {
    let mut routine = json_file(&world.path("state/routines/demo-zoe.json"));
    (routine["id"], routine["repo"]) = (json!("other-zoe"), json!("other"));
    world.write("state/routines/other-zoe.json", &routine.to_string());
    for name in ["config/demo.app.env", "config/demo.app.pem", "config/demo/agents/zoe.md"] {
        let text = fs::read_to_string(world.path(name)).expect("a file of the first repository");
        world.write(&name.replace("/demo", "/other"), &text);
    }
    world.write("state/setup/other.json", r#"{"ready": "2026-12-24"}"#);
}

#[test]
fn after_a_limit_no_session_of_its_account_starts_before_it_ends() {
    let world = squad();
    another_repository(&world);
    world.plays("zoe", json!([{"dies": limit(&world, 3600)}, idle()]));
    world.pulsar(&["run", "demo-squad"]);
    assert_eq!(world.worked(), ["zoe"], "the next agent of the pass started");
    assert!(summary(&world, "demo-squad").contains("the usage limit of its account holds until "));
    world.pulsar(&["run", "demo-night"]);
    world.pulsar(&["run", "demo-zoe"]);
    world.pulsar(&["run", "other-zoe"]);
    assert_eq!(world.worked(), ["zoe"], "a second constellation, an agent alone or a second repository started");
    let status = world.pulsar(&["status"]);
    assert!(status.out.contains("its account waits until "), "{status:?}");

    // The same repository with another account goes on.
    world.write("home/.claude-two/.credentials.json", "{}");
    world.write("state/accounts/other", &format!("{}\n", world.path("home/.claude-two").display()));
    let ran = world.pulsar(&["run", "other-zoe"]);
    assert_eq!((ran.code, world.worked().len()), (Some(0), 2), "{ran:?}");

    // Only a person at a terminal ends the wait.
    world.pulsar(&["resume", "demo"]);
    world.pulsar(&["run", "demo-night"]);
    assert_eq!(world.worked().len(), 2, "a resume with nobody at a terminal ended the wait");
    let resumed = world.at_terminal(&["resume", "demo"], "");
    assert!(resumed.out.contains("waits for its usage limit no more"), "{resumed:?}");
    world.pulsar(&["run", "demo-night"]);
    assert_eq!(world.worked().len(), 3);
    assert!(!world.pulsar(&["status"]).out.contains("waits until"));
}

#[test]
fn a_restless_run_goes_on_when_the_limit_ends_and_its_cut_session_too() {
    let world = squad();
    // The session ran, and its last words are the message.
    // Enough seconds that the first session of a slow computer still starts before the end.
    let said = limit(&world, 15);
    let ends: f64 = said.rsplit('|').next().and_then(|second| second.parse().ok()).expect("its end");
    world.plays("zoe", json!([{"error": true, "text": said}, idle()]));
    let ran = world.pulsar(&["restless", "squad", "--hours", "1"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let sessions = world.sessions();
    assert_eq!(world.worked(), ["zoe", "zoe", "max"], "{ran:?}");
    let at = |turn: usize| sessions[turn]["at"].as_f64().expect("its time");
    assert!(at(0) < ends && at(1) >= ends, "it did not wait for the limit: {ran:?}");
    assert_eq!((&sessions[1]["resumed"], &sessions[1]["work"]), (&json!(true), &sessions[0]["work"]));
    assert!(format!("{}{}", ran.out, ran.err).contains("demo-zoe: the cut session goes on"), "{ran:?}");
}

#[test]
fn a_restless_run_that_ends_before_the_limit_does_ends_at_once() {
    let world = squad();
    world.plays("zoe", json!([{"dies": limit(&world, 7200)}]));
    let ran = world.pulsar(&["restless", "squad", "--hours", "1"]);
    assert_eq!((ran.code, world.sessions().len()), (Some(0), 1), "{ran:?}");
    let why = summary(&world, "demo-squad");
    assert!(why.contains("the usage limit of its account holds until ") && why.contains(", and its time is over at "), "{why}");
}

#[test]
fn a_stop_and_a_pause_end_the_wait_for_a_limit() {
    let world = squad();
    world.plays("zoe", json!([{"dies": limit(&world, 3600)}]));
    for (command, why) in [(["stop", "squad"], "stopped by the person"), (["pause", "demo"], "the repository is paused")] {
        let mut run = world.start(&["restless", "squad", "--hours", "2"]);
        world.wait_for("the wait", || world.path("state/active/demo-squad.json").exists() && !world.sessions().is_empty());
        std::thread::sleep(std::time::Duration::from_secs(2));
        assert!(run.goes_on());
        assert_eq!(world.pulsar(&command).code, Some(0));
        let ran = run.end();
        assert_eq!((ran.code, world.sessions().len()), (Some(0), 1), "{ran:?}");
        assert!(summary(&world, "demo-squad").contains(why), "{}", summary(&world, "demo-squad"));
    }
}

#[test]
fn words_about_a_limit_and_times_that_cannot_be_true_set_no_wait() {
    let world = squad();
    let quoted = format!("The log says: {}", limit(&world, 3600));
    let scenes = [
        json!({"text": limit(&world, 3600), "report": limit(&world, 3600)}),
        json!({"error": true, "text": quoted}),
        json!({"dies": limit(&world, -3600)}),
        json!({"dies": limit(&world, 9 * 24 * 3600)}),
        json!({"dies": "You've hit your weekly limit · resets 3pm (Mars/Olympus)"}),
        json!({"dies": "Claude usage limit reached"}),
    ];
    for (turn, scene) in scenes.into_iter().enumerate() {
        let mut all = vec![idle(); turn];
        all.push(scene.clone());
        world.plays("zoe", json!(all));
        world.pulsar(&["run", "demo-squad"]);
        assert_eq!(world.worked()[2 * turn..], ["zoe", "max"], "{scene}");
    }
}

#[test]
fn a_damaged_note_of_the_wait_starts_no_session_and_says_so() {
    let world = squad();
    world.plays("zoe", json!([{"dies": limit(&world, 3600)}, idle()]));
    world.pulsar(&["run", "demo-zoe"]);
    let note = fs::read_dir(world.path("state/limits")).expect("the notes").flatten().next().expect("a note").path();
    fs::write(note, "soon").expect("a damaged note");
    for start in [["run", "demo-squad"], ["run", "demo-zoe"]] {
        let ran = world.pulsar(&start);
        assert_ne!(ran.code, Some(0), "{ran:?}");
        assert!(summary(&world, start[1]).contains("is damaged"), "{ran:?} {:#?}", world.runs(start[1]));
    }
    assert_eq!(world.sessions().len(), 1);
    world.at_terminal(&["resume", "demo"], "");
    world.pulsar(&["run", "demo-zoe"]);
    assert_eq!(world.sessions().len(), 2, "`pulsar resume` removes it");
}

#[test]
fn with_less_than_10_minutes_left_no_session_starts() {
    let world = squad();
    world.plays("zoe", json!([idle()]));
    let ran = world.pulsar(&["restless", "squad", "--hours", "0.1"]);
    assert_eq!((ran.code, world.sessions().len()), (Some(0), 0), "{ran:?}");
    let why = summary(&world, "demo-squad");
    assert!(why.contains("less than 10 minutes of its time are left"), "{why}");
}

/// The setup command can take minutes, so the limit is asked again after it.
#[test]
fn a_limit_that_came_during_the_setup_starts_no_session() {
    // The first setup waits until the case lets it go. Those after it do not.
    let world = squad_with_setup("if mkdir ../../../first 2>/dev/null; then until [ -e ../../../go ]; do sleep 0.05; done; fi");
    world.plays("ann", json!([{"dies": limit(&world, 3600)}]));
    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the setup", || world.path("state/runs/first").exists());
    world.pulsar(&["run", "demo-night"]);
    assert_eq!(world.worked(), ["ann"]);
    world.write("state/runs/go", "");
    let ran = run.end();
    assert_eq!(world.worked(), ["ann"], "a session started after the setup: {ran:?}");
    let why = summary(&world, "demo-squad");
    assert!(why.contains("the usage limit of its account holds until "), "{why}");
    assert!(summary(&world, "demo-zoe").contains("the usage limit of its account holds until "));
}

#[test]
fn with_less_than_10_minutes_left_after_the_setup_no_session_starts() {
    let world = squad_with_setup("sleep 20");
    // 612 seconds: more than 10 minutes before the setup, and less after it.
    let ran = world.pulsar(&["restless", "squad", "--hours", "0.17"]);
    assert_eq!((ran.code, world.sessions().len()), (Some(0), 0), "{ran:?}");
    let why = summary(&world, "demo-squad");
    assert!(why.contains("less than 10 minutes of its time are left"), "{why}");
}
