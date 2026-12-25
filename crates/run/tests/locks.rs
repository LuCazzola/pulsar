//! What the runner's own acts after a pass rest on: the agents' app, and the settings that this computer accepted.
//!
//! `gh`, and the address of GitHub, come from a process, so the look is this test program once more, with the variable `CHILD`.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use base::repository::Clone;
use base::systemd::Systemd;
use base::{Computer, Routine, consent};
use contract::GitHub;
use contract::github::{CLIENT_ID, key};
use serde_json::json;

const CONFIG: &str = ".skills/pulsar/config.toml";

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    fs::write(path, text).expect("a file");
}

fn git(folder: &Path, args: &[&str]) {
    let who = ["-c", "user.name=x", "-c", "user.email=x@example.com"];
    let ran = Command::new("git").args(who).args(args).current_dir(folder).output().expect("git starts");
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
}

fn commit(folder: &Path, config: &str) {
    write(&folder.join(CONFIG), config);
    git(folder, &["add", CONFIG]);
    git(folder, &["commit", "-q", "-m", "x"]);
    git(folder, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
}

#[test]
fn without_the_app_nothing_merges_and_the_accepted_settings_hold() {
    let name = "without_the_app_nothing_merges_and_the_accepted_settings_hold";
    let Some(at) = std::env::var_os("CHILD").map(PathBuf::from) else {
        let folder = tempfile::tempdir().expect("a folder");
        let gh = folder.path().join("bin/gh");
        write(&gh, "#!/bin/sh\necho '{\"id\": 1}'");
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).expect("it can start");
        let path = format!("{}:{}", folder.path().join("bin").display(), std::env::var("PATH").expect("a PATH"));
        let github = GitHub::start();
        // The fake GitHub knows the key of its own process alone. The child takes it from here when its first pass is over.
        write(&folder.path().join("key.pem"), &key().0);
        let mut again = Command::new(std::env::current_exe().expect("this program"));
        again.args([name, "--exact", "--nocapture"]).env("CHILD", folder.path()).env("PATH", path);
        let done = again.env("PULSAR_GITHUB_API", github.url()).output().expect("it starts");
        let said = String::from_utf8_lossy(&done.stdout);
        assert!(done.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&done.stderr));
        return;
    };
    let timer = Systemd { units: at.join("units"), live: false };
    let computer = Computer::at(&at.join("home"), at.join("state"), at.join("config"), timer, Vec::new());
    let folder = at.join("work");
    fs::create_dir_all(&folder).expect("a folder");
    git(&folder, &["init", "-q"]);
    commit(&folder, "[protect]\npaths = [\"rules/\"]\n");
    let clone = Clone { repo: "demo".into(), folder: folder.clone(), default: "main".into() };
    consent::Shown::of(&computer, &clone).expect("shown").accept(&computer, &clone).expect("accepted");
    // What the default branch says now would stop the pass, if the pass read it.
    commit(&folder, "[protect]\npaths = 7\n");
    let routine = json!({"id": "demo-squad", "repo": "demo", "constellation": "squad", "url": "https://github.com/acme/demo"});
    let routine = Routine(routine.as_object().expect("a table").clone());
    let pass = || {
        let (_, passed) = desk::watch::look_after(&computer, "demo", "no GitHub");
        run::after::a_pass(&computer, &clone, &routine, passed.expect("no alarm"))
    };
    let lines = pass();
    let stopped = "approved work and ended branches were not looked at: the agents' GitHub App";
    assert!(lines.len() == 1 && lines[0].starts_with(stopped), "{lines:?}");
    write(&computer.config.join("demo.app.env"), &format!("CLIENT_ID={CLIENT_ID}\n"));
    fs::copy(at.join("key.pem"), computer.config.join("demo.app.pem")).expect("the key");
    let lines = pass();
    assert!(!lines.iter().any(|line| line.contains("were not looked at: the agents' GitHub App") || line.contains("list")), "{lines:?}");
    eprintln!("with the app: {lines:?}");
}
