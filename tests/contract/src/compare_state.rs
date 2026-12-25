//! `compare-state <state folder> <settings folder> <Python program> <Rust program>`: whether both report the same facts
//! about a computer. It works on a copy of the folders, and `src/compare.rs` says what it copies.
use std::path::Path;
use std::process::ExitCode;

use contract::compare::{KNOWN, compare};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [state, settings, python, rust] = &args[..] else {
        println!("not compared: write `compare-state <state folder> <settings folder> <Python program> <Rust program>`");
        return ExitCode::FAILURE;
    };
    match compare(Path::new(state), Path::new(settings), Path::new(python), Path::new(rust), KNOWN) {
        Ok(report) => {
            print!("{}", report.text());
            if report.count() == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        Err(fault) => {
            println!("not compared: {fault}");
            ExitCode::FAILURE
        }
    }
}
