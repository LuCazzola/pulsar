//! A fetch of the desk on a bad line. A shell script stands in the place of git, counts the calls to GitHub and fails as
//! the test says.
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use base::programs::{answer_to, find};
use base::systemd::Systemd;
use base::{Computer, files};
use contract::GitHub;
use contract::github::{CLIENT_ID, key};
use desk::clock::Moment;
use desk::hands::{Environment, Tray};
use desk::{Hands, Locks, Name, NotTaken};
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

    /// A computer that makes a try again after these waits.
    fn computer(&self, waits: Vec<u64>) -> Computer {
        let timer = Systemd { units: self.path("units"), live: false };
        Computer::at(&self.path("home"), self.path("state"), self.path("config"), timer, waits)
    }

    /// With the git of the test, and a new token.
    fn hands(&self, computer: &Computer) -> Hands {
        let path = std::env::var("PATH").expect("a PATH");
        let env = [
            ("PATH", format!("{}:{path}", self.path("bin").display())),
            ("HOME", self.path("home").display().to_string()),
            ("GIT_CONFIG_GLOBAL", self.path("gitconfig").display().to_string()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
        ];
        let env = Environment::of(env.into_iter().map(|(name, value)| (name.into(), value.into())));
        Hands::with(computer, "demo", URL, Api::at(&self.github.url()), env).expect("a token")
    }

    /// Do this with a tray of a computer that waits no time between two tries.
    fn act<T>(&self, what: impl FnOnce(&Tray) -> T) -> T {
        let hands = self.hands(&self.computer(vec![0, 0, 0]));
        what(&hands.tray().expect("a folder"))
    }

    fn locks_on_github(&self) -> usize {
        let mut git = Command::new("git");
        git.arg("-C").arg(self.path("github.git")).args(["for-each-ref", "refs/pulsar/locks"]);
        answer_to(git, "", Some(60)).text().lines().count()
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

/// Another copy frees its lock while git fetches, so the fetch of all locks ends.
const GONE: &str = "git upload-pack: not our ref 0123456789012345678901234567890123456789";
const FIVE: Name = Name::Issue(5);

#[test]
fn a_lock_is_taken_and_given_back_when_another_one_goes_away_during_the_fetch() {
    // The calls of `take` are a fetch and a push, and so are those of `free`. Each fetch fails once.
    let world = World::new(&format!("case $n in 1|4) {};; esac", says(GONE)));
    let computer = world.computer(Vec::new());
    let mut locks = Locks::of(&computer, "demo", "builder").expect("the locks");
    assert_eq!(locks.take(FIVE, &world.hands(&computer)), Ok(()));
    assert_eq!((world.calls(), world.locks_on_github()), (3, 1));
    assert_eq!(locks.free(|| Ok(world.hands(&computer))), Ok(()));
    assert_eq!((world.calls(), world.locks_on_github()), (6, 0));
}

#[test]
fn when_each_try_at_once_fails_so_the_fault_is_told_and_no_lock_counts_as_free() {
    // Only the first `take` gets through.
    let world = World::new(&format!("[ $n -gt 2 ] && {{ {}; }}", says(GONE)));
    let computer = world.computer(Vec::new());
    let mut locks = Locks::of(&computer, "demo", "builder").expect("the locks");
    assert_eq!(locks.take(FIVE, &world.hands(&computer)), Ok(()));
    let mut other = Locks::of(&computer, "demo", "other").expect("the locks");
    let said = other.take(FIVE, &world.hands(&computer));
    assert!(matches!(&said, Err(NotTaken::Unknown(fault)) if fault.to_string().contains("not our ref")), "{said:?}");
    assert_eq!(world.calls(), 5);
    assert!(other.held(&world.hands(&computer)).is_err());
    assert!(locks.free(|| Ok(world.hands(&computer))).is_err());
    assert_eq!((world.calls(), world.locks_on_github()), (11, 1));
}

#[test]
fn a_push_has_one_try_also_with_those_words() {
    let world = World::new(&says(GONE));
    assert!(world.act(|tray| tray.push("", "refs/pulsar/locks/x", "").is_err()));
    assert_eq!(world.calls(), 1);
}

#[test]
fn the_login_counts_in_the_time_of_a_sign() {
    let world = World::new(":");
    let computer = world.computer(Vec::new());
    let passed = AtomicU32::new(0);
    let clock = || {
        let now = Moment::now()?;
        let later = f64::from(passed.load(Ordering::Relaxed));
        Ok(Moment { wall: now.wall + later, running: now.running + later, ..now })
    };
    let mut locks = Locks::with_clock(&computer, "demo", "builder", clock).expect("the locks");
    assert_eq!(locks.take(FIVE, &world.hands(&computer)), Ok(()));
    let first = locks.mine()[&FIVE].clone();
    let time = Duration::from_secs(2);
    let slow = || {
        let hands = world.hands(&computer);
        std::thread::sleep(time);
        Ok(hands)
    };
    passed.fetch_add(301, Ordering::Relaxed);
    let said = locks.renew_one(slow, time);
    assert!(matches!(said, Err(NotTaken::Unknown(_))), "{said:?}");
    assert_eq!((world.calls(), &locks.mine()[&FIVE]), (2, &first));
    // The next time of the signs, with a quick login.
    passed.fetch_add(301, Ordering::Relaxed);
    assert_eq!(locks.renew_one(|| Ok(world.hands(&computer)), Duration::from_secs(40)), Ok(()));
    assert_ne!(locks.mine()[&FIVE], first);
}
