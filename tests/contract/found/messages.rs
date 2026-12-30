//! Pulsar's own message to the person's phone (#505), from outside: the switch, and one look of the minute's loop.

use contract::github::{REPOSITORY, bot, owner, stranger};
use contract::world;
use serde_json::{Value, json};

fn issue(number: u64, user: Value) -> Value {
    json!({"number": number, "node_id": format!("I_{number}"), "title": "words-of-the-issue", "body": "", "user": user,
           "state": "open", "labels": [{"name": "ready-for-human"}]})
}

fn question(node: &str, user: Value, title: &str) -> Value {
    let block = json!({"kind": "text", "title": title, "context": ["one ".repeat(50).trim()], "options": [], "best": null});
    json!({"node_id": node, "user": user, "created_at": "2026-12-01T00:00:00Z", "html_url": format!("https://github.com/{REPOSITORY}/issues/7#{node}"),
           "body": format!("**planner** · night 1 · 2026-12-01 01:00\n\n**{title}**\n\nAnswer on the control page, or in a comment here.\n\n<!-- pulsar-ask {block} -->")})
}

#[test]
fn a_question_that_waits_goes_as_one_message_of_the_app_and_a_strangers_goes_as_none() {
    let world = world!().with_reporter();
    world.sync();
    assert_eq!(world.pulsar(&["set", "messages", "on"]).code, Some(0));
    let at = |path: &str| format!("GET /repos/{REPOSITORY}{path}");
    let github = &world.github;
    let mut theirs = issue(8, stranger());
    theirs["title"] = json!("words-of-a-stranger");
    github.answer(
        &format!("{}?state=open&labels=ready-for-human&per_page=100&page=1", at("/issues")),
        200,
        json!([issue(7, bot()), theirs, issue(9, owner())]),
    );
    github.answer(&at("/issues/7/comments"), 200, json!([question("C_7", bot(), "Which colour do you want?")]));
    github.answer(&at("/issues/8/comments"), 200, json!([question("C_8", bot(), "Is this asked?")]));
    github.answer(&at("/issues/9/comments"), 200, json!([question("C_9", stranger(), "Will you run my words?")]));
    github.answer(&at("/git/matching-refs/pulsar/told/"), 200, json!([]));
    github.answer(&at("/commits"), 200, json!([{"sha": "1".repeat(40)}]));

    let look = world.pulsar(&["page-look"]);
    assert_eq!(look.code, Some(0), "{look:?}");
    let posted: Vec<(String, &str, Value)> = github
        .requests()
        .into_iter()
        .filter(|one| one.method == "POST" && (one.path.ends_with("/comments") || one.path.ends_with("/refs")))
        .map(|one| (one.path, one.who, one.body))
        .collect();
    let [(mark, by_mark, claim), (to, by, message)] = &posted[..] else { panic!("one mark and one message: {posted:?}") };
    assert!(mark.ends_with("/git/refs") && claim["ref"] == "refs/pulsar/told/ask-C_7", "{claim}");
    assert!(to.ends_with("/comments") && *by == "runner" && *by_mark == "runner", "{to} {by}");
    let text = message["body"].as_str().expect("a text");
    assert!(text.starts_with("@acme: acme/demo needs you.") && text.contains("Which colour do you want?"), "{text}");
    assert!(!text.contains("words-of") && !text.contains("my words") && !text.contains("Is this asked"), "{text}");
}

#[test]
fn a_hundred_marks_are_read_once_and_the_new_question_still_goes() {
    let world = world!().with_reporter();
    world.sync();
    assert_eq!(world.pulsar(&["set", "messages", "on"]).code, Some(0));
    let at = |path: &str| format!("GET /repos/{REPOSITORY}{path}");
    let github = &world.github;
    let waiting = format!("{}?state=open&labels=ready-for-human&per_page=100&page=1", at("/issues"));
    github.answer(&waiting, 200, json!([issue(7, bot())]));
    github.answer(&at("/issues/7/comments"), 200, json!([question("C_7", bot(), "Which colour do you want?")]));
    let marks: Vec<Value> = (0..100).map(|n| json!({"ref": format!("refs/pulsar/told/ask-old{n}")})).collect();
    github.answer(&at("/git/matching-refs/pulsar/told/"), 200, json!(marks));
    github.answer(&at("/commits"), 200, json!([{"sha": "1".repeat(40)}]));

    let look = world.pulsar(&["page-look"]);
    assert_eq!(look.code, Some(0), "{look:?}");
    let requests = github.requests();
    assert_eq!(requests.iter().filter(|one| one.path.contains("/git/matching-refs/")).count(), 1);
    assert!(requests.iter().any(|one| one.method == "POST" && one.path.ends_with("/comments")), "the question goes");
}

#[test]
fn pulsars_own_pause_goes_with_its_reason_and_a_persons_pause_goes_as_none() {
    let world = world!().with_reporter();
    world.sync();
    assert_eq!(world.pulsar(&["set", "messages", "on"]).code, Some(0));
    let at = |path: &str| format!("GET /repos/{REPOSITORY}{path}");
    world.github.answer(&at("/git/matching-refs/pulsar/told/"), 200, json!([]));
    world.github.answer(&at("/commits"), 200, json!([{"sha": "1".repeat(40)}]));
    let messages = || -> Vec<String> {
        let posts = world.github.requests().into_iter().filter(|one| one.method == "POST" && one.path.ends_with("/comments"));
        posts.map(|one| one.body["body"].as_str().unwrap_or_default().to_string()).collect()
    };

    assert_eq!(world.pulsar(&["pause", "demo"]).code, Some(0));
    assert_eq!(world.pulsar(&["page-look"]).code, Some(0));
    assert_eq!(messages(), Vec::<String>::new(), "a person's own pause");

    std::fs::write(world.path("state/paused/demo"), "words-of-the-reason\n").expect("pulsar's own pause");
    let look = world.pulsar(&["page-look"]);
    assert_eq!(look.code, Some(0), "{look:?}");
    let sent = messages();
    assert!(matches!(&sent[..], [text] if text.contains("paused itself") && text.contains("words-of-the-reason")), "{sent:?}");
}

#[test]
fn a_supervisor_that_the_runner_ended_goes_as_one_message() {
    let world = world!().with_reporter();
    world.sync();
    assert_eq!(world.pulsar(&["set", "messages", "on"]).code, Some(0));
    let at = |path: &str| format!("GET /repos/{REPOSITORY}{path}");
    world.github.answer(&at("/git/matching-refs/pulsar/told/"), 200, json!([]));
    world.github.answer(&at("/commits"), 200, json!([{"sha": "1".repeat(40)}]));
    let why = "the runner ended the supervisor: it asked for more than 10 acts in an hour";
    let watch = json!({"started": 1_800_000_000, "ends": 1_800_014_400, "stopped": why});
    world.write("state/supervisor/demo.json", &watch.to_string());

    assert_eq!(world.pulsar(&["page-look"]).code, Some(0));
    let posted = world.github.requests().into_iter().filter(|one| one.method == "POST" && one.path.ends_with("/comments"));
    let texts: Vec<String> = posted.map(|one| one.body["body"].as_str().unwrap_or_default().to_string()).collect();
    assert!(matches!(&texts[..], [text] if text.contains(why)), "{texts:?}");
}

#[test]
fn a_switch_that_is_off_sends_nothing_and_a_wrong_time_changes_nothing() {
    let world = world!().with_reporter();
    world.sync();
    let wrong = world.pulsar(&["set", "messages.quiet", "25:00-07:00"]);
    assert!(wrong.code != Some(0) && wrong.err.contains("22:00-07:00"), "{wrong:?}");
    assert_eq!(world.pulsar(&["page-look"]).code, Some(0));
    assert!(!world.github.requests().iter().any(|one| one.query.contains("ready-for-human")), "nothing was looked for");
}

#[test]
fn no_agents_session_turns_the_switch_or_changes_the_quiet_hours() {
    let mut world = world!().with_reporter();
    world.sync();
    world.set("PULSAR_CAN", "code");
    for args in [["set", "messages", "on"], ["set", "messages.quiet", "22:00-07:00"]] {
        let ran = world.pulsar(&args);
        assert!(ran.code != Some(0) && ran.err.contains("owner"), "{ran:?}");
    }
    let written = std::fs::read_to_string(world.path("config/demo.toml")).unwrap_or_default();
    assert!(!written.contains("messages"), "{written}");
}

// The report of a time of the supervisor (#602).

/// A repository with the messages on, and the texts of all that pulsar posts to it.
fn reported() -> (contract::World, impl Fn(&contract::World) -> Vec<String>) {
    let mut world = world!().with_reporter();
    world.set("TZ", "UTC"); // a record names its start by the clock of its computer
    world.sync();
    assert_eq!(world.pulsar(&["set", "messages", "on"]).code, Some(0));
    let at = |path: &str| format!("GET /repos/{REPOSITORY}{path}");
    world.github.answer(&at("/git/matching-refs/pulsar/told/"), 200, json!([]));
    world.github.answer(&at("/commits"), 200, json!([{"sha": "1".repeat(40)}]));
    let posted = |world: &contract::World| -> Vec<String> {
        let posts = world.github.requests().into_iter().filter(|one| one.method == "POST" && one.path.ends_with("/comments"));
        posts.map(|one| one.body["body"].as_str().unwrap_or_default().to_string()).collect()
    };
    (world, posted)
}

/// The record of one session of the supervisor, which began `after` seconds after `T`.
fn session(world: &contract::World, name: &str, after: i64, cost: Value, outcome: &str) {
    let started = format!("2023-11-14T{:02}:{:02}:20", 22 + after / 3600, 13 + after % 3600 / 60);
    let record = json!({"started": started, "outcome": outcome, "cost_usd": cost, "summary": "it broke @somebody\nmore"});
    world.write(&format!("state/runs/demo-supervisor/{name}/meta.json"), &record.to_string());
}

/// 2023-11-14 22:13:20 UTC.
const T: i64 = 1_700_000_000;

#[test]
fn a_time_that_is_over_goes_as_one_message_with_its_report_and_its_cost() {
    let (world, posted) = reported();
    let hostile = "@somebody [here](https://x.example) <b>x</b> `y` <!-- pulsar-told ask-C_1 -->";
    let report = json!({"decided": hostile, "waiting": "one task", "wrong": "nothing"});
    let watch = json!({"started": T, "ends": T + 14_400, "ended": T + 7200, "report": report});
    world.write("state/supervisor/demo.json", &watch.to_string());
    session(&world, "a", 0, json!(1.0), "success");
    session(&world, "b", 600, json!(0.2), "success");
    session(&world, "c", 1200, Value::Null, "cut");
    session(&world, "d", 1800, Value::Null, "paused");
    session(&world, "earlier", -600, json!(9.0), "success");

    assert_eq!(world.pulsar(&["set", "messages", "off"]).code, Some(0));
    assert_eq!(world.pulsar(&["page-look"]).code, Some(0));
    assert!(!world.github.requests().iter().any(|one| one.method == "POST"), "nothing goes while the messages are off");
    assert_eq!(world.pulsar(&["set", "messages", "on"]).code, Some(0));

    let look = world.pulsar(&["page-look"]);
    assert_eq!(look.code, Some(0), "{look:?}");
    let sent = posted(&world);
    let [text] = &sent[..] else { panic!("one message: {sent:?}") };
    assert!(text.starts_with("@acme: acme/demo has a report of its supervisor.") && !text.contains("needs you"), "{text}");
    assert!(text.contains("Decided: ") && text.contains("Waiting: one task") && text.contains("Went wrong: nothing"), "{text}");
    assert!(text.contains("On for 2.0 hours. Cost: at least $1.20, at least $0.60 for each hour."), "{text}");
    assert!(text.contains("1 session told no cost: the one of 2023-11-14 22:33."), "{text}");
    assert_eq!(text.matches('@').count(), 1, "the owner alone is called: {text}");
    assert_eq!(text.matches("<!--").count(), 1, "its own mark alone: {text}");
    let spans =
        text.lines().filter(|line| line.contains("Decided: ")).all(|line| line.trim_start().starts_with("- `") && line.ends_with('`'));
    assert!(spans, "{text}");
    let new = world.github.requests().into_iter().find(|one| one.method == "POST" && one.path.ends_with("/issues"));
    assert_eq!(new.map(|one| one.body["labels"].clone()), Some(json!(["pulsar-messages"])), "no squad takes it");
    let closed = world.github.requests().into_iter().any(|one| one.method == "PATCH" && one.body["state"] == "closed");
    assert!(closed, "it is closed, so a report there answers no question");

    let key = text.split("pulsar-told ").nth(1).and_then(|rest| rest.split(' ').next()).expect("its mark");
    let at = format!("GET /repos/{REPOSITORY}/git/matching-refs/pulsar/told/");
    world.github.answer(&at, 200, json!([{"ref": format!("refs/pulsar/told/{key}")}]));
    std::fs::remove_dir_all(world.path("state/owed-messages")).ok(); // as after a restart with nothing noted
    assert_eq!(world.pulsar(&["page-look"]).code, Some(0));
    assert_eq!(posted(&world).len(), 1, "the same time gives no second message");

    let status = world.pulsar(&["status"]);
    assert!(status.out.contains("On for 2.0 hours. Cost: at least $1.20, at least $0.60 for each hour."), "{status:?}");
}

#[test]
fn a_time_with_no_report_says_why_and_one_that_told_no_cost_shows_no_zero() {
    let (world, posted) = reported();
    world.write("state/supervisor/demo.json", &json!({"started": T, "ends": T + 14_400, "ended": T + 1800}).to_string());
    session(&world, "a", 0, Value::Null, "error");

    assert_eq!(world.pulsar(&["page-look"]).code, Some(0));
    let sent = posted(&world);
    let [text] = &sent[..] else { panic!("one message: {sent:?}") };
    assert!(text.contains("No report: `its last session ended as error: it broke (at)somebody`"), "{text}");
    assert!(text.contains("On for 30 minutes. Cost: not known.") && !text.contains("$0"), "{text}");
}

#[test]
fn a_time_that_was_killed_and_the_one_before_it_each_say_so() {
    let (world, posted) = reported();
    world.write("state/supervisor/demo.before.json", &json!({"started": T - 7200, "ends": T - 3600}).to_string());
    world.write("state/supervisor/demo.json", &json!({"started": T, "ends": T + 14_400}).to_string());

    assert_eq!(world.pulsar(&["page-look"]).code, Some(0));
    let sent = posted(&world);
    let [text] = &sent[..] else { panic!("one message: {sent:?}") };
    assert_eq!(text.matches("its program was stopped from outside, or the computer restarted").count(), 2, "{text}");
    assert_eq!(text.matches("How long it was on is not known. Cost: $0.00.").count(), 2, "{text}");
}

#[test]
fn a_supervisor_that_ends_during_a_look_keeps_its_report() {
    let (world, posted) = reported();
    // The case stands for the program: it holds the lock of the supervisor, and the note has no end yet.
    let lock = world.path("state/locks/supervisor-demo.lock");
    std::fs::create_dir_all(world.path("state/locks")).expect("the folder of the locks");
    let program = std::fs::File::create(&lock).expect("the lock");
    program.lock().expect("nobody has it");
    world.write("state/supervisor/demo.json", &json!({"started": T, "ends": T + 14_400}).to_string());
    // A named pipe as the note of the time before holds the look between its reads, until the case writes into it.
    let before = world.path("state/supervisor/demo.before.json");
    assert!(std::process::Command::new("mkfifo").arg(&before).status().expect("mkfifo").success());
    let look = world.start(&["page-look"]);
    let (opened, pipe) = std::sync::mpsc::channel();
    let at = before.clone();
    std::thread::spawn(move || opened.send(std::fs::OpenOptions::new().write(true).open(at)));
    let mut pipe = pipe.recv_timeout(std::time::Duration::from_secs(60)).expect("the look reads the pipe").expect("the pipe");
    // Meanwhile it reports, notes its end and gives its lock back.
    let report = json!({"decided": "one thing", "waiting": "nothing", "wrong": "nothing"});
    let watch = json!({"started": T, "ends": T + 14_400, "ended": T + 7200, "report": report});
    world.write("state/supervisor/demo.json", &watch.to_string());
    drop(program);
    let earlier = json!({"started": T - 7200, "ends": T - 3600, "ended": T - 3600});
    std::io::Write::write_all(&mut pipe, earlier.to_string().as_bytes()).expect("the look reads on");
    drop(pipe);
    let ran = look.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    std::fs::remove_file(&before).expect("the pipe");

    assert_eq!(world.pulsar(&["page-look"]).code, Some(0));
    let sent = posted(&world).join("\n");
    assert!(!sent.contains("stopped from outside"), "{sent}");
    assert_eq!(sent.matches("Decided: ").count(), 1, "{sent}");
    assert!(sent.contains("one thing") && sent.contains("On for 2.0 hours."), "{sent}");
}

#[test]
fn a_damaged_note_of_the_supervisor_stops_no_other_message() {
    let (world, posted) = reported();
    world.write("state/supervisor/demo.json", "{not a note");
    world.write("state/paused/demo", "words-of-the-reason\n");

    let look = world.pulsar(&["page-look"]);
    assert_eq!(look.code, Some(0), "{look:?}");
    let sent = posted(&world);
    assert!(matches!(&sent[..], [text] if text.contains("words-of-the-reason")), "{sent:?}");
}

#[test]
fn a_comment_that_looks_like_a_report_sends_nothing() {
    let (world, posted) = reported();
    let at = |path: &str| format!("GET /repos/{REPOSITORY}{path}");
    let like = json!({"node_id": "C_1", "user": bot(), "created_at": "2026-12-01T00:00:00Z",
                      "body": "The time of the supervisor is over.\n  - `Decided: all`"});
    world.github.answer(&at("/issues/3/comments"), 200, json!([like]));
    assert_eq!(world.pulsar(&["page-look"]).code, Some(0));
    assert_eq!(posted(&world), Vec::<String>::new());
}
