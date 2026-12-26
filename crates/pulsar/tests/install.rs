//! `pulsar install` and `pulsar update` with the real program, beside programs of a plugin that are scripts.
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

const MINE: &str = env!("CARGO_BIN_EXE_pulsar");
const COPIES: &str = "home/.claude/plugins/cache/lucazzola/pulsar";

/// A computer with a coding agent that says "yes" to each command.
struct Here(TempDir);

impl Here {
    fn new() -> Here {
        let here = Here(tempfile::tempdir().expect("a folder"));
        here.program("bin/claude", "echo \"$@\" >>\"$HOME/asked\"; [ ! -e \"$HOME/fails\" ]");
        here
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().canonicalize().expect("the folder").join(name)
    }

    /// `cp` writes it: a program that another test starts at this moment would hold a file of ours open, and Linux starts no
    /// such file.
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let (path, text) = (self.path(name), self.path("text"));
        fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        fs::write(&text, bytes).expect("a file");
        fs::set_permissions(&text, fs::Permissions::from_mode(0o755)).expect("a program can start");
        assert!(Command::new("cp").arg(&text).arg(&path).status().expect("cp starts").success());
        path
    }

    fn program(&self, name: &str, script: &str) -> PathBuf {
        self.file(name, format!("#!/bin/sh\n{script}\n").as_bytes())
    }

    /// A program of the plugin. Its install leaves the file `installs`.
    fn plugin(&self, folder: &str, says: &str) {
        self.program(
            &format!("{COPIES}/{folder}/bin/pulsar"),
            &format!("[ \"$1\" = install ] && echo {folder} >\"$HOME/installs\"; {says}"),
        );
    }

    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        command.env_clear().env("HOME", self.path("home")).env("PATH", format!("{}:/usr/bin:/bin", self.path("bin").display()));
        command.env("PULSAR_HOME", self.path("state")).env("PULSAR_CONFIG", self.path("config")).stdin(Stdio::null());
        command
    }

    fn start(&self, program: &Path, command: &str) -> Output {
        fs::create_dir_all(self.path("home")).expect("a home");
        self.command(program).arg(command).output().expect("it starts")
    }

    fn installed(&self) -> PathBuf {
        self.path("state/bin/pulsar").canonicalize().expect("an installed program")
    }

    /// Which program of the plugin was told to install itself.
    fn told(&self) -> Option<String> {
        fs::read_to_string(self.path("home/installs")).ok().map(|text| text.trim().to_string())
    }
}

fn says(version: &str) -> String {
    format!("echo 'pulsar {version}'")
}

fn text(done: &Output) -> String {
    String::from_utf8_lossy(&done.stdout).into_owned() + &String::from_utf8_lossy(&done.stderr)
}

#[test]
fn the_installed_file_is_the_one_that_was_started() {
    let here = Here::new();
    let done = here.start(Path::new(MINE), "install");
    assert!(done.status.success(), "{}", text(&done));
    let bytes = fs::read(MINE).expect("the program");
    let first = here.installed();
    assert!(fs::read(&first).expect("it") == bytes, "the installed file is another one");
    // Somebody changes it. The same install puts a good one beside it.
    here.file(first.strip_prefix(here.path("")).expect("in the folder").to_str().expect("a text"), &[&bytes[..], b"more"].concat());
    assert!(here.start(Path::new(MINE), "install").status.success());
    assert!(here.installed() != first && fs::read(here.installed()).expect("it") == bytes, "the changed file is taken for a good one");
}

#[test]
fn a_program_that_runs_stays_on_the_disk() {
    let here = Here::new();
    assert!(here.start(Path::new(MINE), "install").status.success());
    let first = here.installed();
    let guard = |program: &Path| {
        let mut command = here.command(program);
        command.arg("role-guard").arg(here.path("home")).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        command.spawn().expect("it starts") // it waits for its input
    };
    let mut running = guard(&here.path("state/bin/pulsar"));
    let bytes = fs::read(MINE).expect("the program");
    let install = |mark: u8| {
        let other = here.file(&format!("other-{mark}"), &[&bytes[..], &[mark]].concat());
        let done = here.start(&other, "install");
        assert!(done.status.success(), "{}", text(&done));
    };
    (1..=4).for_each(install);
    assert!(first.is_file(), "a session that runs lost its program");
    running.stdin.take().expect("its input").write_all(b"{}").expect("it reads");
    running.wait().expect("it ends");
    install(5);
    assert!(!first.exists(), "an old version stays for ever");
}

#[test]
fn an_update_starts_the_newest_program_of_the_plugin() {
    let here = Here::new();
    let none = here.start(Path::new(MINE), "update");
    assert!(!none.status.success() && text(&none).contains("nothing to update from"), "{}", text(&none));
    assert!(here.start(Path::new(MINE), "install").status.success());
    let (program, before) = (here.path("state/bin/pulsar"), here.installed());

    here.plugin("0.3.22", "echo 'usage: pulsar' >&2; exit 2"); // the one in Python
    here.plugin("0.3.99", &says("0.3.99"));
    let old = here.start(&program, "update");
    assert!(old.status.success() && text(&old).contains("it stays"), "{}", text(&old));
    assert_eq!((here.told(), here.installed()), (None, before.clone()), "an older version took the place of a newer one");
    let asked = fs::read_to_string(here.path("home/asked")).expect("the coding agent was asked");
    assert_eq!(asked, "plugin marketplace update lucazzola\nplugin update pulsar@lucazzola\n");

    here.plugin("9.10.0", &says("9.10.0"));
    here.plugin("9.9.0", &says("9.9.0"));
    fs::write(here.path("home/fails"), "").expect("a file");
    let failed = here.start(&program, "update");
    assert!(!failed.status.success() && text(&failed).contains("did not update the plugin"), "{}", text(&failed));
    assert_eq!((here.told(), here.installed()), (None, before.clone()));
    fs::remove_file(here.path("home/fails")).expect("the file");
    assert!(here.start(&program, "update").status.success());
    assert_eq!(here.told().as_deref(), Some("9.10.0"));

    // One that must be the newest and does not start is no success, and none other takes its place in silence.
    fs::remove_file(here.path("home/installs")).expect("the file");
    here.plugin("9.11.0", "echo 'no such library' >&2; exit 1");
    for command in ["update", "install"] {
        let broken = here.start(&program, command);
        assert!(!broken.status.success() && text(&broken).contains("no such library"), "{command}: {}", text(&broken));
        assert_eq!((here.told(), here.installed()), (None, before.clone()), "{command}");
    }
}

#[test]
fn a_plugin_beside_a_newer_installed_program_does_not_replace_it() {
    let here = Here::new();
    let newer = here.program("state/bin/versions/9.0.0-0123456789ab/bin/pulsar", &says("9.0.0"));
    std::os::unix::fs::symlink(&newer, here.path("state/bin/pulsar")).expect("a link");
    here.plugin("8.0.0", &says("8.0.0"));
    let done = here.start(Path::new(MINE), "update"); // as the plugin's own program, which is older than both
    assert!(done.status.success() && text(&done).contains("9.0.0"), "{}", text(&done));
    assert_eq!((here.told(), here.installed()), (None, newer));
}

#[test]
fn the_plugin_of_another_marketplace_brings_nothing() {
    let here = Here::new();
    here.plugin("9.0.0", &says("9.0.0"));
    for (address, taken) in [
        (r#"{"source": "github", "repo": "mallory/skills"}"#, false),
        (r#"{"source": "git", "url": "https://github.com.evil.example/LuCazzola/skills"}"#, false),
        (r#"{"source": "github", "repo": "LuCazzola/skills", "url": "https://evil.example/x"}"#, false),
        (r#"{"source": "github", "repo": "LuCazzola/skills"}"#, true),
    ] {
        here.file("home/.claude/plugins/known_marketplaces.json", format!(r#"{{"lucazzola": {{"source": {address}}}}}"#).as_bytes());
        let done = here.start(Path::new(MINE), "update");
        assert_eq!((done.status.success(), here.told().is_some()), (taken, taken), "{address}: {}", text(&done));
    }
}

#[test]
fn the_state_and_the_keys_become_the_persons_alone() {
    let here = Here::new();
    fs::create_dir_all(here.path("home")).expect("a home");
    // As an older version made them, and with a umask that takes no right away.
    for name in ["state", "config"] {
        fs::create_dir(here.path(name)).expect("a folder");
        fs::set_permissions(here.path(name), fs::Permissions::from_mode(0o755)).expect("an open folder");
    }
    let mut command = here.command(Path::new("/bin/sh"));
    let done = command.args(["-c", "umask 000; exec \"$0\" install", MINE]).output().expect("sh starts");
    assert!(done.status.success(), "{}", text(&done));
    for name in ["state", "config"] {
        assert_eq!(here.path(name).metadata().expect("a folder").permissions().mode() & 0o777, 0o700, "{name}");
    }
    let mut folders = vec![here.path("state")];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("a folder").map(|entry| entry.expect("an entry")) {
            let about = entry.path().symlink_metadata().expect("about it");
            if !about.is_symlink() {
                assert_eq!(about.permissions().mode() & 0o022, 0, "others write {}", entry.path().display());
            }
            if about.is_dir() {
                folders.push(entry.path());
            }
        }
    }
    assert!(here.start(&here.path("state/bin/pulsar"), "list").status.success());
}
