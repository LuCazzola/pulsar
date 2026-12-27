//! `cargo run -q --example changes -p pulsar`: moves the entries of `changes/` into `CHANGELOG.md`, before a release.
#[path = "../tests/changes/entries.rs"]
mod entries;

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let root = std::env::args_os().nth(1).map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."), PathBuf::from);
    match entries::put(&root) {
        Ok(moved) => {
            println!("moved {moved} entries into CHANGELOG.md");
            ExitCode::SUCCESS
        }
        Err(fault) => {
            eprintln!("{fault}");
            ExitCode::FAILURE
        }
    }
}
