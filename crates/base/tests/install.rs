//! What an install refuses. A program here is a script that says its version.
//!
//! It is one test, and alone in its program: while another thread starts something, Linux starts no file that was just written.
use std::fs;
use std::path::Path;

use base::install::put;
use base::systemd::Systemd;
use base::{Computer, version::Version};

fn saying(version: &str) -> Vec<u8> {
    format!("#!/bin/sh\necho 'pulsar {version}'\n").into_bytes()
}

/// The version in the name of the folder of an installed program.
fn version_of(program: &Path) -> Option<Version> {
    Version::of(program.ancestors().nth(2)?.file_name()?.to_str()?.rsplit_once('-')?.0)
}

#[test]
fn only_a_program_that_starts_is_installed() {
    let folder = tempfile::tempdir().expect("a folder");
    let state = folder.path().canonicalize().expect("it").join("state");
    let timer = Systemd { units: folder.path().join("units"), live: false };
    let computer = Computer::at(folder.path(), state.clone(), folder.path().join("config"), timer, vec![]);
    let now = || computer.installed().canonicalize().expect("the installed program");
    let names = || {
        let there = fs::read_dir(state.join("bin/versions")).expect("the versions");
        let mut all: Vec<_> = there.map(|entry| entry.expect("an entry").file_name()).collect();
        all.sort();
        all
    };
    put(&computer, &saying("1.0.0")).expect("it is installed");
    let first = now();
    assert_eq!(fs::read(&first).expect("it"), saying("1.0.0"));

    let before = names();
    for (what, bad) in [
        ("a fault at the start", &b"#!/bin/sh\necho 'pulsar 2.0.0'; echo 'no such library' >&2; exit 1\n"[..]),
        ("no version", b"#!/bin/sh\necho hello\n"),
        ("a version that is a path", b"#!/bin/sh\necho 'pulsar 2.0.0-../../x'\n"),
        ("another program", b"#!/bin/sh\necho 'other 2.0.0'\n"),
        ("no program", b"\x7fELF"),
    ] {
        let fault = put(&computer, bad).expect_err(what).to_string();
        assert!(fault.contains("does not start"), "{what}: {fault}");
        assert_eq!((now(), names()), (first.clone(), before.clone()), "{what}");
    }

    // A file that was changed after its install is not taken for a good one, and it stays for who runs it.
    fs::write(&first, saying("6.6.6")).expect("somebody changes it");
    put(&computer, &saying("1.0.0")).expect("it is installed again");
    let second = now();
    assert_ne!(second, first);
    assert_eq!((fs::read(&second).expect("it"), fs::read(&first).expect("it")), (saying("1.0.0"), saying("6.6.6")));

    // An install that was stopped in the middle holds up no later one.
    fs::create_dir_all(state.join("bin/versions/.part/bin")).expect("a part");
    fs::write(state.join("bin/versions/.part/bin/pulsar"), "half").expect("a part");
    std::os::unix::fs::symlink("nowhere", state.join("bin/versions/.link")).expect("a link");
    for version in ["1.1.0", "1.2.0", "1.3.0"] {
        put(&computer, &saying(version)).expect("it is installed");
        assert_eq!(version_of(&now()), Version::of(version));
    }
    assert_eq!(names().len(), 3, "old versions go, and nothing half stays: {:?}", names());
    // Back to one that is there already.
    put(&computer, &saying("1.1.0")).expect("it is installed");
    assert_eq!((version_of(&now()), names().len()), (Version::of("1.1.0"), 3));
}
