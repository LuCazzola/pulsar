//! `pulsar open --pipe`, which the window of the Pulsar client starts: what it answers, and what it refuses.
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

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
