//! The program under test, and what this computer lets a case do.
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use crate::world::{SYSTEM, write_program};

/// The top of the repository that this suite is in.
pub fn repository() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("tests/contract is two folders down")
}

/// The commands that the Rust program has. Each other one still goes to `bin/pulsar`, so that a case can use both: the Rust
/// program makes the timers, and Python runs the session. Each step of the move adds its own, and the last one deletes this table.
/// One with two words is a part of a command, whose other parts are still Python's.
const IN_RUST: &[&str] = &[
    "--version",
    "accept",
    "account",
    "agent",
    "app",
    "available",
    "compare",
    "constellation",
    "doctor",
    "hook",
    "install",
    "job",
    "job-look",
    "list",
    "login-guard",
    "logs",
    "page",
    "page-look",
    "pause",
    "place",
    "places",
    "publish",
    "restless",
    "resume",
    "review",
    "role-guard",
    "run",
    "session-guard",
    "set",
    "setup clean",
    "show",
    "status",
    "stop",
    "sync",
    "talk-guard",
    "team",
    "update",
    "verify",
    // What a session and a person read and write on GitHub.
    "approve",
    "ask",
    "challenge",
    "drop",
    "issue",
    "issues",
    "merge",
    "milestone",
    "notebook",
    "pull",
    "pulls",
    "push",
    "record",
    "reply",
    "runs",
    "unblock",
    "verdict",
    "waiting",
];

/// With this variable `run` is Python's too, and only the other commands are of the Rust program. It is for a case that needs
/// what the Rust run does another way on purpose: it times a lock by a clock that a case cannot set (#147).
const PYTHONS_RUN: &str = "CONTRACT_PYTHONS_RUN";

fn runs_in_python() -> bool {
    std::env::var_os(PYTHONS_RUN).is_some()
}

fn in_rust() -> Vec<&'static str> {
    IN_RUST.iter().copied().filter(|command| *command != "run" || !runs_in_python()).collect()
}

/// What is a script of its own in the Python program, and a command of `pulsar` in another one.
const SCRIPTS: &[(&str, &str)] = &[
    ("compare", "scripts/compare.py"),
    ("hook questions", "templates/pulsar/hooks/guard.py"),
    ("hook runner-age", "hooks/runner_age.py"),
    ("hook setup-consent", "hooks/setup_consent.py"),
    ("hook writing", "hooks/writing.py"),
];

/// The program that `PULSAR_BIN` names, else `bin/pulsar` of this repository. Cargo starts a test in the folder of its
/// package, so a relative path counts from the top of the repository.
fn named() -> PathBuf {
    let named = std::env::var_os("PULSAR_BIN").filter(|name| !name.is_empty());
    let path = repository().join(named.unwrap_or_else(|| "bin/pulsar".into()));
    assert!(path.is_file(), "PULSAR_BIN names no file: {}", path.display());
    path
}

/// The program of today, in Python.
pub fn python() -> PathBuf {
    repository().join("bin/pulsar")
}

/// Whether this is the Rust program, and so one that has only the commands of the table. It says so itself: it alone answers
/// `--version` with its name. Each other program meets every command of a case, also one that does nothing.
fn is_partial(program: &Path) -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| {
        // Nothing of the person around the suite reaches it.
        let asked = Command::new(program).arg("--version").env_clear().env("PATH", SYSTEM).stdin(Stdio::null()).output();
        let done = asked.unwrap_or_else(|error| panic!("PULSAR_BIN cannot start: {}: {error}", program.display()));
        done.status.success() && done.stdout.starts_with(b"pulsar ")
    })
}

/// The program that does `command`, such as `session-guard`.
pub fn that_does(command: &str) -> PathBuf {
    let named = named();
    if is_partial(&named) && !in_rust().contains(&command) { python() } else { named }
}

/// The words that start `command`, one of [`SCRIPTS`], in the program under test.
pub fn start_of(command: &str) -> Vec<String> {
    let program = that_does(command.split(' ').next().unwrap_or(command));
    let script = SCRIPTS.iter().find(|(name, _)| *name == command).expect("a line in SCRIPTS").1;
    if program.canonicalize().ok() == python().canonicalize().ok() {
        return vec!["python3".into(), repository().join(script).display().to_string()];
    }
    std::iter::once(program.display().to_string()).chain(command.split(' ').map(str::to_string)).collect()
}

/// The program under test, which takes each command. For one that has only some commands it is a script that hands the
/// others to Python. Its folder holds nothing else, so it can stand first on a PATH.
pub fn under_test() -> PathBuf {
    static SCRIPT: OnceLock<PathBuf> = OnceLock::new();
    let named = named();
    if !is_partial(&named) {
        return named;
    }
    SCRIPT.get_or_init(|| split(&named)).clone()
}

fn split(rust: &Path) -> PathBuf {
    let pattern = |command: &&str| if command.contains(' ') { format!("'{command}'") } else { format!("{command}' '*") };
    let text = format!(
        "#!/bin/sh\ncase \"$1 $2\" in\n{}) exec '{}' \"$@\" ;;\n*) exec '{}' \"$@\" ;;\nesac\n",
        in_rust().iter().map(pattern).collect::<Vec<_>>().join("|"),
        rust.display(),
        python().display()
    );
    let folder = rust.with_file_name(if runs_in_python() { "split-pythons-run" } else { "split" });
    let script = folder.join("pulsar");
    if std::fs::read_to_string(&script).ok().as_ref() != Some(&text) {
        std::fs::create_dir_all(&folder).expect("a folder beside the program");
        // In one step: another test program can start it at this moment.
        let part = folder.join(format!("part-{}", std::process::id()));
        write_program(&part, &text);
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755)).expect("a script can start");
        std::fs::rename(&part, &script).expect("the script in its place");
    }
    script
}

/// Whether `case` can have a box of `bwrap` here. Without one the output names the case as not run, also when the
/// test passes: cargo hides what `println!` writes, and not this. On GitHub's machines a missing box is a failure.
pub fn box_for(case: &str) -> bool {
    let probe = Command::new("bwrap")
        .args(["--ro-bind", "/", "/", "--dev", "/dev", "--unshare-user", "--unshare-net", "true"])
        .stdin(Stdio::null())
        .output();
    let why = match probe {
        Ok(done) if done.status.success() => return true,
        Ok(done) => String::from_utf8_lossy(&done.stderr).lines().next().unwrap_or("no reason given").to_string(),
        Err(error) => format!("bwrap: {error}"),
    };
    assert!(std::env::var_os("GITHUB_ACTIONS").is_none(), "{case}: GitHub's machine makes no box: {why}");
    let _ = writeln!(std::io::stderr(), "NOT RUN {case}: this computer makes no box in a box ({why})");
    false
}
