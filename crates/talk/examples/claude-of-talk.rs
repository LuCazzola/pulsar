//! A stand-in for Claude Code, which a test puts into its PATH behind a script that names its folder in `STAND_IN_HOME`.
//! `says.json` there has its last messages, one for each session, and `heard` gets one line for each. An object is written as
//! JSON, and {"sleep": <seconds>} takes that long. It tries `gh` as the session could.
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::{Value, json};

/// Each file below this folder, by its way from the top.
fn files(folder: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(folder).expect("a folder").flatten() {
        let path = entry.path();
        if entry.file_type().expect("its kind").is_dir() {
            files(&path, out);
        } else if path.is_file() {
            out.push(path.strip_prefix("./").unwrap_or(&path).display().to_string());
        }
    }
}

fn main() {
    let home = PathBuf::from(std::env::var_os("STAND_IN_HOME").expect("the folder of the test"));
    let mut said: Vec<Value> = serde_json::from_str(&fs::read_to_string(home.join("says.json")).expect("what it says")).expect("a list");
    let now = said.remove(0);
    fs::write(home.join("says.json"), Value::Array(said).to_string()).expect("the rest");
    let gh = Command::new("gh").args(["api", "-X", "GET", "user"]).output().expect("gh starts").status.code();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |flag: &str| &args[args.iter().position(|arg| arg == flag).expect("the flag") + 1];
    let settings: Value = serde_json::from_str(after("--settings")).expect("JSON");
    let mut there = Vec::new();
    files(Path::new("."), &mut there);
    there.sort();
    let env: BTreeMap<String, String> =
        std::env::vars_os().map(|(name, value)| (name.to_string_lossy().into(), value.to_string_lossy().into())).collect();
    // The script around this program adds its variable.
    let env: BTreeMap<String, String> = env.into_iter().filter(|(name, _)| name != "STAND_IN_HOME").collect();
    let mut heard = fs::OpenOptions::new().append(true).create(true).open(home.join("heard")).expect("the notes");
    let line = json!({"args": args, "prompt": after("-p"), "settings": settings,
        "cwd": std::env::current_dir().expect("a folder"), "files": there, "env": env, "gh": gh});
    writeln!(heard, "{line}").expect("the notes");
    if let Some(seconds) = now.get("sleep").and_then(Value::as_f64) {
        std::thread::sleep(Duration::from_secs_f64(seconds));
    }
    let result = match now {
        Value::String(text) => text,
        other => other.to_string(),
    };
    println!("{}", json!({"result": result, "session_id": "s-1", "is_error": false, "total_cost_usd": 0.5}));
}
