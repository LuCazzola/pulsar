//! A restless run while the clock on the wall jumps, and after a restart of the computer. The jump is a library that the case
//! loads into the program: the program itself has no option for its clock.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::thread::sleep;
use std::time::{Duration, Instant};

use contract::{World, world};
use serde_json::{Value, json};

const A_DAY: &str = "86400";

fn library() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/jumps/jump.c");
        let built = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("jump-{}.so", std::process::id()));
        let done = Command::new("cc")
            .args(["-shared", "-fPIC", "-O1", "-o"])
            .args([&built, &source])
            .arg("-ldl")
            .output()
            .expect("a C compiler, which Rust needs to link too");
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        built
    })
}

/// One agent whose first session does work and lasts until the case writes `go`. A second one has nothing to do.
fn team() -> World {
    let mut world = world!();
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    let command = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go").display());
    let held = json!({"report": "Did it.", "calls": [{"tool": "Bash", "input": {"command": command}}]});
    world.plays("zoe", json!([held, {"report": "nothing to do"}]));
    world
}

/// The time of day in `minutes`, in the forms that `form` names.
fn in_minutes(world: &World, minutes: u32, form: &str) -> String {
    let said = world.command("date".as_ref()).args(["-d", &format!("+{minutes} minutes"), form]).output().expect("date starts");
    String::from_utf8_lossy(&said.stdout).trim().to_string()
}

/// The clock jumps while the first session works, and that session ends `later`. With `back_to_right` the clock is right again
/// once the run has gone on: GitHub takes no login from a program whose clock is a day off. Returns how many sessions there
/// were, and what the records say.
fn run_with_a_jump(args: &[&str], jump: &str, later: Duration, back_to_right: bool) -> (usize, String) {
    let mut world = team();
    let file = world.path("jump").display().to_string();
    let library = library().display().to_string();
    world.set("LD_PRELOAD", &library);
    world.set("CLOCK_JUMP", &file);
    world.set("PULSAR_BACKOFF", "1");
    let began = Instant::now();
    let run = world.start(args);
    world.wait_for("the first session", || world.sessions().len() == 1);
    world.write("jump", jump);
    sleep(later.saturating_sub(began.elapsed()));
    world.write("go", "");
    if back_to_right {
        world.wait_for("what comes after the first pass", || world.runs("demo-squad").len() >= 2);
        world.write("jump", "0");
    }
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    (world.sessions().len(), records(&world))
}

/// In no order: the name of a record is a time on the wall.
fn records(world: &World) -> String {
    let words: Vec<String> = world.runs("demo-squad").iter().map(|run| run["summary"].as_str().expect("its words").into()).collect();
    words.join("; ")
}

#[test]
fn a_clock_that_jumps_ahead_ends_no_run_of_some_hours() {
    let (sessions, why) = run_with_a_jump(&["restless", "squad", "--hours", "1"], A_DAY, Duration::ZERO, true);
    assert_eq!((sessions, why.contains("its time is over")), (2, false), "{why}");
}

/// The run has 30 seconds more than the 10 minutes that a session needs. When they are over, no further one starts.
#[test]
fn a_clock_that_jumps_back_makes_no_run_longer() {
    let args = ["restless", "squad", "--hours", "0.175"];
    let (sessions, why) = run_with_a_jump(&args, &format!("-{A_DAY}"), Duration::from_secs(33), false);
    assert_eq!((sessions, why.contains("less than 10 minutes")), (1, true), "{why}");
}

/// The page sends such an end. It is a time on the person's clock, so a jump of that clock reaches it.
#[test]
fn an_end_by_a_time_of_day_follows_the_clock_on_the_wall() {
    let now = in_minutes(&team(), 60, "+%Y-%m-%dT%H:%M:%S%:z");
    let (sessions, why) = run_with_a_jump(&["restless", "squad", "--ends", &now], A_DAY, Duration::ZERO, false);
    assert_eq!((sessions, why.contains("its time is over")), (1, true), "{why}");
}

/// No case can restart the computer. This one hands the run what a program left before a restart: 5 minutes, under another
/// start of the computer. The clock on the wall says an hour.
#[test]
fn a_run_that_goes_on_after_a_restart_takes_the_smaller_time() {
    let world = team();
    let said = in_minutes(&world, 60, "+%Y-%m-%dT%H:%M:%S %s");
    let (until, end) = said.split_once(' ').expect("two forms");
    let end: i64 = end.parse().expect("seconds");
    let note = json!({"end": end, "by_the_wall": false, "start": "another start", "until": 1e9, "left": 300.0});
    world.write("state/restless/demo-squad.json", &note.to_string());
    let ran = world.pulsar(&["restless", "squad", "--until", until, "--cycle", "1"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let why = records(&world);
    assert_eq!((world.sessions().len(), why.contains("less than 10 minutes")), (0, true), "{why}: {ran:?}");
}
