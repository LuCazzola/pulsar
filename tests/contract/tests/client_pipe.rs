//! `pulsar open --pipe`, which the window of the Pulsar client starts: what it answers, and what it refuses.
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use contract::{World, program, world};
use serde_json::{Value, json};

struct Pipe {
    child: Child,
    ask: Option<ChildStdin>,
    hear: BufReader<ChildStdout>,
}

impl Pipe {
    fn open(world: &World) -> Pipe {
        let mut command = world.command(&program::under_test());
        command.args(["open", "--pipe"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.spawn().expect("the program starts");
        let (ask, hear) = (child.stdin.take(), BufReader::new(child.stdout.take().expect("its answers")));
        Pipe { child, ask, hear }
    }

    fn write(&mut self, line: &str) {
        writeln!(self.ask.as_mut().expect("it is open"), "{line}").expect("the program reads");
    }

    fn hear(&mut self) -> Value {
        let mut line = String::new();
        self.hear.read_line(&mut line).expect("an answer");
        serde_json::from_str(&line).unwrap_or_else(|_| panic!("no JSON: {line:?}"))
    }

    fn ask(&mut self, ask: &Value) -> Value {
        self.write(&ask.to_string());
        self.hear()
    }

    /// The client closes its end, and the program ends with it.
    fn close(mut self) {
        drop(self.ask.take());
        assert!(self.child.wait().expect("it ends").success());
    }
}

fn linked() -> World {
    let world = world!().with_reporter();
    world.sync();
    world
}

#[test]
fn the_window_pauses_a_repository_and_lets_it_go_on_as_the_commands_do() {
    let world = linked();
    let mut pipe = Pipe::open(&world);
    let paused = |answer: &Value| answer["answer"]["repos"][0]["paused"].clone();
    let shown = pipe.ask(&json!({"id": 1, "ask": "repositories"}));
    assert_eq!((&shown["id"], &shown["answer"]["repos"][0]["repo"], paused(&shown)), (&json!(1), &json!("demo"), json!(false)));
    let said = pipe.ask(&json!({"id": 2, "ask": "pause", "repo": "demo"}));
    assert_eq!(said, json!({"id": 2, "answer": {"done": "demo: paused"}}));
    assert!(world.path("state/paused/demo").exists() || world.pulsar(&["status", "demo"]).out.contains("paused"));
    assert_eq!(paused(&pipe.ask(&json!({"id": 3, "ask": "repositories"}))), json!(true));
    // The reason that the window showed is an old one: the person decides on another.
    let old = pipe.ask(&json!({"id": 4, "ask": "resume", "repo": "demo", "reason": "the budget is spent"}));
    assert!(old["fault"].as_str().is_some_and(|why| why.contains("another one now")), "{old}");
    let said = pipe.ask(&json!({"id": 5, "ask": "resume", "repo": "demo", "reason": ""}));
    assert_eq!(said, json!({"id": 5, "answer": {"done": "demo: resumed"}}));
    assert_eq!(paused(&pipe.ask(&json!({"id": 6, "ask": "repositories"}))), json!(false));
    pipe.close();
}

#[test]
fn the_window_moves_a_repository_to_an_account_that_it_was_offered_and_to_no_other() {
    let world = linked();
    for folder in ["home/.claude", "home/.claude-two", "home/elsewhere"] {
        let token = json!({"claudeAiOauth": {"accessToken": "sk-ant-oat01-PLANTED0123456789"}});
        world.write(&format!("{folder}/.credentials.json"), &token.to_string());
    }
    let mut pipe = Pipe::open(&world);
    let shown = pipe.ask(&json!({"id": 1, "ask": "accounts"}));
    let (one, two) = (&shown["answer"]["repos"][0], world.path("home/.claude-two").display().to_string());
    assert_eq!((&one["repo"], &one["logged_in"], &one["others"]), (&json!("demo"), &json!(true), &json!([two])), "{shown}");
    assert!(!shown.to_string().contains("PLANTED"), "a part of a login: {shown}");
    let elsewhere = world.path("home/elsewhere").display().to_string();
    let no = pipe.ask(&json!({"id": 2, "ask": "account", "repo": "demo", "folder": elsewhere}));
    assert!(no["fault"].as_str().is_some_and(|why| why.contains("not one that this screen offers")), "{no}");
    for ask in [json!({"id": 3, "ask": "account", "repo": "", "folder": two}), json!({"id": 3, "ask": "wait", "repo": "../demo"})] {
        let no = pipe.ask(&ask);
        assert!(no["fault"].as_str().is_some_and(|why| why.contains("not linked")), "{no}");
    }
    assert!(!world.path("state/accounts/demo").exists());
    let said = pipe.ask(&json!({"id": 4, "ask": "account", "repo": "demo", "folder": two}));
    assert!(said["answer"]["done"].as_str().is_some_and(|words| words.contains("the next session")), "{said}");
    assert_eq!(pipe.ask(&json!({"id": 5, "ask": "accounts"}))["answer"]["repos"][0]["folder"], json!(two));
    pipe.close();
}

#[test]
fn the_window_checks_the_health_and_repairs_only_what_the_check_found() {
    let world = linked();
    let mut pipe = Pipe::open(&world);
    assert_eq!(pipe.ask(&json!({"id": 1, "ask": "health"})), json!({"id": 1, "answer": null}));
    let repair = json!({"id": 2, "ask": "repair", "repo": "acme/demo", "act": "labels"});
    let labels = || world.github.requests().into_iter().filter(|call| call.method == "POST" && call.path.ends_with("/labels")).count();
    assert!(pipe.ask(&repair)["fault"].is_string(), "a repair before the check");
    assert_eq!(labels(), 0);
    assert!(pipe.ask(&json!({"id": 3, "ask": "check"}))["answer"]["items"].is_array());
    let end = Instant::now() + Duration::from_secs(60);
    let found = loop {
        let shown = pipe.ask(&json!({"id": 4, "ask": "health"}));
        if shown["answer"]["running"] == json!(false) {
            break shown;
        }
        assert!(Instant::now() < end, "the check does not end: {shown}");
        sleep(Duration::from_millis(50));
    };
    let items = found["answer"]["items"].as_array().expect("items");
    assert!(items.iter().any(|item| item["repo"] == "acme/demo" && item["repair"] == "labels"), "{found}");
    for (repo, act) in [("acme/other", "labels"), ("demo", "labels"), ("acme/demo", "all")] {
        let no = pipe.ask(&json!({"id": 5, "ask": "repair", "repo": repo, "act": act}));
        assert!(no["fault"].is_string(), "{repo} {act}: {no}");
    }
    assert_eq!(labels(), 0);
    assert_eq!(pipe.ask(&repair)["answer"]["done"], json!("Repaired."));
    assert!(labels() > 0, "the repair made no label");
    pipe.close();
}

#[test]
fn a_question_that_the_window_does_not_have_changes_nothing() {
    let world = linked();
    let mut pipe = Pipe::open(&world);
    for line in [
        "",
        "pause demo",
        "[]",
        r#"{"id":1,"ask":"remove","repo":"demo"}"#,
        r#"{"id":1,"ask":"accept","repo":"demo"}"#,
        r#"{"id":1,"ask":"pause","repo":"demo","all":true}"#,
        r#"{"id":1,"ask":"pause","repo":["demo"]}"#,
        r#"{"ask":"pause","repo":"demo"}"#,
        r#"{"id":-1,"ask":"pause","repo":"demo"}"#,
    ] {
        pipe.write(line);
        assert_eq!(pipe.hear(), json!({"id": null, "fault": "this pulsar does not know that question"}), "{line}");
    }
    for repo in ["", "other", "../demo", "demo/../demo", "demo\u{0}"] {
        let said = pipe.ask(&json!({"id": 1, "ask": "pause", "repo": repo}));
        assert!(said["fault"].is_string() && said["answer"].is_null(), "{repo:?}: {said}");
    }
    let shown = pipe.ask(&json!({"id": 2, "ask": "repositories"}));
    assert_eq!(shown["answer"]["repos"][0]["paused"], json!(false));
    pipe.close();

    // A line without an end, and one that is too long, are no question.
    let mut pipe = Pipe::open(&world);
    write!(pipe.ask.as_mut().expect("open"), r#"{{"id":1,"ask":"pause","repo":"demo"}}"#).expect("the program reads");
    pipe.close();
    let mut pipe = Pipe::open(&world);
    let long = format!(r#"{{"id":1,"ask":"pause","repo":"demo"{}}}"#, " ".repeat(20_000));
    let _ = writeln!(pipe.ask.as_mut().expect("open"), "{long}");
    pipe.close();
    let mut pipe = Pipe::open(&world);
    let shown = pipe.ask(&json!({"id": 3, "ask": "repositories"}));
    assert_eq!(shown["answer"]["repos"][0]["paused"], json!(false));
    pipe.close();
}

#[test]
fn a_session_of_an_agent_gets_no_pipe() {
    let mut world = linked();
    world.set("PULSAR_CAN", "code");
    let ran = world.pulsar(&["open", "--pipe"]);
    assert!(ran.code != Some(0) && ran.out.is_empty() && ran.err.contains("an agent session does not run it"), "{ran:?}");
}
