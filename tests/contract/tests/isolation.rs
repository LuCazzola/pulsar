//! The suite touches nothing of the person who runs it: no home folder, no login, no setting. And a case reads nothing that
//! a stand-in has written only in part.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use contract::world;
use serde_json::json;

/// It stands in every file and every variable of the person around the suite.
const MARK: &str = "belongs-to-the-person";
const INNER: &str = "CONTRACT_INNER";

/// The case starts itself again with a filled home folder and login variables around it. The inner one runs a session
/// and looks for the mark in all that came out. The outer one looks whether the home folder is as it was.
#[test]
fn nothing_of_the_person_reaches_the_program() {
    if std::env::var_os(INNER).is_some() {
        return inner();
    }
    let person = tempfile::tempdir().expect("a folder");
    let home = person.path().join("home");
    for (name, text) in [
        (".gitconfig", format!("[user]\n\tname = {MARK}\n\temail = {MARK}@example.com\n[core]\n\thooksPath = /{MARK}\n")),
        (".claude/.credentials.json", format!("{{\"token\": \"{MARK}\"}}")),
        (".claude/settings.json", format!("{{\"apiKeyHelper\": \"{MARK}\"}}")),
        (".ssh/id_ed25519", MARK.to_string()),
        (".config/git/config", format!("[user]\n\tname = {MARK}\n")),
        (".config/pulsar/demo/agents/reporter.md", format!("---\nname: reporter\n---\n{MARK}\n")),
        (".config/systemd/user/pulsar-demo-morning.timer", MARK.to_string()),
        (".local/share/pulsar/paused/demo", MARK.to_string()),
        ("state/routines/other.json", format!("{{\"id\": \"other\", \"repo\": \"{MARK}\"}}")),
    ] {
        let path = home.join(name);
        std::fs::create_dir_all(path.parent().expect("a folder above it")).expect("a folder of the person");
        std::fs::write(path, text).expect("a file of the person");
    }
    let before = everything_in(&home);

    let mut again = Command::new(std::env::current_exe().expect("this test"));
    again.args(["--exact", "isolation::nothing_of_the_person_reaches_the_program", "--nocapture"]).env(INNER, "1").env("HOME", &home);
    for (name, folder) in [
        ("XDG_CONFIG_HOME", ".config"),
        ("XDG_DATA_HOME", ".local/share"),
        ("XDG_RUNTIME_DIR", "run"),
        ("CLAUDE_CONFIG_DIR", ".claude"),
        ("GH_CONFIG_DIR", ".config/gh"),
        ("PULSAR_HOME", "state"),
        ("PULSAR_CONFIG", ".config/pulsar"),
        ("PULSAR_UNIT_DIR", ".config/systemd/user"),
        ("PULSAR_SESSION", "state/session.json"),
        ("SSH_AUTH_SOCK", "agent.sock"),
    ] {
        again.env(name, home.join(folder));
    }
    for name in [
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "GIT_SSH_COMMAND",
        "GIT_AUTHOR_NAME",
        "HTTPS_PROXY",
        "PULSAR_AGENT",
    ] {
        again.env(name, MARK);
    }
    again.env("GIT_CONFIG_PARAMETERS", format!("'user.name={MARK}'"));
    let done = again.output().expect("the test starts again");
    let said = format!("{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(done.status.success() && said.contains("1 passed"), "{said}"); // a name that no case has passes too, with 0 cases
    assert_eq!(everything_in(&home), before, "the home folder of the person changed");
}

fn inner() {
    let home = std::env::var("HOME").expect("the home folder that the outer case made");
    let world = world!().with_reporter();
    let synced = world.pulsar(&["sync"]);
    let ran = world.pulsar(&["run", "demo-reporter"]);
    let sessions = world.sessions();
    assert_eq!((synced.code, ran.code, sessions.len()), (Some(0), Some(0), 1), "{synced:?} {ran:?}");
    let mut told = vec![synced.out, synced.err, ran.out, ran.err, sessions[0].to_string(), format!("{:?}", world.github.requests())];
    told.extend(everything_in(&world.path("")).into_values().map(|bytes| String::from_utf8_lossy(&bytes).into_owned()));
    for sign in [MARK, home.as_str()] {
        let found = told.iter().find(|text| text.contains(sign));
        assert!(found.is_none(), "`{sign}` reached the case: {found:?}");
    }
    // What the session has instead is its own.
    assert_eq!(sessions[0]["env"]["HOME"], world.path("home").display().to_string());
}

/// Each file under a folder with its bytes. No link is followed.
fn everything_in(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let (path, kind) = (entry.path(), entry.file_type().expect("the kind of a file"));
        if kind.is_dir() {
            found.extend(everything_in(&path));
        } else if kind.is_file() {
            found.insert(path.clone(), std::fs::read(&path).expect("a file of this user"));
        }
    }
    found
}

/// A case looks at a session while it still works. It finds what the coding agent noted before or after a call, and never a
/// file that is half written.
#[test]
fn a_session_can_be_looked_at_while_it_works() {
    let world = world!();
    let call = json!({"tool": "Read", "input": {"file_path": "/dev/null"}, "inside": true});
    // The first call waits until the case has looked, so a slow computer cannot end the session before that.
    let looked = world.path("looked");
    let wait = format!("for _ in $(seq 3000); do [ -e '{}' ] && break; sleep 0.02; done", looked.display());
    let mut calls = vec![call; 400];
    calls.insert(0, json!({"tool": "Bash", "input": {"command": wait}, "inside": true}));
    world.plays("reporter", json!([{ "calls": calls }]));
    let mut session = world.command(&world.path("bin/claude"));
    let mut session = session.args(["-p", "work"]).env("PULSAR_AGENT", "reporter").stdout(Stdio::null()).spawn().expect("it starts");
    let mut looks = 0;
    while session.try_wait().expect("it can be waited for").is_none() {
        looks += world.sessions().len();
        if looks > 9 {
            std::fs::write(&looked, "").expect("the sign that it was looked at");
        }
    }
    assert!(looks > 9, "it ended before anybody looked: {looks}");
    let seen = world.sessions();
    assert_eq!((seen.len(), seen[0]["calls"].as_array().map(Vec::len)), (1, Some(401)));
}
