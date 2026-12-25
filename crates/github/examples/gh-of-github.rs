//! A stand-in for `gh api`, which a test puts into its PATH behind a script that names its folder in `STAND_IN_HOME`.
//! `answers.json` there has "<METHOD> <path>" to its answer, without the query; {"status": 502} is an error, and a text is
//! printed as it is. A list comes in pages of 100. As GitHub does, it gives those of an activity by a cursor alone, and takes
//! no notice of `page` there. `log` gets one line for each call. After a call that starts with the text in `pause-at`, the
//! person pauses the repository. At one that starts with the text in `kill-at`, the program that asks is killed.
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, exit};

use serde_json::{Value, json};

/// Whether the call starts with the text of this file.
fn starts(home: &std::path::Path, file: &str, call: &str) -> bool {
    fs::read_to_string(home.join(file)).is_ok_and(|start| call.starts_with(&start))
}

pub fn main() {
    let home = PathBuf::from(std::env::var_os("STAND_IN_HOME").expect("the folder of the test"));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let method = &args[args.iter().position(|arg| arg == "-X").expect("a method") + 1];
    let target = args.iter().skip(1).find(|arg| arg.contains('/') || ["user", "graphql"].contains(&arg.as_str()));
    let target = target.expect("a path").replace("{owner}/{repo}", "acme/demo");
    let body: Value = if args.iter().any(|arg| arg == "--input") {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text).expect("its input");
        serde_json::from_str(&text).expect("JSON")
    } else {
        Value::Null
    };
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let asked: BTreeMap<&str, &str> = query.split('&').map(|part| part.split_once('=').unwrap_or((part, ""))).collect();
    let mut log = fs::OpenOptions::new().append(true).create(true).open(home.join("log")).expect("the log");
    writeln!(log, "{}", json!([method, target, body])).expect("the log");
    let call = format!("{method} {target}");
    if starts(&home, "pause-at", &call) {
        fs::create_dir_all(home.join("state/paused")).expect("a folder");
        fs::write(home.join("state/paused/demo"), "").expect("the pause");
    }
    if starts(&home, "kill-at", &call) {
        let parent = std::os::unix::process::parent_id().to_string();
        Command::new("kill").args(["-9", &parent]).status().expect("kill starts");
    }

    let all: Value = serde_json::from_str(&fs::read_to_string(home.join("answers.json")).expect("the answers")).expect("JSON");
    let key = if path == "user" { format!("{method} {path}") } else { format!("{method} /{path}") };
    let mut answer = all.get(&key).cloned().unwrap_or_else(|| json!({"status": 404}));
    if let Some(status) = answer.get("status").filter(|_| answer.is_object()) {
        eprintln!("gh: a fault of GitHub (HTTP {status})");
        exit(1);
    }
    let mut link = String::new();
    if let Value::Array(list) = &mut answer {
        let by_cursor = path.ends_with("/activity");
        if !by_cursor {
            let state = asked.get("state").copied().unwrap_or("all");
            list.retain(|one| state == "all" || one.get("state").is_none_or(|is| is == state));
            if let Some(milestone) = asked.get("milestone") {
                list.retain(|one| one["milestone"]["number"].as_u64().map_or("none".into(), |n| n.to_string()) == *milestone);
            }
        }
        let number = |text: &str| text.parse::<usize>().expect("a number");
        let start = if by_cursor {
            asked.get("after").and_then(|after| after.strip_prefix('Y')?.strip_suffix("%3D")).map_or(0, number)
        } else {
            100 * (asked.get("page").map_or(1, |page| number(page)) - 1)
        };
        if by_cursor && list.len() > start + 100 {
            link = format!("Link: <https://github.example/activity?per_page=100&after=Y{}%3D>; rel=\"next\"\r\n", start + 100);
        }
        *list = list.iter().skip(start).take(100).cloned().collect();
    }
    if args.iter().any(|arg| arg == "--include") {
        print!("HTTP/2.0 200 OK\nContent-Type: application/json\r\n{link}\r\n");
    }
    match answer {
        Value::String(text) => println!("{text}"),
        other => println!("{other}"),
    }
}
