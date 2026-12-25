//! One program that stands in for those that act outside a case. `bin/` of the case has a link to it under each name, so
//! the path that started it says which one it is, and the folder of the case.
mod claude;
mod gh;

use std::ffi::OsStr;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The folder of the case.
static WORLD: OnceLock<PathBuf> = OnceLock::new();

fn main() {
    // As Linux was asked to start it. The first argument is only the name, where the PATH was searched.
    let link = Path::new(OsStr::from_bytes(rustix::param::linux_execfn().to_bytes()));
    let name = link.file_name().and_then(OsStr::to_str).expect("a link of the case starts this");
    let case = link.parent().and_then(Path::parent).expect("the link is in bin/ of the case");
    let world = WORLD.get_or_init(|| std::path::absolute(case).expect("the folder of the case"));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args = &args[..];
    std::process::exit(match name {
        "claude" => claude::main(world, args),
        "gh" => gh::main(world, args),
        "systemctl" | "systemd-run" | "loginctl" => systemd(world, name, args),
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
