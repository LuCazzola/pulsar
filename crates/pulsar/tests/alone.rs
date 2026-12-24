//! Each crate builds without the others. A build of the whole workspace puts the features of all crates together, so it hides
//! one that a crate uses and does not ask for.
use std::path::Path;
use std::process::Command;

#[test]
fn each_crate_builds_alone() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the folder of all crates");
    let entries = crates.read_dir().expect("the crates").map(|entry| entry.expect("an entry").path());
    let mut names: Vec<_> =
        entries.filter(|path| path.join("Cargo.toml").is_file()).filter_map(|path| path.file_name().map(ToOwned::to_owned)).collect();
    names.sort();
    assert!(names.len() > 1, "this crate and `base` are there at least: {names:?}");
    let fails = |name: &std::ffi::OsString| {
        let done =
            Command::new(env!("CARGO")).current_dir(crates).args(["check", "--locked", "-p"]).arg(name).output().expect("Cargo starts");
        (!done.status.success()).then(|| format!("{} does not build alone:\n{}", name.display(), String::from_utf8_lossy(&done.stderr)))
    };
    let faults: Vec<String> = names.iter().filter_map(fails).collect();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
