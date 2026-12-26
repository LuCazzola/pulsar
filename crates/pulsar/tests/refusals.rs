//! What the commands of a person refuse, and when a token for the control page is not asked for or a code not shown.
use std::fs::{self, File};
use std::path::Path;
use std::process::Command;

use base::Computer;
use base::runs;
use base::systemd::Systemd;
use contract::github::GitHub;
use contract::page::{Phone, STATE_REPOSITORY};
use contract::world::CONFIG;
use contract::{Ran, World};
use serde_json::json;

const MINE: &str = env!("CARGO_BIN_EXE_pulsar");

/// Whether this is the start of a test with `PULSAR_BIN` on the program of Cargo, which `World` then takes. The first start
/// makes that one and waits for it.
fn on_this_program(name: &str) -> bool {
    if std::env::var_os("PULSAR_BIN").is_some_and(|program| program == MINE) {
        return true;
    }
    let done = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", name, "--nocapture"])
        .env("PULSAR_BIN", MINE)
        .output()
        .expect("it starts");
    let (out, err) = (String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(done.status.success() && out.contains("1 passed"), "{out}\n{err}");
    false
}

fn world() -> World {
    let beside = Path::new(MINE).with_file_name("stand-in");
    let built = Command::new(env!("CARGO")).args(["build", "--quiet", "-p", "contract", "--bin", "stand-in"]).status();
    assert!(built.expect("Cargo starts").success() && beside.is_file(), "the stand-in is not built");
    World::new(beside.to_str().expect("a path"), CONFIG).with_reporter()
}

fn synced() -> World {
    let world = world();
    world.sync();
    world
}

fn said(ran: &Ran) -> String {
    format!("{}{}", ran.out, ran.err)
}

fn refused(world: &World, args: &[&str], why: &str) {
    let ran = world.pulsar(args);
    assert!(ran.code != Some(0) && said(&ran).contains(why), "{args:?}: {ran:?}");
}

fn done(world: &World, args: &[&str]) {
    let ran = world.pulsar(args);
    assert_eq!(ran.code, Some(0), "{args:?}: {ran:?}");
}

#[test]
fn a_change_of_the_constellations_that_cannot_be_is_refused_and_leaves_nothing() {
    if !on_this_program("a_change_of_the_constellations_that_cannot_be_is_refused_and_leaves_nothing") {
        return;
    }
    let world = synced();
    let file = || fs::read_to_string(world.path("config/demo.toml")).unwrap_or_default();
    refused(&world, &["constellation", "agents", "morning"], "has its usual agents");
    refused(&world, &["constellation", "agents", "morning", "ghost"], "no agent 'ghost'");
    refused(&world, &["constellation", "agents", "other", "reporter"], "no constellation");
    refused(&world, &["constellation", "back", "morning"], "was not removed");
    for name in ["morning", "reporter"] {
        refused(&world, &["constellation", "add", name, "reporter"], "is taken");
    }
    refused(&world, &["constellation", "add", "other", "ghost"], "no agent 'ghost'");
    refused(&world, &["constellation", "add", "other", "reporter", "--schedule", "soon"], "calendar");
    assert!(!file().contains("other") && !world.path("state/routines/demo-other.json").exists(), "{}", file());

    done(&world, &["constellation", "add", "mine", "reporter"]);
    refused(&world, &["constellation", "agents", "mine"], "one agent or more");

    // It runs: its note is there, and somebody holds its lock.
    fs::create_dir_all(world.path("state/active")).expect("a folder");
    fs::create_dir_all(world.path("state/locks")).expect("a folder");
    fs::write(world.path("state/active/demo-morning.json"), "{}").expect("the note");
    let lock = File::create(world.path("state/locks/demo-morning.lock")).expect("the lock");
    lock.lock().expect("it is held");
    refused(&world, &["constellation", "remove", "morning"], "runs now");
    lock.unlock().expect("it is free"); // a close alone leaves it held by a child of another case

    done(&world, &["constellation", "remove", "morning"]);
    refused(&world, &["constellation", "add", "morning", "reporter"], "bring it back");
}

#[test]
fn a_name_that_this_computer_does_not_have_stops_the_change_and_the_sync() {
    if !on_this_program("a_name_that_this_computer_does_not_have_stops_the_change_and_the_sync") {
        return;
    }
    let world = synced();
    refused(&world, &["set", "morning.reporter.method", "none"], "no method");
    refused(&world, &["set", "other.enabled", "on"], "other");
    world.write("config/demo/agents/stranger.md", "---\nname: stranger\ncan: code\nharness: other\nmodel: opus\n---\nWork.\n");
    refused(&world, &["sync"], "`harness` is one of");
}

/// A sign-in as far as the question for the token, with these lines typed. `lines` is the height of the window.
fn sign_in(lines: &str, typed: &str) -> (Ran, String) {
    let token = format!("github_pat_{}", "d".repeat(40));
    let mut world = world();
    world.set("LINES", lines);
    world.set("COLUMNS", "160");
    world.hosts_state();
    world.sync();
    let phone = Phone { token: token.clone(), ..Phone::default() };
    GitHub::hosted(&world.github, |page| page.phones = vec![phone]);
    let ran = world.at_terminal(&["page"], &typed.replace("TOKEN", &token));
    (ran, token)
}

#[test]
fn a_small_window_shows_no_half_code() {
    if !on_this_program("a_small_window_shows_no_half_code") {
        return;
    }
    let (ran, _) = sign_in("20", "y\nVega\nMy phone\nTOKEN\nlink\n\n");
    let all = said(&ran);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(all.contains("too small") && !all.contains('▀'), "{all}");
}

#[test]
fn without_a_terminal_no_token_is_asked_for() {
    if !on_this_program("without_a_terminal_no_token_is_asked_for") {
        return;
    }
    let world = world();
    world.hosts_state();
    world.sync();
    let ran = world.pulsar(&["page", "--create", STATE_REPOSITORY]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(said(&ran).contains("run `pulsar page` in a terminal") && !said(&ran).contains("Paste"), "{ran:?}");
}

/// `needs_a_yes_with_its_name`, for a repository that is not there.
#[test]
fn a_yes_with_another_name_makes_no_state_repository() {
    if !on_this_program("a_yes_with_another_name_makes_no_state_repository") {
        return;
    }
    let world = world();
    world.hosts_state();
    world.sync();
    refused(&world, &["page", "--create", "acme/other"], "nothing was made");
    let made = world.github.requests().iter().any(|call| call.method == "POST" && call.path == "/user/repos");
    assert!(!made && !world.path("config/page.json").exists());
}

#[test]
fn outside_a_session_nothing_is_shown() {
    if !on_this_program("outside_a_session_nothing_is_shown") {
        return;
    }
    let world = synced();
    refused(&world, &["show", "a.png", "--title", "A list", "--text", "It is new.", "--task", "5"], "this is not one");
}

/// A stop that a person planned belongs to its run: a new one starts without it.
#[test]
fn a_new_restless_run_forgets_the_stop_of_the_one_before() {
    if !on_this_program("a_new_restless_run_forgets_the_stop_of_the_one_before") {
        return;
    }
    let world = world();
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    world.plays("zoe", json!([{"report": "Did it."}, {"report": "nothing to do"}]));
    let timer = Systemd { units: world.path("units"), live: false };
    let computer = Computer::at(&world.path("home"), world.path("state"), world.path("config"), timer, Vec::new());
    for left in [runs::wish_path(&computer, "demo-squad"), runs::taken_path(&computer, "demo-squad")] {
        fs::create_dir_all(left.parent().expect("a folder")).expect("a folder");
        fs::write(left, r#"{"after": "round"}"#).expect("what is left of the run before");
    }
    done(&world, &["restless", "squad", "--hours", "1"]);
    assert_eq!(world.sessions().len(), 2, "the old stop ended the new run");
}
