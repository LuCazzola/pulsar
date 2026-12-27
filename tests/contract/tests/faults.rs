//! What breaks at night, when nobody looks: the clock jumps, and two computers reach for one task (#486).
use std::fs;

use contract::github::bot;
use contract::stage::{TARGET, config, does};
use contract::{Stage, World, json_file, world};
use serde_json::{Value, json};

const DAY: i64 = 24 * 60 * 60;

fn idle() -> Value {
    json!({"report": "nothing to do"})
}

/// The one agent `zoe`, whose first session reaches a usage limit that ends in an hour.
fn limited() -> World {
    let world = world!();
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    let said = world.command("date".as_ref()).args(["+%s"]).output().expect("date starts");
    let now: i64 = String::from_utf8_lossy(&said.stdout).trim().parse().expect("seconds");
    world.plays("zoe", json!([{"dies": format!("Claude AI usage limit reached|{}", now + 3600)}, idle()]));
    world.pulsar(&["run", "demo-zoe"]);
    assert_eq!(world.worked(), ["zoe"]);
    world
}

/// Move each time of the wall clock in the note of the wait by `seconds`, as if the clock had read that much later when the
/// note was written. So to the program the clock jumped back since then. A negative number is a jump ahead. The clock of
/// this computer stays as it is.
fn noted_on_a_clock_that_was_ahead_by(world: &World, seconds: i64) {
    let note = fs::read_dir(world.path("state/limits")).expect("the notes").flatten().next().expect("a note").path();
    let mut kept = json_file(&note);
    for key in ["at", "until"] {
        if let Some(time) = kept[key].as_i64() {
            kept[key] = json!(time + seconds);
        }
    }
    fs::write(note, kept.to_string()).expect("the note");
}

/// Covers: run
#[test]
fn a_clock_that_jumps_back_a_day_holds_no_session_for_a_day() {
    let world = limited();
    noted_on_a_clock_that_was_ahead_by(&world, DAY);
    let status = world.pulsar(&["status"]);
    let [line] = &status.lines_with(&["its account waits until "])[..] else { panic!("one line: {status:?}") };
    assert!(line.contains("The clock of this computer moved"), "{line}");
    // The note says what was still to wait then: an hour. It does not say a day and an hour.
    let note = fs::read_dir(world.path("state/limits")).expect("the notes").flatten().next().expect("a note").path();
    let mut kept = json_file(&note);
    kept["up"] = json!(kept["up"].as_i64().expect("the time since the start") - 3601);
    fs::write(note, kept.to_string()).expect("the note");
    world.pulsar(&["run", "demo-zoe"]);
    assert_eq!(world.worked(), ["zoe", "zoe"], "the hour is over");
    let status = world.pulsar(&["status"]);
    assert!(!status.out.contains("its account waits"), "the line goes away by itself: {status:?}");
}

/// The limit is a moment that the coding agent named, and a jump ahead does not bring it closer.
///
/// Covers: run
#[test]
fn a_clock_that_jumps_ahead_a_day_ends_no_wait_early() {
    let world = limited();
    noted_on_a_clock_that_was_ahead_by(&world, -DAY);
    world.pulsar(&["run", "demo-zoe"]);
    assert_eq!(world.worked(), ["zoe"]);
}

/// Two computers reach for the same ready task at the same moment, 20 times in two worlds side by side. One gets it each
/// time, and the other reads who has it.
///
/// Covers: run
#[test]
fn of_two_computers_one_takes_a_task_and_the_other_says_why_it_has_none() {
    std::thread::scope(|scope| {
        scope.spawn(ten_races);
        scope.spawn(ten_races);
    });
}

fn ten_races() {
    let stage = Stage::new(world!(&config()));
    for number in 1..=10 {
        stage.issue(number, bot(), &["ready-for-agent"]);
    }
    let ran = stage.world.pulsar_on("b", &["sync"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let place = stage.world.path("race").display().to_string();
    fs::create_dir_all(&place).expect("a folder of the case");
    // Each waits for the other before and after each round: a session that ends frees its locks.
    let runs = |me: &str, other: &str| {
        let branch = format!("agents/pulsar/{me}/issue-$n");
        stage.script(&format!(
            "meet() {{\n  touch {place}/{me}-$1\n  for _ in $(seq 2000); do [ -f {place}/{other}-$1 ] && return; sleep 0.005; done\n  \
             exit 99\n}}\nfor n in 1 2 3 4 5 6 7 8 9 10; do\n  git branch -q --no-track {branch} origin/{TARGET} || exit 99\n  \
             meet $n\n  if said=$(pulsar push {branch} 2>&1); then echo \"$n won\"; else echo \"$n $said\" | head -n 1; fi\ndone\nmeet end\n"
        ))
    };
    let said = std::thread::scope(|scope| {
        let here = scope.spawn(|| stage.session("builder", vec![does(runs("builder", "gardener"))]));
        let there = scope.spawn(|| stage.session_on(Some("b"), "gardener", vec![does(runs("gardener", "builder"))], false));
        [here, there].map(|ran| ran.join().expect("the session ends").remove(0))
    });
    for number in 1..=10 {
        let of = |said: &str| said.lines().find(|line| line.split(' ').next() == Some(&number.to_string())).map(str::to_string);
        let [here, there] = [&said[0], &said[1]].map(|one| of(one).unwrap_or_else(|| panic!("round {number}: {said:?}")));
        let won = format!("{number} won");
        assert!((here == won) != (there == won), "round {number}: {here:?} and {there:?}");
        let lost = if here == won { there } else { here };
        assert!(lost.contains("takes it") || lost.contains("has it") || lost.contains("another"), "round {number}: {lost:?}");
    }
    assert!(stage.locks().is_empty(), "a session that ended keeps no lock: {:?}", stage.locks());
}
