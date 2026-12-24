//! Python and the program under test take turns on one computer: each reads what the other wrote. And what a person hears of
//! a file with a wrong form, or of settings that somebody else changed.
//!
//! With `PULSAR_BIN=bin/pulsar` both are Python.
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

/// A start of Python, whatever program is under test.
fn python(world: &World, args: &[&str]) -> Ran {
    let done = world.command(&program::python()).args(args).output().expect("Python starts");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    Ran { code: done.status.code(), out: text(&done.stdout), err: text(&done.stderr) }
}

fn done(ran: Ran) -> String {
    assert_eq!(ran.code, Some(0), "{ran:?}");
    ran.out
}

/// What one program wrote: the routines, the units, and what this computer accepted.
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

/// What `pulsar set --json` says.
fn settings(answer: &str) -> Value {
    serde_json::from_str::<Value>(answer).expect("one JSON object")["settings"].clone()
}

/// What a person reads, without the empty lines and without the one line that only Python has (COVERAGE.md).
fn lines(text: &str) -> Vec<&str> {
    text.lines().filter(|line| !line.is_empty() && !line.starts_with("ready tasks: ")).collect()
}

#[test]
fn each_program_reads_what_the_other_wrote() {
    for python_first in [true, false] {
        let world = team();
        let ours = |args: &[&str]| done(world.pulsar(args));
        let theirs = |args: &[&str]| done(python(&world, args));
        let first = |args: &[&str]| if python_first { theirs(args) } else { ours(args) };
        let second = |args: &[&str]| if python_first { ours(args) } else { theirs(args) };
        first(&["sync"]);
        let before = written(&world);
        let again = second(&["sync"]);
        assert!(again.lines().count() > 9 && again.lines().all(|line| line.starts_with("unchanged ")), "{python_first}: {again}");
        assert_eq!(written(&world), before);

        first(&["set", "squad.zoe.effort", "low"]);
        first(&["constellation", "remove", "duo"]);
        assert_eq!(settings(&second(&["set", "--json"])), settings(&first(&["set", "--json"])));
        world.plays("zoe", json!([{"calls": [{"tool": "Bash", "input": {"command": "command -v pulsar"}, "inside": true}]}]));
        world.pulsar(&["run", "demo-zoe"]);
        let typed = world.sessions()[0]["calls"][0]["result"]["out"].as_str().unwrap_or("").trim().to_string();
        assert_eq!(typed, program::under_test().display().to_string(), "a session types `pulsar` and gets another program");
        assert_eq!(world.runs("demo-zoe").len(), 1, "a run of Python leaves its record");
        world.write("state/active/demo-squad.json", r#"{"agent": "zoe"}"#); // a run that died left this
        first(&["status"]);
        assert_eq!(world.runs("demo-squad").len(), 1, "nobody recorded the end of the run that died");
        first(&["pause"]);
        for args in [&["list"][..], &["logs", "demo-squad"], &["logs", "demo-zoe"], &["status"]] {
            assert_eq!(lines(&first(args)), lines(&second(args)), "{args:?}");
        }
        second(&["resume"]);
        assert!(!world.path("state/paused/demo").exists());
    }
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
    let strict = program::that_does("sync") != program::python();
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
