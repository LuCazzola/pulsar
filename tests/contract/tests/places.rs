//! A place for jobs, and a job from a session's request to its end: what stays in the files, and who may change them.
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::process::Stdio;
use std::time::Duration;

use contract::{Ran, World, json_file, program, world, world_with_boxes};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use serde_json::{Value, json};

/// `ssh` to another computer, which is the folder `far/` of the case.
const SSH: &str = r#"
for last; do case $last in -G | -N) exit 0 ;; -O) exit 1 ;; esac; done
cd AT/far && HOME=AT/far sh -c "$last""#;
/// A container program that makes no box. To the test of a place it answers as a closed box does, and it runs each other job.
pub(crate) const ENGINE: &str = r#"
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
pub(crate) fn with_far(world: &World) {
    world.program("ssh", &SSH.replace("AT/", &format!("{}/", world.path("").display().to_string().trim_end_matches('/'))));
    world.program("podman", ENGINE);
    world.write("far/a file", "of the other computer");
}

/// The keys of a table in a file.
fn keys(path: &std::path::Path) -> Vec<String> {
    json_file(path).as_object().expect("a table").keys().cloned().collect()
}

fn done(ran: Ran) -> String {
    assert_eq!(ran.code, Some(0), "{ran:?}");
    ran.out
}

/// A later version reads the facts of a place and the record of its test, so both have a fixed form. The list names
/// nothing private, and only a person at a terminal changes a place. A place stays ready until its box changes.
#[test]
fn a_tested_place_is_ready_until_its_box_changes() {
    let mut world = world!();
    with_far(&world);
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    let add = |name| {
        let usual = ["place", "add", name, "--project", "acme/demo", "--hide", "caf\u{e9}", "--box", "podman", "--image", &image];
        [&usual[..], &["--ssh", "zofia@big", "--folder", "~/jobs"]].concat()
    };
    let added = world.at_terminal(&add("far"), "");
    assert_eq!(added.code, Some(0), "{}", added.out);

    let ready = |world: &World, ready: usize| {
        let listed = world.pulsar(&["place", "list"]);
        assert_eq!((listed.lines_with(&[" ready ", "podman", "acme/demo"]).len(), listed.code), (ready, Some(0)), "{listed:?}");
        for private in ["caf\u{e9}", "busybox", "zofia", "big", &world.path("").display().to_string()] {
            assert!(!listed.out.contains(private), "the list names {private}: {}", listed.out);
        }
        listed.out
    };
    contract::fixed(&world, "place/list.txt", &ready(&world, 1));
    let tests = std::fs::read_dir(world.path("state/jobs")).expect("it is there").flatten().map(|entry| entry.path().join("job.json"));
    let tests: Vec<_> = tests.filter(|path| path.is_file()).map(|path| keys(&path)).collect();
    assert_eq!(tests.len(), 1, "one test of the place");
    let form = json!({"facts": keys(&world.path("state/jobs/places/far.json")), "test": tests[0]});
    contract::fixed(&world, "place/form.json", &format!("{form:#}\n"));

    // Without a person at a terminal nothing changes, and a session of a coding agent has no person.
    let acts = [
        &add("mine")[..],
        &["place", "test", "far"],
        &["place", "test", "far", "--real"],
        &["place", "login", "far"],
        &["place", "remove", "far"],
    ];
    let refused =
        |ran: Ran| assert!(ran.code == Some(1) && format!("{}{}", ran.out, ran.err).contains("for a person at a terminal"), "{ran:?}");
    acts.iter().for_each(|act| refused(world.pulsar(act)));
    world.set("CLAUDECODE", "1");
    acts.iter().for_each(|act| refused(world.at_terminal(act, "")));
    world.set("CLAUDECODE", "");
    ready(&world, 1);

    // Who opens the network in the file makes another box.
    let file = "config/places/far.toml";
    let text = std::fs::read_to_string(world.path(file)).expect("the file of the place");
    world.write(file, &text.replace("network = false", "network = true"));
    ready(&world, 0);

    done(at(&world, &["place", "remove", "far"]));
    assert!(done(world.pulsar(&["place", "list"])).starts_with("no place yet"));
    assert!(!world.path("units/pulsar-jobs.timer").exists(), "the timer of the jobs stays without a job");
}

fn at(world: &World, args: &[&str]) -> Ran {
    world.at_terminal(args, "")
}

/// The lines of a file of a place, in one order: a rewrite sorts the settings.
fn settings(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text.lines().filter(|line| !line.is_empty()).map(str::to_string).collect();
    lines.sort();
    lines
}

/// Covers: place
/// Each limit shows with its meaning, several change in one step, all else in the file stays, and the place needs no new
/// test. A share above a new limit is named.
#[test]
fn the_limits_of_a_place_show_and_change_in_one_step() {
    let world = world!();
    with_far(&world);
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    let add = ["place", "add", "far", "--project", "acme/demo", "--box", "podman", "--image", &image, "--ssh", "zofia@big"];
    done(at(&world, &[&add[..], &["--folder", "~/jobs"]].concat()));
    let file = world.path("config/places/far.toml");
    let text = std::fs::read_to_string(&file).expect("the file of the place");
    let gpus = text.lines().find(|line| line.starts_with("gpus = ")).expect("its GPUs");
    std::fs::write(&file, text.replace(&format!("{gpus}\n"), "")).expect("a limit that is missing");

    let shown = done(at(&world, &["place", "limit", "far"]));
    let line = |name: &str| shown.lines().find(|line| line.starts_with(name)).unwrap_or_else(|| panic!("no {name}: {shown}"));
    assert!(line("hours ").contains("24") && line("hours ").contains("for one job"), "{shown}");
    assert!(line("gpus ").contains("missing"), "{shown}");
    for name in ["jobs ", "cpus ", "memory_gb ", "gpu_hours_week ", "disk_gb ", "result_gb "] {
        line(name);
    }

    let before = std::fs::read_to_string(&file).expect("the file of the place");
    let said = done(at(&world, &["place", "limit", "far", "hours=12", "gpus=2"]));
    assert!(said.contains("hours: 24 -> 12") && said.contains("gpus: missing -> 2") && !said.contains("acme/demo"), "{said}");
    let after = std::fs::read_to_string(&file).expect("the file of the place");
    let mut wanted: Vec<String> = settings(&before).into_iter().filter(|line| !line.starts_with("hours = ")).collect();
    wanted.extend(["gpus = 2".into(), "hours = 12".into()]);
    wanted.sort();
    assert_eq!(settings(&after), wanted, "{after}");
    assert_eq!(done(world.pulsar(&["place", "list"])).lines().filter(|line| line.contains(" ready ")).count(), 1);

    let said = done(at(&world, &["place", "limit", "far", "gpu_hours_week=10", "jobs=0.5"]));
    assert!(said.lines().any(|line| line.contains("acme/demo") && line.contains("10")), "{said}");
    assert!(said.lines().any(|line| line.contains("acme/demo") && line.contains("0.5")), "{said}");
}

/// Covers: place
/// What is no limit, no number or no person changes nothing: the file stays byte for byte.
#[test]
fn a_wrong_limit_changes_nothing() {
    let mut world = world!();
    with_far(&world);
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    done(at(&world, &["place", "add", "far", "--box", "podman", "--image", &image, "--ssh", "zofia@big", "--folder", "~/jobs"]));
    let file = world.path("config/places/far.toml");
    let text = std::fs::read(&file).expect("the file of the place");
    let refused = |ran: Ran, why: &str| {
        assert!(ran.code.is_some_and(|code| code != 0) && format!("{}{}", ran.out, ran.err).contains(why), "{why}: {ran:?}");
        assert_eq!(std::fs::read(&file).ok().as_ref(), Some(&text), "{why}");
    };
    refused(world.pulsar(&["place", "limit", "far", "hours=12"]), "for a person at a terminal");
    world.set("CLAUDECODE", "1");
    refused(at(&world, &["place", "limit", "far", "hours=12"]), "for a person at a terminal");
    refused(at(&world, &["place", "limit", "far"]), "for a person at a terminal");
    world.set("CLAUDECODE", "");
    for value in ["-1", "-0", "nan", "inf", "1e999", "", "many", "1 2"] {
        refused(at(&world, &["place", "limit", "far", &format!("gpus={value}")]), "nothing changed");
    }
    for value in ["jobs=0", "hours=0", "disk_gb=0"] {
        refused(at(&world, &["place", "limit", "far", value]), "above 0");
    }
    for name in ["network=1", "private.ssh=1", "hours"] {
        refused(at(&world, &["place", "limit", "far", name]), "nothing changed");
    }
    refused(at(&world, &["place", "limit", "far", "hours=1", "hours=2"]), "twice");
    refused(at(&world, &["place", "limit", "far", "hours=1", "gpus=many"]), "nothing changed");
    for name in ["../places/far", "far/x"] {
        refused(at(&world, &["place", "limit", name, "hours=1"]), "no nickname");
    }
    let faulty = [&text[..], b"pasword = 1\n"].concat();
    std::fs::write(&file, &faulty).expect("a fault");
    let ran = at(&world, &["place", "limit", "far", "hours=1"]);
    assert!(ran.code == Some(1) && ran.out.contains("pasword"), "{ran:?}");
    assert_eq!(std::fs::read(&file).ok(), Some(faulty));
}

/// Covers: place
/// A job that runs goes on over a change of the limits: what would end it or drop its results waits until it is over. The
/// next job gets the new limit.
#[test]
fn a_changed_limit_ends_no_job_that_runs_and_holds_for_the_next() {
    let world = world!().with_reporter();
    with_far(&world);
    world.sync();
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    let add = ["place", "add", "far", "--project", "acme/demo", "--box", "podman", "--image", &image, "--ssh", "zofia@big"];
    done(at(&world, &[&add[..], &["--folder", "~/jobs"]].concat()));
    let person = json!({"login": "acme", "id": 1, "type": "User"});
    let about = json!({"id": 10, "name": "demo", "full_name": "acme/demo", "private": true, "owner": person, "default_branch": "main"});
    world.github.answer("GET /repos/acme/demo", 200, about);
    let issue = json!({"number": 5, "id": 5, "node_id": "I5", "state": "open", "title": "Train it", "body": "", "user": person,
                       "labels": [{"name": "in-progress"}], "author_association": "OWNER",
                       "created_at": "2026-12-24T07:00:00Z", "updated_at": "2026-12-24T07:00:00Z"});
    world.github.answer("GET /repos/acme/demo/issues/5", 200, issue);

    let bin = program::under_test().display().to_string();
    let go = world.path("go").display().to_string();
    let ask = |branch: &str, script: &str| {
        let calls = [
            format!(
                "git checkout -q -b agents/pulsar/reporter/{branch} && echo {branch} > main.py && git add main.py && git commit -q -m work && {bin} push"
            ),
            format!("{bin} job start --issue 5 --name {branch} --hours 0.1 --image small -- sh -c '{script}'"),
        ];
        let calls = calls.map(|command| json!({"tool": "Bash", "input": {"command": command}}));
        world.plays("reporter", json!([{ "calls": calls }]));
        world.pulsar(&["run", "demo-reporter"]);
        world.sessions().last().expect("a session")["calls"][1]["result"].clone()
    };
    let asked = ask("one", &format!("until [ -e {go} ]; do sleep 0.1; done"));
    assert_eq!(asked["ok"], true, "{asked}");
    let folders = std::fs::read_dir(world.path("state/jobs")).expect("the jobs").flatten().map(|entry| entry.path().join("job.json"));
    let record = folders.filter(|path| path.is_file()).find(|path| json_file(path)["name"] == "one").expect("the job");
    let look = |state: &str| {
        done(world.pulsar(&["job-look"]));
        json_file(&record)["state"] == state
    };
    world.wait_for("the start of the job", || look("running"));

    // The job may run for 0.15 hours, half as much again as its estimate.
    let file = world.path("config/places/far.toml");
    let text = std::fs::read(&file).expect("the file of the place");
    let id = json_file(&record)["id"].as_str().expect("its id").to_string();
    for lower in ["hours=0.1", "disk_gb=0.5", "result_gb=1"] {
        let ran = at(&world, &["place", "limit", "far", "gpus=3", lower]);
        assert!(ran.code == Some(1) && ran.out.contains(&id) && ran.out.contains("nothing changed"), "{lower}: {ran:?}");
        assert_eq!(std::fs::read(&file).ok().as_ref(), Some(&text), "{lower}");
    }
    done(at(&world, &["place", "limit", "far", "hours=0.15", "jobs=2", "gpus=0"]));
    assert!(look("running"), "{}", json_file(&record));
    world.write("go", "");
    world.wait_for("the end of the job", || look("done"));

    done(at(&world, &["place", "limit", "far", "hours=0.05"]));
    let asked = ask("two", "true");
    assert!(asked["ok"] == false && asked.to_string().contains("0.05 hours"), "{asked}");
}

/// A session asks for a job, a later look starts it at its place and brings back its end: the job runs once, the results
/// come once, a later session reads them, and the issue goes back to where it was.
#[test]
fn a_job_ends_once_and_a_later_session_reads_its_results() {
    let world = world!().with_reporter();
    with_far(&world);
    world.sync();
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    let place = ["place", "add", "far", "--project", "acme/demo", "--box", "podman", "--image", &image, "--ssh", "zofia@big"];
    let added = world.at_terminal(&[&place[..], &["--folder", "~/jobs"]].concat(), "");
    assert_eq!(added.code, Some(0), "{}", added.out);
    let file = world.path("config/places/far.toml");
    let settings = std::fs::read_to_string(&file).expect("the file of the place");
    std::fs::write(&file, format!("public_log = true\n{settings}")).expect("the file of the place"); // the person opens the log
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
    let look = || {
        done(world.pulsar(&["job-look"]));
    };
    assert_eq!(job()["state"], "queued");
    world.wait_for("the start of the job", || {
        look();
        std::path::Path::new(&count).exists() && job()["state"] == "running"
    });
    let before = job();
    look();
    assert_eq!(job()["state"], "running");
    let form = |job: &Value| job.as_object().expect("a table").keys().cloned().collect::<Vec<_>>();
    assert_eq!(form(&job()), form(&before), "a look changed the form of the record");
    contract::fixed(&world, "job/running.json", &format!("{:#}\n", json!(form(&before))));
    world.write("go", "");
    world.wait_for("the end of the job", || {
        look();
        job()["told"] == true && job()["state"] != "running"
    });
    let job = job();
    contract::fixed(&world, "job/done.json", &format!("{:#}\n", json!(form(&job))));
    assert_eq!((&job["state"], &job["files"], &job["place"]), (&json!("done"), &json!(1), &json!("far")), "{job}");
    assert_eq!(std::fs::read_to_string(folder.join("results/made")).ok().as_deref(), Some("code\n"));
    assert_eq!(std::fs::read_to_string(&count).ok().as_deref(), Some("once\n"), "the job ran twice");
    let written = world.github.requests().into_iter().filter(|call| call.path.contains("/issues/5") && call.method != "GET");
    let (moves, said): (Vec<_>, Vec<_>) = written.partition(|call| call.method == "PATCH");
    assert_eq!(moves.last().map(|call| &call.body["labels"]), Some(&json!(["bug", "in-progress"])));
    assert!(said.last().is_some_and(|call| call.body["body"].to_string().contains("zebra")), "{said:?}");
    let listed = done(world.pulsar(&["job", "list"]));
    let ids = regex::Regex::new(r"\bj[0-9a-f]{8}\b").expect("a pattern"); // each is drawn
    contract::fixed(&world, "job/list.txt", &ids.replace_all(&listed, "<job>"));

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

/// A container program that makes no box, and does wrong what the file `how` says. `changed`: a byte more in the result.
/// `vanishes`: the folder of a job goes while its line is cut. `stays`: a process of the job that is stopped goes on.
/// `slow`: each job takes a while.
const BAD_ENGINE: &str = r#"
[ "$1" = kill ] && exit 0
for word; do case $word in
  type=bind,source=*,target=/work) work=${word#type=bind,source=}; work=${work%,target=/work} ;;
  type=bind,source=*,target=/work/out) out=${word#type=bind,source=}; out=${out%,target=/work/out} ;;
esac; done
how=$(cat AT/how 2>/dev/null)
[ "$how" = slow ] && sleep 4
case $* in *'try home'*)
  echo result >"$out/result"
  printf '%s\n' 'home 0' 'jobs 0' 'socket 0' 'system 0' 'variables 0' 'network 0' 'code 1' 'results 1' 'gpus 0'
  exit 0 ;;
esac
until case $1 in *@sha256:*) true ;; *) false ;; esac; do shift; done
shift
cd "$work" || exit 1
case "$how $3" in
  'changed cp sent'*) PULSAR_OUT=$out "$@"; printf x >>"$out/back"; exit 0 ;;
  'vanishes sleep '*'cp sent'*) sleep 1; rm -rf "${work%/work}"; exit 0 ;;
  'stays sleep 300'*) setsid sh -c 'sleep 40; :' "$4" >/dev/null 2>&1 & ;;
esac
PULSAR_OUT=$out exec "$@""#;

const REAL: [&str; 6] = ["place", "test", "zanzibar", "--real", "--cut", "3"];
/// The programs of a cluster, on the computer that stands for it: each job of its queue is a group of processes.
const SLURM: [(&str, &str); 4] = [
    (
        "sbatch",
        r#"for word; do case $word in --job-name=*) name=${word#--job-name=} ;; esac; run=$word; done
mkdir -p AT/queue && setsid sh "$run" </dev/null >/dev/null 2>&1 &
sleep 0.1; mkdir -p AT/queue; echo $! >"AT/queue/$name"; echo $!"#,
    ),
    (
        "squeue",
        r#"name=; while [ $# -gt 0 ]; do [ "$1" = -n ] && name=$2; shift; done
for job in AT/queue/${name:-*}; do
  [ -f "$job" ] && kill -0 -"$(cat "$job")" 2>/dev/null || continue
  if [ -n "$name" ]; then cat "$job"; else echo "queue|$(cat "$job")|RUNNING"; fi
done"#,
    ),
    (
        "sacct",
        r#"for number; do :; done
for one in $(echo "$number" | tr , ' '); do [ -f "AT/queue/past-$one" ] && echo "$one|CANCELLED"; done; exit 0"#,
    ),
    (
        "scancel",
        r#"[ -f "AT/queue/$2" ] || exit 0
one=$(cat "AT/queue/$2"); : >"AT/queue/past-$one"; kill -TERM -"$one" 2>/dev/null; exit 0"#,
    ),
];
/// An `apptainer` that makes no box. To the test of a place it answers as a closed box does.
const APPTAINER: &str = r#"
for word; do case $word in
  *:/work) work=${word%:/work} ;;
  *:/work/out) out=${word%:/work/out} ;;
esac; done
case $* in *'try home'*)
  echo result >"$out/result"
  printf '%s\n' 'home 0' 'jobs 0' 'socket 0' 'system 0' 'variables 0' 'network 0' 'code 1' 'results 1' 'gpus 0'
  exit 0 ;;
esac
until case $1 in *.sif) true ;; *) false ;; esac; do shift; done
shift
cd "$work" && PULSAR_OUT=$out exec "$@""#;

/// What no report may name.
const PRIVATE: [&str; 8] = ["zofia", "bigbox", "secretacct", "secretpart", "zanzibar", "192.0.2.7", "hidden-group", "/srv/"];

/// A place on the other computer, ready to be tested for real. `more`: options of `place add`.
fn real_place(more: &[&str]) -> World {
    let world = world!();
    with_far(&world);
    world.program("podman", &BAD_ENGINE.replace("AT/", &format!("{}/", world.path("").display().to_string().trim_end_matches('/'))));
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    let add = ["place", "add", "zanzibar", "--box", "podman", "--image", &image, "--ssh", "zofia@bigbox", "--folder", "~/jobs"];
    let private = ["--account", "secretacct", "--partition", "secretpart", "--hide", "hidden-group"];
    done(world.at_terminal(&[&add[..], &private, more].concat(), ""));
    world
}

/// The report that the person pastes: it is whole, and names nothing private.
fn report(said: &str) -> String {
    let report = said.split_once("--- report ---").and_then(|(_, rest)| rest.split_once("--- end of report ---"));
    let report = report.unwrap_or_else(|| panic!("no report: {said}")).0.replace('\r', "");
    for private in PRIVATE {
        assert!(!report.contains(private), "the report names {private}: {report}");
    }
    report
}

/// The line of the report on the step whose name has `step`.
fn line<'a>(report: &'a str, step: &str) -> &'a str {
    report.lines().find(|line| line.contains(step)).unwrap_or_else(|| panic!("no step `{step}`: {report}"))
}

fn jobs_that_go_on(world: &World) -> Vec<Value> {
    let folders = std::fs::read_dir(world.path("state/jobs")).expect("the jobs").flatten().map(|entry| entry.path().join("job.json"));
    let jobs = folders.filter(|path| path.is_file()).map(|path| json_file(&path));
    jobs.filter(|job| ["queued", "sending", "running"].iter().any(|state| job["state"] == *state) && job["gone"] == "").collect()
}

/// One command does the four steps at a place with no project, and a second start does them again. The jobs go the way of
/// each job, so the limits of the place hold: a result that is larger than its limit does not come back.
#[test]
fn the_real_test_of_a_place_does_each_step_and_reports_it() {
    let world = real_place(&[]);
    let ran = real(&world, None);
    assert_eq!(ran.code, Some(0), "{}", ran.out);
    let said = report(&ran.out);
    assert!(said.contains("date: 20") && said.contains("kind: ssh") && said.contains("pulsar 0."), "{said}");
    for step in ["the box holds back", "from its start", "line is cut", "is stopped"] {
        assert!(line(&said, step).starts_with("pass ") && line(&said, step).ends_with(" s)"), "{said}");
    }
    assert!(jobs_that_go_on(&world).is_empty());

    let file = world.path("config/places/zanzibar.toml");
    let text = std::fs::read_to_string(&file).expect("the file of the place");
    std::fs::write(&file, text.replace("result_gb = 2.0", "result_gb = 0.00001")).expect("a limit of 10 kB");
    let ran = real(&world, None);
    assert_eq!(ran.code, Some(1), "{}", ran.out);
    let said = report(&ran.out);
    assert!(line(&said, "from its start").starts_with("FAIL ") && said.contains("did not come back"), "{said}");

    std::fs::write(&file, text.replace("hours = 24.0", "hours = 0.001")).expect("a limit of seconds");
    let ran = real(&world, None);
    let said = report(&ran.out);
    assert!(ran.code == Some(1) && line(&said, "the box holds back").contains("takes no such job"), "{said}");
    assert!(jobs_that_go_on(&world).is_empty());
}

/// The same command at a cluster, and at this computer, which has no line to cut.
#[test]
fn the_real_test_of_a_cluster_and_of_this_computer() {
    let world = world!();
    with_far(&world);
    let at = world.path("").display().to_string();
    for (name, script) in SLURM.iter().chain(&[("apptainer", APPTAINER)]) {
        world.program(name, &script.replace("AT/", &format!("{}/", at.trim_end_matches('/'))));
    }
    world.write("far/small.sif", "image");
    // The digest of the five letters in that file.
    let image = "small = \"~/small.sif@sha256:6105d6cc76af400325e94d588ce511be5bfdbb73b437dc51eca43917d7a43e3d\"";
    // Written by hand: `place add` asks a cluster about its test once a minute only.
    let file = format!(
        "kind = \"slurm\"\n[private]\nssh = \"zofia@bigbox\"\nfolder = \"~/jobs\"\n[box]\nkind = \"apptainer\"\n[box.images]\n{image}\n[limits]\nhours = 24\njobs = 100\ngpus = 8\ngpu_hours_week = 10000\ndisk_gb = 1\n"
    );
    world.write("config/places/zanzibar.toml", &file);
    for (path, mode) in [("config/places", 0o700), ("config/places/zanzibar.toml", 0o600)] {
        std::fs::set_permissions(world.path(path), std::fs::Permissions::from_mode(mode)).expect("for the person alone");
    }
    let ran = real(&world, None);
    let said = report(&ran.out);
    assert_eq!(ran.code, Some(0), "{}", ran.out);
    assert!(said.contains("kind: slurm") && said.lines().filter(|line| line.starts_with("pass ")).count() == 4, "{said}");

    let mut world = world!();
    // With no systemd, pulsar starts a job of this computer itself. Its `PATH` has no folder for temporary files, such as
    // that of the stand-ins, so the container program stands in the state of pulsar.
    world.set("PULSAR_NO_SYSTEMCTL", "1");
    world.write("state/bin/podman", &format!("#!/bin/sh\n{ENGINE}\n"));
    std::fs::set_permissions(world.path("state/bin/podman"), std::fs::Permissions::from_mode(0o755)).expect("it can start");
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    done(world.at_terminal(&["place", "add", "zanzibar", "--box", "podman", "--image", &image], ""));
    let ran = real(&world, None);
    let said = report(&ran.out);
    assert_eq!(ran.code, Some(0), "{}", ran.out);
    assert!(said.contains("kind: here") && line(&said, "line is cut").starts_with("not done "), "{said}");
    assert!(line(&said, "is stopped").starts_with("pass ") && jobs_that_go_on(&world).is_empty(), "{said}");
}

/// A real box of `bwrap`: the look finds the processes of the job in it, and none after the stop.
#[test]
fn the_real_test_passes_in_a_real_box_of_this_computer() {
    if !program::box_for("places::the_real_test_passes_in_a_real_box_of_this_computer") {
        return;
    }
    let mut world = world_with_boxes!(contract::world::CONFIG);
    world.set("PULSAR_NO_SYSTEMCTL", "1");
    done(world.at_terminal(&["place", "add", "zanzibar", "--box", "bwrap"], ""));
    let ran = real(&world, None);
    let said = report(&ran.out);
    eprintln!("{said}");
    assert_eq!(ran.code, Some(0), "{}", ran.out);
    assert!(line(&said, "from its start").starts_with("pass ") && line(&said, "is stopped").starts_with("pass "), "{said}");
}

/// What goes wrong at the place is a failed step, never a passed one: a changed byte, a job that vanished, a process that
/// goes on.
#[test]
fn a_fault_at_the_place_fails_its_step_of_the_real_test() {
    for (how, step, why) in [
        ("changed", "from its start", "not the one that was sent"),
        ("vanishes", "line is cut", "vanished"),
        ("stays", "is stopped", "goes on after the stop"),
    ] {
        let world = real_place(&[]);
        world.write("how", how);
        let ran = real(&world, None);
        assert_eq!(ran.code, Some(1), "{how}: {}", ran.out);
        let said = report(&ran.out);
        assert!(line(&said, step).starts_with("FAIL ") && line(&said, step).contains(why), "{how}: {said}");
        assert!(jobs_that_go_on(&world).is_empty(), "{how}");
    }
}

/// What the place and `ssh` say names the computer and the user. None of it gets into the report.
#[test]
fn the_report_of_the_real_test_names_nothing_private() {
    let world = real_place(&[]);
    let said = "zofia@bigbox 192.0.2.7 secretacct secretpart hidden-group zanzibar /srv/zofia";
    for answer in [format!("echo '{said}: Permission denied (publickey).' >&2; exit 255"), format!("echo 'pulsar: {said}' >&2; exit 7")] {
        world.program("ssh", &format!("for last; do case $last in -G | -N) exit 0 ;; -O) exit 1 ;; esac; done\n{answer}"));
        let ran = real(&world, None);
        assert_eq!(ran.code, Some(1), "{}", ran.out);
        let said = report(&ran.out);
        assert!(line(&said, "the box holds back").starts_with("FAIL "), "{said}");
        for step in ["from its start", "line is cut", "is stopped"] {
            assert!(line(&said, step).starts_with("not done "), "{said}");
        }
    }
}

/// Ctrl-C at a terminal is a key that the program reads, so it stops the job of the step before it ends.
#[test]
fn ctrl_c_at_each_step_of_the_real_test_leaves_no_job_running() {
    for step in ["the box holds back", "from its start", "line is cut", "is stopped"] {
        let world = real_place(&[]);
        world.write("how", "slow");
        let ran = real(&world, Some(step));
        assert_eq!(ran.code, Some(1), "{}", ran.out);
        let report = report(&ran.out);
        assert!(line(&report, step).starts_with("FAIL ") && line(&report, step).contains("you pressed Ctrl-C"), "{report}");
        assert!(report.contains("at the place: no job"), "{report}");
        assert!(jobs_that_go_on(&world).is_empty(), "{step}");
    }
}

/// The real test at a terminal of its own, with no limit of the case on how long it takes: its own longest waits are longer
/// than the wait of a case. With `press`, a Ctrl-C is typed while the step whose name has these words waits for its job.
fn real(world: &World, press: Option<&str>) -> Ran {
    let ours = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a terminal");
    grantpt(&ours).and_then(|()| unlockpt(&ours)).expect("the terminal opens");
    let name = ptsname(&ours, Vec::new()).expect("its name").into_string().expect("a path");
    let theirs = File::options().read(true).write(true).open(name).expect("the other end of the terminal");
    let give = || Stdio::from(theirs.try_clone().expect("the same terminal"));
    let mut command = world.command(&program::under_test());
    let mut child = command.args(REAL).stdin(give()).stdout(give()).stderr(give()).spawn().expect("PULSAR_BIN can start");
    drop((command, theirs));
    let mut ours = File::from(ours);
    // One that hangs is ended, and the case says what it had said.
    let pid = rustix::process::Pid::from_child(&child);
    let (ended, waits) = std::sync::mpsc::channel::<()>();
    let watch = std::thread::spawn(move || {
        if waits.recv_timeout(Duration::from_secs(100)).is_err_and(|error| error == std::sync::mpsc::RecvTimeoutError::Timeout) {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
        }
    });
    let (mut out, mut piece, mut pressed) = (String::new(), [0; 4096], press.is_none());
    // A closed terminal is an error, after all that it said.
    while let Ok(read @ 1..) = ours.read(&mut piece) {
        out.push_str(&String::from_utf8_lossy(&piece[..read]));
        let at = press.and_then(|step| out.lines().position(|line| line.starts_with("step: ") && line.contains(step)));
        // The job of the step is under way once a line on its state came.
        if !pressed && at.is_some_and(|at| out.lines().skip(at + 1).any(|line| line.starts_with("  "))) {
            ours.write_all(&[3]).expect("the person types");
            pressed = true;
        }
    }
    drop(ended);
    watch.join().expect("the watch ends");
    let code = child.wait().expect("it ends").code();
    assert!(pressed, "no step for the key: {out}");
    Ran { code, out, err: String::new() }
}
