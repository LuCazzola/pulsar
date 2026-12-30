//! The screen Board of the local app, asked as its page asks it: the board of `pulsar board`, the handover of
//! `pulsar handover`, the line of `pulsar tell` and the order of `pulsar order`.
use std::thread;

use contract::Stage;
use contract::github::{bot, owner, stranger};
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

/// Whether it was done, and the lines, of a request that tells or orders.
fn said(body: &str) -> (bool, Vec<String>) {
    let answer: Value = serde_json::from_str(body).unwrap_or_else(|_| panic!("an answer: {body}"));
    let lines = answer["lines"].as_array().expect("lines").iter().filter_map(Value::as_str).map(str::to_string).collect();
    (answer["ok"] == json!(true), lines)
}

/// "Tell the squad", as the page sends it: the task and the squad in headers, the text as the body.
fn tell(app: &App, task: &str, squad: &str, text: &str) -> (u16, String) {
    let length = text.len().to_string();
    let headers = [("X-Session", app.session.as_str()), ("X-Task", task), ("X-Squad", squad), ("Content-Length", &length)];
    let body = app.post("/tell?repo=demo", &headers, text);
    (if body.starts_with('{') { 200 } else { 404 }, body)
}

/// "Goes first", as the page sends it: the task that waits, and the one that goes first.
fn order(app: &App, task: &str, first: &str) -> (bool, Vec<String>) {
    let (status, body) = app.request("POST", "/order?repo=demo", &[("X-Session", &app.session), ("X-Task", task), ("X-First", first)]);
    assert_eq!(status, 200, "{body}");
    said(&body)
}

fn holds(stage: &Stage) -> String {
    let ran = stage.world.pulsar(&["told"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    ran.out.trim().to_string()
}

/// Two open tasks, #5 and #4.
fn two() -> Stage {
    let stage = stage();
    for number in [4, 5] {
        stage.issue(number, bot(), &["ready-for-agent"]);
        stage.comments(number, &[]);
    }
    stage.pulls(&[]);
    stage
}

/// Covers: open
#[test]
fn the_app_tells_a_squad_one_line_as_the_command_does_and_once_for_two_presses() {
    let mut stage = two();
    let app = App::open(&mut stage.world);
    let both = thread::scope(|scope| {
        let press = || said(&tell(&app, "5", "day", "keep the old\r\n<b>name</b>\u{202e}").1);
        [scope.spawn(press), scope.spawn(press)].map(|one| one.join().expect("an answer"))
    });
    assert!(both.iter().all(|(ok, _)| *ok), "{both:?}");
    assert_eq!(holds(&stage), "t1 · day · #5 · keep the old <b>name</b>?", "{both:?}");
    let lines: Vec<&String> = both.iter().flat_map(|(_, lines)| lines).collect();
    assert!(lines.iter().all(|line| line.starts_with("t1: day ") && line.contains("#5")), "{lines:?}");
    assert!(lines.iter().any(|line| line.contains("at once") && line.contains("next request")), "{lines:?}");

    // The list of the squads has it at once.
    let (status, body) = app.request("GET", "/look?repo=demo", &[("X-Session", &app.session)]);
    assert_eq!(status, 200, "{body}");
    let state: Value = serde_json::from_str(&body).expect("the state");
    assert_eq!((&state["standing"][0]["id"], &state["standing"][0]["squad"]), (&json!("t1"), &json!("day")), "{state}");

    // The screen knows the squads of this computer, and how long a text can be.
    let shown = board(&app);
    assert_eq!(shown["most"], json!(500), "{shown}");
    let squads = shown["squads"].as_array().expect("squads");
    assert!(squads.contains(&json!("day")) && squads.contains(&json!("night")), "{squads:?}");
}

/// Covers: open
#[test]
fn the_words_of_the_supervisor_are_not_told_already_for_the_person() {
    let mut stage = two();
    // The supervisor said the same words to the same squad, about the same task.
    let by = json!({"kind": "first", "why": "one file", "session": "s"});
    let line = json!({"id": "t1", "squad": "day", "task": 5, "text": "take it first", "at": 1, "supervisor": by});
    stage.world.write("state/told/demo.json", &json!({"last": 1, "all": [line]}).to_string());
    let app = App::open(&mut stage.world);
    let (ok, lines) = said(&tell(&app, "5", "day", "take it first").1);
    assert!(ok && lines[0].starts_with("t2: day "), "{lines:?}");
    let held = holds(&stage);
    assert!(held.contains("t2 · day · #5 · take it first") && held.contains("from the supervisor"), "{held}");
}

/// Covers: open
#[test]
fn a_text_that_the_command_refuses_is_refused_in_its_words_and_nothing_is_told() {
    let mut stage = two();
    stage.issue(66, stranger(), &["ready-for-agent"]);
    let mut closed = stage.issue(7, bot(), &[]);
    closed["state"] = "closed".into();
    stage.world.github.answer("GET /repos/acme/demo/issues/7", 200, closed);
    let app = App::open(&mut stage.world);
    let long = "x".repeat(501);
    let cases = [
        ("5", "day", ""),
        ("5", "day", " \n "),
        ("5", "day", long.as_str()),
        ("5", "nobody", "one"),
        ("66", "day", "one"),
        ("7", "day", "one"),
    ];
    for (task, squad, text) in cases {
        let (ok, lines) = said(&tell(&app, task, squad, text).1);
        let command = stage.world.pulsar(&["tell", squad, task, text]);
        assert!(!ok && command.code == Some(1) && command.err.contains(&lines[0]), "{task} {squad}: {lines:?} {command:?}");
    }
    assert_eq!(holds(&stage), "no text holds");
    // A repository that is not here.
    let headers = [("X-Session", app.session.as_str()), ("X-Task", "5"), ("X-Squad", "day")];
    assert_eq!(app.request("POST", "/tell?repo=other", &headers).0, 404);
}

/// Covers: open
#[test]
fn a_task_goes_first_from_the_app_with_the_words_of_the_command() {
    let mut stage = two();
    let app = App::open(&mut stage.world);
    let (ok, lines) = order(&app, "5", "4");
    assert!(ok && lines[0].starts_with("#5 waits for #4: nobody takes it"), "{lines:?}");
    let written = stage.sent("POST", "/issues/5/comments");
    assert_eq!(written.len(), 1, "{written:?}");
    assert_eq!(written[0]["body"], "Blocked by #4. Was: ready-for-agent.\nOrder: #4 goes first.");

    // The second press, once GitHub shows the first one.
    stage.issue(5, bot(), &["blocked"]);
    stage.comments(5, &[(owner(), written[0]["body"].as_str().expect("a text"))]);
    let (ok, lines) = order(&app, "5", "4");
    assert!(ok && lines == ["#5 waits for #4 already"], "{lines:?}");
    // A circle is refused in the words of the command, and nothing changes.
    let before = stage.seen();
    let (ok, lines) = order(&app, "4", "5");
    let command = stage.world.pulsar(&["order", "4", "5"]);
    assert!(!ok && lines[0].contains("circle") && command.err.contains(&lines[0]), "{lines:?} {command:?}");
    assert_eq!(stage.seen().1, before.1, "nothing was written to GitHub");
}

/// Covers: open
#[test]
fn an_order_with_what_is_no_open_task_changes_nothing() {
    let mut stage = two();
    stage.issue(66, stranger(), &["ready-for-agent"]);
    let mut pull = stage.issue(8, bot(), &[]);
    pull["pull_request"] = json!({});
    stage.world.github.answer("GET /repos/acme/demo/issues/8", 200, pull);
    let mut closed = stage.issue(7, bot(), &[]);
    closed["state"] = "closed".into();
    stage.world.github.answer("GET /repos/acme/demo/issues/7", 200, closed);
    let app = App::open(&mut stage.world);
    let before = stage.seen().1;
    for (task, first) in [("5", "66"), ("66", "5"), ("5", "8"), ("5", "7"), ("7", "5"), ("5", "5")] {
        let (ok, lines) = order(&app, task, first);
        let command = stage.world.pulsar(&["order", task, first]);
        assert!(!ok && command.code == Some(1) && command.err.contains(&lines[0]), "{task} {first}: {lines:?} {command:?}");
    }
    assert_eq!(stage.seen().1, before, "nothing was written to GitHub");
}

/// Covers: open
#[test]
fn only_the_person_at_the_app_tells_and_orders() {
    let mut stage = two();
    let app = App::open(&mut stage.world);
    let before = stage.seen().1;
    let headers = [("X-Session", app.session.as_str()), ("X-Task", "5"), ("X-Squad", "day"), ("X-First", "4")];
    for address in ["/tell?repo=demo", "/order?repo=demo"] {
        let mut asked = headers.to_vec();
        asked.push(("Origin", "https://evil.example"));
        assert_eq!(app.request("POST", address, &asked).0, 404, "another site: {address}");
        assert_eq!(app.request("POST", address, &headers[1..]).0, 404, "no session: {address}");
        assert_eq!(app.request("GET", address, &headers).0, 404, "a plain look: {address}");
    }
    // The page of the phone has no such request.
    for act in ["tell", "order"] {
        let body = json!({"v": 1, "id": "00000000-0000-4000-8000-000000000000", "made": "2026-12-28T07:00:00Z", "do": act, "task": 5, "squad": "day", "first": 4, "text": "one"});
        let (_, answer) = app.send_body("/request?repo=demo", &body.to_string());
        assert!(answer.contains("\"ok\":false"), "{answer}");
    }
    // A session of an agent opens no app, so it has no session of it.
    stage.session("gardener", vec![refused("pulsar open"), refused("pulsar tell day 5 one"), refused("pulsar order 5 4")]);
    assert_eq!(holds(&stage), "no text holds");
    assert_eq!(stage.seen().1, before, "nothing was written to GitHub");
}

/// Covers: open
#[test]
fn two_presses_at_once_on_goes_first_give_one_order() {
    let mut stage = two();
    let app = App::open(&mut stage.world);
    let both = thread::scope(|scope| {
        let press = || order(&app, "5", "4");
        let presses = [scope.spawn(press), scope.spawn(press)];
        // GitHub shows the order once the first press is through with its writes: the label comes after the comment.
        let done = (0..3000).any(|_| {
            thread::sleep(std::time::Duration::from_millis(1));
            stage.seen().1.iter().any(|one| one == "PATCH /repos/acme/demo/issues/5")
        });
        assert!(done, "no order: {:?}", stage.seen().1);
        let written = stage.sent("POST", "/issues/5/comments");
        stage.comments(5, &[(owner(), written[0]["body"].as_str().expect("a text"))]);
        presses.map(|one| one.join().expect("an answer"))
    });
    assert!(both.iter().all(|(ok, _)| *ok), "{both:?}");
    assert_eq!(stage.sent("POST", "/issues/5/comments").len(), 1, "{both:?} {:?}", stage.seen().1);
}
