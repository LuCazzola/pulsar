//! A computer that holds a state: what a person reads of it, what a file of it looks like, and what they hear of one with a
//! wrong form, or of settings that somebody else changed. The fixed answers in `fixed/` were recorded from pulsar in Python.
use std::collections::BTreeMap;

use contract::world::{BOB, CONFIG};
use contract::{Ran, World, json_file, program, world};
use serde_json::{Value, json};

const SETTINGS: &str = ".skills/pulsar/config.toml";

/// Two agents in one constellation, with settings of this computer.
fn team() -> World {
    let world = world!();
    world.agent("zoe", "code");
    world.agent("max", "review");
    world.write("config/demo/methods/tiger.md", "# Method: tiger\n");
    let lines = "[branches.late]\nagents = [\"zoe:tiger\", \"max\"]\n[branches.deep]\nmark = \"deep\"\nagents = [\"zoe\"]\n";
    world.constellation("squad", &format!("description = \"Work.\"\nschedule = \"*-*-* 02:00:00\"\nprefer = [\"One\"]\n{lines}"));
    let own = "[agents.zoe]\nmodel = \"haiku\"\n[constellations.squad]\nruns = 2\n[constellations.squad.agents.max]\nmax_minutes = 9\n";
    world.write("config/demo.toml", &format!("{own}[constellations.duo]\norder = [\"zoe\", \"max\"]\n"));
    world
}

fn done(ran: Ran) -> String {
    assert_eq!(ran.code, Some(0), "{ran:?}");
    ran.out
}

/// What the program wrote: the routines, the units, and what this computer accepted.
fn written(world: &World) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for folder in ["state/routines", "units"] {
        for entry in std::fs::read_dir(world.path(folder)).expect("it is there").flatten() {
            let text = std::fs::read_to_string(entry.path()).expect("a text");
            let value = serde_json::from_str(&text).unwrap_or(json!(text)); // a unit is no JSON
            out.push((entry.file_name().to_string_lossy().into_owned(), value));
        }
    }
    out.sort_by(|one, other| one.0.cmp(&other.0));
    out.push(("accepted".into(), json_file(&world.path("state/setup/demo.accepted.json"))));
    out
}

/// The routines, the units, what this computer accepted and the settings are files that a later version reads.
#[test]
fn what_sync_and_set_write_has_a_fixed_form() {
    let world = team();
    done(world.pulsar(&["sync"]));
    let before = written(&world);
    contract::fixed(&world, "sync/written.json", &format!("{:#}\n", json!(before)));
    let again = done(world.pulsar(&["sync"]));
    assert!(again.lines().count() > 9 && again.lines().all(|line| line.starts_with("unchanged ")), "{again}");
    assert_eq!(written(&world), before);

    done(world.pulsar(&["set", "squad.zoe.effort", "low"]));
    done(world.pulsar(&["constellation", "remove", "duo"]));
    let set: Value = serde_json::from_str(&done(world.pulsar(&["set", "--json"]))).expect("one JSON object");
    contract::fixed(&world, "sync/settings.json", &format!("{:#}\n", set["settings"]));
}

/// A run that died leaves its note of who is at work, and its free lock. The next look records its end.
#[test]
fn status_records_the_end_of_a_run_that_died() {
    let world = team();
    done(world.pulsar(&["sync"]));
    world.write("state/active/demo-squad.json", r#"{"agent": "zoe"}"#);
    world.write("state/locks/demo-squad.lock", ""); // the run held it, and nobody does now
    done(world.pulsar(&["status"]));
    assert_eq!(world.runs("demo-squad").len(), 1, "nobody recorded the end of the run that died");
}

/// A session types `pulsar` and gets the program that runs it, not another one of this computer.
#[test]
fn a_session_types_pulsar_and_gets_the_program_that_runs_it() {
    let world = team();
    done(world.pulsar(&["sync"]));
    world.plays("zoe", json!([{"calls": [{"tool": "Bash", "input": {"command": "command -v pulsar"}, "inside": true}]}]));
    world.pulsar(&["run", "demo-zoe"]);
    let typed = world.sessions()[0]["calls"][0]["result"]["out"].as_str().unwrap_or("").trim().to_string();
    assert_eq!(typed, program::under_test().display().to_string());
    assert_eq!(world.runs("demo-zoe").len(), 1);
}

/// No program under test wrote this state folder: its files are as 0.3.22 left them on a computer that was in use.
#[test]
fn a_person_reads_a_state_folder_of_0_3_22() {
    let world = world!();
    contract::earlier::state_of_0_3_22(&world);
    let accepted = world.path("state/setup/demo.accepted.json");
    let before = json_file(&accepted);
    for (file, command) in [
        ("list.txt", &["list"][..]),
        ("logs-squad.txt", &["logs", "demo-squad", "-n", "1000000"]),
        ("logs-zoe.txt", &["logs", "demo-zoe", "-n", "1000000"]),
        ("logs-last.txt", &["logs", "demo-squad", "-n", "1"]),
        ("status.txt", &["status", "demo"]),
        ("status.txt", &["status"]),
    ] {
        contract::fixed(&world, &format!("state-0.3.22/{file}"), &done(world.pulsar(command)));
    }
    // A command that only shows takes no other settings.
    assert_eq!(json_file(&accepted), before);
}

/// What `doctor` says of each item: `pass`, `FAIL` or `note`.
fn words(text: &str) -> BTreeMap<String, String> {
    let line = |line: &str| {
        let (word, rest) = line.split_once("  ").filter(|(word, _)| ["pass", "FAIL", "note"].contains(word))?;
        Some((rest.split_once(": ").map_or(rest, |(item, _)| item).to_string(), word.to_string()))
    };
    text.lines().filter_map(line).collect()
}

/// The answer is that of the Rust program. Python says other things after an item, so its items and their words are
/// compared, but for the known differences that `COVERAGE.md` names.
#[test]
fn doctor_of_a_state_folder_of_0_3_22_has_a_fixed_answer() {
    const PYTHON_ALONE: [&str; 6] = [
        "`claude` on the PATH",
        "`bwrap` on the PATH",
        "`socat` on the PATH",
        "the agents' Claude account is logged in",
        "pulsar's own guard is there for each session",
        "agent sessions start without connectors",
    ];
    const RUST_ALONE: &str = "Claude Code is ready";
    const OF_THIS_VERSION: &str = "the repository's pulsar files are of this version";
    let world = world!();
    contract::earlier::state_of_0_3_22(&world);
    let ran = world.pulsar(&["doctor", "."]);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    if !program::is_python() {
        contract::fixed(&world, "state-0.3.22/doctor.txt", &ran.out);
        return;
    }
    let (mut ours, mut wanted) = (words(&ran.out), words(&contract::answer("state-0.3.22/doctor.txt")));
    PYTHON_ALONE.iter().for_each(|item| assert_eq!(ours.remove(*item).as_deref(), Some("pass"), "{item}: {ran:?}"));
    assert_eq!(wanted.remove(RUST_ALONE).as_deref(), Some("pass"));
    assert_eq!([&mut ours, &mut wanted].map(|all| all.remove(OF_THIS_VERSION).expect("a line")), ["pass", "note"]);
    assert_eq!(ours, wanted, "{ran:?}");
}

/// Before 0.3.19 `dev-squad` was `dev-cycle` or `nightly-dev`. Known difference: Python takes an old name for the new one, and
/// the Rust program knows it no more than any other word. It says so where it meets one.
#[test]
fn the_rust_program_knows_no_old_name_of_a_constellation() {
    // Side by side, because each one makes several worlds. A panic in one fails the case.
    std::thread::scope(|both| {
        for old in ["dev-cycle", "nightly-dev"] {
            both.spawn(move || old_name(old));
        }
    });
}

fn old_name(old: &str) {
    let strict = !program::is_python();
    let squad = "state/routines/demo-dev-squad.json";
    let note = format!("demo.toml sets the constellation '{old}', and there is none of that name");
    for line in ["removed = true", "enabled = false", "[constellations.OLD.agents.builder]\nmodel = \"haiku\""] {
        let world = world!();
        world.write("config/demo.toml", &format!("[constellations.{old}]\n{}\n", line.replace("OLD", old)));
        let said = done(world.pulsar(&["sync"]));
        assert_eq!(said.contains(&note), strict, "{line}: {said}");
        if line != "removed = true" {
            assert_eq!(json_file(&world.path(squad))["enabled"], strict || !line.starts_with("enabled"), "{line}");
            continue;
        }
        assert_eq!(world.path(squad).exists(), strict, "{said}");
        if strict {
            // Nothing was removed, so nothing comes back, and the name is free.
            let ran = world.pulsar(&["constellation", "back", old]);
            assert!(ran.code == Some(1) && ran.err.contains(&format!("there is no constellation '{old}' here")), "{ran:?}");
            done(world.pulsar(&["constellation", "add", old, "builder"]));
            assert!(world.path(&format!("state/routines/demo-{old}.json")).exists() && world.path(squad).exists());
        }
    }

    let world = world!();
    done(world.pulsar(&["sync"]));
    let (runs, id, unknown) = (format!("{old}.runs"), format!("demo-{old}"), format!("there is no constellation '{old}' here"));
    for (args, says) in [
        (&["set", &runs, "2"][..], format!("'{runs}' is no setting")),
        (&["logs", &id], format!("no routine named '{id}'")),
        (&["constellation", "agents", old, "builder"], unknown.clone()),
        (&["constellation", "remove", old], unknown.clone()),
        (&["constellation", "back", old], unknown),
    ] {
        let ran = world.pulsar(args);
        assert_eq!((ran.code, ran.err.contains(&says)), (Some(i32::from(strict)), strict), "{args:?}: {ran:?}");
    }

    // A file of the person makes a constellation of its name, whatever that name is. It takes no other one's place.
    let world = world!();
    world.write(&format!("config/demo/constellations/{old}.toml"), "description = \"Mine.\"\nagents = [\"builder\"]\n");
    done(world.pulsar(&["sync"]));
    assert_eq!(json_file(&world.path(&format!("state/routines/{id}.json")))["description"], "Mine.");
    assert_eq!(world.path(squad).exists(), strict);
}

/// Bob merges what decides what runs here. Nothing of it reaches this computer.
#[test]
fn sync_refuses_settings_that_somebody_else_merged() {
    let world = team();
    done(world.pulsar(&["sync"]));
    let before = written(&world);
    for (what, config) in [
        ("the setup command", format!("{CONFIG}[environment]\nsetup = \"true\"\n")),
        ("the sandbox", CONFIG.replace("allowed_domains = [", "allowed_domains = [\"example.org\", ")),
        ("the trust list", format!("{CONFIG}[trust]\npeople = [\"bob\"]\n")),
        ("a place that no session gets", CONFIG.replace("bash_sandbox = true", "allow_read = [\"~/.ssh\"]")),
        ("no TOML", "[sandbox\n".into()),
    ] {
        world.merge(BOB, &[(SETTINGS, &config)]);
        let ran = world.pulsar(&["sync"]);
        assert_eq!((ran.code, written(&world) == before), (Some(1), true), "{what}: {ran:?}");
    }
    world.merge(BOB, &[(SETTINGS, CONFIG)]);
    done(world.pulsar(&["sync"])); // they are again what this computer accepted
}

/// The person hears which file is wrong. Python ends some of these with a traceback, so it is asked for no more than an end
/// that is no success.
#[test]
fn a_file_with_a_wrong_form_is_named() {
    let world = team();
    done(world.pulsar(&["sync"]));
    let strict = !program::is_python();
    let run = "state/runs/demo-squad/20261223-070000/meta.json";
    for (file, text, command) in [
        ("config/demo.toml", "[agents.zoe\n", "sync"),
        ("config/demo.toml", "agents = 3\n", "sync"),
        ("config/demo.toml", "[agents.zoe]\nmodel = 3\n", "set"),
        ("config/demo.toml", "[agents.zoe]\ncan = \"review\"\n", "sync"),
        ("config/demo/agents/zoe.md", "---\nname: zoe\nmax_minutes: long\n---\nYou work.\n", "sync"),
        ("config/demo/agents/zoe.md", "---\nname: zoe\ncan: everything\n---\nYou work.\n", "sync"),
        ("config/demo/constellations/squad.toml", "agents = 5\n", "sync"),
        ("config/demo/constellations/squad.toml", "agents = [\"zoe\"\n", "sync"),
        ("config/demo/constellations/squad.toml", "agents = [\"nobody\"]\n", "sync"),
        ("state/routines/demo-squad.json", "{\"id\": \"demo-squad\"", "logs demo-squad"),
        ("state/setup/demo.accepted.json", "{}", "sync"),
        (run, "{", "list"),
        (run, "[1]", "logs demo-squad"),
        (run, "{\"outcome\": 3}", "status"),
    ] {
        let path = world.path(file);
        let before = std::fs::read_to_string(&path).ok();
        world.write(file, text);
        let ran = world.pulsar(&command.split(' ').collect::<Vec<_>>());
        assert_ne!(ran.code, Some(0), "{file} {text}: {ran:?}");
        if strict {
            let name = path.file_name().expect("a name").to_string_lossy().into_owned();
            assert!(ran.code == Some(1) && ran.err.contains(&name) && !ran.err.contains("panicked"), "{file} {text}: {ran:?}");
        }
        before.map_or_else(|| std::fs::remove_file(&path).expect("it was written"), |before| world.write(file, &before));
    }
    // A damaged routine holds up nothing but itself. The next sync writes it again.
    world.write("state/routines/demo-squad.json", "[]");
    let ran = world.pulsar(&["list"]);
    assert!(ran.code == Some(0) && ran.err.contains("demo-squad.json") && ran.out.contains("demo-zoe"), "{ran:?}");
    // Known difference: Python says that, and its `sync` ends at the damaged file.
    let (synced, listed) = (world.pulsar(&["sync"]), world.pulsar(&["list"]));
    assert_eq!(synced.code == Some(0) && listed.out.contains("demo-squad"), strict, "{synced:?}");
}
