//! `pulsar app` in an agent's session.
use std::process::Command;

#[test]
fn an_agents_session_makes_no_app_and_takes_no_key() {
    let folder = tempfile::tempdir().expect("a folder");
    for args in [&["app", "demo"][..], &["app", "demo", "--key", "key.pem"]] {
        let mut pulsar = Command::new(env!("CARGO_BIN_EXE_pulsar"));
        // An empty PATH: a start of git, gh or a browser would fail with another word.
        pulsar.args(args).env_clear().env("HOME", folder.path()).env("PATH", "").env("PULSAR_CAN", "code").env("DISPLAY", ":0");
        let done = pulsar.current_dir(folder.path()).output().expect("the program starts");
        let said = String::from_utf8_lossy(&done.stderr);
        assert_eq!(done.status.code(), Some(1), "{said}");
        assert!(said.contains("no agent's session makes the app or takes a key"), "{said}");
        assert_eq!(std::fs::read_dir(folder.path()).expect("the folder").count(), 0, "{args:?}");
    }
}
