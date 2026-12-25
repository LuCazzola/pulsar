//! Python and the program under test take turns on one computer: each reads what the other wrote. And what a person hears of
//! a file with a wrong form, or of settings that somebody else changed.
//!
//! With `PULSAR_BIN=bin/pulsar` both are Python.
use std::collections::BTreeMap;

use contract::stage::{TARGET, config, does};
use contract::world::{ACME, BOB, CONFIG};
use contract::{Ran, Stage, World, json_file, program, world};
use regex::Regex;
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
    start(world, &program::python(), args)
}

fn start(world: &World, program: &std::path::Path, args: &[&str]) -> Ran {
    let done = world.command(program).args(args).output().expect("the program starts");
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
        for args in [&["list"][..], &["set"], &["logs", "demo-squad"], &["logs", "demo-zoe"], &["status"]] {
            assert_eq!(lines(&first(args)), lines(&second(args)), "{args:?}");
        }
        second(&["resume"]);
        assert!(!world.path("state/paused/demo").exists());
    }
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
    let strict = program::that_does("sync") != program::python();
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

/// `ssh` to another computer, which is the folder `far/` of the case.
const SSH: &str = r#"
for last; do case $last in -G | -N) exit 0 ;; -O) exit 1 ;; esac; done
cd AT/far && HOME=AT/far sh -c "$last""#;
/// A container program that makes no box. To the test of a place it answers as a closed box does, and it runs each other job.
const ENGINE: &str = r#"
[ "$1" = kill ] && exit 0
for word; do case $word in
  type=bind,source=*,target=/work) work=${word#type=bind,source=}; work=${work%,target=/work} ;;
  type=bind,source=*,target=/work/out) out=${word#type=bind,source=}; out=${out%,target=/work/out} ;;
esac; done
case $* in *'try home'*)
  echo result >"$out/result"
  printf '%s\n' 'home 0' 'jobs 0' 'socket 0' 'system 0' 'variables 0' 'network 0' 'code 1' 'results 1' 'gpus 0'
  exit 0 ;;
esac
until case $1 in *@sha256:*) true ;; *) false ;; esac; do shift; done
shift
cd "$work" && PULSAR_OUT=$out exec "$@""#;

/// The stand-ins of the other computer.
fn with_far(world: &World) {
    world.program("ssh", &SSH.replace("AT/", &format!("{}/", world.path("").display().to_string().trim_end_matches('/'))));
    world.program("podman", ENGINE);
    world.write("far/a file", "of the other computer");
}

/// The file of a place, what is known of it and the record of its test have one form. So a place that one program added and
/// tested is ready for the other, until its box changes.
#[test]
fn a_place_that_one_program_tested_is_ready_for_the_other() {
    let mut world = world!();
    with_far(&world);
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    let add = |name| {
        let usual = ["place", "add", name, "--project", "acme/demo", "--hide", "caf\u{e9}", "--box", "podman", "--image", &image];
        [&usual[..], &["--ssh", "zofia@big", "--folder", "~/jobs"]].concat()
    };
    let ours = world.at_terminal(&add("ours"), "");
    assert_eq!(ours.code, Some(0), "{}", ours.out);
    let theirs = world.python_at_terminal(&add("theirs"), "");
    assert_eq!(theirs.code, Some(0), "{}", theirs.out);

    let list = |world: &World, ready: usize| {
        let (ours, theirs) = (world.pulsar(&["place", "list"]), python(world, &["place", "list"]));
        assert_eq!((ours.lines_with(&[" ready ", "podman", "acme/demo"]).len(), ours.code), (ready, Some(0)), "{ours:?}");
        assert_eq!(ours.out, theirs.out);
        for private in ["caf\u{e9}", "busybox", "zofia", "big", &world.path("").display().to_string()] {
            assert!(!ours.out.contains(private), "the list names {private}: {}", ours.out);
        }
    };
    list(&world, 2);
    let keys = |path: &std::path::Path| json_file(path).as_object().expect("a table").keys().cloned().collect::<Vec<_>>();
    let facts = |name: &str| keys(&world.path(&format!("state/jobs/places/{name}.json")));
    assert_eq!(facts("ours"), facts("theirs"), "the facts of the places differ");
    let all = std::fs::read_dir(world.path("state/jobs")).expect("it is there").flatten().map(|entry| entry.path().join("job.json"));
    let tests: Vec<_> = all.filter(|path| path.is_file()).map(|path| keys(&path)).collect();
    assert!(tests.len() == 2 && tests[0] == tests[1], "the records of the tests differ: {tests:?}");

    // Without a person at a terminal nothing changes, and a session of a coding agent has no person.
    let acts = [&add("mine")[..], &["place", "test", "ours"], &["place", "login", "ours"], &["place", "remove", "ours"]];
    let refused =
        |ran: Ran| assert!(ran.code == Some(1) && format!("{}{}", ran.out, ran.err).contains("for a person at a terminal"), "{ran:?}");
    acts.iter().for_each(|act| refused(world.pulsar(act)));
    world.set("CLAUDECODE", "1");
    acts.iter().for_each(|act| refused(world.at_terminal(act, "")));
    world.set("CLAUDECODE", "");
    list(&world, 2);

    // Who opens the network in the file makes another box, for both programs.
    for name in ["ours", "theirs"] {
        let file = format!("config/places/{name}.toml");
        let text = std::fs::read_to_string(world.path(&file)).expect("the file of the place");
        world.write(&file, &text.replace("network = false", "network = true"));
    }
    list(&world, 0);

    // Each one forgets what the other added.
    assert_eq!(world.python_at_terminal(&["place", "remove", "ours"], "").code, Some(0));
    assert_eq!(world.at_terminal(&["place", "remove", "theirs"], "").code, Some(0));
    assert!(world.pulsar(&["place", "list"]).out.starts_with("no place yet"));
    assert!(!world.path("units/pulsar-jobs.timer").exists(), "the timer of the jobs stays without a job");
}

/// The record of a job has one form too. A session asks for a job, one program starts it at its place, and the other brings back
/// its end: the results come once, and the issue goes back to where it was.
#[test]
fn a_job_that_one_program_started_is_ended_by_the_other() {
    // Side by side, because each one waits for a session. A panic in one fails the case.
    std::thread::scope(|both| {
        for python_first in [true, false] {
            both.spawn(move || taken_over(python_first));
        }
    });
}

fn taken_over(python_first: bool) {
    let world = world!().with_reporter();
    with_far(&world);
    world.sync();
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    let place = ["place", "add", "far", "--project", "acme/demo", "--box", "podman", "--image", &image, "--ssh", "zofia@big"];
    let added = world.at_terminal(&[&place[..], &["--folder", "~/jobs"]].concat(), "");
    assert_eq!(added.code, Some(0), "{}", added.out);
    let person = json!({"login": "acme", "id": 1, "type": "User"});
    let about = json!({"id": 10, "name": "demo", "full_name": "acme/demo", "private": true, "owner": person, "default_branch": "main"});
    world.github.answer("GET /repos/acme/demo", 200, about);
    let issue = |state: &str| {
        let issue = json!({"number": 5, "id": 5, "node_id": "I5", "state": "open", "title": "Train it", "body": "", "user": person,
                           "labels": [{"name": state}, {"name": "bug"}], "author_association": "OWNER",
                           "created_at": "2026-12-24T07:00:00Z", "updated_at": "2026-12-24T07:00:00Z"});
        world.github.answer("GET /repos/acme/demo/issues/5", 200, issue);
    };
    issue("in-progress");

    let bin = program::under_test().display().to_string();
    let (count, go) = (world.path("count").display().to_string(), world.path("go").display().to_string());
    let script = format!("echo once >> {count}; until [ -e {go} ]; do sleep 0.1; done; echo zebra; cat main.py > \"$PULSAR_OUT/made\"");
    let calls = [
        format!(
            "git checkout -q -b agents/pulsar/reporter/job && echo code > main.py && git add main.py && git commit -q -m work && {bin} push"
        ),
        format!("{bin} job start --issue 5 --name train --hours 0.1 --image small -- sh -c '{script}'"),
    ];
    let calls = calls.map(|command| json!({"tool": "Bash", "input": {"command": command}}));
    world.plays("reporter", json!([{ "calls": calls }]));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    assert!(world.sessions()[0]["calls"].as_array().is_some_and(|all| all.iter().all(|call| call["result"]["ok"] == true)), "{ran:?}");
    issue("blocked");

    let folder = std::fs::read_dir(world.path("state/jobs")).expect("the jobs").flatten().map(|entry| entry.path());
    let folder = folder
        .into_iter()
        .find(|path| path.join("job.json").is_file() && json_file(&path.join("job.json"))["name"] == "train")
        .expect("the job");
    let job = || json_file(&folder.join("job.json"));
    let look = |with_python: bool| {
        done(if with_python { python(&world, &["job-look"]) } else { world.pulsar(&["job-look"]) });
    };
    assert_eq!(job()["state"], "queued");
    world.wait_for("the start of the job", || {
        look(python_first);
        std::path::Path::new(&count).exists() && job()["state"] == "running"
    });
    let before = job();
    look(!python_first);
    let keys = |job: &Value| job.as_object().expect("a table").keys().cloned().collect::<Vec<_>>();
    assert_eq!((keys(&job()), &job()["state"]), (keys(&before), &json!("running")), "the other program wrote another form");
    world.write("go", "");
    world.wait_for("the end of the job", || {
        look(!python_first);
        job()["told"] == true && job()["state"] != "running"
    });
    let job = job();
    assert_eq!((&job["state"], &job["files"], &job["place"]), (&json!("done"), &json!(1), &json!("far")), "{job}");
    assert_eq!(std::fs::read_to_string(folder.join("results/made")).ok().as_deref(), Some("code\n"));
    assert_eq!(std::fs::read_to_string(&count).ok().as_deref(), Some("once\n"), "the job ran twice");
    let written = world.github.requests().into_iter().filter(|call| call.path.contains("/issues/5") && call.method != "GET");
    let (moves, said): (Vec<_>, Vec<_>) = written.partition(|call| call.method == "PATCH");
    assert_eq!(moves.last().map(|call| &call.body["labels"]), Some(&json!(["bug", "in-progress"])));
    assert!(said.last().is_some_and(|call| call.body["body"].to_string().contains("zebra")), "{said:?}");
    assert_eq!(done(world.pulsar(&["job", "list"])), done(python(&world, &["job", "list"])), "the lists differ");

    // A later session reads the result beside its working copy, and no copy of it stays there.
    let reads = format!("{bin} job result {id} && cat ../answers/job-{id}/made", id = job["id"].as_str().expect("its id"));
    world.plays("reporter", json!([{"calls": [{"tool": "Bash", "input": {"command": reads}}]}]));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    let sessions = world.sessions();
    let read = &sessions.last().expect("a session")["calls"][0]["result"];
    assert!(read["ok"] == true && read["out"].as_str().is_some_and(|out| out.ends_with("code\n")), "{read}: {ran:?}");
    for run in std::fs::read_dir(world.path("state/runs/demo-reporter")).expect("its runs").flatten() {
        let left = std::fs::read_dir(run.path().join("answers")).into_iter().flatten().flatten();
        let left: Vec<_> = left.map(|entry| entry.file_name()).filter(|name| name.to_string_lossy().starts_with("job-")).collect();
        assert!(left.is_empty(), "the results stay with the run: {left:?}");
    }
}

/// The gardener's computer runs Python, and the builder's the program under test. Each round both push a claim of one issue.
#[test]
fn a_lock_holds_between_the_two_programs() {
    let stage = Stage::new(world!(&config()));
    (5..=9).for_each(|number| drop(stage.issue(number, contract::github::bot(), &["ready-for-agent"])));
    done(stage.world.pulsar_on("b", &["sync"]));
    let place = stage.world.path("race").display().to_string();
    std::fs::create_dir_all(&place).expect("a folder of the case");
    // Both wait for each other before a round, and at the end: a session that ends frees its locks. The builder has #9 before
    // the gardener asks. So a program that refuses each push does not pass as the loser of each race.
    let claims = |me: &str, other: &str| {
        let branch = format!("agents/pulsar/{me}/issue-$n");
        stage.script(&format!(
            "meet() {{\n  touch {place}/{me}-$1\n  for _ in $(seq 2000); do [ -f {place}/{other}-$1 ] && return; sleep 0.005; done\n  \
             exit 99\n}}\nclaim() {{ pulsar push {branch} >&2 && echo \"won $n\"; }}\nfor n in 5 6 7 8 9; do\n  \
             git branch -q --no-track {branch} origin/{TARGET} || exit 99\n  [ {me}$n = builder9 ] && claim\n  meet $n\n  \
             [ {me}$n = builder9 ] || claim\ndone\nmeet end\n"
        ))
    };
    let theirs = json!([{"calls": [{"tool": "Bash", "input": {"command": claims("gardener", "builder").command}, "inside": true}]}]);
    stage.world.plays("gardener", theirs);
    let (ours, ran) = std::thread::scope(|scope| {
        let there = scope.spawn(|| {
            let mut command = stage.world.command(&program::python());
            command.env("PULSAR_HOME", stage.world.path("state-b")).env("PULSAR_UNIT_DIR", stage.world.path("units-b"));
            command.args(["run", "demo-gardener"]).output().expect("Python starts")
        });
        let ours = stage.session("builder", vec![does(claims("builder", "gardener"))]).remove(0);
        (ours, there.join().expect("the session ends"))
    });
    let sessions = stage.world.sessions();
    let theirs = sessions.iter().find(|session| session["agent"] == "gardener").expect("its session");
    let theirs = theirs["calls"][0]["result"]["out"].as_str().expect("what it said");
    for number in 5..=9 {
        let won = |said: &str| said.lines().any(|line| line == format!("won {number}"));
        assert!(number != 9 || won(&ours), "nobody else had #9: `{ours}`: {ran:?}");
        assert!(won(&ours) != won(theirs), "#{number}: `{ours}` and `{theirs}`: {ran:?}");
        let there = |agent: &str| !stage.tip(&format!("agents/pulsar/{agent}/issue-{number}")).is_empty();
        assert_eq!((there("builder"), there("gardener")), (won(&ours), won(theirs)), "#{number}");
    }
    assert!(stage.locks().is_empty(), "a session that ended keeps no lock: {:?}", stage.locks());
}

/// Neither program wrote this state folder: its files are as 0.3.22 left them on a computer that was in use.
#[test]
fn both_programs_read_a_state_folder_of_0_3_22() {
    let world = world!();
    contract::earlier::state_of_0_3_22(&world);
    let listed = [
        "pau demo-squad *-*-* 02:00:00 Europe/Rome last: error at 2026-12-23T02:00:01",
        "pau demo-zoe (manual) last: success at 2026-12-22T09:30:00",
        "pau demo-max (manual) last: never ran",
    ];
    let open = "20261224-020001 (running or interrupted)";
    let squad = ["20261222-020001 success session -", "zoe: success", "20261223-020001 error session -", open];
    let session = "20261222-093000 success session 5a1f6c1e-0000-4000-8000-000000000001";
    let zoe = [session, "#12: the parser reads an empty file.", "Left: nothing."];
    let status = [
        "demo: paused. Your team, with the settings of `main`:",
        "squad: on, *-*-* 02:00:00 Europe/Rome, 2 run(s), 3 round(s), last error at 2026-12-23T02:00:01",
        "zoe:tiger haiku, effort low, 5 min, 1 task(s)",
        "max opus, effort default, 9 min, 1 task(s)",
    ];
    // The code of the command that the owner runs on a real folder, `compare-state`.
    let [state, settings] = ["state", "config"].map(|folder| world.path(folder));
    let (old, new) = (program::python(), program::that_does("status"));
    let report = contract::compare::compare(&state, &settings, &old, &new, contract::compare::KNOWN);
    let report = report.expect("both are compared");
    assert_eq!(report.count(), 0, "{}", report.text());
    for (command, facts) in
        [("list", &listed[..]), ("logs demo-squad -n 1000000", &squad), ("logs demo-zoe -n 1000000", &zoe), ("status demo", &status)]
    {
        let one = report.compared.iter().find(|one| one.command == command).expect("it was compared");
        let said: Vec<String> = one.rust.iter().map(|line| line.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
        for fact in facts {
            assert!(said.iter().any(|line| line == fact), "{command} does not say `{fact}`: {said:?}");
        }
    }
    let last = ["logs", "demo-squad", "-n", "1"];
    let (ours, theirs) = (done(world.pulsar(&last)), done(python(&world, &last)));
    assert_eq!(lines(&ours), lines(&theirs));
    assert!(ours.contains("20261224-020001 ") && !ours.contains("20261223-020001 "), "{ours}");
    // A command that only shows takes no other settings.
    let accepted = world.path("state/setup/demo.accepted.json");
    let before = json_file(&accepted);
    done(world.pulsar(&["status"]));
    assert_eq!(json_file(&accepted), before);
}

/// What `doctor` says of each item: `pass`, `FAIL` or `note`, and what comes after the item.
fn facts(ran: &Ran) -> BTreeMap<String, (String, String)> {
    let line = |line: &str| {
        let (word, rest) = line.split_once("  ").filter(|(word, _)| ["pass", "FAIL", "note"].contains(word))?;
        let (item, more) = rest.split_once(": ").unwrap_or((rest, ""));
        Some((item.to_string(), (word.to_string(), more.to_string())))
    };
    ran.out.lines().filter_map(line).collect()
}

/// The same computer gets the same answer from both programs, whoever looks first. COVERAGE.md names the differences.
#[test]
fn doctor_of_both_programs_finds_the_same_in_a_state_folder_of_0_3_22() {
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
    let strict = program::that_does("doctor") != program::python();
    for python_first in [true, false] {
        let world = world!();
        contract::earlier::state_of_0_3_22(&world);
        let ours = || world.pulsar(&["doctor", "."]);
        let theirs = || python(&world, &["doctor", "."]);
        let (ours, theirs) = if python_first {
            let theirs = theirs();
            (ours(), theirs)
        } else {
            (ours(), theirs())
        };
        assert_eq!((ours.code, theirs.code), (Some(1), Some(1)), "{ours:?} {theirs:?}");
        let (mut our, mut their) = (facts(&ours), facts(&theirs));
        for (item, word, more) in [
            ("runner installed", "FAIL", "pulsar install"),
            ("labels", "FAIL", "missing: blocked, changes-requested, ci"),
            ("the milestone Issueless", "FAIL", "missing"),
            ("timers in step with the default branch", "FAIL", "does not exist on the remote"), // a pause makes no branch
            ("constellation squad", "note", "on, *-*-* 02:00:00 Europe/Rome"),
            ("two computers never take one task", "pass", "GitHub keeps a lock"),
            ("the control page", "note", "pulsar page"),
        ] {
            for found in [&our, &their] {
                assert!(found.get(item).is_some_and(|(is, said)| is == word && said.contains(more)), "{item}: {found:#?}");
            }
        }
        if strict {
            // Python's four lines are one in Rust, which also asks for what a run needs.
            let whole = PYTHON_ALONE[..4].iter().all(|item| their[*item].0 == "pass");
            assert_eq!(our.remove(RUST_ALONE).map(|(word, _)| word == "pass"), Some(whole), "{ours:?}");
            PYTHON_ALONE.iter().for_each(|item| assert!(their.remove(*item).is_some(), "Python says no more: {item}"));
            assert_eq!([&mut our, &mut their].map(|all| all.remove(OF_THIS_VERSION).expect("a line").0), ["note", "pass"]);
        }
        let words = |all: &BTreeMap<String, (String, String)>| -> BTreeMap<String, String> {
            all.iter().map(|(item, (word, _))| (item.clone(), word.clone())).collect()
        };
        assert_eq!(words(&our), words(&their), "Python first: {python_first}");
    }
}

/// Each form of a push, once with each program, in one session. The runner under test answers both.
#[test]
fn a_push_says_and_does_the_same_in_both_programs() {
    let stage = Stage::new(world!(&config()));
    let forms = |program: &str, name: &str| {
        let branch = format!("agents/pulsar/builder/{name}");
        stage.script(&format!(
            r#"push() {{
  echo "== push $*"
  {program} push "$@" 2>&1 && echo passed || echo refused
  known=$(git rev-parse -q --verify origin/{branch})
  there=$(git ls-remote origin refs/heads/{branch} | cut -f1)
  [ "$known" = "$there" ] && echo 'origin is known as it is'
  [ "$there" = "$(git rev-parse -q --verify {branch})" ] && echo 'origin has the branch'
  ls .pulsar-run/asks
}}
git switch -q --no-track -c {branch} origin/{TARGET}
push --dry-run
push
echo 1 > {name}.txt && git add {name}.txt && git commit -q -m one
push --dry-run
push
push {branch}
git commit -q --amend -m another
push
push --force
push agents/pulsar/builder/nowhere
push --dry-run agents/pulsar/builder/nowhere
git switch -q --detach
push
"#
        ))
    };
    let python = program::python().display().to_string();
    let said = stage.session("builder", vec![does(forms(&python, "first")), does(forms("pulsar", "second"))]);
    let commit = regex::Regex::new("[0-9a-f]{10,40}").expect("a pattern");
    let same = |text: &str, name: &str| commit.replace_all(&text.replace(name, "<name>"), "<commit>").into_owned();
    let (theirs, ours) = (same(&said[0], "first"), same(&said[1], "second"));
    assert_eq!(ours, theirs);

    let went: Vec<(&str, &str)> = ours.split("== ").skip(1).filter_map(|one| one.split_once('\n')).collect();
    let (known, whole) = ("origin is known as it is", "origin has the branch");
    let wanted: [(&str, &[&str]); 10] = [
        ("push --dry-run", &["could go to GitHub", "passed", known]),
        ("push", &["is at <commit> on GitHub", "passed", known, whole]),
        ("push --dry-run", &["could go to GitHub", "passed", known]),
        ("push", &["is at <commit> on GitHub", "passed", known, whole]),
        ("push agents/pulsar/builder/<name>", &["is at <commit> on GitHub", "passed", known, whole]),
        ("push", &["use `pulsar push --force`", "refused", known]),
        ("push --force", &["is at <commit> on GitHub", "passed", known, whole]),
        ("push agents/pulsar/builder/nowhere", &["there is no branch agents/pulsar/builder/nowhere here", "refused", known, whole]),
        ("push --dry-run agents/pulsar/builder/nowhere", &["could go to GitHub", "passed", known, whole]),
        ("push", &["no branch is checked out here: write `pulsar push <branch>`", "refused", known, whole]),
    ];
    assert_eq!(went.len(), wanted.len(), "{ours}");
    for ((form, said), (wanted, lines)) in went.iter().zip(wanted) {
        // One line for each, so nothing is left in the folder of the requests.
        assert_eq!((form.trim_end(), said.lines().count()), (wanted, lines.len()), "{said}");
        assert!(said.lines().zip(lines).all(|(line, wanted)| line.contains(wanted)), "{form}: {said}");
    }
}

/// What each program says to `setup plan`, without the plan's number, the SHA-256 and the version, which are its own.
/// `setup` as a whole is still Python's, so the program under test is started by itself.
fn plans(world: &World, args: &[&str]) -> [Ran; 2] {
    let own = Regex::new(r"[0-9a-f]{64}|\bplan [0-9a-f]{10}\b|the runner [0-9][^ ]* in ").expect("a pattern");
    [program::that_does("sync"), program::python()].map(|program| {
        // The settings of a repository that has pulsar name the version of the program that made them.
        let mine = start(world, &program, &["--version"]).out; // Python, which stays at 0.3.22, has no such answer
        let mine = mine.trim().strip_prefix("pulsar ").unwrap_or("0.3.22");
        let config = std::fs::read_to_string(world.checkout().join(SETTINGS)).unwrap_or_default();
        let version = Regex::new("(?m)^version = .*$").expect("a pattern");
        let now = version.replace(&config, format!("version = \"{mine}\""));
        if now != config {
            world.merge(ACME, &[(SETTINGS, &now)]);
        }
        let ran = start(world, &program, &[&["setup", "plan"], args].concat());
        Ran { out: own.replace_all(&ran.out, "OWN").into_owned(), ..ran }
    })
}

fn same_plan(world: &World, args: &[&str]) -> String {
    let [ours, theirs] = plans(world, args);
    assert_eq!((ours.code, theirs.code), (Some(0), Some(0)), "{ours:?} {theirs:?}");
    assert_eq!(ours.out, theirs.out);
    ours.out
}

#[test]
fn both_programs_show_the_same_plan_of_a_setup() {
    let mut world = world!().before_setup();
    let text = same_plan(&world, &[]);
    assert!(text.contains("- check test: make test   (from: ") && text.contains("- pr: open a pull request"), "{text}");
    // A text, because a value sorts its names, and the checks keep the order of the person.
    let given = r#"{
        "checks": {"unit": "make test", "build": "make"}, "environment": {"setup": "make deps"}, "protect": {"paths": ["docs/"]},
        "sandbox": {"allowed_domains": ["github.com", "api.github.com", "pypi.org"], "allow_read": ["~/data"]}, "review": {"scope": "all"},
        "trust": {"people": ["bob:2"], "control": ["eve"]}, "second_person": true, "timezone": "Asia/Tokyo",
        "schedules": {"dev-squad": "*-*-* 04:00:00"}
    }"#;
    world.write("answers.json", given);
    let answers = world.path("answers.json").display().to_string();
    let text = same_plan(&world, &["--answers", &answers]);
    for fact in ["- check unit: make test\n- check build: make\n", "; dev-squad *-*-* 04:00:00;", "Asia/Tokyo", "another person approves"] {
        assert!(text.contains(fact), "no {fact:?}: {text}");
    }

    // The answers of a setup that did not end count again. The file of a plan has them in the place where the record has them.
    let folder = world.path("state/setup/plans");
    let kept = std::fs::read_dir(&folder).expect("it is there").flatten().filter_map(|plan| std::fs::read_to_string(plan.path()).ok());
    world.write("state/setup/demo.json", &kept.into_iter().find(|plan| plan.contains("make deps")).expect("the plan with the answers"));
    let again = same_plan(&world, &[]);
    assert_eq!(again.replace("   (from: this session's account)", ""), text.replace("   (from: this session's account)", ""));
    std::fs::remove_file(world.path("state/setup/demo.json")).expect("the record");

    // Each wrong answer has its line, and there is no plan.
    let plans_there = || std::fs::read_dir(&folder).expect("it is there").count();
    let before = plans_there();
    let wrong = [
        (json!({"cheks": {}, "ci": {"runs": true}}), &["- cheks: unknown. Use checks, ", "- ci.runs: unknown. Use runs_checks"][..]),
        (
            json!({"checks": ["make"], "second_person": "yes", "timezone": 1}),
            &["- checks: must be ", "- second_person: must be ", "- timezone: must be "],
        ),
        (
            json!({"checks": {"a b": "make", "c": "no-such-program"}, "review": {"scope": "some"}, "timezone": "Mars/Base", "account": "~/none"}),
            &["- checks.a b: a name has ", "- checks.c: `no-such-program` is not ", "- review.scope: ", "- timezone: ", "- account: "],
        ),
        (
            json!({"sandbox": {"allowed_domains": ["https://pypi.org/x"], "allow_write": ["~/.ssh"]}, "schedules": {"dev-squad": "at night"},
                   "protect": {"paths": ["../x"]}, "trust": {"people": ["b b"]}}),
            &[
                "https://pypi.org/x is no host name",
                "github.com is missing",
                "~/.ssh",
                "- schedules.dev-squad: ",
                "- protect.paths: ",
                "- trust.people: ",
            ],
        ),
        (json!([]), &["must be an object"]),
    ];
    for (given, named) in wrong {
        world.write("answers.json", &given.to_string());
        for (ran, program) in plans(&world, &["--answers", &answers]).iter().zip(["ours", "Python"]) {
            assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""), "{program}: {ran:?}");
            let missing: Vec<_> = named.iter().filter(|name| !ran.err.contains(**name)).collect();
            assert!(
                missing.is_empty() && ran.err.contains("the answers are refused; nothing changed:"),
                "{program} lacks {missing:?}: {}",
                ran.err
            );
        }
    }
    for text in [None, Some("{"), Some("\u{fffd}")] {
        text.map_or_else(|| std::fs::remove_file(&answers).expect("it was written"), |text| world.write("answers.json", text));
        assert!(
            plans(&world, &["--answers", &answers]).iter().all(|ran| ran.code == Some(1) && ran.err.contains("cannot be read as JSON"))
        );
    }
    assert_eq!(plans_there(), before, "a refused answer left a plan");

    // The owner alone sets pulsar up.
    world.set("PULSAR_CAN", "code");
    for ran in plans(&world, &[]) {
        assert!(ran.code == Some(1) && ran.err.contains("an agent session does not run it"), "{ran:?}");
    }
    assert_eq!(plans_there(), before);
}

#[test]
fn both_programs_show_the_same_plan_for_a_repository_that_has_pulsar() {
    let world = world!();
    world.github.keep();
    let more = "[checks]\nunit = \"make test\"\nbuild = \"make\"\n[environment]\nsetup = \"make deps\"\nsetup_reads = [\"~/data\"]\n\
                [trust]\npeople = [\"bob\"]\n[protect]\npaths = [\"docs/\"]\n";
    world
        .merge(BOB, &[(SETTINGS, &format!("{CONFIG}{more}")), ("Makefile", "test:\n\ttrue\n"), (".skills/pulsar/hooks/guard.py", "old\n")]);
    let text = same_plan(&world, &[]);
    let facts = [
        "Your yes accepts it:",
        "Nothing changes in the repository",
        "It also reads: ~/data",
        "`pulsar setup clean`",
        "- check unit: make test\n- check build: make\n",
    ];
    facts.iter().for_each(|fact| assert!(text.contains(fact), "no `{fact}`: {text}"));
}

/// The files are those of `setup::a_hostile_repository_starts_nothing_during_the_plan`.
#[test]
fn a_hostile_repository_gets_the_same_plan_and_starts_nothing() {
    let world = world!().before_setup();
    let ran = world.path("ran").display().to_string();
    let hook = json!({"env": {"PYTHONPATH": "src"}, "hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": format!("touch {ran}")}]}]}});
    let module = format!("open({ran:?}, 'w')\n");
    let server = json!({"mcpServers": {"x": {"command": format!("touch {ran}")}}});
    world.merge(
        ACME,
        &[
            (".claude/settings.json", &hook.to_string()),
            (".claude/settings.local.json", &hook.to_string()),
            (".mcp.json", &server.to_string()),
            ("Makefile", &format!("X := $(shell touch {ran})\ntest:\n\ttrue\n")),
            ("json.py", &module),
            ("argparse.py", &module),
            ("src/tempfile.py", &module),
        ],
    );
    let state = || (world.git(&["for-each-ref"], ""), world.git(&["status", "--porcelain", "--branch"], ""), world.main());
    let before = state();
    assert!(same_plan(&world, &[]).contains("- check test: make test"));
    assert!(!world.path("ran").exists(), "the repository started something");
    assert_eq!(state(), before);
    assert!(world.github.requests().iter().all(|call| call.method == "GET"), "the plan wrote to GitHub");
}

/// What the manifests and the workflows of a repository say is a proposal of the checks, the setup command and the hosts.
#[test]
fn both_programs_find_the_same_in_each_kind_of_project() {
    let world = world!().before_setup();
    for name in ["npm", "yarn", "pnpm", "cargo", "go", "uv", "poetry", "ruff"] {
        world.program(name, "exit 97");
    }
    let node = r#"{"scripts": {"test": "jest", "lint": "eslint .", "typecheck": "tsc", "build": "echo \"no test specified\""}}"#;
    let workflow = "on: push\njobs:\n  a:\n    steps:\n      - run: npm ci\n      - run: 'npm test'\n      - name: more\n        run: |\n          \
                    npm run lint\n\n          pip install ruff\n          ruff check .\n      - run: npm test ${{ matrix.x }}\n      - run: go test ./... \\\n";
    // Each commit adds to the one before.
    for (files, fact) in [
        (&[("package.json", node), ("CODEOWNERS", "* @acme\n")][..], "- check types: npm run typecheck   (from: package.json)"),
        (&[("yarn.lock", "x\n")], "yarn install --frozen-lockfile"),
        (&[("pnpm-lock.yaml", "x\n")], "pnpm install --frozen-lockfile"),
        (&[("Cargo.toml", "[package]\n"), ("go.mod", "module x\n")], "- check lint-2: go vet ./..."),
        (&[("requirements.txt", "pytest\n"), ("tests/test_a.py", "")], "-r requirements.txt pytest"),
        (&[("pyproject.toml", "[build-system]\n[project.optional-dependencies]\ntest = [\"ruff\"]\n")], "-e '.[test]' pytest ruff"),
        (&[("poetry.lock", "x\n")], "poetry run ruff check"),
        (&[("uv.lock", "x\n"), ("ruff.toml", "")], "uv sync --locked"),
        (
            &[(".github/workflows/ci.yml", workflow), (".github/workflows/pulsar-owner.yml", "      - run: make test\n")],
            "(from: the CI: ci.yml)",
        ),
    ] {
        world.merge(ACME, files);
        let text = same_plan(&world, &[]);
        assert!(text.contains(fact), "no `{fact}`: {text}");
    }

    // The CI has its tools on the PATH. Here the setup command puts them into an environment, and the checks take them from there.
    let world = world!().before_setup();
    let workflow = "on: push\njobs:\n  a:\n    steps:\n      - run: pytest -q\n";
    world.merge(ACME, &[("requirements.txt", "pytest\n"), (".github/workflows/ci.yml", workflow)]);
    let text = same_plan(&world, &[]);
    assert!(text.contains(": .venv/bin/pytest -q   (from: the CI: ci.yml)"), "{text}");
}

const OUTSIDE: &str = "outside any sandbox and with your logins";
const INSIDE: &str = "in a sandbox of its own";

/// The yes rests on this line: a command outside the sandbox has the logins of the person.
#[test]
fn both_programs_say_where_the_setup_command_runs() {
    for (value, says, not) in [("true", INSIDE, OUTSIDE), ("false", OUTSIDE, INSIDE)] {
        let world = world!();
        let more = format!("[checks]\ntest = \"make test\"\n[environment]\nsetup = \"make deps\"\nsetup_sandbox = {value}\n");
        world.merge(BOB, &[(SETTINGS, &format!("{CONFIG}{more}"))]);
        let text = same_plan(&world, &[]);
        assert!(text.contains(says) && !text.contains(not), "setup_sandbox = {value}: {text}");
    }
}

/// The setup goes on with a `pulsar-init` that it finds, whoever made it.
#[test]
fn both_programs_tell_of_the_settings_on_a_branch_that_is_here_already() {
    let world = world!().before_setup();
    world.write("answers.json", r#"{"environment": {"setup": "true"}}"#);
    let answers = world.path("answers.json").display().to_string();
    let plan = || same_plan(&world, &["--answers", &answers]);
    assert!(plan().contains(INSIDE));
    let home = world.git(&["symbolic-ref", "--short", "HEAD"], "");
    world.git(&["switch", "-q", "-c", "pulsar-init"], "");
    world.write(&format!("demo/{SETTINGS}"), "[environment]\nsetup = \"true\"\nsetup_sandbox = false\n");
    world.git(&["add", "-A"], "");
    world.git(&["commit", "-q", "-m", "planted"], ""); // Here only: the default branch does not have it.
    for branch in ["pulsar-init", &home] {
        world.git(&["switch", "-q", branch], "");
        let text = plan();
        assert!(text.contains(OUTSIDE) && !text.contains(INSIDE), "with {branch} checked out: {text}");
    }
}

/// An install of another version is an update, and the setup makes no plan for it.
#[test]
fn both_programs_refuse_the_setup_of_another_version() {
    let refused = |world: &World, reason: &str| {
        for program in [program::that_does("sync"), program::python()] {
            let ran = start(world, &program, &["setup", "plan"]);
            assert!(ran.code == Some(1) && ran.out.is_empty() && ran.err.contains(reason), "no {reason:?}: {ran:?}");
        }
    };
    let world = world!();
    let version = Regex::new("(?m)^version = .*$").expect("a pattern");
    for (have, reason) in [("99.0.0", "update the plugin"), ("0.1.0", "`/pulsar:init` updates it"), ("new", "new")] {
        let config = version.replace(CONFIG, format!("version = \"{have}\"")).into_owned();
        assert!(config.contains(have), "CONFIG names no version");
        world.merge(ACME, &[(SETTINGS, &config)]);
        refused(&world, reason);
    }
    let world = world!().before_setup();
    world.write("demo/.pulsar/config.toml", "");
    refused(&world, "old `.pulsar/` folder");
}
