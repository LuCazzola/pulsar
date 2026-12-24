//! Several computers on one project, and a default branch that somebody else changed. Two computers are two folders
//! `PULSAR_HOME` with one GitHub.
use std::time::{SystemTime, UNIX_EPOCH};

use contract::github::{bot, owner};
use contract::stage::{Act, Step, TARGET, config, does, refused};
use contract::{Stage, world};
use serde_json::{Value, json};

const OTHER: Option<&str> = Some("b");

/// Two computers. The builder works on this one, and the gardener on the other: two names, so their branches differ, and
/// only the lock of the issue is between them.
fn two(issues: impl Iterator<Item = u64>) -> Stage {
    let stage = Stage::new(world!(&config()));
    for number in issues {
        stage.issue(number, bot(), &["ready-for-agent"]);
    }
    let ran = stage.world.pulsar_on("b", &["sync"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    stage
}

fn branch(agent: &str, issue: u64) -> String {
    format!("agents/pulsar/{agent}/issue-{issue}")
}

/// A claim: the branch of an issue goes to GitHub before any work, at the commit of the target. No hook sees it, so
/// only the runner can refuse it.
fn claim(stage: &Stage, agent: &str, issue: u64) -> Act {
    let branch = branch(agent, issue);
    stage.script(&format!("git branch -q --no-track -f {branch} origin/{TARGET} || exit 99\npulsar push {branch}\n"))
}

/// The agents that have a branch for an issue on GitHub.
fn has(stage: &Stage, issue: u64) -> Vec<&'static str> {
    ["builder", "gardener"].into_iter().filter(|agent| !stage.tip(&branch(agent, issue)).is_empty()).collect()
}

/// Ten rounds, in two worlds at the same time so that they take half as long.
#[test]
fn one_computer_wins_each_race_for_an_issue() {
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(five_races);
        }
    });
}

fn five_races() {
    let stage = two(1..=5);
    let place = stage.world.path("race").display().to_string();
    std::fs::create_dir_all(&place).expect("a folder of the case");
    // Each waits until the other is at the same round, and then both push at once. They also wait for each other at the
    // end: a session that ends frees its locks, and a slower computer would then win the last round too.
    let runs = |me: &str, other: &str| {
        let branch = format!("agents/pulsar/{me}/issue-$n");
        stage.script(&format!(
            "meet() {{\n  touch {place}/{me}-$1\n  for _ in $(seq 2000); do [ -f {place}/{other}-$1 ] && return; sleep 0.005; done\n  \
             exit 99\n}}\nfor n in 1 2 3 4 5; do\n  git branch -q --no-track {branch} origin/{TARGET} || exit 99\n  meet $n\n  \
             pulsar push {branch} >&2 && echo \"won $n\"\ndone\nmeet end\n"
        ))
    };
    let won = std::thread::scope(|scope| {
        let here = scope.spawn(|| stage.session("builder", vec![does(runs("builder", "gardener"))]));
        let there = scope.spawn(|| stage.session_on(OTHER, "gardener", vec![does(runs("gardener", "builder"))], false));
        [here, there].map(|ran| ran.join().expect("the session ends").remove(0))
    });
    for number in 1..=5 {
        let wins = |said: &str| said.lines().any(|line| line == format!("won {number}"));
        let winners: Vec<&str> =
            ["builder", "gardener"].into_iter().zip(&won).filter(|(_, said)| wins(said)).map(|(agent, _)| agent).collect();
        assert_eq!(winners.len(), 1, "round {number}: {won:?}");
        assert_eq!(has(&stage, number), winners, "round {number}");
    }
    assert!(stage.locks().is_empty(), "a session that ended keeps no lock: {:?}", stage.locks());
}

#[test]
fn a_dead_computers_lock_is_taken_over_and_a_living_ones_is_not() {
    let stage = two(5..=5);
    // The session on the other computer ends with a fault and keeps its lock, and nobody comes back for it. Its branch goes,
    // so nothing but the lock says that the issue is taken.
    stage.session_on(OTHER, "gardener", vec![does(claim(&stage, "gardener", 5))], true);
    stage.world.git(
        &["-C", &stage.world.path("demo.git").display().to_string(), "update-ref", "-d", &format!("refs/heads/{}", branch("gardener", 5))],
        "",
    );
    let [lock] = &stage.locks()[..] else { panic!("one lock: {:?}", stage.locks()) };
    let sign = lock.split(' ').nth(1).expect("its commit").to_string();

    // This computer remembers since when it sees the same sign. An older time there takes the place of a wait.
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("a clock").as_secs();
    let file = stage.world.path("state/locks/demo.seen.json").display().to_string();
    let remembers = |since: &str, minutes: u64| {
        let note = json!({"issue-5": [since, now - 60 * minutes]});
        does(stage.script(&format!("grep -q {sign} {file} || exit 99\nprintf '%s' '{note}' > {file}\n")))
    };
    let mine = || claim(&stage, "builder", 5);
    let steps: Vec<Step> = vec![
        refused(mine()),
        remembers(&sign, 29),
        refused(mine()),
        remembers(&"0".repeat(40), 31), // the holder gave a new sign since then
        refused(mine()),
        remembers(&sign, 31),
        does(mine()),
    ];
    stage.session("builder", steps);
    assert_eq!(has(&stage, 5), ["builder"]);
}

#[test]
fn a_line_that_is_cut_leaves_no_issue_taken_twice() {
    let stage = two(5..=6);
    let (lost, dead) = (stage.world.path("cut-after").display().to_string(), stage.world.path("cut-before").display().to_string());
    // The line is cut in a push: after GitHub took it, so its answer is lost, or before GitHub heard of it.
    stage.world.program(
        "git",
        &format!(
            "[ \"$*\" = 'remote get-url origin' ] && set -- config --get remote.origin.url\ncase \" $* \" in *' push '*)\n  \
             [ -f {dead} ] && {{ echo 'fatal: unable to access: Could not resolve host: github.com' >&2; exit 128; }}\n  \
             [ -f {lost} ] && {{ /usr/bin/git \"$@\" >/dev/null 2>&1; echo 'fatal: the remote end hung up unexpectedly' >&2; exit 128; }};;\nesac\nexec /usr/bin/git \"$@\""
        ),
    );
    let set = |how: &str, file: &str| does(stage.script(&format!("{how} {file}\n")));
    let first = vec![
        set("touch", &lost),
        refused(claim(&stage, "builder", 5)),
        set("rm", &lost),
        set("touch", &dead),
        refused(claim(&stage, "builder", 6)),
        set("rm", &dead),
    ];
    stage.session_on(None, "builder", first, true);
    assert_eq!((has(&stage, 5), has(&stage, 6), stage.locks().len()), (vec![], vec![], 1), "one push reached GitHub: the lock of #5");

    // The other computer finds #5 taken and #6 free. When the line is back, it is the other way round here.
    stage.session_on(OTHER, "gardener", vec![refused(claim(&stage, "gardener", 5)), does(claim(&stage, "gardener", 6))], true);
    stage.session("builder", vec![does(claim(&stage, "builder", 5)), refused(claim(&stage, "builder", 6))]);
    assert_eq!((has(&stage, 5), has(&stage, 6)), (vec!["builder"], vec!["gardener"]));
}

#[test]
fn a_default_branch_that_the_app_changed_stops_everything() {
    let stage = Stage::new(world!(&config()));
    let main = stage.world.main();
    let changed_by = |all: &[Value]| {
        let entry = |(at, who): (usize, &Value)| json!({"id": at + 1, "activity_type": "push", "actor": who, "ref": "refs/heads/main", "before": main, "after": main, "timestamp": "2026-12-22T01:00:00Z"});
        let mut entries: Vec<Value> = all.iter().enumerate().map(entry).collect();
        entries.reverse(); // GitHub gives the newest first
        stage.world.github.answer("GET /repos/acme/demo/activity", 200, json!(entries));
    };
    let run = || {
        let ran = stage.world.pulsar(&["run", "demo-builder"]);
        (ran, stage.world.sessions().len())
    };
    stage.world.plays("builder", json!([{"report": "Done."}]));
    // The owner changes the default branch as often as they like.
    changed_by(&[owner()]);
    assert_eq!(run().1, 1);
    changed_by(&[owner(), owner()]);
    assert_eq!(run().1, 2);
    changed_by(&[owner(), owner(), bot()]);
    assert_eq!(run().1, 2, "a session started after the app changed the default branch");
    let resumed = stage.world.pulsar(&["resume", "demo"]);
    assert_ne!(resumed.code, Some(0), "a resume with nobody at a terminal went through: {resumed:?}");
    let (ran, sessions) = run();
    assert_eq!(sessions, 2, "the pause is over: {ran:?}");
    let night = stage.world.pulsar(&["run", "demo-night"]);
    assert_eq!(stage.world.sessions().len(), 2, "the constellation started: {night:?}");
}
