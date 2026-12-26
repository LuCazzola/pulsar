//! The program under test, and what this computer lets a case do.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use crate::world::SYSTEM;

/// The top of the repository that this suite is in.
pub fn repository() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("tests/contract is two folders down")
}

/// The one case whose `run` is Python's on the Rust program too: it makes 31 minutes pass by the clock on the wall, which
/// the Rust run does not read on purpose (#147). Its file is protected, so the choice is made here.
const NEEDS_PYTHONS_RUN: &str = "locks::a_dead_computers_lock_is_taken_over_and_a_living_ones_is_not";

/// The one case that lets the control page talk to the Rust program: while `PULSAR_BIN` names Python, it takes the one
/// that Cargo built.
const NEEDS_THE_RUST_PROGRAM: &str = "page_live::the_page_in_chrome_and_the_rust_program_do_an_answer_and_a_setting";

/// What is a script of its own in the Python program, and a command of `pulsar` in another one.
const SCRIPTS: &[(&str, &str)] = &[
    ("compare", "scripts/compare.py"),
    ("hook questions", "templates/pulsar/hooks/guard.py"),
    ("hook runner-age", "hooks/runner_age.py"),
    ("hook setup-consent", "hooks/setup_consent.py"),
    ("hook writing", "hooks/writing.py"),
];

/// The program under test: the one that `PULSAR_BIN` names, else `bin/pulsar` of this repository, else the `pulsar` that Cargo
/// built with the tests. Cargo starts a test in the folder of its package, so a relative path counts from the top of the
/// repository.
pub fn under_test() -> PathBuf {
    let named = std::env::var_os("PULSAR_BIN").filter(|name| !name.is_empty());
    let path = match named {
        Some(named) => repository().join(named),
        None if python().is_file() => python(),
        None => built(),
    };
    assert!(path.is_file(), "PULSAR_BIN names no file: {}", path.display());
    path
}

/// `pulsar` in the folder of the build, above the test program. Cargo puts it there when it tests the whole workspace.
fn built() -> PathBuf {
    let tests = std::env::current_exe().expect("this program");
    let found = tests.ancestors().map(|folder| folder.join("pulsar")).find(|program| program.is_file());
    found.expect("no program to test: name one in PULSAR_BIN, or test the whole workspace")
}

/// The program of today, in Python.
pub fn python() -> PathBuf {
    repository().join("bin/pulsar")
}

/// The program of the version before: the one in Python, while this repository has it, else the program under test. A case
/// that compares the two goes on with one program twice.
pub fn before() -> PathBuf {
    if python().is_file() { python() } else { under_test() }
}

/// Whether the program under test is the one in Python. A case asks this where the two differ on purpose.
pub fn is_python() -> bool {
    under_test().canonicalize().ok() == python().canonicalize().ok()
}

/// Whether this program is the Rust one. It says so itself: it alone answers `--version` with its name.
fn is_rust(program: &Path) -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| {
        // Nothing of the person around the suite reaches it.
        let asked = Command::new(program).arg("--version").env_clear().env("PATH", SYSTEM).stdin(Stdio::null()).output();
        let done = asked.unwrap_or_else(|error| panic!("PULSAR_BIN cannot start: {}: {error}", program.display()));
        done.status.success() && done.stdout.starts_with(b"pulsar ")
    })
}

/// The program that the running case starts with these words: the one under test, but for [`NEEDS_PYTHONS_RUN`].
pub(crate) fn starts(args: &[&str]) -> PathBuf {
    let named = under_test();
    if std::thread::current().name() == Some(NEEDS_THE_RUST_PROGRAM) {
        return if is_rust(&named) { named } else { built() };
    }
    // A program that does nothing gets each command of a case, or that case would prove no refusal.
    let needs = args.first() == Some(&"run") && std::thread::current().name() == Some(NEEDS_PYTHONS_RUN);
    if needs && is_rust(&named) { python() } else { named }
}

/// The words that start `command`, one of [`SCRIPTS`], in the program under test.
pub fn start_of(command: &str) -> Vec<String> {
    let script = SCRIPTS.iter().find(|(name, _)| *name == command).expect("a line in SCRIPTS").1;
    if is_python() {
        return vec!["python3".into(), repository().join(script).display().to_string()];
    }
    std::iter::once(under_test().display().to_string()).chain(command.split(' ').map(str::to_string)).collect()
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
