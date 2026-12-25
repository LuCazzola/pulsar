//! A place for jobs, and a job from a session's request to its end: what stays in the files, and who may change them.
use contract::{Ran, World, json_file, program, world};
use serde_json::{Value, json};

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
    let acts = [&add("mine")[..], &["place", "test", "far"], &["place", "login", "far"], &["place", "remove", "far"]];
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
