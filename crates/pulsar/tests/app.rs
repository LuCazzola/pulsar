//! What `pulsar app` refuses, and whom it tells the address of its page.
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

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

/// A computer with a repository of acme/demo and no app. Its `gh` fails, and its browser writes down the address that it gets.
struct Here(tempfile::TempDir);

impl Here {
    fn new() -> Here {
        let here = Here(tempfile::tempdir().expect("a folder"));
        for name in ["home", "bin"] {
            fs::create_dir(here.path(name)).expect("a folder");
        }
        here.program("gh", "exit 1");
        here.git(&["init", "-q", "-b", "main", "work"]);
        here.git(&["-C", "work", "remote", "add", "origin", "https://github.com/acme/demo.git"]);
        here
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().canonicalize().expect("the folder").join(name)
    }

    /// `cp` writes it: a program that another test starts at this moment would hold a file of ours open.
    fn program(&self, name: &str, script: &str) {
        let (text, path) = (self.path("text"), self.path("bin").join(name));
        fs::write(&text, format!("#!/bin/sh\n{script}\n")).expect("a file");
        fs::set_permissions(&text, fs::Permissions::from_mode(0o755)).expect("a program can start");
        assert!(Command::new("cp").arg(&text).arg(path).status().expect("cp starts").success());
    }

    fn git(&self, args: &[&str]) {
        let mut git = Command::new("git");
        git.args(["-c", "user.name=acme", "-c", "user.email=acme@example.com"]).args(args);
        let done = git.env("HOME", self.path("home")).current_dir(self.path("")).output().expect("git starts");
        assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
    }

    /// The cache clone, as a command before this one left it: so nothing is asked of github.com.
    fn cloned(&self) {
        self.git(&["init", "-q", "--bare", "-b", "main", "hub.git"]);
        self.git(&["clone", "-q", "hub.git", "seed"]);
        self.git(&["-C", "seed", "commit", "-q", "--allow-empty", "-m", "first"]);
        self.git(&["-C", "seed", "push", "-q", "origin", "HEAD:main"]);
        self.git(&["clone", "-q", "hub.git", "home/.local/share/pulsar/repos/demo/base"]);
    }

    /// The command for the app, with a screen and no terminal.
    fn app(&self) -> Command {
        let mut pulsar = Command::new(env!("CARGO_BIN_EXE_pulsar"));
        pulsar.args(["app", "demo"]).env_clear().env("HOME", self.path("home")).current_dir(self.path("work"));
        pulsar.env("PATH", format!("{}:/usr/bin:/bin", self.path("bin").display())).env("DISPLAY", ":0");
        pulsar.env("BROWSER", "browser").env("TOLD", self.path("told")).stdin(Stdio::null());
        pulsar
    }
}

fn said(done: &Output) -> String {
    String::from_utf8_lossy(&done.stdout).into_owned() + &String::from_utf8_lossy(&done.stderr)
}

#[test]
fn with_no_terminal_and_no_browser_the_app_gives_the_steps_and_keeps_nothing() {
    let here = Here::new();
    here.program("browser", "echo \"$1\" >\"$TOLD\"");
    for (what, name, value) in [
        ("no screen", "DISPLAY", ""),
        ("a connection", "SSH_CONNECTION", "10.0.0.1 1 10.0.0.2 22"),
        ("a terminal of ssh", "SSH_TTY", "/dev/pts/0"),
        ("an old ssh", "SSH_CLIENT", "10.0.0.1 1 22"),
    ] {
        let done = here.app().env(name, value).output().expect("the program starts");
        let said = said(&done);
        assert_eq!(done.status.code(), Some(1), "{what}: {said}");
        assert!(said.contains("in your own terminal on this computer") && said.contains("two buttons"), "{what}: {said}");
        assert!(!said.contains("127.0.0.1") && !said.contains("data:text"), "{what}: {said}");
        assert!(!here.path("told").exists(), "{what}: a browser was opened");
        assert_eq!(fs::read_dir(here.path("home")).expect("the home").count(), 0, "{what}: something was written");
    }
}

/// Whoever reads the address of the page can send the key of another app to it.
#[test]
fn the_secret_address_goes_to_the_browser_alone() {
    let here = Here::new();
    here.cloned();
    let kept = |here: &Here| ["home/.config/pulsar/demo.app.env", "home/.config/pulsar/demo.app.pem"].map(|file| here.path(file).exists());
    let address = |here: &Here| fs::read_to_string(here.path("told")).expect("the browser was told").trim().to_string();

    // A browser that does not open: the program gives up, and does not print the address in its place.
    here.program("browser", "echo \"$1\" >\"$TOLD\"; exit 1");
    let done = here.app().output().expect("the program starts");
    let words = said(&done);
    assert!(!done.status.success() && words.contains("no browser opened here"), "{words}");
    let secret = address(&here);
    assert!(secret.starts_with("http://127.0.0.1:"), "{secret}");
    assert!(!words.contains("127.0.0.1") && !words.contains("data:text"), "{words}");
    assert_eq!(kept(&here), [false, false]);

    // One that opens gets it, and the person reads which button to press.
    here.program("browser", "echo \"$1\" >\"$TOLD\"");
    let mut pulsar = here.app().stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("the program starts");
    let mut words = String::new();
    let mut lines = BufReader::new(pulsar.stdout.take().expect("its output"));
    while !words.contains("Press \"Create GitHub App\"") && lines.read_line(&mut words).expect("a line") > 0 {}
    pulsar.kill().expect("it waits for the person");
    pulsar.wait().expect("it ends");
    lines.read_to_string(&mut words).expect("the rest");
    assert!(words.contains("Your browser opens GitHub"), "{words}");
    assert!(address(&here).starts_with("http://127.0.0.1:") && !words.contains("127.0.0.1"), "{words}");
}
