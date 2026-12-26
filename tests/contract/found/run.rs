//! Known differences: Python looks at the default branch around a run and not between its sessions. It does not say why a cut
//! session did not go on when its tries are over, or when another coding agent works. And it gives one up that the usage limit
//! held back.
//!
//! These cases fail on the day when Python does it too. Then they move to `tests/stops.rs`.
use contract::{World, json_file, program, world};
use serde_json::{Value, json};

fn python() -> bool {
    program::is_python()
}

fn squad() -> World {
    let world = world!();
    world.agent("zoe", "code");
    world.agent("max", "code");
    world.constellation("squad", "agents = [\"zoe\", \"max\"]\n");
    world.sync();
    world
}

#[test]
fn no_further_session_starts_after_the_app_changed_the_default_branch() {
    let world = squad();
    let command = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go").display());
    world.plays("zoe", json!([{"calls": [{"tool": "Bash", "input": {"command": command}}]}]));
    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the first session", || world.sessions().len() == 1);
    let main = world.main();
    let change = json!({"id": 1, "activity_type": "push", "actor": contract::github::bot(), "ref": "refs/heads/main", "before": main,
                        "after": main, "timestamp": "2026-12-22T01:00:00Z"});
    world.github.answer("GET /repos/acme/demo/activity", 200, json!([change]));
    world.write("go", "");
    let ran = run.end();
    assert_ne!(ran.code, Some(0), "{ran:?}");
    assert_eq!(world.worked().len(), if python() { 2 } else { 1 }, "{ran:?}");
}

/// The record of the session after one that was cut, whose note `change` damaged, and whether it went on.
fn after(change: impl Fn(&World, &mut Value)) -> (World, String, bool) {
    let world = squad();
    world.plays("zoe", json!([{"error": true}, {"report": "Did it."}]));
    assert_ne!(world.pulsar(&["run", "demo-zoe"]).code, Some(0), "a failed session is a failure");
    let mut note = json_file(&world.path("state/resume/demo-zoe.json"));
    change(&world, &mut note);
    world.write("state/resume/demo-zoe.json", &note.to_string());
    let ran = world.pulsar(&["run", "demo-zoe"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let record = world.runs("demo-zoe").pop().expect("a record");
    let went_on = world.sessions().pop().expect("a session")["resumed"] == true;
    assert_eq!(record["resumed"], went_on);
    assert!(!world.path("state/resume/demo-zoe.json").exists(), "a session that ended well is not taken up again");
    (world, record["not_resumed"].as_str().unwrap_or_default().to_string(), went_on)
}

#[test]
fn the_record_says_why_a_cut_session_did_not_go_on() {
    let (_world, said, went_on) = after(|_, _| {});
    assert_eq!((said, went_on), (String::new(), true), "the cut session itself is whole");
    let why = |why: &str| if python() { String::new() } else { why.to_string() };
    let (_world, said, went_on) = after(|_, note| note["attempts"] = json!(3));
    assert_eq!((said, went_on), (why("it went on 3 times already"), false));
    let (_world, said, went_on) = after(|_, note| note["harness"] = json!("other"));
    assert_eq!((said, went_on), (why("another coding agent works here now, and it cannot go on with that conversation"), false));
    let (_world, said, went_on) = after(|_, note| note["session_id"] = json!("--other"));
    assert_eq!((said.ends_with("`session_id` is missing or has a wrong form"), went_on), (!python(), python()));
}

/// A conversation that does not start again is lost, so the next session is new. A spent usage limit comes back with time.
#[test]
fn a_cut_session_that_does_not_start_again_is_lost_and_one_that_only_waits_is_not() {
    let third_goes_on = |says: &str| {
        let world = squad();
        world.plays("zoe", json!([{"error": true}, {"dies": says}, {"report": "Did it."}]));
        for _ in 0..3 {
            world.pulsar(&["run", "demo-zoe"]);
        }
        let resumed: Vec<bool> = world.sessions().iter().map(|session| session["resumed"] == true).collect();
        assert_eq!((resumed.len(), resumed[1]), (3, true), "{says}");
        resumed[2]
    };
    assert!(!third_goes_on("No conversation found with session ID"));
    assert_eq!(third_goes_on("Claude usage limit reached"), !python());
}

/// A spent usage limit holds back a session that goes on. Its note stays, so its lock stays too. Python drops both.
#[test]
fn a_cut_session_that_waits_for_its_usage_limit_keeps_its_lock() {
    let world = squad();
    world.agent("ann", "plan");
    world.constellation("plans", "agents = [\"ann\"]\n");
    world.sync();
    world.plays("ann", json!([{"error": true}, {"dies": "Claude usage limit reached"}]));
    for _ in 0..2 {
        world.pulsar(&["run", "demo-ann"]);
    }
    let hub = world.path("demo.git").display().to_string();
    let locks = world.git(&["-C", &hub, "for-each-ref", "--format=%(refname:lstrip=3)", "refs/pulsar/locks"], "");
    assert_eq!(locks.trim(), if python() { "" } else { "plan-round" });
}

/// An update moves the installed link. A session that runs keeps the version that it started with, so its guards name the
/// file of that version and not the link.
#[test]
fn a_session_names_the_version_that_it_started_with() {
    let world = squad();
    let installed = world.pulsar(&["install"]);
    assert_eq!(installed.code, Some(0), "{installed:?}");
    world.plays("zoe", json!([{"report": "Did it."}]));
    let ran = world.start_installed(&["run", "demo-zoe"]).end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let hooks = world.sessions()[0]["settings"]["hooks"].to_string();
    let (link, versions) = (world.path("state/bin/pulsar"), world.path("state/bin/versions"));
    let named = [versions, link].map(|path| hooks.contains(&path.display().to_string()));
    // Python's hooks name the link, and each of them starts the version that the note of the session names.
    assert_eq!(named, if python() { [false, true] } else { [true, false] }, "{hooks}");
}
