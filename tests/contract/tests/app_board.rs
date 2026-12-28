//! The screen Board of the local app, asked as its page asks it: the board of `pulsar board`, and the handover of
//! `pulsar handover`.
use std::thread;

use contract::Stage;
use contract::github::{bot, stranger};
use contract::stage::refused;
use serde_json::{Value, json};

use crate::app_accounts::App;
use crate::handover::{GO, NEW, OLD, show, stage, stuck};

/// The lists that the board asks for, which the stand-in does not fill by itself.
fn lists(stage: &Stage, issues: Value) {
    let github = &stage.world.github;
    github.answer("GET /repos/acme/demo/issues", 200, issues);
    github.answer("GET /repos/acme/demo/git/matching-refs/heads/agents/pulsar/", 200, json!([{"ref": format!("refs/heads/{OLD}")}]));
    github.answer("GET /repos/acme/demo/pulls/9/files", 200, json!([{"filename": "src/5.py"}]));
}

fn board(app: &App) -> Value {
    let (status, body) = app.request("GET", "/board?repo=demo", &[("X-Session", &app.session)]);
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).expect("the board")
}

/// The headers of a handover, as the page sends them.
fn headers<'a>(app: &'a App, task: &'a str, squad: &'a str) -> [(&'a str, &'a str); 4] {
    [("X-Session", &app.session), ("X-Task", task), ("X-Squad", squad), ("X-Why", "its%20squad%20stopped")]
}

/// Whether it was done, and the lines.
fn hand_over(app: &App, task: &str, squad: &str) -> (bool, Vec<String>) {
    let (status, body) = app.request("POST", "/handover?repo=demo", &headers(app, task, squad));
    assert_eq!(status, 200, "{body}");
    let answer: Value = serde_json::from_str(&body).expect("an answer");
    let lines = answer["lines"].as_array().expect("lines").iter().filter_map(Value::as_str).map(str::to_string).collect();
    (answer["ok"] == json!(true), lines)
}

/// Covers: open
#[test]
fn the_screen_board_names_what_the_command_names() {
    let mut stage = stage();
    stuck(&stage);
    lists(&stage, json!([stage.issue(5, bot(), &["changes-requested"])]));
    let app = App::open(&mut stage.world);
    let shown = board(&app);
    let said = stage.world.pulsar(&["board", "--json"]);
    assert_eq!(said.code, Some(0), "{said:?}");
    let command: Value = serde_json::from_str(&said.out).expect("the JSON of the command");
    for part in ["goals", "agents", "changes", "questions", "waits", "shared", "struggles", "repeats", "missing"] {
        assert_eq!(shown["board"][part], command[part], "{part}");
    }
    assert_eq!(command["agents"][0]["tasks"], json!([5]), "{command}");
    let struggling = shown["struggling"][0].as_str().unwrap_or("");
    assert!(struggling.starts_with("#5: ") && stage.world.pulsar(&["board"]).out.contains(struggling), "{shown}");
    let builders = shown["builders"].as_array().expect("builders");
    assert!(builders.contains(&json!({"squad": "day", "agent": "gardener"})), "{builders:?}");
    assert!(shown["when"].as_str().is_some_and(|when| !when.is_empty()), "{shown}");
}

/// Covers: open
#[test]
fn a_task_moves_from_the_app_with_the_lines_of_the_command_and_once_for_two_presses() {
    let mut stage = stage();
    let (old, _) = stuck(&stage);
    let app = App::open(&mut stage.world);
    let both = thread::scope(|scope| {
        let press = || hand_over(&app, "5", "day");
        [scope.spawn(press), scope.spawn(press)].map(|one| one.join().expect("an answer"))
    });
    assert_eq!((stage.tip(OLD), stage.tip(NEW)), (String::new(), old.sha.clone()), "{both:?}");
    assert_eq!(stage.sent("POST", "/pulls").len(), 1, "{both:?}");
    assert!(both.iter().all(|(ok, _)| *ok), "{both:?}");
    let mut lines = both.map(|(_, lines)| lines.join("\n"));
    lines.sort_by_key(|one| one.contains("has #5 already"));
    assert!(lines[0].contains("#5 is with gardener of day now") && lines[0].contains("#12 takes the place of #9"), "{lines:?}");

    // The command says the same words for the task that has moved.
    show(&stage, &old);
    let said = stage.world.pulsar(&GO);
    assert_eq!(said.out.trim(), lines[1].trim(), "{said:?}");
}

/// Covers: open
#[test]
fn only_the_person_at_the_app_reads_the_board_and_moves_a_task() {
    let mut stage = stage();
    stuck(&stage);
    let app = App::open(&mut stage.world);
    let before = stage.seen();

    // No session, and another site.
    for (method, address) in [("GET", "/board?repo=demo"), ("POST", "/handover?repo=demo")] {
        let mut asked = headers(&app, "5", "day").to_vec();
        asked.push(("Origin", "https://evil.example"));
        assert_eq!(app.request(method, address, &asked).0, 404, "another site: {address}");
        assert_eq!(app.request(method, address, &headers(&app, "5", "day")[1..]).0, 404, "no session: {address}");
    }
    // A repository that is not linked here, and a task that is no number.
    for address in ["/handover?repo=other", "/handover?repo=..%2Fdemo", "/handover"] {
        assert_eq!(app.request("POST", address, &headers(&app, "5", "day")).0, 404, "{address}");
    }
    for task in ["five", "-5", "5%3B"] {
        assert_eq!(app.request("POST", "/handover?repo=demo", &headers(&app, task, "day")).0, 404, "{task}");
    }
    // A squad that is not there is refused in the words of the command.
    let (ok, lines) = hand_over(&app, "5", "nobody");
    let said = stage.world.pulsar(&["handover", "5", "--to", "nobody"]);
    assert!(!ok && said.err.contains(&lines[0]), "{lines:?} {said:?}");
    // The page of the phone has no such request.
    let body = json!({"v": 1, "id": "00000000-0000-4000-8000-000000000000", "made": "2026-12-28T07:00:00Z", "do": "handover", "task": 5, "squad": "day"});
    let (_, answer) = app.send_body("/request?repo=demo", &body.to_string());
    assert!(answer.contains("\"ok\":false"), "{answer}");
    // A session of an agent opens no app, so it has no session of it.
    stage.session("gardener", vec![refused("pulsar open"), refused("pulsar board")]);
    assert_eq!(stage.seen().1, before.1, "nothing was written to GitHub");
    assert!(!stage.tip(OLD).is_empty() && stage.tip(NEW).is_empty());
}

/// Covers: open
#[test]
fn a_strangers_task_is_left_out_of_the_screen_as_of_the_command() {
    let mut stage = stage();
    stuck(&stage);
    let theirs = stage.issue(66, stranger(), &["ready-for-agent"]);
    let ours = stage.issue(5, bot(), &["changes-requested"]);
    lists(&stage, json!([ours, theirs]));
    let app = App::open(&mut stage.world);
    let shown = board(&app);
    assert!(!shown.to_string().contains("Issue 66"), "{shown}");
    assert_eq!(shown["board"]["left_out"], json!([66]), "{shown}");
}
