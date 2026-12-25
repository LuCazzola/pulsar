//! An alarm on the default branch that comes while the only session of a run works.
use contract::github::{bot, owner};
use contract::stage::{Stage, TARGET, config};
use contract::{program, world};
use serde_json::{Value, json};

use crate::passes::{during_a_run, with_approved_work};

/// GitHub's record of the default branch: the owner's push, and after it the app's when `alarm` is on.
pub(crate) fn record(stage: &Stage, alarm: bool) {
    let main = stage.tip("main");
    let entry = |id: u32, who: Value| json!({"id": id, "activity_type": "push", "actor": who, "ref": "refs/heads/main", "before": main, "after": main, "timestamp": "2026-12-22T01:00:00Z"});
    let mut all = vec![entry(1, owner())];
    if alarm {
        all.insert(0, entry(2, bot()));
    }
    stage.world.github.answer("GET /repos/acme/demo/activity", 200, json!(all));
}

/// A file where the folder of the pauses belongs, so no pause can be written.
fn no_folder_for_a_pause(stage: &Stage) {
    let paused = stage.world.path("state/paused");
    let _ = std::fs::remove_dir(&paused);
    std::fs::write(&paused, "").expect("no folder for a pause");
}

#[test]
fn an_alarm_whose_pause_cannot_be_written_merges_nothing() {
    let (stage, _, ended) = with_approved_work();
    record(&stage, false);
    let ran = during_a_run(&stage, || {
        record(&stage, true);
        no_folder_for_a_pause(&stage);
    });
    let done = (stage.sent("PUT", "/pulls/9/merge").len(), stage.sent("POST", "/pulls").len(), stage.tip(&ended).is_empty());
    assert_eq!(done, (0, 0, false), "work went on after the alarm: {ran:?}");
    assert_ne!(ran.code, Some(0), "{ran:?}");
    // Python ends with the fault of the file, and does not say who.
    if program::that_does("run") != program::python() {
        let summary = stage.world.runs("demo-short").last().map(|run| run["summary"].to_string()).unwrap_or_default();
        for said in [&summary, &format!("{}{}", ran.out, ran.err)] {
            assert!(said.contains("the agents' app changed `main`") && said.contains("state/paused"), "{said}");
        }
    }
    let sessions = stage.world.sessions().len();
    let again = stage.world.pulsar(&["run", "demo-short"]);
    assert_eq!(stage.world.sessions().len(), sessions, "a session started after the alarm: {again:?}");
}

/// No constellation follows that would look later.
#[test]
fn an_agent_alone_ends_with_an_error_after_an_alarm() {
    let stage = Stage::new(world!(&config()));
    stage.commit(TARGET, TARGET, "src/before.py", "x = 0\n");
    record(&stage, false);
    stage.world.plays("gardener", json!([{"report": "nothing to do"}]));
    assert_eq!(stage.world.pulsar(&["run", "demo-gardener"]).code, Some(0));
    let go = stage.world.path("go");
    let command = format!("until [ -e '{}' ]; do sleep 0.05; done", go.display());
    let held = json!({"report": "nothing to do", "calls": [{"tool": "Bash", "input": {"command": command}}]});
    stage.world.plays("gardener", json!([held]));
    let run = stage.world.start(&["run", "demo-gardener"]);
    stage.world.wait_for("the session", || stage.world.sessions().len() == 2);
    record(&stage, true);
    stage.world.write("go", "");
    let ran = run.end();
    assert_ne!(ran.code, Some(0), "the app changed the default branch during the session: {ran:?}");
}
