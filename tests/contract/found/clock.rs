//! Known difference: the Python program times the lock of another computer by the clock on the wall, and the Rust program by the
//! time since its own start, which never jumps (#147).
//!
//! The case fails on the day when Python does it too. `tests/locks.rs` of the `desk` crate shows that Rust takes such a lock over.
use std::time::{SystemTime, UNIX_EPOCH};

use contract::github::bot;
use contract::stage::{Stage, Step, TARGET, config, does, refused};
use contract::{program, world};
use serde_json::json;

#[test]
fn an_older_time_in_the_note_of_a_lock_ends_it_for_python_only() {
    let stage = Stage::new(world!(&config()));
    stage.issue(5, bot(), &["ready-for-agent"]);
    let ran = stage.world.pulsar_on("b", &["sync"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let claim = |agent: &str| {
        let branch = format!("agents/pulsar/{agent}/issue-5");
        stage.script(&format!("git branch -q --no-track -f {branch} origin/{TARGET} || exit 99\npulsar push {branch}\n"))
    };
    // The session on the other computer ends with a fault and keeps its lock. Its branch goes, so only the lock is left.
    stage.session_on(Some("b"), "gardener", vec![does(claim("gardener"))], true);
    let hub = stage.world.path("demo.git").display().to_string();
    stage.world.git(&["-C", &hub, "update-ref", "-d", "refs/heads/agents/pulsar/gardener/issue-5"], "");
    let [lock] = &stage.locks()[..] else { panic!("one lock: {:?}", stage.locks()) };
    let sign = lock.split(' ').nth(1).expect("its commit");

    let since = SystemTime::now().duration_since(UNIX_EPOCH).expect("a clock").as_secs() - 60 * 31;
    let file = stage.world.path("state/locks/demo.seen.json").display().to_string();
    let note = json!({"issue-5": [sign, since]});
    let older = does(stage.script(&format!("grep -q {sign} {file} || exit 99\nprintf '%s' '{note}' > {file}\n")));
    let python = program::that_does("run") == program::python();
    let then: Step = if python { does(claim("builder")) } else { refused(claim("builder")) };
    stage.session("builder", vec![refused(claim("builder")), older, then]);
    assert_eq!(!stage.tip("agents/pulsar/builder/issue-5").is_empty(), python);
}
