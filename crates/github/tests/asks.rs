//! What is asked or changed on GitHub only with good ground: a question on an issue, the names that may control pulsar, a
//! milestone, and the checks of a commit. GitHub is a stand-in for `gh`, and nothing leaves this computer.
//!
//! Programs come from the PATH of a process, so a look is this test program once more, with the variable `CHILD`.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use base::repository::Clone;
use base::systemd::Systemd;
use base::{Computer, Table};
use github::ask::{Draft, Kind, ask};
use github::milestones::{set_due, set_ranks};
use github::reviews::{Checks, checks_of};
use github::{Gh, Policy, Session};
use guard::trust::Account;
use serde_json::{Value, json};

const CHILD: &str = "PULSAR_TEST_ASKS";

fn program(at: &Path, text: &str) {
    fs::create_dir_all(at.join("bin")).expect("a folder");
    fs::write(at.join("bin/gh"), text).expect("a file");
    fs::set_permissions(at.join("bin/gh"), fs::Permissions::from_mode(0o755)).expect("a program can start");
}

/// The stand-in of the collection tests, with these answers. Cargo builds it with the tests.
fn answers(at: &Path, answers: Value) {
    let tests = std::env::current_exe().expect("this program");
    let stand_in = tests.ancestors().map(|folder| folder.join("examples/gh-of-github")).find(|program| program.is_file());
    let stand_in = stand_in.expect("the stand-in: `cargo test` builds it, and `--test` alone does not");
    program(at, &format!("#!/bin/sh\nSTAND_IN_HOME='{}' exec '{}' \"$@\"\n", at.display(), stand_in.display()));
    fs::write(at.join("answers.json"), answers.to_string()).expect("a file");
}

/// Run the test `name` once more with `gh` on its PATH. None in the first run, the folder of the stand-in in the second.
fn inside(name: &str, make: impl FnOnce(&Path)) -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os(CHILD) {
        return Some(folder.into());
    }
    let folder = tempfile::tempdir().expect("a folder");
    make(folder.path());
    let path = format!("{}:{}", folder.path().join("bin").display(), std::env::var("PATH").expect("a PATH"));
    let done = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", name, "--nocapture"])
        .env(CHILD, folder.path())
        .env("PATH", path)
        .output()
        .expect("the look starts");
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&done.stderr));
    None
}

fn calls(at: &Path) -> String {
    fs::read_to_string(at.join("log")).unwrap_or_default()
}

fn owner() -> Value {
    json!({"login": "acme", "id": 1, "type": "User"})
}

fn computer(at: &Path) -> Computer {
    Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, Vec::new())
}

#[test]
fn nothing_is_asked_on_the_issue_of_a_stranger() {
    let Some(at) = inside("nothing_is_asked_on_the_issue_of_a_stranger", |at| {
        let mallory = json!({"login": "mallory", "id": 66, "type": "User"});
        answers(
            at,
            json!({"GET /repos/acme/demo": {"owner": owner()},
                           "GET /repos/acme/demo/issues/6": {"number": 6, "node_id": "I", "title": "x", "state": "open", "labels": [], "user": mallory}}),
        );
        fs::write(at.join("session.json"), "{}").expect("a note");
    }) else {
        return;
    };
    let gh = Gh::at(&at);
    let session = Session::of(at.join("session.json")).expect("a session");
    let options = [("Yes", "The task goes on."), ("No", "I write a parser.")].map(|(text, effect)| (text.into(), vec![effect.into()]));
    let context = "The export must read a new file type. The parser that is here cannot do it, and three tries with it failed.\n\n\
                   A package does it in one call. It has the same licence as this project. Until you answer, the task waits.";
    let draft =
        Draft { title: "May I add a package?".into(), kind: Kind::YesNo, options: options.into(), best: None, context: context.into() };
    let policy = || Policy::by_settings(&gh, &Table::new(), "", 0);
    let refused = ask(&gh, &session, policy, 6, draft).expect_err("a stranger's issue").to_string();
    assert!(refused.contains("not trusted"), "{refused}");
    assert!(!calls(&at).contains("\"POST\"") && !calls(&at).contains("\"PUT\""), "{}", calls(&at));
}

/// A name in `control` counts from the settings that this computer accepted, and not from those that came after.
#[test]
fn a_name_that_nobody_accepted_here_controls_nothing() {
    let Some(at) = inside("a_name_that_nobody_accepted_here_controls_nothing", |at| {
        answers(at, json!({"GET /repos/acme/demo": {"owner": owner()}, "GET user": owner()}));
    }) else {
        return;
    };
    let folder = at.join("clone");
    fs::create_dir_all(folder.join(".skills/pulsar")).expect("a folder");
    let git = |args: &[&str]| {
        let who = ["-c", "user.name=a", "-c", "user.email=a@example.com", "-c", "commit.gpgsign=false"];
        let done = Command::new("git").args(who).args(args).current_dir(&folder).output().expect("git starts");
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        String::from_utf8_lossy(&done.stdout).trim().to_string()
    };
    let commit = |text: &str| {
        fs::write(folder.join(".skills/pulsar/config.toml"), text).expect("a file");
        git(&["add", "-A"]);
        git(&["commit", "-qm", "x"]);
        git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        git(&["rev-parse", "HEAD"])
    };
    git(&["init", "-q"]);
    let computer = computer(&at);
    let accept = |sha: &str| {
        fs::create_dir_all(computer.state.join("setup")).expect("a folder");
        let kept = json!({"commit": sha, "settings": {}}).to_string();
        fs::write(computer.state.join("setup/demo.accepted.json"), kept).expect("a file");
    };
    let clone = Clone { repo: "demo".into(), folder: folder.clone(), default: "main".into() };
    let alice = Account { login: "alice".into(), id: Some(2), kind: "User".into() };
    let may = || Policy::accepted(&computer, &Gh::at(&at), &clone).expect("a policy").may_control(&alice);
    accept(&commit("[trust]\n"));
    let with_alice = commit("[trust]\ncontrol = [\"alice:2\"]\n");
    assert!(!may(), "nobody accepted the name yet");
    accept(&with_alice);
    assert!(may());
}

/// `Issueless` is pulsar's own, and a milestone that is gone is none: neither is written.
#[test]
fn a_milestone_of_pulsar_or_a_gone_one_is_not_edited() {
    let Some(at) = inside("a_milestone_of_pulsar_or_a_gone_one_is_not_edited", |at| {
        let one = |number: u64, title: &str| json!({"number": number, "id": number, "node_id": "M", "title": title, "state": "open", "description": "Text.", "open_issues": 0});
        answers(
            at,
            json!({"GET /repos/acme/demo/milestones": [one(1, "Issueless"), one(3, "Export")],
                           "GET /repos/acme/demo/milestones/1": one(1, "Issueless"),
                           "PATCH /repos/acme/demo/milestones/3": one(3, "Export")}),
        );
    }) else {
        return;
    };
    let (computer, gh) = (computer(&at), Gh::at(&at));
    set_ranks(&computer, &gh, &[vec![3], vec![1, 99]]).expect("ranked");
    let refused = set_due(&computer, &gh, 1, Some("2099-05-01".parse().expect("a day"))).expect_err("pulsar's own").to_string();
    assert!(refused.contains("never edited"), "{refused}");
    let log = calls(&at);
    assert_eq!(log.matches("\"PATCH\"").count(), 1, "{log}");
    assert!(log.contains("\"PATCH\",\"repos/acme/demo/milestones/3\""), "{log}");
}

/// The second page of the check runs counts too.
#[test]
fn a_check_that_failed_after_a_hundred_good_ones_is_a_failure() {
    let Some(at) = inside("a_check_that_failed_after_a_hundred_good_ones_is_a_failure", |at| {
        let good = json!({"status": "completed", "conclusion": "success"});
        let bad = json!({"status": "completed", "conclusion": "failure"});
        fs::write(at.join("one.json"), json!({"check_runs": vec![good; 100]}).to_string()).expect("a file");
        fs::write(at.join("two.json"), json!({"check_runs": [bad]}).to_string()).expect("a file");
        let at = at.display();
        program(
            Path::new(&at.to_string()),
            &format!(
                "#!/bin/sh\ncase \"$*\" in\n*check-runs*'&page=2'*) cat '{at}/two.json' ;;\n*check-runs*) cat '{at}/one.json' ;;\n\
                 *) echo '{{\"statuses\": []}}' ;;\nesac\n"
            ),
        );
    }) else {
        return;
    };
    assert_eq!(checks_of(&Gh::at(&at), "abc").expect("checks"), Checks::Failure);
}
