//! The form of a request: what this crate says to one table of texts is what the program before it said.
use jiff::Timestamp;
use requests::Request;
use requests::shape::Id;
use serde_json::{Value, json};

const ID: &str = "00000000-1111-4222-8333-444444444444";
const NOW: &str = "2026-12-25T06:00:00Z";
const MADE: &str = "2026-12-25T05:59:00.123Z";

fn now() -> Timestamp {
    NOW.parse().expect("a time")
}

/// What this crate says to each text: why it is refused, "" when it is taken.
fn rust(texts: &[String]) -> Vec<String> {
    let id = Id::of(ID).expect("an id");
    texts
        .iter()
        .map(|text| Request::read(text.as_bytes(), &id, now(), now()).err().map_or_else(String::new, |why| why.to_string()))
        .collect()
}

/// What Python's `read_shape` said to the same texts in the same order, at commit 76a505a: each line is how many in a row got
/// one answer, then a tab and the answer. A line
/// with a count alone is for texts that were taken. A change of the tables below needs the lines for the new texts,
/// written by hand.
fn fixed() -> Vec<String> {
    let lines = include_str!("fixed/shape.txt").lines().map(|line| line.split_once('\t').unwrap_or((line, "")));
    lines.flat_map(|(count, why)| std::iter::repeat_n(why.to_string(), count.parse().expect("a count"))).collect()
}

/// Each request as the page sends it, some with more than one good value.
fn good() -> Vec<Value> {
    let (squad, talk, sum) = ("nightly", "00000000-aaaa-4bbb-8ccc-dddddddddddd", "a1".repeat(20));
    let set =
        |agent: Value, key: &str, value: Value| json!({"do": "set", "constellation": squad, "agent": agent, "key": key, "value": value});
    let mut all = vec![
        json!({"do": "pause"}),
        json!({"do": "resume"}),
        json!({"do": "answer", "ask": "issue-5", "value": "Yes,\n\tdo it", "head": sum}),
        json!({"do": "answer", "ask": "merge-20", "value": "no", "head": "b".repeat(64)}),
        set(Value::Null, "on", json!(false)),
        set(Value::Null, "schedule", json!("Mon..Fri *-*-* 04:00:00 Europe/Rome")),
        set(Value::Null, "schedule", json!("")),
        set(json!("builder"), "harness", json!("claude-code")),
        set(json!("builder"), "model", json!("opus[1m]")),
        set(json!("builder"), "effort", json!("max")),
        set(json!("builder"), "method", json!("lion")),
        set(json!("builder"), "max_minutes", json!(1440)),
        set(json!("builder"), "max_tasks", json!(1)),
        json!({"do": "constellation-add", "constellation": "mine", "does": "", "schedule": "", "agents": ["builder", "planner"]}),
        json!({"do": "constellation-agents", "constellation": squad, "agents": []}),
        json!({"do": "task-line", "number": 5, "mark": ""}),
        json!({"do": "task-line", "number": 1_000_000_000, "mark": "explore"}),
        json!({"do": "rank", "order": [[3, 4], [5]]}),
        json!({"do": "milestone-close", "number": 3}),
        json!({"do": "milestone-due", "number": 3, "due": "2099-03-01"}),
        json!({"do": "milestone-due", "number": 3, "due": ""}),
        json!({"do": "talk-start", "talk": talk, "about": "new", "wish": "Save the list"}),
        json!({"do": "talk-start", "talk": talk, "about": 3, "wish": "Save the list"}),
        json!({"do": "talk-start", "talk": talk, "about": "3", "wish": "Save the list"}),
        json!({"do": "talk-answer", "talk": talk, "count": 0, "value": "Yes"}),
        json!({"do": "ask-about", "item": "pull-30", "text": "Why?", "at": null}),
        json!({"do": "ask-about", "item": "issue-30", "text": "Why?", "at": 3.2}),
        json!({"do": "job-stop", "job": "j0123abcd"}),
        json!({"do": "job-ask", "job": "j0123abcd", "text": "How far is it?"}),
    ];
    all.extend(
        ["run-once", "stop", "stop-round", "stop-undo", "constellation-remove", "constellation-back"]
            .map(|kind| json!({"do": kind, "constellation": squad})),
    );
    all.extend(["talk-create", "talk-cancel"].map(|kind| json!({"do": kind, "talk": talk})));
    for prefer in [Value::Null, json!("fast"), json!("any"), json!("even"), json!(3)] {
        all.push(json!({"do": "restless", "constellation": squad, "until": "2026-12-25T09:00:00+02:00", "prefer": prefer}));
    }
    for one in &mut all {
        for (key, value) in [("v", json!(1)), ("id", json!(ID)), ("made", json!(MADE))] {
            one[key] = value;
        }
    }
    all
}

/// Values that some key of some request must not take.
fn strange() -> Vec<Value> {
    let texts = [
        "",
        " ",
        "x",
        "new",
        "old",
        "no",
        "../nightly",
        "nightly.toml/..",
        "nightly\n",
        "Nightly",
        "-x",
        "--help",
        "*fast",
        "slow",
        "sandbox",
        "people",
        "can",
        "account",
        "protect",
        "target",
        "on",
        "model",
        "max_tasks",
        "issue-0",
        "issue-05",
        "issue-5/../7",
        "issue-1234567890",
        "merge-20",
        "pull-30",
        "2099-02-31",
        "2099-3-01",
        "20990301",
        "2026-12-25T09:00:00",
        "2026-12-25T09:00:00Z",
        "2026-13-25T09:00:00Z",
        "2026-12-25T25:00:00Z",
        "*-*-* 04:00:00\nOnBootSec=1",
        "\u{1b}[2J",
        "a\r\nb",
        "a\u{7f}",
        "\u{0}",
        "claude-code",
        "j0123ABCD",
        "--all",
        "é",
        "\u{85}\u{a0}",
    ];
    let mut all: Vec<Value> = texts.map(Value::from).into();
    let long = [40, 41, 81, 82, 200, 201, 2000, 2001, 4000, 4001].map(|length| json!("x".repeat(length)));
    all.extend(long);
    all.extend([
        json!(null),
        json!(true),
        json!(false),
        json!(-1),
        json!(0),
        json!(1),
        json!(4),
        json!(5),
        json!(100),
        json!(101),
        json!(1000),
        json!(1001),
        json!(1441),
    ]);
    all.extend([json!(1.0), json!(1.5), json!(86400), json!(86400.5), json!(1_000_000_001), json!(u64::MAX), json!(1e300)]);
    all.extend([
        json!([]),
        json!({}),
        json!([[]]),
        json!([[3], []]),
        json!([[3], [3]]),
        json!([[3, 3]]),
        json!([[0]]),
        json!([["3"]]),
        json!([3]),
        json!({"a": 1}),
    ]);
    all.extend([
        json!(["builder", "builder"]),
        json!(["../builder"]),
        json!([1]),
        json!(vec!["a"; 13]),
        json!((0..13).map(|n| format!("a{n}")).collect::<Vec<_>>()),
    ]);
    all.push(json!((1..=101).map(|n| vec![n]).collect::<Vec<_>>()));
    all
}

#[test]
fn the_same_requests_are_taken_and_refused_as_before() {
    let mut texts: Vec<String> = Vec::new();
    let (good, strange) = (good(), strange());
    texts.extend(good.iter().map(Value::to_string));
    let taken = texts.len();
    for one in &good {
        let keys: Vec<&String> = one.as_object().expect("an object").keys().collect();
        for key in &keys {
            let mut without = one.clone();
            without.as_object_mut().expect("an object").remove(*key);
            texts.push(without.to_string());
            without["zeta"] = json!(1);
            texts.push(without.to_string());
            for value in &strange {
                let mut other = one.clone();
                other[*key] = value.clone();
                texts.push(other.to_string());
            }
        }
        for (key, value) in [
            ("alpha", json!(1)),
            ("command", json!("ls")),
            ("path", json!("/etc/passwd")),
            ("agent", Value::Null),
            (&"k".repeat(60), json!(1)),
        ] {
            let mut more = one.clone();
            if more.get(key).is_none() {
                more[key] = value;
                texts.push(more.to_string());
            }
        }
    }
    // The text itself.
    let whole = good[4].to_string();
    texts.extend([
        whole.replacen('{', r#"{"value": true, "#, 1),
        whole.replacen("false", r#"{"a": 1, "a": 2}"#, 1),
        whole[..whole.len() / 2].to_string(),
        format!("[{whole}]"),
        format!("{whole} x"),
        format!("\u{feff}{whole}"),
        whole.replacen("nightly", r"\ud800", 1),
        whole.replacen("nightly", r"nigh\u0074ly", 1),
        whole.replacen("\"v\":1", "\"v\":1.0", 1),
        "[".repeat(9000),
        String::new(),
        "null".into(),
        "7".into(),
    ]);
    // Its age.
    for made in
        ["2026-12-24T05:59:59Z", "2026-12-24T06:00:00Z", "2026-12-25T06:15:00Z", "2026-12-25T06:15:01Z", "2026-12-25T05:59:00", "yesterday"]
    {
        let mut one = good[0].clone();
        one["made"] = json!(made);
        texts.push(one.to_string());
    }
    let (rust, fixed) = (rust(&texts), fixed());
    assert_eq!(rust.len(), fixed.len(), "the table changed");
    assert!(rust[..taken].iter().all(String::is_empty), "{:?}", &rust[..taken]);
    let differ: Vec<_> = texts.iter().zip(rust.iter().zip(&fixed)).filter(|(_, (rust, fixed))| rust != fixed).collect();
    assert!(differ.is_empty(), "{} of {} differ, such as {:#?}", differ.len(), texts.len(), &differ[..differ.len().min(12)]);
    let refused = rust.iter().filter(|why| !why.is_empty()).count();
    assert!(refused > 10 * taken, "{refused} of {} were refused", texts.len());
    println!("{} requests, {refused} refused", texts.len());
}

/// Both times count: a request that somebody pushes again is as old as it was.
#[test]
fn an_old_request_stays_old_and_a_long_one_is_not_read() {
    let (id, one) = (Id::of(ID).expect("an id"), good()[0].to_string());
    let read = |text: &str, pushed: &str| Request::read(text.as_bytes(), &id, pushed.parse().expect("a time"), now()).map_err(|why| why.0);
    assert!(read(&one, NOW).is_ok());
    assert!(read(&one, "2026-12-24T05:59:59Z").is_err_and(|why| why.contains("older than 24 hours")));
    let old = one.replace(MADE, "2026-12-24T05:59:59Z");
    assert!(read(&old, NOW).is_err_and(|why| why.contains("older than 24 hours")));
    // Python takes the word, which is no JSON, and refuses the value.
    assert!(read(&one.replacen("\"v\":1", "\"v\":NaN", 1), NOW).is_err_and(|why| why.contains("not readable JSON")));
    assert!(read(&format!("{one}{}", " ".repeat(20_000)), NOW).is_err_and(|why| why.contains("too long")));
}

#[test]
fn a_page_from_before_is_told_to_load_again() {
    let from_before = json!({"v": 1, "id": ID, "made": MADE, "do": "answer", "ask": "issue-5", "value": "yes"});
    let said = rust(&[from_before.to_string()]);
    assert!(said[0].contains("Load the page again"), "{said:?}");
}

/// The program before had no news to close, so the table has no line for it.
#[test]
fn a_request_to_close_news_names_the_news_and_its_time() {
    let one =
        |news: Value, since: Value| json!({"v": 1, "id": ID, "made": MADE, "do": "news-close", "news": news, "since": since}).to_string();
    let said = rust(&[
        one(json!("settings-taken"), json!("2026-12-25T05:00:00Z")),
        one(json!("../trouble"), json!("2026-12-25T05:00:00Z")),
        one(json!(""), json!("2026-12-25T05:00:00Z")),
        one(json!("results"), json!("yesterday")),
        one(json!("results"), Value::Null),
    ]);
    let [news, since] = ["The request's news is not valid.", "The request's since is not valid."];
    assert_eq!(said, ["", news, news, since, since]);
}

#[test]
fn a_way_of_a_goal_names_only_branches_that_can_collect_work() {
    let asked = |key: &str, value: Value| {
        let mut one = json!({"v": 1, "id": ID, "made": MADE, "do": "milestone-way", "number": 3,
                             "branch": "agents/pulsar/rust", "next": "", "ask": "each change"});
        one[key] = value;
        let (id, now) = (Id::of(ID).expect("an id"), MADE.parse().expect("a time"));
        Request::read(one.to_string().as_bytes(), &id, now, now).is_ok()
    };
    assert!(asked("number", json!(3)));
    let name_of = |signs: usize| format!("agents/pulsar/{}", "a".repeat(signs - "agents/pulsar/".len()));
    for key in ["branch", "next"] {
        assert!(asked(key, json!(name_of(120))), "{key}");
        let mut one = json!({"v": 1, "id": ID, "made": MADE, "do": "milestone-way", "number": 3,
                             "branch": "", "next": "", "ask": "each change"});
        one[key] = json!(name_of(121));
        let (id, now) = (Id::of(ID).expect("an id"), MADE.parse().expect("a time"));
        let said = Request::read(one.to_string().as_bytes(), &id, now, now).expect_err("121 signs").to_string();
        assert!(said.contains(key) && said.contains("120 signs"), "{said}");
        for bad in [
            "main",
            "refs/heads/main",
            "HEAD",
            "feature/x",
            "agents/pulsar/..",
            "agents/pulsar/a..b",
            "agents/pulsar/a\u{1b}[2J",
            "agents/pulsar/a\n",
            "agents/pulsar/a\nRank: 1",
            "agents/pulsar/a\rRank: 1",
        ] {
            assert!(!asked(key, json!(bad)), "{key}: {bad:?}");
        }
    }
    assert!(!asked("ask", json!("goal done\nRank: 1")));
    assert!(!asked("zeta", json!(1)), "a key that the shape does not know");
}

/// The two requests about copies came after the program before this one, so no fixed answer has them.
#[test]
fn a_copy_is_started_and_stopped_by_a_name_that_is_a_name_and_the_limit_is_no_setting() {
    let ask = |mut one: Value| {
        for (key, value) in [("v", json!(1)), ("id", json!(ID)), ("made", json!(MADE))] {
            one[key] = value;
        }
        rust(&[one.to_string()]).remove(0)
    };
    let another =
        |name: &str| json!({"do": "another", "constellation": name, "until": "2026-12-25T09:00:00Z", "prefer": null, "after": NOW});
    let stop = |name: &str, started: &str| json!({"do": "copy-stop", "constellation": name, "started": started, "undo": false});
    assert_eq!((ask(another("squad")), ask(stop("squad-b", NOW))), (String::new(), String::new()));
    let long = "a".repeat(200);
    for name in ["../squad-b", "squad/b", "squad b", "Squad-B", "squad\n", "", long.as_str()] {
        for one in [another(name), stop(name, NOW)] {
            assert_eq!(ask(one), "The request's constellation is not valid.", "{name:?}");
        }
    }
    assert_eq!(ask(stop("squad-b", "yesterday")), "The request's started is not valid.");
    let limit = json!({"do": "set", "constellation": "squad", "agent": null, "key": "copies", "value": 9});
    assert_eq!(ask(limit), "The request's key is not valid.");
    let mut many = another("squad");
    many["copies"] = json!(9);
    assert_eq!(ask(many), "The request has the wrong keys: copies.");
}

/// The app has repairs, which are no request: a file of the state repository that asks for one is refused here, where each
/// file is read.
#[test]
fn what_only_the_app_does_is_no_request() {
    let id = "00000000-0000-4000-8000-000000000001";
    for kind in ["repair", "refresh"] {
        let one = json!({"v": 1, "id": id, "made": now().to_string(), "do": kind, "act": "labels"});
        let read = Request::read(one.to_string().as_bytes(), &Id::of(id).expect("an id"), now(), now());
        assert_eq!(read.expect_err("no request").to_string(), "Pulsar does not know this request.", "{kind}");
    }
}

/// A project of this computer is for the person at it: the phone page has no request that searches, lists or clones.
#[test]
fn no_request_of_the_page_searches_lists_or_clones() {
    let kinds = ["search", "found", "from-github", "link", "where", "clone"];
    let texts: Vec<String> = kinds
        .iter()
        .map(|kind| json!({"v": 1, "id": ID, "made": MADE, "do": kind, "repo": "acme/demo"}).to_string())
        .chain([json!({"v": 1, "id": ID, "made": MADE, "do": "pause"}).to_string()])
        .collect();
    let said = rust(&texts);
    let (pause, refused) = said.split_last().expect("some answers");
    assert!(pause.is_empty() && refused.iter().all(|why| !why.is_empty()), "{said:?}");
}

#[test]
fn a_request_for_messages_with_a_time_that_is_none_or_a_wrong_key_is_refused() {
    let id = Id::of(ID).expect("an id");
    let read = |mut one: Value| {
        for (key, value) in [("v", json!(1)), ("id", json!(ID)), ("made", json!(MADE)), ("do", json!("messages"))] {
            one[key] = value;
        }
        Request::read(one.to_string().as_bytes(), &id, now(), now()).map_err(|why| why.to_string())
    };
    for good in ["", "22:00-07:00"] {
        read(json!({"on": true, "quiet": good})).expect(good);
    }
    for wrong in [json!("24:00-07:00"), json!("22:00"), json!("night"), json!("22:00-22:00"), json!(null), json!(22)] {
        assert_eq!(read(json!({"on": true, "quiet": wrong})), Err("The request's quiet is not valid.".into()), "{wrong}");
    }
    assert_eq!(read(json!({"on": "yes", "quiet": ""})), Err("The request's on is not valid.".into()));
    assert!(read(json!({"on": true, "quiet": "", "repo": "x"})).is_err_and(|why| why.contains("wrong keys")));
}
