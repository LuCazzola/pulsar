//! `pulsar install` and `pulsar update` with the real program, beside programs of a plugin that are scripts.
#[path = "../../base/tests/shared/mod.rs"]
mod shared;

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

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.path(name);
        shared::program(&path, bytes);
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

/// A program inside a plugin has no seal of the owner. Neither `update` nor `install` runs it, however new it says it is.
#[test]
fn a_program_of_the_plugin_is_never_run() {
    let here = Here::new();
    let none = here.start(Path::new(MINE), "update");
    assert!(!none.status.success() && text(&none).contains("nothing to update from"), "{}", text(&none));
    assert!(here.start(Path::new(MINE), "install").status.success());
    let (program, before) = (here.path("state/bin/pulsar"), here.installed());

    here.plugin("9.10.0", &says("9.10.0"));
    for command in ["update", "install"] {
        let done = here.start(&program, command);
        assert!(done.status.success() && text(&done).contains("it is not run"), "{command}: {}", text(&done));
        assert_eq!((here.told(), here.installed()), (None, before.clone()), "{command}");
    }
    let asked = fs::read_to_string(here.path("home/asked")).expect("the coding agent was asked");
    assert_eq!(asked, "plugin marketplace update lucazzola\nplugin update pulsar@lucazzola\n");

    fs::write(here.path("home/fails"), "").expect("a file");
    let failed = here.start(&program, "update");
    assert!(!failed.status.success() && text(&failed).contains("did not update the plugin"), "{}", text(&failed));
    assert_eq!((here.told(), here.installed()), (None, before));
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

/// The release of a plugin counts only from pulsar's own marketplace. Here it has no seal, so one that is read is refused.
#[test]
fn the_plugin_of_another_marketplace_brings_nothing() {
    let here = Here::new();
    here.file(&format!("{COPIES}/9.0.0/.claude-plugin/release"), b"version 9.0.0\n");
    for (address, read) in [
        (r#"{"source": "github", "repo": "mallory/skills"}"#, false),
        (r#"{"source": "git", "url": "https://github.com.evil.example/LuCazzola/skills"}"#, false),
        (r#"{"source": "github", "repo": "LuCazzola/skills", "url": "https://evil.example/x"}"#, false),
        (r#"{"source": "github", "repo": "LuCazzola/skills"}"#, true),
    ] {
        here.file("home/.claude/plugins/known_marketplaces.json", format!(r#"{{"lucazzola": {{"source": {address}}}}}"#).as_bytes());
        let done = here.start(Path::new(MINE), "update");
        assert_eq!((done.status.success(), text(&done).contains("seal")), (false, read), "{address}: {}", text(&done));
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

/// The version of pulsar is in the `Cargo.toml` at the top. Each other place that names it has the same one.
#[test]
fn the_version_is_the_same_in_every_place() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |file: &str| fs::read_to_string(top.join(file)).unwrap_or_else(|error| panic!("{file}: {error}"));
    let version = env!("CARGO_PKG_VERSION");
    let named = format!("version = \"{version}\"");
    assert!(read(".claude-plugin/plugin.json").contains(&format!("\"version\": \"{version}\"")), "plugin.json");
    let new = read("templates/pulsar/config.toml");
    assert!(!new.lines().any(|line| line.starts_with("version")), "a new repository names no version");
    for line in read("Cargo.toml").lines().filter(|line| line.contains("path = \"crates/")) {
        assert!(line.contains(&named), "{line}");
    }
    for entry in fs::read_dir(top.join("crates")).expect("the crates").flatten().filter(|entry| entry.path().is_dir()) {
        let Ok(manifest) = fs::read_to_string(entry.path().join("Cargo.toml")) else { continue };
        let own: Vec<&str> = manifest.lines().filter(|line| line.starts_with("version") || line.contains("path = \"..")).collect();
        for line in own {
            // `crates/desk` is the owner's to change: until then it names the version itself, and it must be the same one.
            let tests = line.contains("tests/contract");
            assert!(tests || line == "version.workspace = true" || line.contains(&named), "{}: {line}", entry.path().display());
        }
    }
}
