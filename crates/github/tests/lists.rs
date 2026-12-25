//! Whose word counts for a review, what waits for whom, and what the lists leave to others.
//!
//! `gh` comes from the PATH of a process, so a look is this test program once more, with the variable `CHILD`.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use base::repository::Clone;
use base::systemd::Systemd;
use base::{Computer, Table};
use github::Session;
use github::asking::runner;
use github::gh::Gh;
use github::reading;
use github::reviews::{review_of, waiting};
use github::trust::Policy;
use serde_json::{Value, json};

const APP: &str = "pulsar-x[bot]";
const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const REPO: &str = "/repos/acme/demo";

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    fs::write(path, text).expect("a file");
}

/// The script that starts the stand-in for `gh`, which Cargo builds with the tests, for a test in `home`.
fn stand_in(home: &Path) -> String {
    let tests = std::env::current_exe().expect("this program");
    let program = tests.ancestors().map(|folder| folder.join("examples").join("gh-of-github")).find(|program| program.is_file());
    let program = program.expect("the stand-in: `cargo test` builds it, and `--test` alone does not");
    format!("#!/bin/sh\nSTAND_IN_HOME='{}' exec '{}' \"$@\"\n", home.display(), program.display())
}

/// In the test's own process: start it once more with the stand-in for `gh`, and give None. There: the folder.
fn child(name: &str) -> Option<PathBuf> {
    if let Some(at) = std::env::var_os("CHILD") {
        return Some(at.into());
    }
    let folder = tempfile::tempdir().expect("a folder");
    let gh = folder.path().join("bin/gh");
    write(&gh, &stand_in(folder.path()));
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).expect("it can start");
    let path = format!("{}:{}", folder.path().join("bin").display(), std::env::var("PATH").expect("a PATH"));
    let mut again = Command::new(std::env::current_exe().expect("this program"));
    let done = again.args([name, "--exact", "--nocapture"]).env("CHILD", folder.path()).env("PATH", path).output().expect("it starts");
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&done.stderr));
    None
}

fn answers(at: &Path, all: &[(String, Value)]) {
    let mut table = serde_json::Map::new();
    table.insert(format!("GET {REPO}"), json!({"id": 10, "owner": owner(), "default_branch": "main"}));
    table.insert("GET user".into(), owner());
    table.extend(all.iter().cloned());
    write(&at.join("answers.json"), &Value::Object(table).to_string());
}

fn owner() -> Value {
    json!({"login": "acme", "id": 1, "type": "User"})
}

fn app() -> Value {
    json!({"login": APP, "id": 7, "type": "Bot"})
}

fn mallory() -> Value {
    json!({"login": "mallory", "id": 66, "type": "User"})
}

fn pull(number: u64, user: Value, branch: &str, from: u64) -> Value {
    json!({"number": number, "node_id": format!("P_{number}"), "title": "x", "user": user, "state": "open", "draft": false,
           "html_url": format!("https://x/{number}"), "head": {"ref": branch, "sha": SHA, "repo": {"id": from}},
           "base": {"ref": "main", "repo": {"id": 10}}})
}

fn settings(text: &str) -> Table {
    base::tables::parse(text).expect("TOML")
}

fn checks() -> [(String, Value); 2] {
    [
        (format!("GET {REPO}/commits/{SHA}/status"), json!({"statuses": []})),
        (format!("GET {REPO}/commits/{SHA}/check-runs"), json!({"check_runs": []})),
    ]
}

#[test]
fn a_review_counts_from_the_reviewer_and_the_owner_alone() {
    let Some(at) = child("a_review_counts_from_the_reviewer_and_the_owner_alone") else { return };
    let gh = Gh::at(&at);
    let bob = json!({"login": "bob", "id": 8, "type": "User"});
    let status = |state: &str, who: &Value| json!({"context": "pulsar/review", "state": state, "creator": who});
    for (who, said) in [(app(), "success"), (owner(), "success"), (bob, ""), (mallory(), ""), (Value::Null, "")] {
        let mut all = checks().to_vec();
        // The newest is first: an older word of the reviewer does not take its place.
        all.push((format!("GET {REPO}/commits/{SHA}/statuses"), json!([status("success", &who), status("failure", &app())])));
        answers(&at, &all);
        let policy = Policy::by_settings(&gh, &settings("[trust]\npeople = [\"bob\"]\n"), APP, 0).expect("a policy");
        assert_eq!(review_of(&gh, SHA, &policy).expect("a review").0, said, "{who}");
    }
}

/// A repository with these accepted settings, on a computer of its own.
fn accepted(at: &Path) -> (Computer, Clone, String) {
    let folder = at.join("work");
    write(&folder.join(".skills/pulsar/config.toml"), &format!("[identity]\ngithub_app = \"{}\"\n", APP.trim_end_matches("[bot]")));
    let git = |args: &[&str]| {
        let mut git = Command::new("git");
        git.args(["-c", "user.name=x", "-c", "user.email=x@example.com"]).args(args).current_dir(&folder);
        let ran = git.output().expect("git starts");
        assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
        String::from_utf8_lossy(&ran.stdout).trim().to_string()
    };
    git(&["init", "-q"]);
    git(&["add", ".skills"]);
    git(&["commit", "-q", "-m", "x"]);
    let commit = git(&["rev-parse", "HEAD"]);
    let timer = Systemd { units: at.join("units"), live: false };
    let computer = Computer::at(&at.join("home"), at.join("state"), at.join("config"), timer, Vec::new());
    write(&computer.state.join("setup/demo.accepted.json"), &json!({"commit": commit, "settings": {}}).to_string());
    (computer, Clone { repo: "demo".into(), folder, default: "main".into() }, commit)
}

#[test]
fn a_fork_waits_for_nothing_of_pulsar() {
    let Some(at) = child("a_fork_waits_for_nothing_of_pulsar") else { return };
    let (computer, clone, _) = accepted(&at);
    for (from, waits) in [(11, false), (10, true)] {
        let mut all = checks().to_vec();
        all.push((format!("GET {REPO}/pulls"), json!([pull(10, owner(), "agents/pulsar/main", from)])));
        all.push((format!("GET {REPO}/commits/{SHA}/statuses"), json!([])));
        answers(&at, &all);
        let lines = waiting(&computer, &clone).expect("the lines");
        assert_eq!(lines.iter().any(|line| line.contains("waits for you") || line.contains("waits for the reviewer")), waits, "{lines:?}");
        assert_eq!(lines.iter().any(|line| line == "no pull request waits"), !waits, "{lines:?}");
    }
}

/// What the owner keeps for themself is read from the accepted settings. When nobody knows which these are, nothing is said.
#[test]
fn a_damaged_note_of_what_was_accepted_says_nothing_of_what_waits() {
    let Some(at) = child("a_damaged_note_of_what_was_accepted_says_nothing_of_what_waits") else { return };
    let (computer, clone, commit) = accepted(&at);
    answers(&at, &[(format!("GET {REPO}/pulls"), json!([]))]);
    waiting(&computer, &clone).expect("the honest one");
    let unknown = json!({"commit": "c".repeat(40), "settings": {}}).to_string();
    for damaged in ["[]".to_string(), "{".to_string(), json!({"commit": commit}).to_string(), unknown] {
        write(&computer.state.join("setup/demo.accepted.json"), &damaged);
        let said = waiting(&computer, &clone);
        assert!(said.is_err(), "{damaged}: {said:?}");
    }
}

#[test]
fn the_lists_leave_out_what_others_hold() {
    let Some(at) = child("the_lists_leave_out_what_others_hold") else { return };
    let beside = at.join("run");
    fs::create_dir_all(beside.join("work")).expect("a folder");
    write(&beside.join("session.json"), &json!({"agent": "builder", "tag": "night 1", "can": "code"}).to_string());
    runner::open(&beside).expect("served");
    let issue = |number: u64| {
        json!({"number": number, "node_id": format!("I_{number}"), "title": format!("task {number}"), "user": owner(),
               "state": "open", "labels": []})
    };
    let node = |id: &str| {
        json!({"id": id, "lastEditedAt": null, "userContentEdits": {"totalCount": 0, "nodes": []},
               "timelineItems": {"filteredCount": 0, "nodes": []}})
    };
    let mut all = checks().to_vec();
    all.push((format!("GET {REPO}/issues"), json!([issue(5), issue(7)])));
    all.push((
        format!("GET {REPO}/pulls"),
        json!([pull(9, app(), "agents/pulsar/builder/issue-9", 10), pull(10, app(), "agents/pulsar/builder/issue-10", 10)]),
    ));
    all.push((format!("GET {REPO}/commits/{SHA}/statuses"), json!([])));
    all.push(("POST /graphql".into(), json!({"data": {"nodes": [node("I_5"), node("I_7"), node("P_9"), node("P_10")]}})));
    answers(&at, &all);
    let gh = Gh::at(&at);
    let policy = Policy::by_settings(&gh, &settings(""), APP, 0).expect("a policy");
    let session = Session::of(beside.join("session.json")).expect("a session");
    let over = AtomicBool::new(false);
    let (issues, pulls) = std::thread::scope(|scope| {
        // The runner says what other agents hold.
        scope.spawn(|| {
            let mut seen = Vec::new();
            while !over.load(Ordering::Relaxed) {
                for name in runner::waiting(&beside.join("work")) {
                    if !seen.contains(&name) {
                        let held = json!({"issue-5": "another", "pull-9": "another"}).to_string();
                        runner::answer(&beside, &name, true, &held).expect("an answer");
                        seen.push(name);
                    }
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let issues = reading::issues(&gh, &policy, Some(&session), None, false);
        let pulls = reading::pulls(&gh, &policy, Some(&session));
        over.store(true, Ordering::Relaxed);
        (issues.expect("the issues").join("\n"), pulls.expect("the pull requests").join("\n"))
    });
    assert!(issues.contains("task 7") && !issues.contains("task 5"), "{issues}");
    assert!(issues.contains("another agent works on them: #5"), "{issues}");
    assert!(pulls.contains("#9     NOT YOURS to review, another agent reviews it now"), "{pulls}");
    assert!(pulls.contains("#10    an agent's"), "{pulls}");
}
