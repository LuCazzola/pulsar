//! Acts of the program that a person counts on, and that nothing else here would miss.
use contract::stage::{Stage, TARGET, config, does};
use contract::{program, world};
use serde_json::{Value, json};

use crate::passes::{during_a_run, with_approved_work};

/// Their own pause does not hold the review that the person asks for. Its verdict arrives, and nothing merges.
#[test]
fn a_review_in_a_pause_gives_its_verdict_and_merges_nothing() {
    let stage = Stage::new(world!(&config()));
    stage.commit(TARGET, TARGET, "src/before.py", "x = 0\n");
    let pull = stage.work(9);
    stage.pulls(&[&pull]);
    let says = stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass.");
    let steps = [stage.reads(&pull.sha), says, does("pulsar verdict 9 --approve --text .pulsar-run/say.md")];
    let calls: Vec<Value> = steps
        .iter()
        .map(|step| {
            let (contract::stage::Step::Does(act) | contract::stage::Step::Refused(act)) = step;
            json!({"tool": "Bash", "input": {"command": act.command}, "inside": act.inside})
        })
        .collect();
    stage.world.plays("reviewer", json!([{"calls": calls, "report": "Done."}]));
    assert_eq!(stage.world.pulsar(&["pause", "demo"]).code, Some(0));
    let ran = stage.world.pulsar(&["review", "9"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let session = stage.world.sessions().pop().expect("a session");
    assert_eq!(session["calls"][2]["result"]["ok"], true, "the desk did not take the verdict: {session:#}");
    assert_eq!(stage.sent("POST", &format!("/statuses/{}", pull.sha)).len(), 1, "{ran:?}");
    assert!(stage.sent("PUT", "/pulls/9/merge").is_empty(), "{ran:?}");
}

/// A lock goes after three days without a new sign, which no case can wait for. The pass has to look, so that this computer
/// counts since when it sees the sign. `crates/desk/tests/locks.rs` shows that it then goes.
#[test]
fn a_pass_looks_for_the_locks_of_computers_that_never_came_back() {
    let (stage, _, _) = with_approved_work();
    crate::alarms::record(&stage, false);
    stage.world.lock_elsewhere("issue-5");
    let ran = during_a_run(&stage, || ());
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let seen = std::fs::read_to_string(stage.world.path("state/locks/demo.seen.json")).unwrap_or_default();
    assert!(seen.contains("issue-5"), "no pass looked at the lock: {seen}");
}

/// A program reads JSON, so a command between backticks inside it gets no color, also at a terminal.
#[test]
fn json_has_no_color_at_a_terminal() {
    let mut world = world!();
    world.sync();
    world.set("TERM", "xterm");
    // Such an account is not ready, and the answer names what to take out of which file.
    world.write("home/.claude/settings.json", r#"{"env": {"ANTHROPIC_API_KEY": "x"}}"#);
    let ran = world.at_terminal(&["available", "--details", "--json"], "");
    assert!(ran.out.contains('`') && !ran.out.contains('\x1b'), "{:?}", ran.out);
}

/// The session of the login test tries the way to GitHub, and writes nothing there.
///
/// Known difference: in Python the trial counts in a pause only, so outside one such a session really pushes.
#[test]
fn the_session_of_verify_pushes_nothing() {
    let world = world!().with_reporter();
    world.program("socat", "exit 0");
    world.sync();
    let program = program::that_does("push").display().to_string();
    let python = program::that_does("verify") == program::python();
    let push = format!("git checkout -q -b agents/pulsar/verify/real && '{program}' push agents/pulsar/verify/real");
    world.plays("verify", json!([{"calls": [{"tool": "Bash", "input": {"command": push}}]}]));
    let ran = world.pulsar(&["verify", "--login", "."]);
    let session = world.sessions().pop().expect("a session");
    let call = &session["calls"][0];
    assert!(call["allowed"] == true && call["result"]["ok"] == python, "{call:#} {ran:?}");
    let hub = world.path("demo.git").display().to_string();
    assert_eq!(!world.git(&["-C", &hub, "for-each-ref", "refs/heads/agents/pulsar/verify"], "").is_empty(), python, "{call:#}");
}
