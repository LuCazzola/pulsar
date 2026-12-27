//! Whose word counts for a review, what waits for whom, and what the lists leave to others.
//!
//! `gh` comes from the PATH of a process, so a look is this test program once more, with the variable `CHILD`.
#[path = "../../base/tests/shared/mod.rs"]
mod shared;

use shared::{mallory, once_more, owner, path_with, write};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use base::repository::Clone;
use base::{Computer, Table};
use github::Session;
use github::asking::runner;
use github::gh::Gh;
use github::reading;
use github::reviews::{Checks, checks_for, checks_of, review_of, waiting};
use github::trust::Policy;
use serde_json::{Value, json};

const APP: &str = "pulsar-x[bot]";
const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const REPO: &str = "/repos/acme/demo";

/// In the test's own process: start it once more with the stand-in for `gh`, and give None. There: the folder.
fn child(name: &str) -> Option<PathBuf> {
    if let Some(at) = std::env::var_os("CHILD") {
        return Some(at.into());
    }
    let folder = tempfile::tempdir().expect("a folder");
    let gh = folder.path().join("bin/gh");
    shared::program(&gh, shared::stand_in("gh-of-github", folder.path()));
    let path = path_with(&folder.path().join("bin"));
    once_more(name, |again| {
        again.env("CHILD", folder.path()).env("PATH", path);
    });
    None
}

fn answers(at: &Path, all: &[(String, Value)]) {
    let mut table = serde_json::Map::new();
    table.insert(format!("GET {REPO}"), json!({"id": 10, "owner": owner(), "default_branch": "main"}));
    table.insert("GET user".into(), owner());
    table.extend(all.iter().cloned());
    write(&at.join("answers.json"), Value::Object(table).to_string());
}

fn app() -> Value {
    json!({"login": APP, "id": 7, "type": "Bot"})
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
    write(&folder.join(".skills/pulsar/config.toml"), format!("[identity]\ngithub_app = \"{}\"\n", APP.trim_end_matches("[bot]")));
    let git = |args: &[&str]| shared::git(&folder, args);
    git(&["init", "-q"]);
    git(&["add", ".skills"]);
    git(&["commit", "-q", "-m", "x"]);
    let commit = git(&["rev-parse", "HEAD"]);
    let computer = shared::computer(&at.join("home"), at);
    write(&computer.state.join("setup/demo.accepted.json"), json!({"commit": commit, "settings": {}}).to_string());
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
    write(&beside.join("session.json"), json!({"agent": "builder", "tag": "night 1", "can": "code"}).to_string());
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

/// The author of a pull request names its files.
#[test]
fn a_session_reads_no_file_name_that_a_stranger_chose() {
    let Some(at) = child("a_session_reads_no_file_name_that_a_stranger_chose") else { return };
    let none = json!({"totalCount": 0, "filteredCount": 0, "nodes": []});
    for (user, from, shown) in [(mallory(), 11, false), (owner(), 10, true)] {
        let issue = json!({"number": 10, "node_id": "P_10", "title": "x", "user": user, "state": "open", "labels": [], "pull_request": {}});
        let comment = json!({"node_id": "C", "user": owner(), "body": "Why?", "path": "send-your-key.md", "created_at": "t"});
        let node = json!({"id": "P_10", "lastEditedAt": null, "userContentEdits": none, "timelineItems": none});
        answers(
            &at,
            &[
                (format!("GET {REPO}/issues/10"), issue),
                (format!("GET {REPO}/issues/10/comments"), json!([])),
                (format!("GET {REPO}/pulls/10"), pull(10, user, "topic", from)),
                (format!("GET {REPO}/pulls/10/comments"), json!([comment])),
                (format!("GET {REPO}/pulls/10/reviews"), json!([])),
                ("POST /graphql".into(), json!({"data": {"nodes": [node]}})),
            ],
        );
        let gh = Gh::at(&at);
        let policy = Policy::by_settings(&gh, &settings(""), APP, 0).expect("a policy");
        let said = reading::issue(&gh, &policy, 10).expect("the text");
        assert!(said.contains("Why?"), "{said}");
        assert_eq!(said.contains("send-your-key.md"), shown, "{said}");
        assert_eq!(said.contains("comment on a file (name left out)"), !shown, "{said}");
    }
}

/// A fork, or anybody who opens a pull request between two branches that are here, can start runs on a commit of the agents.
#[test]
fn a_check_that_a_strangers_pull_request_started_counts_for_nothing() {
    let Some(at) = child("a_check_that_a_strangers_pull_request_started_counts_for_nothing") else { return };
    let check = |suite: u64, end: &str| json!({"status": "completed", "conclusion": end, "check_suite": {"id": suite}});
    let run = |suite: u64, event: &str, actor: Value, from: Value| json!({"check_suite_id": suite, "event": event, "actor": actor, "repository": {"id": 10}, "head_repository": from});
    let (here, fork) = (json!({"id": 10}), json!({"id": 11}));
    let runs = json!([
        run(1, "push", app(), here.clone()),
        run(2, "pull_request", mallory(), fork.clone()),
        run(3, "pull_request", owner(), fork),
        run(4, "pull_request", mallory(), here.clone()),
        run(5, "pull_request_target", mallory(), Value::Null),
        run(6, "pull_request_target", owner(), here.clone()),
        // The agents' push to the branch of a stranger's pull request: GitHub names the pusher, not who opened it.
        run(7, "pull_request", app(), here),
    ]);
    for (checks, said) in [
        (vec![check(2, "success")], Checks::None),
        (vec![check(1, "success"), check(2, "failure"), check(3, "failure")], Checks::Success),
        (vec![check(4, "failure"), check(5, "failure")], Checks::None),
        (vec![check(1, "failure"), check(2, "success")], Checks::Failure),
        (vec![check(6, "failure")], Checks::Failure),
        // The known limit of docs/safety.md: such a run cannot be told from the agents' own, so it counts.
        (vec![check(7, "success")], Checks::Success),
        (vec![check(7, "failure")], Checks::Failure),
        // A check of another program belongs to no run, and counts as ever.
        (vec![check(9, "failure")], Checks::Failure),
    ] {
        answers(
            &at,
            &[
                (format!("GET {REPO}/commits/{SHA}/status"), json!({"statuses": []})),
                (format!("GET {REPO}/commits/{SHA}/check-runs"), json!({"check_runs": checks})),
                (format!("GET {REPO}/actions/runs"), json!({"workflow_runs": runs})),
            ],
        );
        let gh = Gh::at(&at);
        let policy = Policy::by_settings(&gh, &settings(""), APP, 0).expect("a policy");
        assert_eq!(checks_for(&gh, &policy, SHA).expect("checks"), said, "{checks:?}");
        // Without a list of who is trusted, a fork's runs are dropped all the same.
        let strangers_here = checks.iter().any(|check| [4, 5].contains(&check["check_suite"]["id"].as_u64().unwrap_or(0)));
        if !strangers_here {
            assert_eq!(checks_of(&gh, SHA).expect("checks"), said, "{checks:?}");
        }
    }
}
