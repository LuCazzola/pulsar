//! The program under test, and what this computer lets a case do.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The top of the repository that this suite is in.
pub fn repository() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("tests/contract is two folders down")
}

/// `PULSAR_BIN`, else `bin/pulsar` of this repository. Cargo starts a test in the folder of its package, so a relative
/// path counts from the top of the repository.
pub fn under_test() -> PathBuf {
    let named = std::env::var_os("PULSAR_BIN").filter(|name| !name.is_empty());
    let path = repository().join(named.unwrap_or_else(|| "bin/pulsar".into()));
    assert!(path.is_file(), "PULSAR_BIN names no file: {}", path.display());
    path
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
