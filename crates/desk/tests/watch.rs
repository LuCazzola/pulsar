//! One whole look at the default branch: the clone, the settings that count here, the login of the app, and GitHub's record
//! through `gh`. It takes its programs from the PATH of its process, so the test starts itself once more for each look.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use base::programs::{command, end_of};
use base::{Computer, files, pause};
use contract::GitHub;
use contract::github::{CLIENT_ID, bot, key, owner};
use serde_json::{Value, json};

const URL: &str = "https://github.com/acme/demo.git";
const CHILD: &str = "PULSAR_TEST_LOOKS";

#[test]
fn a_whole_look_reads_the_settings_and_the_record() {
    if std::env::var_os(CHILD).is_some() {
        let computer = Computer::here().expect("a computer");
        let look = desk::watch::look(&computer, "demo", URL).expect("a look");
        println!("\nrefuses: {:?}, paused: {}", look.refuses(), pause::on(&computer, "demo"));
        return;
    }
    let folder = tempfile::tempdir().expect("a folder");
    let (at, github) = (folder.path(), GitHub::start());
    let write = |name: &str, text: &str| files::write_whole(&at.join(name), text).expect("a file");
    write("config/demo.app.env", &format!("CLIENT_ID={CLIENT_ID}\n"));
    write("config/demo.app.pem", &key().0);
    write("gitconfig", &format!("[url \"{}\"]\n\tinsteadOf = {URL}\n", at.join("github").display()));
    write("github/.skills/pulsar/config.toml", "[trust]\nbots = [\"queue[bot]\"]\n");
    for args in [&["init", "-q", "-b", "trunk"][..], &["add", ".skills"], &["commit", "-q", "-m", "x"]] {
        let who = ["-c", "user.name=x", "-c", "user.email=x@example.com"];
        let said = end_of(command("git", &[&who[..], args].concat(), Some(&at.join("github"))), Some(60));
        assert!(said.ok, "git {args:?}: {}", said.err);
    }
    // `gh` notes what it is asked for.
    let (asked, answer) = (at.join("asked"), at.join("answer"));
    fs::create_dir(at.join("bin")).expect("a folder");
    contract::world::write_program(
        &at.join("bin/gh"),
        format!("#!/bin/sh\necho \"$*\" >> {}\ncat {}\n", asked.display(), answer.display()),
    );
    fs::set_permissions(at.join("bin/gh"), fs::Permissions::from_mode(0o755)).expect("a program can start");

    let look = |entries: &[(i64, Value)]| {
        let entries: Vec<Value> = entries.iter().map(|(id, who)| json!({"id": id, "actor": who, "activity_type": "push"})).collect();
        write("answer", &json!(entries).to_string());
        said_by_a_look(at, &github.url())
    };
    let queue = || json!({"login": "queue[bot]", "id": 9, "type": "Bot"});
    let clean = "refuses: None, paused: false";
    assert_eq!(look(&[(1, bot())]), clean, "the first look learns");
    assert_eq!(look(&[(3, queue()), (2, owner()), (1, bot())]), clean);
    let said = look(&[(4, bot()), (3, queue())]);
    assert!(said.starts_with("refuses: Some(\"the agents' app changed `trunk` itself") && said.ends_with("paused: true"), "{said}");
    let asked = fs::read_to_string(asked).expect("gh was asked");
    assert!(asked.lines().all(|line| line.ends_with("repos/acme/demo/activity?ref=refs/heads/trunk&per_page=100&page=1")), "{asked}");
    write("answer", "no JSON");
    assert_eq!(said_by_a_look(at, &github.url()), "refuses: None, paused: true", "one look without an answer refuses nothing new");
}

/// What a look says in a process of its own, on the computer in this folder.
fn said_by_a_look(at: &Path, github: &str) -> String {
    let path = format!("{}:{}", at.join("bin").display(), std::env::var("PATH").expect("a PATH"));
    let done = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", "a_whole_look_reads_the_settings_and_the_record", "--nocapture"])
        .envs([(CHILD, "1"), ("PULSAR_GITHUB_API", github), ("PATH", &path), ("PULSAR_FETCH_RETRIES", ""), ("GIT_CONFIG_NOSYSTEM", "1")])
        .envs([("HOME", at.to_path_buf()), ("PULSAR_HOME", at.join("state")), ("PULSAR_CONFIG", at.join("config"))])
        .env("GIT_CONFIG_GLOBAL", at.join("gitconfig"))
        .output()
        .expect("the look starts");
    let said = String::from_utf8_lossy(&done.stdout).into_owned();
    let line = said.lines().find(|line| line.starts_with("refuses: "));
    line.unwrap_or_else(|| panic!("no look: {said}{}", String::from_utf8_lossy(&done.stderr))).to_string()
}
