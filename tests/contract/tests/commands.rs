//! The first commands of a person: `sync`, `list`, `status`, `logs`, and `pause` with `resume`.
use contract::{World, json_file, world};
use serde_json::json;

/// A repository whose timers are there.
fn synced() -> World {
    let world = world!().with_reporter();
    let ran = world.pulsar(&["sync"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    world
}

/// The record of a run that ended, as `pulsar run` leaves it.
fn ran_before(world: &World, id: &str, stamp: &str, outcome: &str, summary: &str) {
    let record = json!({"id": id, "started": "2026-12-23T07:00:00", "ended": "2026-12-23T07:10:00", "outcome": outcome, "session_id": format!("session-{stamp}"),
                        "summary": summary, "sessions": [], "cost_usd": 1.5});
    world.write(&format!("state/runs/{id}/{stamp}/meta.json"), &record.to_string());
}

#[test]
fn sync_makes_the_timers_that_the_team_asks_for() {
    let world = synced();
    let routine = json_file(&world.path("state/routines/demo-morning.json"));
    assert_eq!(
        (&routine["repo"], &routine["agents"], &routine["target"]),
        (&json!("demo"), &json!(["reporter"]), &json!("agents/pulsar/main"))
    );
    let timer = std::fs::read_to_string(world.path("units/pulsar-demo-morning.timer")).expect("the timer");
    assert!(timer.lines().any(|line| line == "OnCalendar=*-*-* 07:00:00 Europe/Rome"), "{timer}");
    let told = world.systemctl();
    assert!(told.iter().any(|call| call.contains("enable --now pulsar-demo-morning.timer")), "{told:?}");
    assert!(!world.path("units/pulsar-demo-reporter.timer").exists(), "an agent with no time of its own has no timer");
    let collect = world.git(&["-C", &world.path("demo.git").display().to_string(), "rev-parse", "agents/pulsar/main"], "");
    assert_eq!(collect, world.main(), "the branch that the agents' work merges into starts at the default branch");

    // The person takes the constellation away, and its timer goes too.
    std::fs::remove_file(world.path("config/demo/constellations/morning.toml")).expect("it was there");
    assert_eq!(world.pulsar(&["sync"]).code, Some(0));
    assert!(!world.path("units/pulsar-demo-morning.timer").exists() && !world.path("state/routines/demo-morning.json").exists());
    let told = world.systemctl();
    assert!(told.iter().any(|call| call.contains("disable --now pulsar-demo-morning.timer")), "{told:?}");
}

#[test]
fn list_shows_each_routine_with_its_time_and_its_last_result() {
    let world = synced();
    ran_before(&world, "demo-morning", "20261222-070000", "success", "fine");
    ran_before(&world, "demo-morning", "20261223-070000", "budget", "spent");
    let ran = world.pulsar(&["list"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(ran.lines_with(&["demo-morning", "*-*-* 07:00:00 Europe/Rome", "budget", "2026-12-23T07:00:00"]).len(), 1, "{}", ran.out);
    assert_eq!(ran.lines_with(&["demo-reporter"]).len(), 1, "{}", ran.out);
}

#[test]
fn status_shows_the_settings_that_the_agents_run_with() {
    let world = synced();
    let ran = world.pulsar(&["status"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(ran.lines_with(&["morning", "*-*-* 07:00:00 Europe/Rome"]).len(), 1, "{}", ran.out);
    assert_eq!(ran.lines_with(&["reporter", "opus", "5 min"]).len(), 1, "{}", ran.out);
    // A setting on this computer alone counts, and the line says so.
    assert_eq!(world.pulsar(&["set", "reporter.model", "haiku"]).code, Some(0));
    let ran = world.pulsar(&["status", "demo"]);
    assert_eq!(ran.lines_with(&["reporter", "haiku", "5 min"]).len(), 1, "{}", ran.out);
    assert_ne!(world.pulsar(&["status", "nobody-knows"]).code, Some(0));
}

#[test]
fn logs_show_the_last_runs_and_their_reports() {
    let world = synced();
    ran_before(&world, "demo-morning", "20261221-070000", "success", "the first");
    ran_before(&world, "demo-morning", "20261222-070000", "error", "the second\nwith two lines");
    ran_before(&world, "demo-morning", "20261223-070000", "success", "the third");
    let ran = world.pulsar(&["logs", "demo-morning", "-n", "2"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(ran.lines_with(&["20261222-070000", "error", "session-20261222-070000"]).len(), 1, "{}", ran.out);
    let place = |text: &str| ran.out.find(text);
    assert!(place("with two lines") < place("the third") && place("with two lines").is_some(), "{}", ran.out);
    assert_eq!(place("the first"), None, "two runs were asked for");
    assert_ne!(world.pulsar(&["logs", "demo-nothing"]).code, Some(0));
}

#[test]
fn pause_holds_one_repository_until_resume() {
    let world = synced();
    let (note, on) = (world.path("state/paused/demo"), world.pulsar(&["list"]).out);
    let ran = world.pulsar(&["pause", "acme/demo"]);
    assert_eq!((ran.code, note.is_file()), (Some(0), true), "{ran:?}");
    assert_ne!(world.pulsar(&["list"]).out, on, "`list` does not show the pause");
    // A name that is not known pauses nothing, and says so.
    assert_ne!(world.pulsar(&["pause", "other"]).code, Some(0));
    assert!(!world.path("state/paused/other").exists());
    // With no name it is the repository of the folder.
    assert_eq!((world.pulsar(&["resume"]).code, note.exists()), (Some(0), false));
    assert_eq!(world.pulsar(&["list"]).out, on);
}
