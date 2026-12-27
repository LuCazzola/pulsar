//! `pulsar setup remove`: one repository leaves this computer, and the others stay.
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::Path;

use contract::page::{STATE_REPOSITORY, at_terminal_meanwhile};
use contract::world::{BOB, CONFIG};
use contract::{Ran, World, world};
use serde_json::json;

use crate::setup::finished;

const ASKS: &str = "Remove it?";

/// All that a removal could change on this computer, without the locks and the clones.
fn traces(world: &World) -> BTreeMap<String, String> {
    fn below(folder: &Path, found: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                below(&path, found);
            } else {
                found.insert(path.display().to_string(), fs::read_to_string(&path).unwrap_or_default());
            }
        }
    }
    let mut found = BTreeMap::new();
    for folder in ["state/routines", "state/setup", "state/copies", "config", "units"] {
        below(&world.path(folder), &mut found);
    }
    found
}

/// The names of the files in a folder of the case that have `part` in them.
fn named(world: &World, folder: &str, part: &str) -> Vec<String> {
    let there = fs::read_dir(world.path(folder)).into_iter().flatten().flatten();
    let mut found: Vec<String> =
        there.map(|entry| entry.file_name().to_string_lossy().into_owned()).filter(|name| name.contains(part)).collect();
    found.sort();
    found
}

/// No timer, routine or line of `pulsar list` names the repository.
fn assert_gone(world: &World) {
    assert_eq!(named(world, "units", "pulsar-demo-r"), Vec::<String>::new());
    assert_eq!(named(world, "units", "pulsar-demo-m"), Vec::<String>::new());
    assert_eq!(named(world, "state/routines", ".json").iter().filter(|name| !name.starts_with("demo-web-")).count(), 0);
    let list = world.pulsar(&["list"]);
    assert!(list.out.lines().all(|line| line.contains("demo-web-")), "{list:?}");
}

/// A repository with its timers: the agent `reporter` and the constellation `morning`.
fn linked() -> World {
    let world = world!().with_reporter();
    world.sync();
    assert!(!named(&world, "units", "pulsar-demo-morning").is_empty());
    world
}

fn says_yes(world: &World, args: &[&str]) -> Ran {
    at_terminal_meanwhile(world, args, &[(ASKS, "y")], || {})
}

/// Covers: setup remove
#[test]
fn a_repository_is_linked_removed_and_linked_again_with_a_new_yes() {
    let world = finished();
    assert!(!named(&world, "units", "pulsar-demo-").is_empty());
    world.write("state/accounts/demo", "default\n");
    let ran = says_yes(&world, &["setup", "remove"]);
    assert_eq!(ran.code, Some(0), "{}", ran.out);
    for kept in ["state/accounts/demo", "state/repos/demo"] {
        assert!(world.path(kept).exists(), "{kept} stays");
        assert!(ran.out.contains(&world.path(kept).display().to_string()), "no {kept}: {}", ran.out);
    }
    for words in ["Goes:", "Stays:", "demo.app.pem", "https://github.com/settings/apps/", "in a checkout links it again"] {
        assert!(ran.out.contains(words), "no {words}: {}", ran.out);
    }
    assert_gone(&world);
    assert!(world.path("config/demo.app.pem").is_file(), "the key stays");
    assert!(!world.path("state/setup/demo.accepted.json").exists());

    let synced = world.pulsar(&["sync"]);
    assert_ne!(synced.code, Some(0), "{synced:?}");
    assert!(synced.err.contains("`pulsar setup`"), "{synced:?}");
    assert_gone(&world);

    let no = world.at_terminal(&["setup"], "n\n");
    assert!(no.out.contains("Start?"), "it asks for the yes again: {}", no.out);
    assert_gone(&world);
    let again = at_terminal_meanwhile(&world, &["setup"], &[("Start?", "y"), ("Set it up now?", "n")], || {});
    assert_eq!(again.code, Some(0), "{}", again.out);
    assert!(!named(&world, "units", "pulsar-demo-").is_empty(), "{}", again.out);
}

/// Covers: setup remove
#[test]
fn a_removal_without_the_persons_yes_changes_nothing() {
    let mut world = linked();
    let before = traces(&world);
    let no = at_terminal_meanwhile(&world, &["setup", "remove"], &[(ASKS, "")], || {});
    assert_eq!(no.code, Some(1), "{}", no.out);
    for ran in [world.pulsar(&["setup", "remove"]), world.piped(&["setup", "remove", "demo"], "y\n")] {
        assert_ne!(ran.code, Some(0), "{ran:?}");
        assert!(ran.err.contains("in a terminal"), "{ran:?}");
        assert!(ran.out.contains("Goes:"), "what would go is shown: {ran:?}");
    }
    world.set("PULSAR_CAN", "code");
    let agent = world.at_terminal(&["setup", "remove"], "y\n");
    assert_ne!(agent.code, Some(0), "{}", agent.out);
    assert!(agent.out.contains("an agent session does not run it"), "{}", agent.out);
    assert_eq!(traces(&world), before);
}

/// A second repository on this computer, whose name begins as the first one's does.
fn second(world: &World) {
    let routine = json!({"id": "demo-web-morning", "repo": "demo-web", "url": "https://github.com/acme/demo-web.git",
                         "constellation": "morning", "schedule": "*-*-* 08:00:00"});
    world.write("state/routines/demo-web-morning.json", &routine.to_string());
    world.write("units/pulsar-demo-web-morning.timer", "[Timer]\n");
    world.write("units/pulsar-demo-web-morning.service", "[Service]\n");
    world.write("state/setup/demo-web.json", r#"{"ready": "2026-12-24"}"#);
    world.write("state/setup/demo-web.accepted.json", "{}");
    world.write("config/page.json", &json!({"state_repo": STATE_REPOSITORY, "repos": ["demo", "demo-web"]}).to_string());
}

fn of_second(world: &World) -> BTreeMap<String, String> {
    traces(world).into_iter().filter(|(path, _)| path.contains("demo-web")).collect()
}

/// Covers: setup remove
#[test]
fn the_name_alone_removes_one_repository_and_leaves_its_neighbour() {
    let world = linked();
    second(&world);
    let others = of_second(&world);
    fs::remove_dir_all(world.checkout()).expect("the checkout goes");
    let before = traces(&world);
    for name in ["../demo", "demo/..", "Demo", "dem"] {
        let ran = world.at_terminal(&["setup", "remove", name], "y\n");
        assert_eq!(ran.code, Some(1), "{name}: {}", ran.out);
        assert!(ran.out.contains("nothing changed"), "{name}: {}", ran.out);
    }
    assert_eq!(traces(&world), before);

    let ran = says_yes(&world, &["setup", "remove", "demo"]);
    assert_eq!(ran.code, Some(0), "{}", ran.out);
    assert_gone(&world);
    assert_eq!(of_second(&world), others);
    let page: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(world.path("config/page.json")).expect("the page")).expect("JSON");
    assert_eq!(page["repos"], json!(["demo-web"]));
    // The state repository of this case answers nothing: all of this computer's part is done all the same.
    assert!(ran.out.contains("Left on GitHub"), "{}", ran.out);
    // Again, with nothing left to do.
    let again = says_yes(&world, &["setup", "remove", "demo"]);
    assert_eq!(again.code, Some(0), "{}", again.out);
}

/// The lock of a run, as the run itself holds it.
fn held(world: &World, name: &str) -> File {
    fs::create_dir_all(world.path("state/locks")).expect("the locks");
    let file = File::options().create(true).truncate(false).write(true).open(world.path("state/locks").join(name)).expect("a lock");
    file.lock().expect("nobody has it");
    file
}

/// Covers: setup remove
#[test]
fn what_goes_on_stops_the_removal_and_is_named() {
    let world = linked();
    let before = traces(&world);
    let refused = |says: &str| {
        let ran = world.at_terminal(&["setup", "remove"], "y\n");
        assert_eq!(ran.code, Some(1), "{}", ran.out);
        assert!(ran.out.contains(says) && !ran.out.contains(ASKS), "no {says}: {}", ran.out);
        assert_eq!(traces(&world), before);
    };
    let run = held(&world, "demo-morning.lock");
    refused("stop morning --repo demo");
    drop(run);
    let agent = held(&world, "demo-reporter.lock");
    refused("demo-reporter runs");
    drop(agent);

    let record = json!({"id": "j0123abcd", "asked": "2026-12-24T07:00:00+00:00", "name": "train", "run": ["true"], "results": "out",
                        "hours": 1, "repo": "demo", "state": "running"});
    world.write("state/jobs/j0123abcd/job.json", &record.to_string());
    refused("pulsar job stop j0123abcd");
    fs::remove_dir_all(world.path("state/jobs")).expect("the job ends");

    world.write("state/page/demo/talks/j00000001.json", r#"{"status": "thinking"}"#);
    let page = held(&world, "page.lock");
    refused("a talk on the control page works");
    drop(page);
}

/// Covers: setup remove
#[test]
fn a_run_that_starts_while_the_question_stands_stops_the_removal() {
    let world = linked();
    let before = traces(&world);
    let mut run = None;
    let ran = at_terminal_meanwhile(&world, &["setup", "remove"], &[(ASKS, "y")], || run = Some(held(&world, "demo-morning.lock")));
    assert_eq!(ran.code, Some(1), "{}", ran.out);
    assert!(ran.out.contains("stop morning --repo demo"), "{}", ran.out);
    assert_eq!(traces(&world), before);
}

/// Covers: setup remove
#[test]
fn a_removal_that_was_cut_goes_on_and_ends_the_same_way() {
    let world = linked();
    fs::remove_dir_all(world.checkout()).expect("the checkout goes");
    let systemctl = world.path("bin/systemctl");
    let stand_in = fs::read_link(&systemctl).expect("the stand-in");
    // The command dies as it takes the first timer away.
    world.program("systemctl", "kill -9 $PPID");
    let cut = world.at_terminal(&["setup", "remove", "demo"], "y\n");
    assert_ne!(cut.code, Some(0), "{}", cut.out);
    assert!(!named(&world, "state/routines", ".json").is_empty(), "it was cut before its end: {}", cut.out);
    fs::remove_file(&systemctl).expect("the script");
    std::os::unix::fs::symlink(stand_in, &systemctl).expect("the stand-in again");
    let again = says_yes(&world, &["setup", "remove", "demo"]);
    assert_eq!(again.code, Some(0), "{}", again.out);
    assert_gone(&world);
}

/// The accepted settings go after the timers: a timer that stays must not take what somebody else merged.
/// Covers: setup remove
#[test]
fn a_removal_that_stops_in_the_middle_accepts_no_settings_of_somebody_else() {
    let world = linked();
    let opened = CONFIG.replace("deny_read = [\"~\"]", "deny_read = []");
    assert_ne!(opened, CONFIG);
    world.merge(BOB, &[(".skills/pulsar/config.toml", &opened)]);
    let accepted = || fs::read_to_string(world.path("state/setup/demo.accepted.json")).expect("what was accepted");
    let before = accepted();
    let refused = || {
        let synced = world.pulsar(&["sync"]);
        assert_ne!(synced.code, Some(0), "{synced:?}");
        assert!(synced.err.contains("you did not accept that"), "{synced:?}");
        assert_eq!(accepted(), before);
    };
    refused();
    // The timers cannot be taken away: the command fails, or dies there.
    let systemctl = world.path("bin/systemctl");
    let stand_in = fs::read_link(&systemctl).expect("the stand-in");
    for script in ["exit 1", "kill -9 $PPID"] {
        world.program("systemctl", script);
        let stopped = world.at_terminal(&["setup", "remove", "demo"], "y\n");
        assert_ne!(stopped.code, Some(0), "{script}: {}", stopped.out);
        assert!(!world.path("state/setup/demo.json").exists(), "{script}: the removal had begun");
        assert!(!named(&world, "units", "pulsar-demo-morning").is_empty(), "{script}: the timer stays");
        fs::remove_file(&systemctl).expect("the script");
        std::os::unix::fs::symlink(&stand_in, &systemctl).expect("the stand-in again");
        refused();
    }
}

/// Covers: setup remove
#[test]
fn the_state_of_the_control_page_loses_this_computers_entry() {
    let mut world = world!();
    world.with_work();
    let page = world.with_page();
    let done = page.publish();
    assert_eq!(done.code, Some(0), "{done:?}");
    let written = |world: &World| {
        let bare = world.path("state.git").display().to_string();
        world.git(&["-C", &bare, "ls-tree", "-r", "--name-only", "main"], "")
    };
    assert!(written(page.world).contains("/demo/state.json"));
    let ran = says_yes(page.world, &["setup", "remove"]);
    assert_eq!(ran.code, Some(0), "{}", ran.out);
    assert!(!ran.out.contains("Left on GitHub"), "{}", ran.out);
    assert!(!written(page.world).contains("/demo/"), "{}", written(page.world));
}
