//! Puts the file of the Pulsar client into the program. A release names it in `PULSAR_CLIENT`, and another build has none.
use std::path::PathBuf;
use std::{env, fs};

fn main() {
    println!("cargo::rerun-if-env-changed=PULSAR_CLIENT");
    let client = env::var_os("PULSAR_CLIENT").filter(|path| !path.is_empty()).map(PathBuf::from);
    let bytes = client.map_or_else(Vec::new, |path| {
        println!("cargo::rerun-if-changed={}", path.display());
        fs::read(&path).unwrap_or_else(|error| panic!("PULSAR_CLIENT names {}: {error}", path.display()))
    });
    let to = PathBuf::from(env::var_os("OUT_DIR").expect("cargo names the folder")).join("client");
    fs::write(to, bytes).expect("the file for the program");
}
