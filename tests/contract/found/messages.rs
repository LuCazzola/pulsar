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
