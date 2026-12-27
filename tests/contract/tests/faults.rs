//! What breaks at night, when nobody looks: a full disk, a GitHub that never answers, a clock that jumps and two computers
//! that reach for one task (#486).
use std::fs;
use std::net::TcpListener;
use std::time::{Duration, Instant};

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

fn note_of_the_wait(world: &World) -> (std::path::PathBuf, Value) {
    let note = fs::read_dir(world.path("state/limits")).expect("the notes").flatten().next().expect("a note").path();
    let kept = json_file(&note);
    (note, kept)
}

/// Add `seconds` to the number under `key` in the note of the wait. So a case writes the note that the program would have
/// written on another clock. The clock of this computer stays as it is.
fn moved(world: &World, key: &str, seconds: i64) {
    let (note, mut kept) = note_of_the_wait(world);
    // A note of an older version has `until` alone. The case then shows what that version does.
    if let Some(number) = kept[key].as_i64() {
        kept[key] = json!(number + seconds);
    }
    fs::write(note, kept.to_string()).expect("the note");
}

/// Covers: run
#[test]
fn a_clock_that_jumps_back_a_day_holds_no_session_for_a_day() {
    let world = limited();
    // To the program the clock went back a day since it noted the limit: the note was written a day later than it is now.
    moved(&world, "at", DAY);
    moved(&world, "until", DAY);
    let status = world.pulsar(&["status"]);
    let [line] = &status.lines_with(&["its account waits until "])[..] else { panic!("one line: {status:?}") };
    assert!(line.contains("The clock of this computer went back"), "{line}");
    // An hour was still to wait then. Once it passed, and not a day and an hour later, the next start goes on.
    moved(&world, "up", -3601);
    world.pulsar(&["run", "demo-zoe"]);
    assert_eq!(world.worked(), ["zoe", "zoe"], "the hour is over");
    let status = world.pulsar(&["status"]);
    assert!(!status.out.contains("its account waits"), "the line goes away by itself: {status:?}");
}

/// The clock was a day behind when the limit was noted, and is right now. The limit ends when the coding agent said.
///
/// Covers: run
#[test]
fn a_clock_that_jumps_ahead_a_day_holds_no_session_for_a_day() {
    let world = limited();
    moved(&world, "at", -DAY);
    let status = world.pulsar(&["status"]);
    let [line] = &status.lines_with(&["its account waits until "])[..] else { panic!("one line: {status:?}") };
    assert!(!line.contains("went back"), "{line}");
    // The named moment comes.
    moved(&world, "until", -3601);
    world.pulsar(&["run", "demo-zoe"]);
    assert_eq!(world.worked(), ["zoe", "zoe"]);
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

/// Give the folder of the last run of the constellation a time still to come: the one that it has when the clock was ahead
/// during that run, and was corrected since.
fn made_by_a_clock_ahead(world: &World) {
    let runs = world.path("state/runs/demo-squad");
    let last = fs::read_dir(&runs).expect("the runs").flatten().map(|run| run.path()).max().expect("a run");
    fs::rename(last, runs.join("29991231-000000")).expect("the folder of that run");
}

/// The session of `agent` in the run `id` first fills the disk, and then does `then`. From there on the runner may make no
/// file longer than nothing: each write of it fails. The kernel says "File too large" then, and a full disk says "No space
/// left on device". No case here fills a disk or needs root.
fn run_that_cannot_write(world: &World, agent: &str, id: &str, then: &[&str]) -> contract::Ran {
    // The session finds the runner above itself. The signal that would end it at the limit is ignored from its start on, so a
    // write fails instead, as it does on a full disk.
    let fill = "p=$PPID; while [ \"$p\" -gt 1 ]; do tr '\\0' ' ' </proc/$p/cmdline | grep -q ' run demo-' && break; \
                p=$(awk '/^PPid:/ {print $2}' /proc/$p/status); done; prlimit --pid $p --fsize=0:";
    let call = |command: &&str| json!({"tool": "Bash", "input": {"command": command}, "inside": true});
    let calls: Vec<Value> = [fill].iter().chain(then).map(call).collect();
    world.plays(agent, json!([{"calls": calls, "report": "Did it."}]));
    let mut run = world.command("sh".as_ref());
    run.args(["-c", "trap '' XFSZ; exec \"$0\" \"$@\""]).arg(contract::program::under_test()).args(["run", id]);
    let out = run.output().expect("a shell");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    contract::Ran { code: out.status.code(), out: text(&out.stdout), err: text(&out.stderr) }
}

/// Each file below `state/` with its text.
fn state(folder: &std::path::Path, found: &mut std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let kind = entry.file_type().expect("its kind");
        if kind.is_dir() && entry.file_name() != "work" && entry.file_name() != "repos" {
            state(&entry.path(), found);
        } else if kind.is_file() {
            found.insert(entry.path(), fs::read(entry.path()).unwrap_or_default());
        }
    }
}

/// Covers: run
#[test]
fn a_disk_that_fills_in_the_middle_of_a_run_loses_no_file_and_is_told_until_a_run_works() {
    let world = world!();
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    world.plays("zoe", json!([idle()]));
    world.pulsar(&["run", "demo-squad"]);
    let mut before = Default::default();
    state(&world.path("state"), &mut before);

    let ran = run_that_cannot_write(&world, "zoe", "demo-squad", &[]);
    assert!(ran.code != Some(0) && ran.err.contains("meta.json: File too large"), "{ran:?}");
    // Each file of before is there and whole, and no part of a write stays behind.
    let mut after = std::collections::BTreeMap::new();
    state(&world.path("state"), &mut after);
    for path in before.keys() {
        assert!(after.contains_key(path), "{} is gone", path.display());
    }
    for (path, text) in &after {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        assert!(!name.starts_with(".") || name == ".lock", "a part of a write: {}", path.display());
        if path.extension().is_some_and(|kind| kind == "json") {
            assert!(serde_json::from_slice::<Value>(text).is_ok(), "{} is not whole", path.display());
        }
    }
    let status = world.pulsar(&["status"]);
    let [line] = &status.lines_with(&["left no record"])[..] else { panic!("one line: {status:?}") };
    assert!(line.contains("state/runs/demo-squad/") && line.contains("free space, then `pulsar run demo-squad`"), "{line}");

    // There is room again. The clock was ahead during the run that left no record.
    made_by_a_clock_ahead(&world);
    world.plays("zoe", json!([idle()]));
    let next = world.pulsar(&["run", "demo-squad"]);
    assert_eq!((next.code, world.worked().len()), (Some(0), 3), "{next:?}");
    let status = world.pulsar(&["status"]);
    assert!(!status.out.contains("left no record"), "{status:?}");
}

/// GitHub takes the connection of the runner's own request and never answers. The request ends after 30 seconds, which is
/// most of the time of this case. The cases of a silent `gh` or `git` are further below.
///
/// Covers: run
#[test]
fn a_github_that_never_answers_the_runner_starts_no_session_and_is_told() {
    let mut world = world!();
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    world.plays("zoe", json!([idle()]));
    // It takes connections into its queue, and nothing reads them.
    let silent = TcpListener::bind("127.0.0.1:0").expect("a port of this computer");
    let real = world.github.url();
    world.set("PULSAR_GITHUB_API", &format!("http://{}", silent.local_addr().expect("its address")));
    let begin = Instant::now();
    let ran = world.pulsar(&["run", "demo-squad"]);
    assert!(begin.elapsed() < Duration::from_secs(45), "{:?}: {ran:?}", begin.elapsed());
    assert!(ran.code != Some(0) && world.sessions().is_empty(), "a session started blind: {ran:?}");
    world.set("PULSAR_GITHUB_API", &real); // so that `status` waits for nothing
    let status = world.pulsar(&["status"]);
    let [line] = &status.lines_with(&["GitHub could not be reached"])[..] else { panic!("one line: {status:?}") };
    assert!(line.contains("`pulsar run demo-squad`"), "{line}");

    // GitHub is back. The clock was ahead during the run that did not start, and is right again.
    made_by_a_clock_ahead(&world);
    let next = world.pulsar(&["run", "demo-squad"]);
    assert_eq!((next.code, world.worked().len()), (Some(0), 1), "{next:?}");
    let status = world.pulsar(&["status"]);
    assert!(!status.out.contains("GitHub could not be reached"), "{status:?}");
    let list = world.pulsar(&["list"]);
    let [line] = &list.lines_with(&["demo-squad"])[..] else { panic!("one line: {list:?}") };
    assert!(line.contains("last: success"), "{line}");
}

/// The disk fills right before a session takes a task, so the runner cannot keep the note of its lock. The task is not half
/// taken: once there is room, a session takes it.
///
/// Covers: run
#[test]
fn a_disk_that_is_full_when_a_task_is_taken_leaves_it_to_the_next_start() {
    let stage = Stage::new(world!(&config()));
    stage.issue(5, bot(), &["ready-for-agent"]);
    let branch = "agents/pulsar/builder/issue-5";
    let claim = stage.script(&format!("git branch -q --no-track -f {branch} origin/{TARGET} || exit 99\npulsar push {branch}\n"));
    let ran = run_that_cannot_write(&stage.world, "builder", "demo-builder", &[&format!("timeout 5 {}", claim.command)]);
    assert!(ran.code != Some(0) && ran.err.contains("File too large"), "{ran:?}");
    // The claim did not go half way: no lock and no branch is on GitHub.
    assert_eq!((stage.locks(), stage.tip(branch)), (vec![], String::new()), "{ran:?}");
    // There is room again.
    stage.session("builder", vec![does(claim)]);
    assert!(!stage.tip(branch).is_empty() && stage.locks().is_empty(), "{:?}", stage.locks());
}

/// A run that did not start, and after it a run whose record could not be written. `status` speaks of the later one alone.
///
/// Covers: run
#[test]
fn a_run_that_left_no_record_is_the_one_that_status_speaks_of() {
    let mut world = world!();
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    // Nothing listens at the port of a listener that is gone, so the connection is refused.
    let gone = TcpListener::bind("127.0.0.1:0").and_then(|port| port.local_addr()).expect("a port of this computer");
    let real = world.github.url();
    world.set("PULSAR_GITHUB_API", &format!("http://{gone}"));
    let ran = world.pulsar(&["run", "demo-squad"]);
    assert!(ran.code != Some(0) && world.sessions().is_empty(), "{ran:?}");
    world.set("PULSAR_GITHUB_API", &real);
    let ran = run_that_cannot_write(&world, "zoe", "demo-squad", &[]);
    assert_eq!(world.worked(), ["zoe"], "it started: {ran:?}");
    let status = world.pulsar(&["status"]);
    assert_eq!(status.lines_with(&["left no record"]).len(), 1, "{status:?}");
    assert!(!status.out.contains("did not start") && !status.out.contains("preflight-failed"), "{status:?}");
}

/// `git` as GitHub's silence leaves it: a fetch brings nothing, and does not end. It names a child of its own in `left`.
fn silent_fetch(world: &World) {
    let left = world.path("left").display().to_string();
    world.program("git", &format!("case \" $* \" in *\" fetch \"*) sleep 60 & echo $! > {left}; wait ;; esac; exec /usr/bin/git \"$@\""));
}

/// Covers: run, status
#[test]
fn a_silent_git_fetch_is_ended_leaves_no_child_and_is_told_until_github_answers() {
    let mut world = world!();
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    world.plays("zoe", json!([idle()]));
    world.set("PULSAR_SILENCE", "2");
    silent_fetch(&world);
    let begin = Instant::now();
    let ran = world.pulsar(&["run", "demo-squad"]);
    assert!(begin.elapsed() < Duration::from_secs(30), "{:?}: {ran:?}", begin.elapsed());
    assert!(ran.code != Some(0) && world.sessions().is_empty(), "{ran:?}");
    let child = fs::read_to_string(world.path("left")).expect("the fetch started");
    assert!(!std::path::Path::new(&format!("/proc/{}", child.trim())).exists(), "a child stays behind: {child}");
    let status = world.pulsar(&["status"]);
    let [line] = &status.lines_with(&["GitHub does not answer", " since "])[..] else { panic!("one line: {status:?}") };
    assert!(line.contains("`git`"), "{line}");

    world.program("git", "exec /usr/bin/git \"$@\"");
    let status = world.pulsar(&["status"]);
    assert!(status.code == Some(0) && status.lines_with(&["GitHub does not answer", " since "]).is_empty(), "{status:?}");
}

/// Covers: run
#[test]
fn a_fetch_that_is_slow_and_still_brings_data_is_not_ended() {
    let mut world = world!();
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    world.plays("zoe", json!([idle()]));
    world.set("PULSAR_SILENCE", "2");
    // The first fetch takes 3 seconds, more than the time of silence, and says something twice a second.
    let once = world.path("slowed").display().to_string();
    let slow = format!(
        "case \" $* \" in *\" fetch \"*) [ -e {once} ] || {{ for n in 1 2 3 4 5 6; do echo . >&2; sleep 0.5; done; echo . >{once}; }} ;; \
         esac; exec /usr/bin/git \"$@\""
    );
    world.program("git", &slow);
    let ran = world.pulsar(&["run", "demo-squad"]);
    assert_eq!((ran.code, world.worked().len()), (Some(0), 1), "{ran:?}");
    assert!(world.path("slowed").exists(), "a slow fetch passed");
    let status = world.pulsar(&["status"]);
    assert!(!status.out.contains("GitHub does not answer"), "{status:?}");
}

/// Covers: status
#[test]
fn a_silent_gh_is_ended_and_is_told_until_github_answers() {
    let mut world = world!();
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    world.set("PULSAR_SILENCE", "1");
    world.program("gh", "exec sleep 60");
    let begin = Instant::now();
    let status = world.pulsar(&["status"]);
    assert!(begin.elapsed() < Duration::from_secs(40), "{:?}: {status:?}", begin.elapsed());
    let [line] = &status.lines_with(&["GitHub does not answer", " since "])[..] else { panic!("one line: {status:?}") };
    assert!(line.contains("`gh`"), "{line}");

    world.program("gh", "exit 0");
    let status = world.pulsar(&["status"]);
    assert!(status.lines_with(&["GitHub does not answer", " since "]).is_empty(), "{status:?}");
}
