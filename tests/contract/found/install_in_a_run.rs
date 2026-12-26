//! An install or a way back while runs work (#244). The hooks of the program in Python start Python with the installed
//! link. So a link that leads to the Rust program makes each later session of a run of 0.3 useless.
use std::fs::{self, File};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::process::Command;

use contract::world::write_program;
use contract::{World, program, world};
use serde_json::{Value, json};

const OLD: &str = "versions/0.3.22-000000000000/bin/pulsar";

/// `zoe` in the constellation `squad`, whose sessions wait for the file `go` and then make one call.
fn team() -> World {
    let world = world!();
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    world.plays("zoe", json!([{"until": "go", "calls": [{"tool": "Bash", "input": {"command": "echo still here"}}]}]));
    world
}

/// The installed program becomes one in Python, as far as an install can see it: its folder has `pulsar_core/`.
fn install_the_old(world: &World) -> PathBuf {
    let link = world.path("state/bin/pulsar");
    let file = world.path("state/bin").join(OLD);
    let folder = file.ancestors().nth(2).expect("the folder of the version");
    fs::create_dir_all(folder.join("pulsar_core")).expect("a folder");
    fs::create_dir_all(folder.join("bin")).expect("a folder");
    write_program(&file, "#!/bin/sh\nexit 0\n");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("a program can start");
    let _ = fs::remove_file(&link);
    symlink(OLD, &link).expect("the link");
    link
}

/// The link, the note of the way back, and the versions on this computer.
fn installed(world: &World) -> (Option<PathBuf>, Option<String>, Vec<String>) {
    let versions = fs::read_dir(world.path("state/bin/versions")).into_iter().flatten().flatten();
    let mut versions: Vec<String> = versions.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    versions.sort();
    let link = fs::read_link(world.path("state/bin/pulsar")).ok();
    (link, fs::read_to_string(world.path("state/bin/before")).ok(), versions)
}

/// The command fails, names each of `says`, and leaves the installed program as it was.
fn refused(world: &World, args: &[&str], says: &[&str]) {
    let before = installed(world);
    let ran = world.pulsar(args);
    assert_ne!(ran.code, Some(0), "{args:?}: {ran:?}");
    for words in says {
        assert!(ran.err.contains(words), "{args:?} does not say `{words}`: {ran:?}");
    }
    assert_eq!(installed(world), before, "{args:?} changed something: {ran:?}");
}

fn succeeds(world: &World, args: &[&str]) {
    let ran = world.pulsar(args);
    assert_eq!(ran.code, Some(0), "{args:?}: {ran:?}");
}

#[test]
fn an_install_refuses_while_a_run_of_the_old_program_works() {
    if program::is_python() {
        return; // the program in Python has no such check
    }
    let world = team();
    // The version that a way back would take, installed while nothing runs.
    succeeds(&world, &["install"]);
    let (name, ..) = installed(&world);
    let name = name.expect("a link").iter().nth(1).expect("the folder of the version").to_string_lossy().into_owned();
    let link = install_the_old(&world);
    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the session", || world.sessions().len() == 1);
    let stop = format!("{} stop squad --repo demo", link.display());
    refused(&world, &["install"], &[&stop]);
    let ran = world.pulsar(&["install"]);
    assert!(!ran.err.contains("demo-zoe"), "the agent of the constellation has no stop of its own: {ran:?}");
    // The way back onto this program is such a step too.
    world.write("state/bin/before", &format!("{name}\n"));
    refused(&world, &["update", "--back"], &[&stop]);
    world.write("go", "");
    assert_eq!(run.end().code, Some(0));
    // The run is over, and the files of its locks stay. Nobody holds them.
    assert!(world.path("state/locks/demo-squad.lock").is_file(), "no lock file is left, so this proves nothing");
    succeeds(&world, &["update", "--back"]);
    assert_ne!(fs::read_link(&link).expect("a link"), PathBuf::from(OLD));
}

#[test]
fn an_install_names_how_to_end_an_agent_that_runs_alone() {
    if program::is_python() {
        return;
    }
    let world = team();
    install_the_old(&world);
    let run = world.start(&["run", "demo-zoe"]);
    world.wait_for("the session", || world.sessions().len() == 1);
    refused(&world, &["install"], &["demo-zoe runs: `kill "]);
    world.write("go", "");
    assert_eq!(run.end().code, Some(0));
    succeeds(&world, &["install"]);
}

/// A `sync` of 0.3 renames the file of a removed constellation or agent, also while it runs. A damaged file is as silent.
/// The run holds its lock all the same, and the command that the refusal names ends it.
#[test]
fn an_install_finds_a_run_whose_routine_is_removed_or_damaged() {
    if program::is_python() {
        return;
    }
    let world = team();
    install_the_old(&world);
    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the session", || world.sessions().len() == 1);
    let routines = world.path("state/routines");
    let remove = |id: &str| fs::rename(routines.join(format!("{id}.json")), routines.join(format!("{id}.removed"))).expect("the routine");
    // One process holds both locks, so it is one run with one command.
    remove("demo-squad");
    refused(&world, &["install"], &["demo-squad, demo-zoe runs: `kill "]);
    remove("demo-zoe");
    refused(&world, &["install"], &["demo-squad, demo-zoe runs: `kill "]);
    world.write("state/routines/demo-squad.json", "{");
    refused(&world, &["install"], &["demo-squad, demo-zoe runs: `kill "]);
    let ran = world.pulsar(&["install"]);
    let pid = ran.err.split("`kill ").nth(1).and_then(|rest| rest.split('`').next()).expect("the command");
    assert!(Command::new("kill").arg(pid).status().expect("kill starts").success());
    run.end();
    succeeds(&world, &["install"]);
}

/// A talk of the control page runs in the loop of the page, which holds `page.lock`.
#[test]
fn an_install_refuses_while_a_talk_of_the_old_program_works() {
    if program::is_python() {
        return;
    }
    let world = team();
    install_the_old(&world);
    let talk = |status: &str| world.write("state/page/demo/talks/abc.json", &json!({"status": status}).to_string());
    fs::create_dir_all(world.path("state/locks")).expect("a folder");
    let page = File::create(world.path("state/locks/page.lock")).expect("a lock file");
    page.lock().expect("the loop of the page holds it");
    talk("thinking");
    refused(&world, &["install"], &["systemctl --user stop pulsar-page.service"]);
    // It waits for the person now, so no session of it works.
    talk("asking");
    succeeds(&world, &["install"]);
    install_the_old(&world);
    talk("thinking");
    // No loop is there: the next one starts the turn anew. A close alone frees nothing while a child of another case still
    // holds a copy of the open file.
    page.unlock().expect("the loop of the page is gone");
    succeeds(&world, &["install"]);
}

/// The same bytes with another version, so an install of it has a way back.
fn newer_copy(world: &World) -> PathBuf {
    let from = program::under_test();
    let said = world.command(&from).arg("--version").output().expect("it starts");
    let old = String::from_utf8_lossy(&said.stdout).trim().strip_prefix("pulsar ").expect("a version").to_string();
    let new = format!("9{}", &old[1..]);
    let mut bytes = fs::read(&from).expect("the program");
    let places: Vec<usize> = bytes.windows(old.len()).enumerate().filter(|(_, part)| *part == old.as_bytes()).map(|(at, _)| at).collect();
    for at in places {
        bytes[at..at + new.len()].copy_from_slice(new.as_bytes());
    }
    let to = world.path("newer");
    write_program(&to, bytes);
    fs::set_permissions(&to, fs::Permissions::from_mode(0o755)).expect("a program can start");
    to
}

/// A session of this program names it by the folder of its version, so the way back needs no check.
#[test]
fn the_way_back_leaves_a_run_of_this_program_whole() {
    if program::is_python() {
        return;
    }
    let world = team();
    succeeds(&world, &["install"]);
    let newer = world.command(&newer_copy(&world)).arg("install").output().expect("it starts");
    assert!(newer.status.success(), "{}", String::from_utf8_lossy(&newer.stderr));
    let run = world.start_installed(&["run", "demo-squad"]);
    world.wait_for("the session", || world.sessions().len() == 1);
    let link = fs::read_link(world.path("state/bin/pulsar")).expect("a link");
    succeeds(&world, &["update", "--back"]);
    assert_ne!(fs::read_link(world.path("state/bin/pulsar")).expect("a link"), link, "the way back did not happen");
    world.write("go", "");
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let call: &Value = &world.sessions()[0]["calls"][0];
    assert_eq!(call["allowed"], true, "the guard of the run does not start any more: {call}");
    assert_eq!(world.runs("demo-zoe")[0]["outcome"], "success");
}
