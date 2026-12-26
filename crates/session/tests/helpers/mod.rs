//! What the tests of this crate share: a computer in a temporary folder, a working copy with one commit, and programs that
//! stand in for others.
#![allow(dead_code)] // each test program uses a part
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use base::Computer;
use base::systemd::Systemd;
use session::agent::{Conversation, Guard, Kind};
use session::{Environment, Policy, Session, WorkingCopy};

pub struct Place {
    folder: tempfile::TempDir,
    pub computer: Computer,
    pub work: WorkingCopy,
}

impl Place {
    pub fn new() -> Place {
        Place::within(&std::env::temp_dir())
    }

    pub fn within(folder: &Path) -> Place {
        // Only a folder that is there is hidden. It is made before any case runs a program, so that two programs that one case
        // compares see the same. Claude Code makes it for the person's own sessions.
        let persons = format!("/tmp/claude-{}", rustix::process::getuid().as_raw());
        let _ = std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(persons);
        let folder = tempfile::Builder::new().prefix("session-").tempdir_in(folder).expect("a folder");
        let at = folder.path().canonicalize().expect("it is there");
        for name in ["home/.claude", "state/runs/work", "config", "bin", "record", "login", "temp"] {
            fs::create_dir_all(at.join(name)).expect("a folder");
        }
        let work = at.join("state/runs/work");
        for (name, text) in
            [("CLAUDE.md", "Be kind.\n"), ("src/lib.rs", "// code\n"), ("keys.toml", "a = 1\n"), ("docs/AGENTS.md", "Be brief.\n")]
        {
            fs::create_dir_all(work.join(name).parent().expect("a folder")).expect("a folder");
            fs::write(work.join(name), text).expect("a file");
        }
        for args in [&["init", "-q"][..], &["add", "CLAUDE.md", "src", "keys.toml", "docs"], &["commit", "-q", "-m", "x"]] {
            let who = ["-c", "user.name=x", "-c", "user.email=x@example.com"];
            let done = Command::new("git").args(who).args(args).current_dir(&work).output().expect("git starts");
            assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
        }
        let timer = Systemd { units: at.join("units"), live: false };
        let computer = Computer::at(&at.join("home"), at.join("state"), at.join("config"), timer, Vec::new());
        let work = WorkingCopy::at(&work).expect("a working copy");
        Place { folder, computer, work }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().canonicalize().expect("it is there").join(name)
    }

    /// Put a shell script on the PATH of the case.
    pub fn program(&self, name: &str, script: &str) {
        let path = self.path("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).expect("a program");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("a program can start");
    }

    /// The environment of the person's shell, with these variables too, as a session gets it.
    pub fn env(&self, more: &[(&str, &str)]) -> Environment {
        let path = format!("{}:/usr/bin:/bin", self.path("bin").display());
        let home = self.path("home").display().to_string();
        let all = [("PATH", path.as_str()), ("HOME", home.as_str()), ("PULSAR_CAN", "code")];
        Environment::clean(all.iter().chain(more).map(|(name, value)| (name.into(), value.into())))
    }

    /// A session with a policy that uses each part of one.
    pub fn session(&self, env: Environment) -> Session<'_> {
        let words = |list: &[&str]| list.iter().map(ToString::to_string).collect::<Vec<_>>();
        let guard = |command: &[&str], kinds: &[Kind]| Guard { command: words(command), kinds: kinds.to_vec() };
        let reading = [Kind::Read, Kind::Edit, Kind::Search, Kind::Command, Kind::Other];
        Session {
            prompt: "Do it; then \"rest\".".into(),
            work: &self.work,
            env,
            account: self.path("home/.claude"),
            login: self.path("login"),
            conversation: Conversation::New("11111111-1111-4111-8111-111111111111".into()),
            name: "pulsar/demo-ann".into(),
            model: "opus".into(),
            effort: "high".into(),
            policy: Policy {
                domains: words(&["github.com", "api.github.com"]),
                allow_write: words(&["~/data", "/srv/cache"]),
                deny_read: words(&["~", "/srv/keys"]),
                allow_read: words(&["~/.gitconfig"]),
                deny_write: words(&["/srv/work/.claude"]),
                private: words(&["/srv/keys/", "~/.config/gh/", "~/.git-credentials"]),
                guards: vec![
                    guard(&["/opt/my programs/pulsar", "login-guard", "it's"], &reading),
                    guard(&["/opt/pulsar", "session-guard"], &[Kind::Command, Kind::Write, Kind::Subagent]),
                ],
                reads_only: false,
            },
            limit: Duration::from_secs(30),
            command_minutes: 12,
            record: self.path("record"),
        }
    }
}
