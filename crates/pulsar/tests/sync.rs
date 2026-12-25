//! What a sync costs. The outside suite cannot hold this: the program in Python reads git anew for each constellation.
use std::path::Path;

use contract::World;
use contract::world::CONFIG;

/// A sync starts git for a branch once, however many constellations work into it. Each start costs time at each run.
#[test]
fn a_sync_checks_a_shared_target_branch_once() {
    // A sync needs no coding agent, so `true` stands in for each program.
    let world = World::new("true", CONFIG).with_reporter();
    for name in ["noon", "evening"] {
        world.constellation(name, "description = \"Write a report.\"\nagents = [\"reporter\"]\nschedule = \"*-*-* 07:00:00\"\n");
    }
    let log = world.path("git.log");
    world.program(
        "git",
        &format!(
            r#"echo "$*" >> '{}'; [ "$*" = "remote get-url origin" ] && set -- config --get remote.origin.url; exec /usr/bin/git "$@""#,
            log.display()
        ),
    );
    let sync = || {
        let done = world.command(Path::new(env!("CARGO_BIN_EXE_pulsar"))).arg("sync").output().expect("the program starts");
        assert!(done.status.success(), "{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    };
    sync(); // makes the collection branch
    std::fs::remove_file(&log).expect("the calls of the first sync");
    sync();
    let calls = std::fs::read_to_string(&log).expect("the calls of git");
    let of_the_target: Vec<&str> =
        calls.lines().filter(|call| call.starts_with("merge-base") || call.ends_with(" refs/remotes/origin/agents/pulsar/main")).collect();
    assert_eq!(
        of_the_target,
        [
            "rev-parse --verify --quiet refs/remotes/origin/agents/pulsar/main",
            "merge-base --is-ancestor refs/remotes/origin/main refs/remotes/origin/agents/pulsar/main",
            "rev-parse --verify --quiet refs/remotes/origin/agents/pulsar/main",
        ],
        "{calls}"
    );
}
