//! Two reads that start fewer programs, and give the answers that they gave before.
use std::fs;
use std::path::Path;
use std::process::Command;

use base::Computer;
use base::consent::accepted_state;
use base::repository::{CONFIG, Clone};
use base::systemd::Systemd;

fn computer(at: &Path) -> Computer {
    let timer = Systemd { units: at.join("units"), live: false };
    Computer::at(at, at.join("state"), at.join("config"), timer, vec![])
}

fn git(folder: &Path, args: &[&str]) -> String {
    let ran = Command::new("git")
        .args(["-c", "user.name=acme", "-c", "user.email=acme@example.com", "-C"])
        .arg(folder)
        .args(args)
        .output()
        .expect("git starts");
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
    String::from_utf8_lossy(&ran.stdout).trim().to_string()
}

/// The default branch stands in one file of the clone. The folder here is no repository, so git could not answer.
#[test]
fn the_default_branch_is_read_from_its_file() {
    let folder = tempfile::tempdir().expect("a folder");
    let origin = folder.path().join("state/repos/demo/base/.git/refs/remotes/origin");
    fs::create_dir_all(&origin).expect("the folders of a clone");
    let computer = computer(folder.path());
    fs::write(origin.join("HEAD"), "ref: refs/remotes/origin/release/2\n").expect("the file");
    assert_eq!(Clone::as_fetched(&computer, "demo").map(|clone| clone.default).ok().as_deref(), Some("release/2"));
    // Anything else is for git to judge, and this folder gives it nothing to read.
    for other in ["", "ref: refs/heads/main\n", "ref: refs/remotes/origin/\n", "ref: refs/remotes/origin/a b\n", "0123\n"] {
        fs::write(origin.join("HEAD"), other).expect("the file");
        assert!(Clone::as_fetched(&computer, "demo").is_err(), "{other:?} was taken for a branch");
    }
}

/// One start of git answers both whether the accepted commit is here and what its settings are.
#[test]
fn the_settings_of_the_accepted_commit_stay_the_three_answers() {
    let folder = tempfile::tempdir().expect("a folder");
    let repository = folder.path().join("demo");
    fs::create_dir_all(repository.join(".skills/pulsar")).expect("a folder");
    git(folder.path(), &["init", "-q", "-b", "main", "demo"]);
    git(&repository, &["commit", "-q", "--allow-empty", "-m", "no settings"]);
    let without = git(&repository, &["rev-parse", "HEAD"]);
    fs::write(repository.join(CONFIG), "version = \"1\"\n").expect("settings");
    git(&repository, &["add", CONFIG]);
    git(&repository, &["commit", "-q", "-m", "settings"]);
    let with = git(&repository, &["rev-parse", "HEAD"]);
    let tree = git(&repository, &["rev-parse", "HEAD^{tree}"]);

    let computer = computer(folder.path());
    fs::create_dir_all(computer.state.join("setup")).expect("a folder");
    let clone = Clone { repo: "demo".into(), folder: repository, default: "main".into() };
    let accept = |commit: &str| {
        let kept = format!("{{\"commit\": \"{commit}\", \"settings\": {{}}}}");
        fs::write(computer.state.join("setup/demo.accepted.json"), kept).expect("what was accepted");
        accepted_state(&computer, &clone)
    };
    let (commit, settings) = accept(&with).expect("a commit that is here");
    assert_eq!((commit, settings.get("version").and_then(|version| version.as_str())), (with, Some("1")));
    assert!(accept(&without).expect("a commit without the file").1.is_empty());
    for gone in ["1111111111111111111111111111111111111111", &tree] {
        let fault = accept(gone).expect_err("no commit of this clone").to_string();
        assert!(fault.contains("is not on this computer"), "{fault}");
    }
}

/// A tag stands in for a branch of the same name, and a clone from before 0.3.17 can hold tags of GitHub's.
#[test]
fn a_tag_of_an_old_clone_goes_before_the_next_fetch() {
    let folder = tempfile::tempdir().expect("a folder");
    let origin = folder.path().join("origin");
    fs::create_dir(&origin).expect("a folder");
    git(&origin, &["init", "-q", "-b", "main"]);
    git(&origin, &["commit", "-q", "--allow-empty", "-m", "start"]);
    let computer = computer(folder.path());
    let url = origin.display().to_string();
    let clone = Clone::open(&computer, "demo", &url).expect("a clone");
    let held = folder.path().join("state/repos/demo/base");
    git(&held, &["tag", "main"]);
    git(&held, &["tag", "v1"]);
    drop(clone);
    Clone::open(&computer, "demo", &url).expect("the same clone");
    assert_eq!(git(&held, &["tag", "--list"]), "");
}
