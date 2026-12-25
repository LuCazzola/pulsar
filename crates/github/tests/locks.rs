//! Whom a broken file of accepted settings trusts, and which workflows stop a start.
//!
//! `gh` comes from the PATH of a process, so a look is this test program once more, with the variable `CHILD`.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use base::Computer;
use base::repository::Clone;
use base::systemd::Systemd;
use github::gh::Gh;
use github::rights::no_workflow_writes;
use github::trust::Policy;
use guard::trust::Account;
use serde_json::{Value, json};

/// The answers of `gh`, by the path that was asked.
const GH: &str = r#"#!/bin/sh
for path; do :; done
case "$path" in
    user) echo '{"login": "own", "id": 1, "type": "User"}' ;;
    */workflow) cat "$CHILD/workflow" ;;
    */protection) cat "$CHILD/protection" ;;
    *) echo '{"owner": {"login": "own", "id": 1, "type": "User"}}' ;;
esac"#;

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    fs::write(path, text).expect("a file");
}

fn child(name: &str) -> Option<PathBuf> {
    if let Some(at) = std::env::var_os("CHILD") {
        return Some(at.into());
    }
    let folder = tempfile::tempdir().expect("a folder");
    let gh = folder.path().join("bin/gh");
    write(&gh, GH);
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).expect("it can start");
    let path = format!("{}:{}", folder.path().join("bin").display(), std::env::var("PATH").expect("a PATH"));
    let mut again = Command::new(std::env::current_exe().expect("this program"));
    let done = again.args([name, "--exact", "--nocapture"]).env("CHILD", folder.path()).env("PATH", path).output().expect("it starts");
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&done.stderr));
    None
}

fn git(folder: &Path, args: &[&str]) -> String {
    let ran = Command::new("git")
        .args(["-c", "user.name=x", "-c", "user.email=x@example.com"])
        .args(args)
        .current_dir(folder)
        .output()
        .expect("git starts");
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
    String::from_utf8_lossy(&ran.stdout).trim().to_string()
}

#[test]
fn a_broken_file_of_accepted_settings_trusts_nobody_of_the_lists() {
    let Some(at) = child("a_broken_file_of_accepted_settings_trusts_nobody_of_the_lists") else { return };
    let folder = at.join("work");
    write(&folder.join(".skills/pulsar/config.toml"), "[trust]\npeople = [\"ann\"]\ncontrol = [\"cay\"]\n");
    git(&folder, &["init", "-q"]);
    git(&folder, &["add", ".skills"]);
    git(&folder, &["commit", "-q", "-m", "x"]);
    let commit = git(&folder, &["rev-parse", "HEAD"]);
    let timer = Systemd { units: at.join("units"), live: false };
    let computer = Computer::at(&at.join("home"), at.join("state"), at.join("config"), timer, Vec::new());
    let clone = Clone { repo: "demo".into(), folder: folder.clone(), default: "main".into() };
    let user = |login: &str| Account { login: login.into(), id: Some(9), kind: "User".into() };
    let good = json!({"commit": commit, "settings": {}}).to_string();
    for (file, trusted) in [(good.as_str(), true), ("{", false), (r#"{"commit": 1}"#, false)] {
        write(&computer.state.join("setup/demo.accepted.json"), file);
        let policy = Policy::accepted(&computer, &Gh::at(&folder), &clone).expect("a policy");
        assert_eq!(policy.trusts(Some(&user("ann"))), trusted, "{file}");
        assert_eq!(policy.may_control(&user("cay")), trusted, "{file}");
        assert!(!policy.trusts(Some(&user("eve"))), "{file}");
    }
}

#[test]
fn a_workflow_that_may_write_stops_a_start_without_an_approval_by_a_person() {
    let Some(at) = child("a_workflow_that_may_write_stops_a_start_without_an_approval_by_a_person") else { return };
    let clone = Clone { repo: "demo".into(), folder: at.clone(), default: "main".into() };
    let given = |may: &str, approves: Value| json!({"default_workflow_permissions": may, "can_approve_pull_request_reviews": approves});
    let count = |count: u64| json!({"required_pull_request_reviews": {"required_approving_review_count": count}});
    for (workflow, protection, passes) in [
        (given("read", true.into()), Value::Null, true),
        (given("write", false.into()), count(1), true),
        (given("write", false.into()), count(0), false),
        (given("write", false.into()), Value::Null, false),
        (given("write", true.into()), count(1), false),
        (given("write", Value::Null), count(1), false),
    ] {
        write(&at.join("workflow"), &workflow.to_string());
        write(&at.join("protection"), &protection.to_string());
        let said = no_workflow_writes(&clone, "https://github.com/acme/demo");
        assert_eq!(said.is_ok(), passes, "{workflow} {protection}: {said:?}");
    }
}
