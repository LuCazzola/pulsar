//! The step from 0.3.22 to this program and back, with the real program in Python. It goes with the Python program.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use contract::world::CONFIG;
use contract::{World, program};
use serde_json::json;

#[path = "../../../crates/pulsar/tests/site/mod.rs"]
mod site;
use site::{Site, download, release};

const INSTALLER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../release/installer.sh");
/// The program of the outside suite that stands in for `gh`, `claude` and `systemctl`.
const STAND_IN: &str = env!("CARGO_BIN_EXE_stand-in");

fn text(done: &Output) -> String {
    String::from_utf8_lossy(&done.stdout).into_owned() + &String::from_utf8_lossy(&done.stderr)
}

/// The Rust program: the one under test, else one built beside the stand-in, because only its own package gets its path
/// from Cargo. A build while the Rust program is under test could replace it under the cases that run at the same time.
fn built() -> PathBuf {
    if !program::is_python() {
        return program::under_test();
    }
    let built = Command::new(env!("CARGO")).args(["build", "--quiet", "-p", "pulsar"]).status();
    let mine = Path::new(STAND_IN).with_file_name("pulsar");
    assert!(built.expect("Cargo starts").success() && mine.is_file(), "the program is not built");
    mine
}

/// Each file of the person's state, settings, keys and timers, with its bytes. The programs are in `state/bin`.
fn kept(world: &World) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut folders: Vec<PathBuf> = ["state", "config", "units"].iter().map(|name| world.path(name)).collect();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("a folder").flatten() {
            let path = entry.path();
            if path == world.path("state/bin") || path.extension().is_some_and(|end| end == "lock") {
                continue;
            }
            match entry.file_type().expect("its kind") {
                kind if kind.is_dir() => folders.push(path),
                kind if kind.is_file() => {
                    files.insert(path.clone(), fs::read(&path).expect("a file"));
                }
                _ => {}
            }
        }
    }
    files
}

fn faults(said: &str) -> BTreeSet<String> {
    let item = |line: &str| line.strip_prefix("FAIL  ").map(|rest| rest.split(':').next().unwrap_or(rest).to_string());
    said.lines().filter_map(item).collect()
}

/// The step from 0.3.22, with the real program in Python on a linked repository with a team, settings, timers and a run.
#[test]
fn a_computer_of_0_3_22_keeps_its_state_and_can_go_back() {
    let world = World::new(STAND_IN, CONFIG).with_reporter().before_setup();
    let site = Site::start();
    let run = |program: &Path, args: &[&str]| world.command(program).args(args).stdin(Stdio::null()).output().expect("it starts");
    let done = |program: &Path, args: &[&str]| {
        let done = run(program, args);
        assert!(done.status.success(), "{args:?}: {}", text(&done));
        text(&done)
    };
    // Its setup, to the last gate: one yes, the person's merge, and the rest.
    done(&program::python(), &["install"]);
    let planned = world.python_at_terminal(&["setup"], "y\n");
    assert_eq!(planned.code, Some(3), "{}", planned.out);
    world.merge_setup();
    done(&program::python(), &["setup", "apply"]);
    let link = world.path("state/bin/pulsar");
    done(&link, &["sync"]);
    done(&link, &["set", "reporter.model", "haiku"]);
    world.write(
        "state/runs/demo-morning/20261224-070000/meta.json",
        r#"{"id": "demo-morning", "started": "2026-12-24T07:00:00", "outcome": "done"}"#,
    );
    let python = link.canonicalize().expect("the program in Python");
    let faults_before = faults(&text(&run(&link, &["doctor", "."])));
    // Each gate is measured, and none asks for anything.
    let asks_nothing = || {
        let said = done(&link, &["setup", "status"]);
        assert!(said.contains("pass  health") && said.contains("All gates pass"), "{said}");
    };
    asks_nothing();
    let before = kept(&world);
    assert!(before.keys().any(|path| path.extension().is_some_and(|end| end == "timer")), "no timer is in the case");

    let built = built();
    let mine = fs::read(&built).expect("the program");
    let said = text(&run(&built, &["--version"]));
    let version = said.trim().strip_prefix("pulsar ").expect("its version");
    site.put("/digests", release(version, &mine).as_bytes(), false);
    site.put(&download(version), &mine, false);
    let installed = world
        .command(Path::new("sh"))
        .arg(INSTALLER)
        .env("PULSAR_SITE", &site.address)
        .env("PULSAR_DIGESTS", format!("{}/digests", site.address))
        .env("TMPDIR", world.path("tmp"))
        .current_dir(world.path("tmp"))
        .stdin(Stdio::null())
        .output()
        .expect("sh starts");
    assert!(installed.status.success(), "{}", text(&installed));
    assert!(fs::read(&link).expect("the installed program") == mine);
    let after = kept(&world);
    let changed: Vec<_> = before.keys().chain(after.keys()).filter(|path| before.get(*path) != after.get(*path)).collect();
    assert_eq!(changed, Vec::<&PathBuf>::new());
    let faults_after = faults(&text(&run(&link, &["doctor", "."])));
    assert!(faults_after.is_subset(&faults_before), "new faults: {:?}", faults_after.difference(&faults_before));
    asks_nothing();

    let back = done(&link, &["update", "--back"]);
    assert!(back.contains("is version 0.3.22 again"), "{back}");
    assert_eq!(link.canonicalize().expect("a program"), python);
    done(&link, &["sync"]);
    assert!(done(&link, &["list"]).contains("demo-morning"));

    // The time of the timer comes: the command of its service, through the installed link.
    let runs = || fs::read_dir(world.path("state/runs/demo-morning")).expect("the runs").count();
    let earlier = runs();
    let words = world.timer_command("demo-morning");
    let fired = done(&link, &words.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(runs(), earlier + 1, "no run began: {fired}");
}

/// Install the program that Cargo built in the middle of a run of the real program in Python, and go back in the middle
/// of a run of this one (#244).
#[test]
fn a_run_that_works_keeps_its_program_over_an_install_and_over_the_way_back() {
    let world = World::new(STAND_IN, CONFIG);
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    let built = built();
    let run = |program: &Path, args: &[&str]| world.command(program).args(args).stdin(Stdio::null()).output().expect("it starts");
    let done = |program: &Path, args: &[&str]| {
        let done = run(program, args);
        assert!(done.status.success(), "{args:?}: {}", text(&done));
        text(&done)
    };
    done(&program::python(), &["install"]);
    let link = world.path("state/bin/pulsar");
    done(&link, &["sync"]);
    let python = link.canonicalize().expect("the program in Python");
    let call = |go: &str, report: &str| json!({"report": report, "until": go, "calls": [{"tool": "Bash", "input": {"command": "echo still here"}}]});
    world.plays("zoe", json!([call("first", "Did it."), call("second", "Did it."), call("third", "nothing to do")]));
    let allowed = |number: usize| {
        let session = &world.sessions()[number];
        assert_eq!(session["calls"][0]["allowed"], true, "a session could do nothing: {session}");
    };

    let old = world.start_installed(&["run", "demo-squad"]);
    world.wait_for("the session of 0.3.22", || world.sessions().len() == 1);
    let refused = run(&built, &["install"]);
    let stop = format!("{} stop squad --repo demo", link.display());
    assert!(!refused.status.success() && text(&refused).contains(&stop), "{}", text(&refused));
    assert_eq!(link.canonicalize().ok(), Some(python.clone()));
    // The command that it names ends the run after this session.
    done(&link, &["stop", "squad", "--repo", "demo"]);
    world.write("first", "");
    assert_eq!(old.end().code, Some(0));
    allowed(0);
    done(&built, &["install"]);

    // Now a run of this program, and the way back in its first session. The next round is Python's.
    let new = world.start_installed(&["restless", "squad", "--hours", "1"]);
    world.wait_for("the session of this program", || world.sessions().len() == 2);
    done(&link, &["update", "--back"]);
    assert_eq!(link.canonicalize().ok(), Some(python));
    world.write("second", "");
    world.write("third", "");
    let ran = new.end();
    assert_eq!((ran.code, world.sessions().len()), (Some(0), 3), "{ran:?}");
    allowed(1);
    allowed(2);
}
