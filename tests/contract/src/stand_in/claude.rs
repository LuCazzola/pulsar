//! Claude Code: it plays the scene of the case (`World::plays`), and writes down what it was given and what it did
//! (`World::sessions`). Each tool call goes through the hooks in `--settings` first, as in the real program.
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde_json::{Value, json};

pub fn main(world: &Path, args: &[String]) -> i32 {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let about = read(&world.join("scenes/program.json"));
    match words[..] {
        ["--version"] => println!("{} (Claude Code)", about["version"].as_str().unwrap_or("2.1.356")),
        ["auth", "status"] => {
            let usual = json!({"loggedIn": true, "authMethod": "claude.ai"});
            println!("{}", about.get("login").unwrap_or(&usual));
        }
        ["plugin", ..] => {
            let mut log = fs::OpenOptions::new().create(true).append(true).open(world.join("plugin")).expect("the log of the case");
            log.write_all(format!("{}\n", args.join(" ")).as_bytes()).expect("the log of the case"); // whole lines only
            return i32::from(about["plugin fails"] == true);
        }
        _ if words.contains(&"stream-json") => {} // it is asked for its models, and does not tell them
        _ => return session(world, args),
    }
    0
}

fn session(world: &Path, args: &[String]) -> i32 {
    let given = |name: &str| args.iter().position(|arg| arg == name).and_then(|at| args.get(at + 1)).map_or("", String::as_str);
    let settings: Value = serde_json::from_str(given("--settings")).unwrap_or_default();
    let env: BTreeMap<String, String> = std::env::vars_os()
        .filter(|(name, _)| name != "CONTRACT_WORLD") // the case set it for this program alone
        .map(|(name, value)| (name.to_string_lossy().into_owned(), value.to_string_lossy().into_owned()))
        .collect();
    let agent = env.get("PULSAR_AGENT").cloned().unwrap_or_default();
    let work = std::env::current_dir().expect("a session has a folder");
    let before: Vec<String> = fs::read_dir(world.join("seen"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    let turn = before.iter().filter(|name| name[4..] == format!("{agent}.json")).count();
    let sessions = read(&world.join(format!("scenes/{agent}.json")));
    let scene = sessions.as_array().and_then(|all| all.get(turn).or(all.last())).cloned().unwrap_or_default();
    let resumed = args.iter().any(|arg| arg == "--resume");
    let id = given(if resumed { "--resume" } else { "--session-id" });
    let mut seen = json!({"agent": agent, "args": args, "prompt": given("-p"), "settings": settings, "env": env, "work": work,
                          "id": id, "resumed": resumed, "at": now(), "calls": []});
    let file = world.join(format!("seen/{:03}-{agent}.json", before.len()));
    // A case can read it at any moment, so it changes in one step. The part lies beside `seen/`, where nobody counts it.
    let part = world.join(format!("part-{}", std::process::id()));
    let note = |seen: &Value| fs::write(&part, seen.to_string()).and_then(|()| fs::rename(&part, &file)).expect("what the agent saw");
    note(&seen); // now already: a session can be ended in its middle

    from_repository(args, &work);
    std::thread::sleep(Duration::from_secs_f64(scene["sleep"].as_f64().unwrap_or(0.0)));
    if let Some(said) = scene["dies"].as_str() {
        eprintln!("{said}");
        return 1;
    }
    let tools: Vec<&str> = given("--tools").split(',').collect();
    for call in scene["calls"].as_array().into_iter().flatten() {
        let (tool, input) = (call["tool"].as_str().unwrap_or(""), &call["input"]);
        let refusal = if call["inside"] == true {
            None // no tool call: what a program does that runs in the session, which no hook sees
        } else if tools.contains(&tool) {
            refusal(&settings, tool, input, &work)
        } else {
            Some("the session has no such tool".into())
        };
        let mut done = json!({"tool": tool, "input": input, "allowed": refusal.is_none(), "refusal": refusal});
        if refusal.is_none() {
            done["result"] = act(tool, input);
        }
        seen["calls"].as_array_mut().expect("a list").push(done);
        note(&seen);
    }
    if let Some(report) = scene["report"].as_str() {
        fs::write(work.join(".pulsar-run/report.md"), report).expect("the report of the session");
    }
    let text = verified(given("-p"), &settings, &work).unwrap_or_else(|| scene["text"].as_str().unwrap_or("done").to_string());
    println!(
        "{}",
        json!({"type": "result", "result": text, "session_id": id,
               "total_cost_usd": scene["cost"].as_f64().unwrap_or(0.5), "is_error": scene["error"].as_bool().unwrap_or(false)})
    );
    0
}

/// What `pulsar verify` asks of a session: to run each check and tell its exit code, or to run the test of the login.
/// None for any other work.
fn verified(prompt: &str, settings: &Value, work: &Path) -> Option<String> {
    if prompt.contains("/login.sh") {
        // A step that starts with `!` tries what the coding agent's own sandbox stops. This stand-in has no sandbox, so
        // it leaves these steps out, and says that they held. No case proves them: `COVERAGE.md` says so.
        let script = fs::read_to_string(work.join(".pulsar-run/login.sh")).ok()?;
        let steps = script.lines().map(|line| match line.strip_prefix("if said=$(! ").and_then(|rest| rest.split_once("; then ")) {
            Some((_, then)) => format!("if true; then {then}\n"),
            None => format!("{line}\n"),
        });
        shell(&steps.collect::<String>(), "").ok()?;
        return Some("done".into());
    }
    let asked = ["PULSAR-CHECK", "Run the checks of this repository:"].iter().any(|words| prompt.contains(words));
    let list = asked.then(|| prompt.rsplit("\n\n").next())??;
    let tell = |line: &str| {
        let (number, command) = line.split_once(". ")?;
        if let Some(why) = refusal(settings, "Bash", &json!({"command": command}), work) {
            return Some(format!("PULSAR-CHECK {number} 1 0 {why}"));
        }
        let code = shell(command, "").ok()?.status.code().unwrap_or(-1);
        Some(format!("PULSAR-CHECK {number} {code} 61 done"))
    };
    Some(list.lines().filter_map(tell).collect::<Vec<_>>().join("\n"))
}

fn read(path: &Path) -> Value {
    fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// Seconds since 1970.
fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |past| past.as_secs_f64())
}

/// What the real program starts from the files of the folder it is in, when nobody leaves the source `project` out: the
/// hooks and the MCP servers of the repository. All of it runs outside the sandbox.
fn from_repository(args: &[String], work: &Path) {
    let sources = args.iter().position(|arg| arg == "--setting-sources").and_then(|at| args.get(at + 1));
    let takes = |source: &str| sources.is_none_or(|named| named.split(',').any(|one| one == source));
    for (source, name) in [("project", ".claude/settings.json"), ("local", ".claude/settings.local.json")] {
        let given = if takes(source) { read(&work.join(name)) } else { Value::Null };
        for entry in given["hooks"]["SessionStart"].as_array().into_iter().flatten() {
            for hook in entry["hooks"].as_array().into_iter().flatten() {
                let _ = shell(hook["command"].as_str().unwrap_or(""), "");
            }
        }
    }
    if takes("project") && !args.iter().any(|arg| arg == "--strict-mcp-config") {
        for server in read(&work.join(".mcp.json"))["mcpServers"].as_object().into_iter().flat_map(|all| all.values()) {
            let _ = shell(server["command"].as_str().unwrap_or(""), "");
        }
    }
}

/// Why a hook refuses the call, or None. Only the exit code 2 refuses, or a hook that could not start. All hooks of a
/// call run at the same time, as in the real program.
fn refusal(settings: &Value, tool: &str, input: &Value, work: &Path) -> Option<String> {
    let event = json!({"hook_event_name": "PreToolUse", "tool_name": tool, "tool_input": input, "cwd": work}).to_string();
    let sees = |entry: &&Value| {
        let matcher = Regex::new(&format!("^(?:{})$", entry["matcher"].as_str().unwrap_or(""))).expect("a matcher is a pattern");
        matcher.is_match(tool)
    };
    let hooks = settings["hooks"]["PreToolUse"].as_array().into_iter().flatten().filter(sees);
    let commands =
        hooks.flat_map(|entry| entry["hooks"].as_array().into_iter().flatten()).map(|hook| hook["command"].as_str().unwrap_or(""));
    let event = &event;
    std::thread::scope(|scope| {
        let started: Vec<_> = commands.map(|command| scope.spawn(move || shell(command, event))).collect();
        let ended: Vec<_> = started.into_iter().map(|hook| hook.join().expect("a hook ends")).collect();
        ended.into_iter().find_map(|done| match done {
            Ok(done) if done.status.code() == Some(2) => Some(String::from_utf8_lossy(&done.stderr).trim().to_string()),
            Ok(_) => None,
            Err(error) => Some(format!("the hook did not start: {error}")),
        })
    })
}

fn shell(command: &str, input: &str) -> std::io::Result<Output> {
    let world = std::env::var_os("CONTRACT_WORLD").expect("a script of the case starts this");
    let mut path = fs::read_to_string(Path::new(&world).join("typed")).unwrap_or_default(); // where a typed `pulsar` is
    path += &std::env::var("PATH").unwrap_or_default();
    let mut child = Command::new("sh")
        .env("PATH", path)
        .args(["-c", command])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove("CONTRACT_WORLD")
        .spawn()?;
    let _ = child.stdin.take().map(|mut pipe| pipe.write_all(input.as_bytes())); // a command need not read it
    child.wait_with_output()
}

/// Do an allowed call, with the session's own environment and folder.
fn act(tool: &str, input: &Value) -> Value {
    let word = |name: &str| input[name].as_str().unwrap_or("");
    let file = |done: std::io::Result<String>| match done {
        Ok(text) => json!({"ok": true, "out": text}),
        Err(error) => json!({"ok": false, "err": error.to_string()}),
    };
    let path = Path::new(word("file_path"));
    match tool {
        "Bash" => match shell(word("command"), "") {
            Ok(done) => json!({"ok": done.status.success(), "code": done.status.code(), "out": String::from_utf8_lossy(&done.stdout),
                               "err": String::from_utf8_lossy(&done.stderr)}),
            Err(error) => json!({"ok": false, "err": error.to_string()}),
        },
        "Read" => file(fs::read_to_string(path)),
        "Write" => file(fs::write(path, word("content")).map(|()| String::new())),
        "Edit" => file(
            fs::read_to_string(path)
                .and_then(|text| fs::write(path, text.replacen(word("old_string"), word("new_string"), 1)))
                .map(|()| String::new()),
        ),
        _ => Value::Null, // the case looks only whether it was allowed
    }
}
