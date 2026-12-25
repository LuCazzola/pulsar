//! What a repository, a setting of this computer and the PATH of a shell may not do, each with a use beside it that passes.
//!
//! Programs and variables come from a process, so some looks are this test program once more, with the variable `CHILD`.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use base::repository::Clone;
use base::routines::{self, Routine};
use base::set::{self, Change, CodingAgents};
use base::systemd::Systemd;
use base::{Computer, Result, consent, github, local, sync};
use serde_json::{Value, json};

const CONFIG: &str = ".skills/pulsar/config.toml";

fn computer(at: &Path) -> Computer {
    let timer = Systemd { units: at.join("units"), live: false };
    Computer::at(&at.join("home"), at.join("state"), at.join("config"), timer, Vec::new())
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    fs::write(path, text).expect("a file");
}

fn program(path: &Path, script: &str) {
    write(path, &format!("#!/bin/sh\n{script}\n"));
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("it can start");
}

fn git(folder: &Path, args: &[&str]) -> String {
    let ran = Command::new("git")
        .args(["-c", "user.name=x", "-c", "user.email=x@example.com", "-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(folder)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git starts");
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
    String::from_utf8_lossy(&ran.stdout).trim().to_string()
}

/// Run the test `name` again with these variables, and without those of a session.
fn again(name: &str, at: &Path, variables: &[(&str, String)]) {
    let mut child = Command::new(std::env::current_exe().expect("this program"));
    child.args([name, "--exact", "--nocapture"]).env("CHILD", at).env_remove("PULSAR_CAN").env_remove("XDG_RUNTIME_DIR");
    child.envs(variables.iter().map(|(name, value)| (*name, value.as_str())));
    let done = child.output().expect("it starts");
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&done.stderr));
}

fn child() -> Option<PathBuf> {
    std::env::var_os("CHILD").map(PathBuf::from)
}

/// A repository whose default branch is `main`, and its commits.
fn repository(at: &Path) -> Clone {
    let folder = at.join("work");
    fs::create_dir_all(&folder).expect("a folder");
    git(&folder, &["init", "-q"]);
    Clone { repo: "demo".into(), folder, default: "main".into() }
}

fn commit(clone: &Clone, config: &str) -> String {
    write(&clone.folder.join(CONFIG), config);
    git(&clone.folder, &["add", CONFIG]);
    git(&clone.folder, &["commit", "-q", "--allow-empty", "-m", "x"]);
    git(&clone.folder, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(&clone.folder, &["rev-parse", "HEAD"])
}

#[test]
fn an_answer_that_names_nobody_is_not_the_person() {
    let Some(at) = child() else {
        let folder = tempfile::tempdir().expect("a folder");
        program(
            &folder.path().join("bin/gh"),
            r#"case "$*" in *activity*) printf 'HTTP/2.0 200 OK\r\n\r\n'; cat "$CHILD/record" ;; *) cat "$CHILD/user" ;; esac"#,
        );
        let path = format!("{}:{}", folder.path().join("bin").display(), std::env::var("PATH").expect("a PATH"));
        return again("an_answer_that_names_nobody_is_not_the_person", folder.path(), &[("PATH", path)]);
    };
    let computer = computer(&at);
    let clone = repository(&at);
    let old = commit(&clone, "[merge]\nby = \"owner\"\n");
    consent::Shown::of(&computer, &clone).expect("shown").accept(&computer, &clone).expect("accepted");
    let new = commit(&clone, "[merge]\nby = \"agents\"\n");
    let me = json!({"id": 5, "login": "me"});
    for (user, actor, passes) in [
        (json!({}), me.clone(), false),
        (json!({"id": 0}), json!({"id": 0}), false),
        (me.clone(), Value::Null, false),
        (me.clone(), json!({"login": "me"}), false),
        (me.clone(), me.clone(), true),
    ] {
        write(&at.join("user"), &user.to_string());
        write(&at.join("record"), &json!([{"before": old, "after": new, "actor": actor}]).to_string());
        let said = consent::check(&computer, &clone);
        assert_eq!(said.is_ok(), passes, "{user} {actor}: {said:?}");
    }
}

#[test]
fn a_repository_that_never_lived_here_takes_nothing_by_itself() {
    let folder = tempfile::tempdir().expect("a folder");
    let computer = computer(folder.path());
    let clone = repository(folder.path());
    commit(&clone, "[merge]\nby = \"agents\"\n");
    let why = consent::check(&computer, &clone).expect_err("nothing was accepted").to_string();
    assert!(why.contains("not accepted on this computer yet"), "{why}");
    assert!(consent::kept(&computer, "demo").expect("read").is_none());
    write(&computer.state.join("setup/demo.json"), r#"{"ready": true}"#);
    consent::check(&computer, &clone).expect("an install from before takes them once");
    assert!(consent::kept(&computer, "demo").expect("read").is_some());
}

#[test]
fn the_accepted_merge_rules_hold_after_the_default_branch_loosens_them() {
    let folder = tempfile::tempdir().expect("a folder");
    let computer = computer(folder.path());
    let clone = repository(folder.path());
    commit(&clone, "[merge]\nby = \"owner\"\n");
    consent::Shown::of(&computer, &clone).expect("shown").accept(&computer, &clone).expect("accepted");
    let rule = || consent::accepted_config(&computer, &clone).expect("read")["merge"]["by"].clone();
    commit(&clone, "[merge]\nby = \"agents\"\n");
    assert_eq!(rule(), "owner");
    consent::Shown::of(&computer, &clone).expect("shown").accept(&computer, &clone).expect("a yes");
    assert_eq!(rule(), "agents");
}

#[test]
fn a_setting_of_this_computer_sets_no_rule_of_the_repository() {
    let folder = tempfile::tempdir().expect("a folder");
    let computer = computer(folder.path());
    let read = |text: &str| {
        write(&local::path(&computer, "demo"), text);
        local::read(&computer, "demo")
    };
    for key in ["target", "review", "trust", "sandbox", "protect"] {
        for text in [
            format!("[{key}]\nx = 1\n"),
            format!("[agents.ann]\n{key} = \"x\"\n"),
            format!("[constellations.squad]\n{key} = \"x\"\n"),
            format!("[constellations.squad.agents.ann]\n{key} = \"x\"\n"),
        ] {
            let why = read(&text).expect_err(&text).to_string();
            assert!(why.contains(key), "{text}: {why}");
        }
    }
    let good = read("[agents.ann]\nmethod = \"lion\"\n[constellations.squad]\nschedule = \"daily\"\n").expect("these can be set");
    let methods = ["lion".to_string()];
    local::check_method(&good.agents["ann"], &methods).expect("it is one");
    let unknown = read("[agents.ann]\nmethod = \"tiger\"\n").expect("a name");
    assert!(local::check_method(&unknown.agents["ann"], &methods).is_err());
    computer.timer.check("Mon..Fri 01:00").expect("a schedule");
    assert!(computer.timer.check("some day").is_err());
}

struct Ready;

impl CodingAgents for Ready {
    fn is_ready(&self, _: &str, _: &str) -> Result<()> {
        Ok(())
    }

    fn models(&self, _: &str, _: &str) -> Result<Vec<String>> {
        Ok(vec!["opus".into()])
    }
}

#[test]
fn the_command_sets_no_rule_of_the_repository() {
    let Some(at) = child() else {
        let folder = tempfile::tempdir().expect("a folder");
        return again("the_command_sets_no_rule_of_the_repository", folder.path(), &[]);
    };
    let computer = computer(&at);
    let routine = json!({"id": "demo-ann", "repo": "demo", "agent": "ann", "url": "x"});
    write(&routines::path_of(&computer, "demo-ann"), &routine.to_string());
    let run = |setting: &str| {
        let change = Change { repo: "demo", setting, value: Some("x"), unset: false };
        set::set(&computer, &change, &Ready).expect_err(setting).to_string()
    };
    for key in ["target", "review", "trust", "sandbox", "protect"] {
        let why = run(&format!("ann.{key}"));
        assert!(why.contains("cannot be set on one machine"), "{key}: {why}");
    }
    // A key that can be set gets further: it fails only where this folder has no repository to sync.
    let why = run("ann.model");
    assert!(!why.contains("cannot be set on one machine"), "{why}");
}

#[test]
fn the_repository_does_not_open_the_setup_gate_and_a_routine_that_was_off_stays_off() {
    let folder = tempfile::tempdir().expect("a folder");
    let computer = computer(folder.path());
    let clone = repository(folder.path());
    commit(&clone, "[sandbox]\nverified = \"2026-12-01\"\n");
    git(folder.path(), &["clone", "-q", "--bare", "work", "origin.git"]);
    let url = folder.path().join("origin.git").display().to_string();
    let why = sync::repository(&computer, "demo", &url).expect_err("no setup here").to_string();
    assert!(why.contains("setup is not finished on this computer"), "{why}");
    assert!(routines::of(&computer, "demo").is_empty());

    write(&computer.state.join("setup/demo.json"), r#"{"ready": true}"#);
    sync::repository(&computer, "demo", &url).expect("the setup is finished");
    let enabled = |id: &str| routines::load(&computer, id).expect("a routine").enabled();
    assert!(enabled("demo-builder") && enabled("demo-planner"));
    let Routine(mut off) = routines::load(&computer, "demo-builder").expect("a routine");
    off.insert("enabled".into(), false.into());
    write(&routines::path_of(&computer, "demo-builder"), &Value::Object(off).to_string());
    sync::repository(&computer, "demo", &url).expect("again");
    assert!(!enabled("demo-builder") && enabled("demo-planner"));

    // A schedule that systemd does not know stops the sync.
    write(&local::path(&computer, "demo"), "[constellations.dev-squad]\nschedule = \"some day\"\n");
    let why = sync::repository(&computer, "demo", &url).expect_err("no time").to_string();
    assert!(why.contains("not a systemd calendar expression"), "{why}");
}

#[test]
fn a_timer_keeps_only_folders_named_from_the_top_that_not_everybody_writes() {
    let name = "a_timer_keeps_only_folders_named_from_the_top_that_not_everybody_writes";
    let Some(at) = child() else {
        // Not under /tmp: folders there go for another reason.
        let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("a folder");
        let at = folder.path().canonicalize().expect("it is there");
        for (name, mode) in [("good", 0o755), ("open", 0o777)] {
            fs::create_dir(at.join(name)).expect("a folder");
            fs::set_permissions(at.join(name), fs::Permissions::from_mode(mode)).expect("its mode");
        }
        let path = format!("relative:.:{0}/open:{0}/good", at.display());
        return again(name, &at, &[("PATH", path), ("TMPDIR", at.join("temp").display().to_string())]);
    };
    let computer = computer(&at);
    let wanted = format!("{}:{}", computer.state.join("bin").display(), at.join("good").display());
    assert_eq!(routines::unit_path(&computer), wanted);
}

/// GitHub's answer about a list that lies under a key, such as `check_runs`. Without the key nothing is known.
#[test]
fn an_answer_without_its_list_is_no_empty_list() {
    let name = "an_answer_without_its_list_is_no_empty_list";
    let Some(at) = child() else {
        let folder = tempfile::tempdir().expect("a folder");
        program(&folder.path().join("bin/gh"), r#"cat "$CHILD/answer""#);
        let path = format!("{}:{}", folder.path().join("bin").display(), std::env::var("PATH").expect("a PATH"));
        return again(name, folder.path(), &[("PATH", path)]);
    };
    for answer in [json!({}), json!([]), Value::Null, json!({"message": "odd"}), json!({"check_runs": null})] {
        write(&at.join("answer"), &answer.to_string());
        let said = github::all_under(&at, "x", "check_runs");
        assert!(said.is_err(), "{answer}: {said:?}");
    }
    write(&at.join("answer"), r#"{"check_runs": []}"#);
    assert_eq!(github::all_under(&at, "x", "check_runs").expect("a list"), Vec::<Value>::new());
}
