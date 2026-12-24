//! One program that stands in for those that act outside a case. Its first argument says for which. A script in `bin/` of
//! the case starts it, and names the folder of the case in `CONTRACT_WORLD`.
mod claude;
mod gh;

use std::io::Write;
use std::path::{Path, PathBuf};

fn main() {
    let world = PathBuf::from(std::env::var_os("CONTRACT_WORLD").expect("a script of the case starts this"));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (name, args) = args.split_first().expect("the program that this stands in for");
    std::process::exit(match name.as_str() {
        "claude" => claude::main(&world, args),
        "gh" => gh::main(&world, args),
        "systemctl" | "systemd-run" | "loginctl" => systemd(&world, name, args),
        _ => {
            eprintln!("this case has no stand-in for {name}: World::program gives it one");
            97
        }
    })
}

/// systemd of a user who is logged in: it writes down what it was told, and does nothing.
fn systemd(world: &Path, name: &str, args: &[String]) -> i32 {
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(world.join("systemctl")).expect("the log of the case");
    log.write_all(format!("{name} {}\n", args.join(" ")).as_bytes()).expect("the log of the case");
    match (name, args.first().map(String::as_str)) {
        ("systemctl", Some("--version")) => println!("systemd 255 (255.4)"),
        ("loginctl", Some("show-user")) => println!("yes"),
        _ => {}
    }
    0
}
