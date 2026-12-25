//! Known differences: `pulsar doctor` of the Python program asks for `--plugin` to see a changed program. Without a word of
//! GitHub it lets some items pass, and leaves one out. It passes a file in the state repository that is not of pulsar (#46).
//!
//! A case fails on the day when Python does it too. Then it moves to `tests/setup.rs`.
use std::fs;

use contract::kept::stored;
use contract::world::write_program;
use contract::{program, world};
use serde_json::json;

/// One byte of the installed program is another one, and nobody names the plugin to compare it with.
#[test]
fn a_changed_program_is_found_without_the_plugin() {
    let world = world!();
    assert_eq!(world.pulsar(&["install"]).code, Some(0));
    let whole = world.pulsar(&["doctor", "."]);
    assert_eq!(whole.lines_with(&["pass  runner installed"]).len(), 1, "{whole:?}");

    let file = world.path("state/bin/pulsar").canonicalize().expect("the installed program");
    let mut bytes = fs::read(&file).expect("the installed program");
    *bytes.last_mut().expect("a program is not empty") ^= 1;
    write_program(&file, bytes);
    let changed = world.pulsar(&["doctor", "."]);
    let found = changed.lines_with(&["FAIL  runner installed", "somebody changed it"]).len();
    assert_eq!((changed.code, found), (Some(1), usize::from(program::that_does("doctor") != program::python())), "{changed:?}");
}

/// Nothing listens where GitHub was. What only GitHub can say is then no `pass`.
#[test]
fn a_github_that_gives_no_answer_is_never_a_pass() {
    const GITHUB_SAYS: [&str; 15] = [
        "the app ",
        "the owner's workflow knows",
        "a token for ",
        "a lock on ",
        "a workflow gets no login",
        "GitHub starts the workflow",
        "two computers never take one task",
        "main requires the status",
        "main takes ",
        "protection of main",
        "agents/pulsar/main takes ",
        "whose issues and answers",
        "who controls pulsar",
        "labels",
        "the milestone ",
    ];
    let mut world = world!();
    world.sync();
    let before = world.pulsar(&["doctor", "."]);
    let passed = |out: &str| -> Vec<String> {
        let lines = out.lines().filter_map(|line| line.strip_prefix("pass  "));
        lines.filter(|item| GITHUB_SAYS.iter().any(|start| item.starts_with(start))).map(str::to_string).collect()
    };
    assert!(passed(&before.out).len() >= 5, "GitHub answers, and few items pass: {before:?}");

    let nowhere = "http://127.0.0.1:9";
    world.write("github", nowhere);
    world.set("PULSAR_GITHUB_API", nowhere);
    let silent = world.pulsar(&["doctor", "."]);
    assert_eq!(silent.code, Some(1), "{silent:?}");
    if program::that_does("doctor") == program::python() {
        assert_eq!(passed(&silent.out).len(), 3, "the two lines on who is trusted, and the one on the owner's workflow: {silent:?}");
        return;
    }
    assert_eq!(passed(&silent.out), Vec::<String>::new(), "{silent:?}");
    assert!(silent.lines_with(&["FAIL", "not known"]).len() >= 5, "{silent:?}");
}

/// GitHub protects `main`, and does not say who can push. Then nobody knows whether one person alone can change it.
#[test]
fn an_unknown_number_of_people_is_told() {
    let world = world!();
    world.github.keep();
    world.github.kept(|kept| kept.protection.insert("main".into(), stored(&json!({"enforce_admins": true}))));
    let told = usize::from(program::that_does("doctor") != program::python());
    for (status, answer) in [(502, json!({"message": "Bad gateway"})), (200, json!({}))] {
        world.github.answer("GET /repos/acme/demo/collaborators", status, answer);
        let ran = world.pulsar(&["doctor", "."]);
        assert_eq!(ran.lines_with(&["no single person changes main"]).len(), told, "{status}: {ran:?}");
        assert_eq!(ran.lines_with(&["note  no single person changes main: "]).len(), told, "{status}: {ran:?}");
    }
}

/// Who has the page's token can put any file into the state repository. The person is told, and nothing stops.
#[test]
fn a_file_that_is_not_of_pulsar_is_noted() {
    let mut world = world!();
    let page = world.with_page();
    let item = "the state repository holds pulsar's files only";
    let commit = "commit refs/heads/main\ncommitter a <a@b> 0 +0000\ndata 0\n";
    let marked = "M 100644 inline README.md\ndata 18\n# State of pulsar\n\n";
    page.git(&["fast-import", "--quiet"], &format!("{commit}{marked}"));
    let found = |out: &str| out.lines().filter(|line| line.get(6..).is_some_and(|rest| rest.starts_with(item))).collect::<String>();
    let clean = page.world.pulsar(&["doctor", "."]);
    assert_eq!(found(&clean.out), format!("pass  {item}"), "{clean:?}");

    let added = "from refs/heads/main^0\nM 100644 inline notes.txt\ndata 2\nx\n\n";
    page.git(&["fast-import", "--quiet"], &format!("{commit}{added}"));
    let ran = page.world.pulsar(&["doctor", "."]);
    let told = if program::that_does("doctor") == program::python() {
        format!("pass  {item}")
    } else {
        format!("note  {item}: notes.txt is not of pulsar. It stays there, and stops nothing")
    };
    assert_eq!(found(&ran.out), told, "{ran:?}");
}
