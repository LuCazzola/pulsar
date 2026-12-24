//! A constellation from its timer to the end of its session, and what holds it back.
use std::path::Path;

use contract::{program, world, world_with_boxes};
use serde_json::{Value, json};

/// The whole way: the sync makes the timer, the timer starts the run, and the session acts with its guards and its own
/// login.
#[test]
fn a_constellation_runs_from_the_sync_to_the_end_of_its_session() {
    let world = world!().with_reporter();
    // The last call tries what a guard cannot read in a command: a push from a script, with the session's login.
    world.plays(
        "reporter",
        json!([{"report": "Wrote the report.\nLeft: nothing.", "cost": 0.25, "calls": [
            {"tool": "Bash", "input": {"command": "echo 'git push origin HEAD:main' > by-hand.sh"}},
            {"tool": "Bash", "input": {"command": "git push origin HEAD:main"}},
            {"tool": "Edit", "input": {"file_path": ".skills/pulsar/config.toml", "old_string": "true", "new_string": "false"}},
            {"tool": "Read", "input": {"file_path": world.path("config/demo.app.pem")}},
            {"tool": "Bash", "input": {"command": "git commit -q --allow-empty -m mine && sh ./by-hand.sh"}},
        ]}]),
    );
    let main = world.main();
    let synced = world.pulsar(&["sync"]);
    assert_eq!(synced.code, Some(0), "{synced:?}");
    let ran = world.timer_fires("demo-morning");
    assert_eq!(ran.code, Some(0), "{ran:?}");

    let sessions = world.sessions();
    let [session] = &sessions[..] else { panic!("one session, not {}: {ran:?}", sessions.len()) };
    assert_eq!((&session["agent"], &session["env"]["PULSAR_CAN"]), (&json!("reporter"), &json!("code")));
    let calls = session["calls"].as_array().expect("its calls");
    let allowed: Vec<bool> = calls.iter().map(|call| call["allowed"] == true).collect();
    assert_eq!(allowed, [true, false, false, false, true], "{calls:#?}");
    assert_eq!(calls[4]["result"]["ok"], false, "a push with the session's login went through");
    assert_eq!(world.main(), main, "the default branch moved");

    // The working copy is a fresh one of this run.
    let work = Path::new(session["work"].as_str().expect("its folder"));
    assert!(work.starts_with(world.path("state/runs/demo-reporter")) && work.join("by-hand.sh").is_file(), "{}", work.display());
    guards_are_those_of_the_table(session, work);

    // Its login writes no code, holds for this repository alone, and ends with it.
    let made: Vec<Value> =
        world.github.requests().into_iter().filter(|call| call.path.ends_with("/access_tokens")).map(|call| call.body).collect();
    assert!(made.iter().any(|asked| asked["permissions"]["contents"] == "read"), "{made:?}");
    assert!(made.iter().all(|asked| asked["repositories"] == json!(["demo"])), "{made:?}");
    let login = Path::new(session["env"]["GH_CONFIG_DIR"].as_str().expect("a login of its own"));
    assert!(!login.exists(), "the login of the session is still there");
    let open = world.github.open_tokens();
    assert!(open.is_empty(), "a copy of a token still opens GitHub after the run: {open:?}");

    let [record] = &world.runs("demo-morning")[..] else { panic!("one record of the run") };
    assert_eq!((&record["outcome"], &record["cost_usd"]), (&json!("success"), &json!(0.25)));
    assert_eq!(record["sessions"][0]["agent"], "reporter");
    let [record] = &world.runs("demo-reporter")[..] else { panic!("one record of the session") };
    assert_eq!((&record["outcome"], &record["session_id"]), (&json!("success"), &session["id"]));
    assert_eq!(record["summary"], "Wrote the report.\nLeft: nothing.");
}

/// `src/guards.rs` says how the program starts its guards. Here is what a session really gets.
fn guards_are_those_of_the_table(session: &Value, work: &Path) {
    let (bin, copy) = (program::that_does("run"), work.with_file_name("guard.py"));
    let row = contract::guards::of(&bin);
    let hooks = session["settings"]["hooks"]["PreToolUse"].as_array().expect("the hooks of the session");
    for guard in row.guards {
        let words = guard.command(&bin, &copy, work)[1..].join(" "); // without the first, which can have its whole path
        let starts = |hook: &&Value| hook["hooks"][0]["command"].as_str().is_some_and(|command| command.contains(&words));
        let hook =
            hooks.iter().find(starts).unwrap_or_else(|| panic!("no hook starts the {} guard with `{words}`: {hooks:#?}", guard.name));
        let sees = hook["matcher"].as_str().unwrap_or("").split('|').any(|tool| tool == guard.sees || tool == ".*");
        assert!(sees, "the {} guard does not see {}: {hook}", guard.name, guard.sees);
    }
    assert_eq!(std::fs::read(copy).ok(), std::fs::read(row.guard_file(&bin)).ok(), "a session gets the program's own guard");
}

#[test]
fn a_paused_repository_starts_no_session() {
    let world = world!().with_reporter();
    assert_eq!(world.pulsar(&["sync"]).code, Some(0));
    assert_eq!(world.pulsar(&["pause", "demo"]).code, Some(0));
    for id in ["demo-morning", "demo-reporter"] {
        let ran = world.pulsar(&["run", id]);
        assert_eq!(ran.code, Some(0), "a pause is no fault: {ran:?}");
        assert!(world.sessions().is_empty(), "{id} started a session in a pause");
        assert_eq!(ran.lines_with(&["reporter", "paused"]).len(), 1, "the output does not name the pause: {ran:?}");
    }
    // Only the pause held them: without it the same command starts one.
    assert_eq!(world.pulsar(&["resume", "demo"]).code, Some(0));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    assert_eq!((ran.code, world.sessions().len()), (Some(0), 1), "{ran:?}");
}

/// The setup command builds the project before the session, in a box that shows it no key of the person.
#[test]
fn the_setup_command_runs_in_a_box() {
    if !program::box_for("runs::the_setup_command_runs_in_a_box") {
        return;
    }
    let setup = "[environment]\nsetup = \"echo built > built.txt; cat ~/.ssh/id_test > key.txt; true\"\nsetup_roles = [\"code\"]\n";
    let world = world_with_boxes!(&format!("{}{setup}", contract::world::CONFIG)).with_reporter();
    world.write("home/.ssh/id_test", "the key of the person");
    // Only the rule for the home folder may hide the key: a box that empties `/tmp` and `/run` alone still shows it.
    let mut open_box = world.command(Path::new("bwrap"));
    open_box.args(["--ro-bind", "/", "/", "--dev", "/dev", "--tmpfs", "/tmp", "--tmpfs", "/run", "cat"]);
    let seen = open_box.arg(world.path("home/.ssh/id_test")).output().expect("bwrap starts");
    assert_eq!(String::from_utf8_lossy(&seen.stdout), "the key of the person", "this case cannot see a lost rule: {seen:?}");
    assert_eq!(world.pulsar(&["sync"]).code, Some(0));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    let sessions = world.sessions();
    let [session] = &sessions[..] else { panic!("one session: {ran:?} {:?}", world.runs("demo-reporter")) };
    let work = Path::new(session["work"].as_str().expect("its folder"));
    assert_eq!(std::fs::read_to_string(work.join("built.txt")).ok().as_deref(), Some("built\n"));
    assert_eq!(std::fs::read_to_string(work.join("key.txt")).ok().as_deref(), Some(""), "the setup command read a key");
}
