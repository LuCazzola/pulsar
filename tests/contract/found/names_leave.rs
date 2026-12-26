//! What names a machine stays on the computer that started the job (#281): a job puts the private words into its log, an error,
//! the name of a file and a file, and this computer has a fault with a path of the person. Nothing that leaves names them.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use contract::{json_file, program, world};
use serde_json::{Value, json};

use crate::places::with_far;

/// The host, its address, the user, a word as an account has it, and the folder there.
const PRIVATE: [&str; 5] = ["login7.example-centre.org", "192.0.2.7", "zofia", "ABC_123", "jobs-of-zofia"];

fn no_private_word(what: &str, text: &str) {
    for word in PRIVATE {
        assert!(!text.to_lowercase().contains(&word.to_lowercase()), "{what} names `{word}`: {text}");
    }
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    entries.flat_map(|path| if path.is_dir() { files(&path) } else { vec![path] }).collect()
}

#[test]
fn no_name_of_a_machine_leaves_with_a_log_a_file_or_a_fault() {
    let world = &mut world!().with_reporter();
    with_far(world);
    world.sync();
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    let hidden = ["--hide", PRIVATE[0], "--hide", PRIVATE[1], "--hide", PRIVATE[3]];
    let place = ["place", "add", "far", "--project", "acme/demo", "--box", "podman", "--image", &image];
    let there = ["--ssh", "zofia@big", "--folder", "~/jobs-of-zofia"];
    let added = world.at_terminal(&[&place[..], &there, &hidden].concat(), "");
    assert_eq!(added.code, Some(0), "{}", added.out);
    // A place with no folder of its own gets one whose name says nothing.
    let other = ["place", "add", "near", "--project", "acme/other", "--box", "podman", "--image", &image, "--ssh", "zofia@big"];
    let added = world.at_terminal(&other, "");
    assert!(added.code == Some(0) && added.out.contains("its jobs go to ~/pulsar-jobs"), "{}", added.out);
    let settings = fs::read_to_string(world.path("config/places/near.toml")).expect("the file of the place");
    assert!(settings.contains("~/pulsar-jobs"), "{settings}");
    // A folder that names the user there: a job can read its path, and the person hears it. The stand-in's user is this one.
    let user = Command::new("id").arg("-un").output().expect("it runs").stdout;
    let folder = format!("~/jobs-{}", String::from_utf8_lossy(&user).trim());
    let third = ["place", "add", "mine", "--project", "acme/other", "--box", "podman", "--image", &image, "--ssh", "zofia@big"];
    let added = world.at_terminal(&[&third[..], &["--folder", &folder]].concat(), "");
    assert!(added.code == Some(0) && added.out.contains("holds the name of the user there"), "{}", added.out);
    let acme = json!({"login": "acme", "id": 1, "type": "User"});
    let about = json!({"id": 10, "name": "demo", "full_name": "acme/demo", "private": true, "owner": acme, "default_branch": "main"});
    world.github.answer("GET /repos/acme/demo", 200, about);
    let issue = json!({"number": 5, "id": 5, "node_id": "I5", "state": "open", "title": "Train it", "body": "", "user": acme,
                       "labels": [{"name": "in-progress"}], "author_association": "OWNER",
                       "created_at": "2026-12-24T07:00:00Z", "updated_at": "2026-12-24T07:00:00Z"});
    world.github.answer("GET /repos/acme/demo/issues/5", 200, issue);

    // The job reads the words from a file: in its own command they would be words that the agent has already.
    world.write("names", &format!("{}\n", PRIVATE.join(" ")));
    let names = world.path("names").display().to_string();
    let script = format!(r#"cat {names}; cp {names} "$PULSAR_OUT/inside"; read a b c d e < {names}; cp {names} "$PULSAR_OUT/of-$c-$d""#);
    let bin = program::under_test().display().to_string();
    let calls = [
        format!(
            "git checkout -q -b agents/pulsar/reporter/job && echo code > main.py && git add main.py && git commit -q -m work && {bin} push"
        ),
        format!("{bin} places"),
        format!("{bin} job start --issue 5 --name train --hours 0.1 --image small -- sh -c '{script}'"),
        format!("{bin} job list"),
    ];
    let calls = calls.map(|command| json!({"tool": "Bash", "input": {"command": command}}));
    world.plays("reporter", json!([{ "calls": calls }]));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    let session = world.sessions().pop().unwrap_or_else(|| panic!("no session: {ran:?}"));
    assert!(session["calls"].as_array().is_some_and(|all| all.iter().all(|call| call["result"]["ok"] == true)), "{session:#}");
    no_private_word("the prompt and the answers of the session", &session.to_string());

    let jobs = || {
        let all = files(&world.path("state/jobs")).into_iter().filter(|path| path.ends_with("job.json"));
        all.map(|path| (json_file(&path), path)).filter(|(job, _)| job["name"] == "train").collect::<Vec<_>>()
    };
    world.wait_for("the end of the job", || {
        world.pulsar(&["job-look"]);
        jobs().iter().all(|(job, _)| job["told"] == true && job["state"] == "done")
    });
    let (job, record) = jobs().remove(0);
    let id = job["id"].as_str().expect("its id");

    // What a later session gets, and so what it could commit.
    let reads = format!(
        "{bin} job show {id} && {bin} job log {id} && {bin} job result {id} && ls ../answers/job-{id} && cat ../answers/job-{id}/*"
    );
    // Its report repeats the words, as an agent could: the line of the run goes to the page.
    let report = format!("Ran on {} as {}.\nLeft: nothing.", PRIVATE[0], PRIVATE[2]);
    world.plays("reporter", json!([{"calls": [{"tool": "Bash", "input": {"command": reads}}], "report": report}]));
    world.pulsar(&["run", "demo-reporter"]);
    let read = world.sessions().pop().expect("a session")["calls"][0]["result"].clone();
    assert!(read["ok"] == true && read["out"].as_str().is_some_and(|out| out.contains("inside")), "{read}");
    no_private_word("the results and the log", &read.to_string());
    let results = record.parent().expect("the folder of the job").join("results");
    for file in files(&results) {
        no_private_word("a result", &format!("{} {}", file.display(), fs::read_to_string(&file).unwrap_or_default()));
    }

    let written: Vec<Value> = world.github.requests().into_iter().filter(|call| call.method != "GET").map(|call| call.body).collect();
    let said = json!(written).to_string();
    assert!(said.contains("pulsar job log"), "the issue does not say how to read the log: {said}");
    no_private_word("an issue or a comment", &said);

    // A fault of this computer: its text has a path below the home folder of the person.
    world.with_work();
    let page = world.with_page();
    page.world.sync();
    page.look();
    // What this computer wrote for the page, each with the words: two runs, a talk about the job and an interview, a picture
    // of a task, and the result of a request.
    let words = format!("Ran on {} as {}.", PRIVATE[0], PRIVATE[2]);
    for (routine, stamp) in [("demo-spare", "20261224-010000"), ("demo-nightly", "20261224-020000")] {
        let run = json!({"started": "2026-12-24T02:00:00Z", "ended": "2026-12-24T03:00:00Z", "outcome": "success",
                         "sessions": [{"agent": "builder", "outcome": "success", "line": words}]});
        page.world.write(&format!("state/runs/{routine}/{stamp}/meta.json"), &run.to_string());
    }
    let talk = |name: &str, more: Value| {
        let mut talk = json!({"id": name, "made": 1.0, "status": "done", "why": words});
        talk.as_object_mut().expect("a table").extend(more.as_object().cloned().expect("a table"));
        page.world.write(&format!("state/page/demo/talks/{name}.json"), &talk.to_string());
    };
    let said = json!([{"who": "agent", "text": words, "when": "2026-12-24T02:00:00Z"}]);
    talk(id, json!({"kind": "job", "said": said}));
    talk("00000000-0000-4000-8000-00000000abcd", json!({"about": "new", "wish": words}));
    let picture = json!({"task": 4, "title": "A picture", "text": words, "kind": "image", "file": format!("{}.png", "a".repeat(64)),
                         "at": contract::page::now(), "by": "nightly", "asked": false});
    page.world.write("state/page/demo/media/index.json", &json!({"m1": picture}).to_string());
    let result = json!([{"id": "r1", "ok": false, "text": words, "when": "2026-12-24T02:00:00Z", "by": "acme", "do": "pause", "sum": ""}]);
    page.world.write("state/page/demo/results.json", &result.to_string());
    let published = page.publish();
    assert_eq!(published.code, Some(0), "{published:?}");
    let state = page.state();
    let arrived = |what: &str, text: &Value| {
        let text = text.to_string();
        assert!(text.contains("Ran on [hidden]"), "{what} did not arrive: {text} in {state}");
    };
    arrived("the line of a run", &state["runs"]);
    arrived("the report", &state["report"]);
    arrived("the talk about a job", &state["jobs"]);
    arrived("the interview", &state["talks"]);
    arrived("the result of a request", &state["results"]);
    let pictures: Vec<&Value> = state["report"]
        .as_array()
        .expect("parts")
        .iter()
        .flat_map(|part| part["items"].as_array().into_iter().flatten())
        .filter(|item| !item["media"].is_null())
        .collect();
    arrived("the text of a picture", &json!(pictures.iter().map(|item| &item["media"]["alt"]).collect::<Vec<_>>()));
    no_private_word("state.json", &state.to_string());
    let results = page.home("page/demo/results.json");
    let _ = fs::remove_file(&results);
    fs::create_dir_all(&results).expect("a folder in the place of the file");
    let published = page.pulsar(&["page-look"]);
    let troubles = page.troubles().join("\n");
    assert!(troubles.contains("not brought up to date") && troubles.contains("Is a directory"), "{troubles}: {published:?}");
    let folder = page.world.path("").display().to_string();
    assert!(!troubles.contains(folder.trim_end_matches('/')), "the page shows a path: {troubles}");
    let state = page.state().to_string();
    assert!(published.code == Some(0), "{published:?}");
    assert!(!state.contains(folder.trim_end_matches('/')), "the state shows a path: {state}");
    no_private_word("state.json", &state);
    assert!(published.err.contains(&results.display().to_string()), "the whole text is not on this computer: {published:?}");
}
