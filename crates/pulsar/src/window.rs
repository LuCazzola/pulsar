//! `pulsar open` with the window of the Pulsar client. A release has the client inside, so one download, one seal and one way
//! back hold for both. The window needs the web view of the system. Without it the app opens in the browser.
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use base::programs::end_of;
use base::text::last_line;
use base::{Computer, Fault, Result, files};

/// The client, empty in a build that got none.
const CLIENT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/client"));
/// What the client says to `--check`. It starts only with each library that it needs.
const ANSWER: &str = "pulsar-client";
/// How long that may take, on a slow computer too.
const CHECK_SECONDS: u64 = 30;

/// Open the window, or show the one that is open. False when this computer or this build has none.
pub fn open(computer: &Computer) -> Result<bool> {
    open_this(computer, CLIENT)
}

fn open_this(computer: &Computer, client: &[u8]) -> Result<bool> {
    if client.is_empty() {
        return Ok(false);
    }
    let file = put(computer, client)?;
    let mut check = Command::new(&file);
    check.arg("--check");
    let said = end_of(check, Some(CHECK_SECONDS));
    if !said.ok || said.text().trim() != ANSWER {
        let why = if said.err.is_empty() { String::new() } else { format!(" ({})", last_line(&said.err)) };
        computer.tell(format!(
            "the window of pulsar does not start here{why}, so the app opens in your browser. The window needs the web view \
             WebKitGTK 4.1: on Ubuntu and Debian, the package libwebkit2gtk-4.1-0"
        ));
        return Ok(false);
    }
    let mut start = Command::new(&file);
    // The window asks the same installation that opened it. It goes on after the end of this terminal.
    start.env("PULSAR_HOME", &computer.state).process_group(0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    start.spawn().map_err(|error| Fault::at(&file, error))?;
    Ok(true)
}

/// The client as a file, exactly as this program has it. One that differs, such as that of another version, is replaced in
/// one step, and a window that runs keeps its own.
fn put(computer: &Computer, client: &[u8]) -> Result<PathBuf> {
    let file = computer.state.join("bin/pulsar-client");
    let is_it = fs::symlink_metadata(&file).is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o777 == 0o755);
    if !is_it || !fs::read(&file).is_ok_and(|there| there == client) {
        files::write_bytes(&file, client)?;
        fs::set_permissions(&file, Permissions::from_mode(0o755)).map_err(|error| Fault::at(&file, error))?;
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use base::systemd::Systemd;

    use super::*;

    fn computer(at: &std::path::Path) -> Computer {
        let systemd = Systemd { units: at.join("units"), live: false };
        Computer::at(&at.join("home"), at.join("state"), at.join("config"), systemd, Vec::new())
    }

    #[test]
    fn the_client_starts_from_a_whole_file_and_asks_this_installation() {
        let made = tempfile::tempdir().expect("a folder");
        let here = computer(made.path());
        let client = b"#!/bin/sh\n[ \"$1\" = --check ] && echo pulsar-client && exit\necho \"$PULSAR_HOME\" >\"$PULSAR_HOME/part\"\nmv \"$PULSAR_HOME/part\" \"$PULSAR_HOME/started\"\n";
        let file = made.path().join("state/bin/pulsar-client");
        // What stands there before is no client of this program: a changed one, one that cannot start, a link elsewhere.
        let elsewhere = made.path().join("elsewhere");
        fs::write(&elsewhere, "mine").expect("a file");
        for before in 0..4 {
            fs::create_dir_all(made.path().join("state/bin")).expect("a folder");
            match before {
                0 => {}
                1 => fs::write(&file, "changed").expect("a file"),
                2 => fs::set_permissions(&file, Permissions::from_mode(0o600)).expect("a mode"),
                _ => {
                    fs::remove_file(&file).expect("the file");
                    std::os::unix::fs::symlink(&elsewhere, &file).expect("a link");
                }
            }
            assert!(open_this(&here, client).expect("it opens"), "{before}");
            let (end, started) = (Instant::now() + Duration::from_secs(20), made.path().join("state/started"));
            while !started.exists() {
                assert!(Instant::now() < end, "{before}: the client did not start");
                std::thread::sleep(Duration::from_millis(20));
            }
            let state = fs::read_to_string(&started).expect("what it wrote");
            assert_eq!(state.trim(), here.state.to_str().expect("a text"));
            fs::remove_file(&started).expect("for the next one");
            assert!(fs::read(&file).expect("the client") == client && !file.is_symlink());
        }
        assert_eq!(fs::read_to_string(&elsewhere).expect("it"), "mine", "a link was followed");
    }

    #[test]
    fn without_a_client_or_its_libraries_the_browser_has_its_turn() {
        let made = tempfile::tempdir().expect("a folder");
        let here = computer(made.path());
        assert!(!open_this(&here, b"").expect("no fault"));
        assert!(!made.path().join("state/bin/pulsar-client").exists());
        for client in ["#!/bin/sh\nexit 127\n", "#!/bin/sh\necho another\n", "no program"] {
            assert!(!open_this(&here, client.as_bytes()).expect("no fault"), "{client}");
        }
    }
}
