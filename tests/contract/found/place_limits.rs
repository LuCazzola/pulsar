//! The limits of a place and the share of each repository (#278): before them, a limit that was missing meant no limit,
//! and each repository that the file named could take the whole place.
use std::fs;

use contract::{Ran, World, json_file, world};
use serde_json::json;

/// `ssh` to another computer, which is the folder `far/` of the case.
const SSH: &str = r#"
for last; do case $last in -G | -N) exit 0 ;; -O) exit 1 ;; esac; done
cd AT/far && HOME=AT/far sh -c "$last""#;
/// A container program that makes no box. To the test of a place it answers as a closed box does.
const ENGINE: &str = r#"
[ "$1" = kill ] && exit 0
echo "$*" >>AT/engine.log
for word; do case $word in
  type=bind,source=*,target=/work/out) out=${word#type=bind,source=}; out=${out%,target=/work/out} ;;
esac; done
case $* in *'try home'*)
  echo result >"$out/result"
  printf '%s\n' 'home 0' 'jobs 0' 'socket 0' 'system 0' 'variables 0' 'network NET' 'code 1' 'results 1' 'gpus 0' ;;
esac"#;
const FILE: &str = "config/places/far.toml";

fn far(network: u8) -> World {
    let world = world!();
    let at = world.path("").display().to_string();
    for (name, script) in [("ssh", SSH), ("podman", ENGINE)] {
        let script = script.replace("AT/", &format!("{}/", at.trim_end_matches('/'))).replace("NET", &network.to_string());
        world.program(name, &script);
    }
    world.write("far/a file", "of the other computer");
    world
}

fn add(world: &World, more: &[&str], typed: &str) -> Ran {
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    let usual = ["place", "add", "far", "--project", "acme/demo", "--box", "podman", "--image", &image];
    world.at_terminal(&[&usual[..], &["--ssh", "zofia@big", "--folder", "~/jobs"], more].concat(), typed)
}

fn file(world: &World) -> String {
    fs::read_to_string(world.path(FILE)).expect("the file of the place")
}

fn started(world: &World) -> usize {
    fs::read_to_string(world.path("engine.log")).unwrap_or_default().lines().count()
}

/// What the watcher says of a job of this repository that waits for the place. The job is not started.
fn refused(world: &World, project: &str) -> String {
    let job = json!({"id": "j00000001", "asked": "2026-12-25T10:00:00+00:00", "name": "train", "run": ["true"], "hours": 1.0,
        "results": "out", "repo": "demo", "project": project, "wanted": "far", "image": "small", "told": true});
    world.write("state/jobs/j00000001/job.json", &job.to_string());
    let before = started(world);
    let ran = world.pulsar(&["job-look"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(started(world), before, "a job was started");
    let now = json_file(&world.path("state/jobs/j00000001/job.json"));
    assert!(now["state"] != "running" && now["state"] != "done", "{now}");
    now["note"].as_str().unwrap_or_default().to_string()
}

#[test]
fn a_place_takes_no_job_without_each_of_the_five_limits() {
    let world = far(0);
    let added = add(&world, &[], "");
    assert_eq!(added.code, Some(0), "{}", added.out);
    let whole = file(&world);
    // `place add` chose each limit that the person did not give, and named it.
    assert!(added.out.contains("limits: 1 jobs, 24 hours, 0 GPUs, 60 GPU hours a week"), "{}", added.out);
    for limit in ["jobs", "hours", "gpus", "gpu_hours_week", "disk_gb"] {
        let mut inside = false;
        let lines = whole.lines().filter(|line| {
            inside = *line == "[limits]" || inside && !line.starts_with('[');
            !(inside && line.starts_with(&format!("{limit} =")))
        });
        world.write(FILE, &lines.map(|line| format!("{line}\n")).collect::<String>());
        assert_ne!(file(&world), whole, "{limit}");
        let note = refused(&world, "acme/demo");
        assert!(note.contains(&format!("no limit `{limit}`")) && note.contains("pulsar place allow far"), "{limit}: {note}");
        let listed = world.pulsar(&["place", "list"]);
        assert!(listed.out.contains("takes no job") && listed.out.contains("pulsar place allow far"), "{limit}: {listed:?}");
    }
}

#[test]
fn a_repository_gets_nothing_of_a_place_before_the_persons_command() {
    let mut world = far(0);
    assert_eq!(add(&world, &[], "").code, Some(0));
    // An old file names the repository in its list. That is no share.
    let old = format!("projects = [\"acme/other\"]\n{}", file(&world));
    world.write(FILE, &old);
    let command = "pulsar place allow far acme/other";
    let note = refused(&world, "acme/other");
    // A part of the name is a private word of this place, so an agent reads the command without it.
    assert!(note.contains("pulsar place allow far "), "{note}");
    assert!(world.pulsar(&["place", "list"]).out.contains(command));

    // Without a person at a terminal nothing changes, and a session of a coding agent has no person.
    let allow = ["place", "allow", "far", "acme/other"];
    let ran = world.pulsar(&allow);
    assert!(ran.code == Some(1) && file(&world) == old, "{ran:?}");
    world.set("CLAUDECODE", "1");
    let ran = world.at_terminal(&allow, "");
    assert!(ran.code == Some(1) && file(&world) == old, "{ran:?}");
    world.set("CLAUDECODE", "");

    let ran = world.at_terminal(&["place", "allow", "far", "not a repository"], "");
    assert!(ran.code == Some(1) && file(&world) == old, "{ran:?}");
    // A terminal that closes gives no answer. Each question has its own Ctrl-D, so a wrong program does not wait.
    for typed in ["\u{4}\u{4}", "1\n\u{4}"] {
        let ran = world.at_terminal(&allow, typed);
        assert!(ran.code == Some(1) && file(&world) == old, "{typed:?}: {ran:?}");
    }
    let ran = world.at_terminal(&allow, "1\n5\n");
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let listed = world.pulsar(&["place", "list"]);
    assert!(listed.out.contains("acme/other: 1 jobs at the same time, 0.0 of 5 GPU hours"), "{listed:?}");
    assert!(!listed.out.contains(command), "{listed:?}");
}

#[test]
fn the_network_of_a_box_counts_only_after_the_typed_nickname() {
    let world = far(1);
    let added = add(&world, &["--network"], "yes\n");
    assert!(added.code == Some(1) && added.out.contains("send away"), "{}", added.out);
    assert_eq!(started(&world), 0, "a job was started: {}", added.out);
    let tested = world.at_terminal(&["place", "test", "far"], "far\n");
    assert_eq!(tested.code, Some(0), "{}", tested.out);

    // Who changes the box by hand is asked again, and no job goes there before.
    world.write(FILE, &file(&world).replace("small = ", "other = "));
    let before = started(&world);
    let tested = world.at_terminal(&["place", "test", "far"], "no\n");
    assert!(tested.code == Some(1) && started(&world) == before, "{}", tested.out);
}
