//! No session goes on without its runner: nothing would hold its time, its budget or its login.
use contract::{program, world};
use serde_json::json;

/// What a program in the session does: it takes no signal, writes down its number, and stops the runner, which started the
/// coding agent, which started it. It gives up by itself after two
/// minutes: much later than the case waits for its end, so only the runner's guard can end it in time.
const STAYS: &str = "trap '' TERM INT HUP; echo $$ > AT/left; kill -s SIGNAL $(sed -n 's/^PPid:[^0-9]*//p' /proc/$PPID/status); \
    i=0; while [ $i -lt 1200 ]; do sleep 0.1; i=$((i+1)); done";

/// A program of the session stops the runner with `signal`. It ends then, too.
fn leaves_nothing(signal: &str) {
    let world = world!();
    world.agent("zoe", "code");
    world.sync();
    let command = STAYS.replace("AT", world.path("").display().to_string().trim_end_matches('/')).replace("SIGNAL", signal);
    world.plays("zoe", json!([{"calls": [{"tool": "Bash", "input": {"command": command}, "inside": true}]}]));
    let ran = world.start(&["run", "demo-zoe"]).end();
    assert_ne!(ran.code, Some(0), "{ran:?}");
    let left = std::fs::read_to_string(world.path("left")).expect("the program ran").trim().to_string();
    let runs = || std::fs::read(format!("/proc/{left}/cmdline")).is_ok_and(|line| !line.is_empty());
    world.wait_for("the end of what the session started", || !runs());
}

#[test]
fn a_runner_that_is_stopped_leaves_no_program_of_its_session() {
    leaves_nothing("TERM");
    // Python takes no step when it is killed, so only the coding agent ends with it there.
    if !program::is_python() {
        leaves_nothing("KILL");
    }
}
