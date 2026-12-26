//! A fetch of the desk on a bad line. A shell script stands in the place of git, counts the calls to GitHub and fails as
//! the test says.
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

use base::programs::{answer_to, find};
use base::systemd::Systemd;
use base::{Computer, files};
use contract::GitHub;
use contract::github::{CLIENT_ID, key};
use desk::Hands;
use desk::hands::{Environment, Tray};
use github::api::Api;

const URL: &str = "https://github.com/acme/demo.git";
const LOCKS: &str = "+refs/pulsar/locks/*:refs/pulsar/locks/*";

struct World {
    folder: tempfile::TempDir,
    github: GitHub,
}

impl World {
    /// `fails` is a piece of shell that runs before each fetch and push. `$n` in it is the number of the call, from 1.
    fn new(fails: &str) -> World {
        let world = World { folder: tempfile::tempdir().expect("a folder"), github: GitHub::start() };
        let mut init = Command::new("git");
        init.args(["init", "-q", "--bare"]).arg(world.path("github.git"));
        assert!(answer_to(init, "", Some(60)).ok);
        let gitconfig = format!("[url \"{}\"]\n\tinsteadOf = {URL}\n", world.path("github.git").display());
        files::write_whole(&world.path("gitconfig"), &gitconfig).expect("a file");
        for (file, text) in [("demo.app.env", format!("CLIENT_ID={CLIENT_ID}\n")), ("demo.app.pem", key().0.clone())] {
            files::write_whole(&world.path("config").join(file), &text).expect("a file");
        }
        let path = std::env::var_os("PATH").expect("a PATH");
        let real = find("git", &path).expect("git is here");
        let script = format!(
            "#!/bin/sh\ncase \" $* \" in *' fetch '*|*' push '*)\n  echo call >> {calls}\n  n=$(wc -l < {calls})\n  {fails};;\nesac\n\
             exec {real} \"$@\"\n",
            calls = world.path("calls").display(),
            real = real.display()
        );
        fs::create_dir(world.path("bin")).expect("a folder");
        contract::world::write_program(&world.path("bin/git"), script);
        fs::set_permissions(world.path("bin/git"), Permissions::from_mode(0o755)).expect("a program can start");
        world
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn calls(&self) -> usize {
        fs::read_to_string(self.path("calls")).map_or(0, |text| text.lines().count())
    }

    /// Do this with a tray of a computer that waits no time between two tries.
    fn act<T>(&self, what: impl FnOnce(&Tray) -> T) -> T {
        let timer = Systemd { units: self.path("units"), live: false };
        let computer = Computer::at(&self.path("home"), self.path("state"), self.path("config"), timer, vec![0, 0, 0]);
        let path = std::env::var("PATH").expect("a PATH");
        let env = [
            ("PATH", format!("{}:{path}", self.path("bin").display())),
            ("HOME", self.path("home").display().to_string()),
            ("GIT_CONFIG_GLOBAL", self.path("gitconfig").display().to_string()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
        ];
        let env = Environment::of(env.into_iter().map(|(name, value)| (name.into(), value.into())));
        let hands = Hands::with(&computer, "demo", URL, Api::at(&self.github.url()), env).expect("a token");
        what(&hands.tray().expect("a folder"))
    }

    /// What a fetch of the locks says, "" when it works.
    fn fetch(&self) -> String {
        self.act(|tray| tray.fetch(LOCKS).err().map(|fault| fault.to_string()).unwrap_or_default())
    }
}

fn says(error: &str) -> String {
    format!("echo 'fatal: {error}' >&2; exit 128")
}

#[test]
fn a_fetch_that_failed_once_is_made_again() {
    let world = World::new(&format!("[ $n = 1 ] && {{ {}; }}", says("the remote end hung up unexpectedly")));
    assert_eq!(world.fetch(), "");
    assert_eq!(world.calls(), 2);
}

#[test]
fn with_no_connection_the_fetch_ends_after_three_tries_and_says_so() {
    let world = World::new(&says("unable to access: Could not resolve host: github.com"));
    let said = world.fetch();
    assert!(said.starts_with("git fetch failed: ") && said.contains("Could not resolve host"), "{said}");
    assert_eq!(world.calls(), 3);
}

#[test]
fn a_refusal_gets_no_second_try() {
    for refusal in ["repository not found", "Authentication failed for the app"] {
        let world = World::new(&says(refusal));
        assert!(world.fetch().contains(refusal), "{refusal}");
        assert_eq!(world.calls(), 1, "{refusal}");
    }
}

#[test]
fn a_push_has_one_try() {
    let world = World::new(&says("the remote end hung up unexpectedly"));
    assert!(world.act(|tray| tray.push("", "refs/pulsar/locks/x", "").is_err()));
    assert_eq!(world.calls(), 1);
}
