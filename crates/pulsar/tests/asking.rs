//! The commands that ask the runner, typed by a person: none of them does anything.
use std::process::Command;

#[test]
fn outside_a_session_a_request_says_whose_it_is_and_does_nothing() {
    let folder = tempfile::tempdir().expect("a folder");
    let commands: [&[&str]; 5] = [
        &["push", "main"],
        &["pull", "--title", "x", "--body", "no-such-file"],
        &["verdict", "5", "--approve", "--text", "no-such-file"],
        &["merge", "5"],
        &["drop", "main"],
    ];
    for args in commands {
        let mut pulsar = Command::new(env!("CARGO_BIN_EXE_pulsar"));
        // An empty PATH: a start of git or gh would fail with another word.
        pulsar.args(args).env_clear().env("HOME", folder.path()).env("PATH", "").current_dir(folder.path());
        let done = pulsar.output().expect("the program starts");
        let said = String::from_utf8_lossy(&done.stderr);
        let wanted = format!("pulsar: `pulsar {}` is for an agent session. In your own session, use GitHub as you always do\n", args[0]);
        assert_eq!((done.status.code(), &*said), (Some(1), &*wanted));
        assert_eq!(std::fs::read_dir(folder.path()).expect("the folder").count(), 0, "{args:?}");
    }
}

#[test]
fn a_question_is_yes_or_no_or_a_choice_and_never_both() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut pulsar = Command::new(env!("CARGO_BIN_EXE_pulsar"));
    pulsar.args(["ask", "5", "--text", "May I?", "--yes-no", "It goes on.", "It stops.", "--choice", "Wait", "It waits."]);
    let done = pulsar.env_clear().env("HOME", folder.path()).env("PATH", "").current_dir(folder.path()).output().expect("it starts");
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.code() != Some(0) && said.contains("cannot be used with"), "{said}");
}
