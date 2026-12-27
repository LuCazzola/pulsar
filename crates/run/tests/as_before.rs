//! The ledger and the records keep the form of the version before. Its texts, from the Python program at commit 76a505a, are
//! in `fixed/`.
mod helpers;

use std::fs;
use std::time::Duration;

use base::runs::{self, Ended, Outcome, Session, Way, time};
use base::{Computer, Table};
use helpers::{ID, Place};
use jiff::{SignedDuration, Zoned};
use run::spend::{Budget, Ledger};
use serde_json::{Value, json};

/// The text with each time as the word that a fixed answer has in its place.
fn without_times(text: &str) -> String {
    let when = regex::Regex::new(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d").expect("a pattern");
    when.replace_all(text, "@WHEN@").into_owned()
}

fn table(value: &Value) -> &Table {
    value.as_object().expect("a table")
}

#[test]
fn a_ledger_gives_the_sum_and_the_reason_of_the_version_before() {
    let place = Place::new();
    let now = Zoned::now();
    let at = |hours: i64| time(&(&now + SignedDuration::from_hours(hours)));
    let started = &now - SignedDuration::from_mins(1);
    let line =
        |agent: &str, by: &str, hours: i64, usd: Value| json!({"agent": agent, "by": by, "at": at(hours), "usd": usd, "ended": true});
    let cut = |agent: &str, until: i64| json!({"agent": agent, "by": ID, "at": at(0), "usd": null, "ended": false, "until": at(until)});
    let told = [line("zoe", ID, 0, json!(0.4)), line("max", ID, 0, json!(0.605)), line("gone", "", 0, json!(1))];
    let before = [line("zoe", ID, -50, json!(3)), line("zoe", ID, -50, json!(1)), line("max", "", -50, json!(9))];
    let ledgers = [
        Some(json!([])),
        Some(json!(told)),
        Some(json!([&told[..], &before[..]].concat())),
        // A cut session told no cost: its agent has one, only another agent has one, nobody has one.
        Some(json!([&before[..], &[cut("zoe", 1)]].concat())),
        Some(json!([&before[..], &[cut("new", -1), line("new", ID, 0, Value::Null)]].concat())),
        Some(json!([cut("new", 1)])),
        Some(json!([cut("new", -1)])),
        Some(json!([line("new", "", 0, Value::Null), line("free", ID, 0, json!(0))])),
        None,
    ];
    let budgets = [
        json!({}),
        json!({"daily_usd": 0, "run_usd": ""}),
        json!({"daily_usd": 1}),
        json!({"daily_usd": 2.005}),
        json!({"daily_usd": 2.01}),
        json!({"run_usd": 1}),
        json!({"run_usd": 0.5, "daily_usd": 60}),
        json!({"run_usd": 100, "daily_usd": 12.5}),
    ];
    let mut cases = Vec::new();
    for (number, lines) in ledgers.iter().enumerate() {
        let repo = format!("demo{number}");
        let keyed = |lines: &Value| -> Value {
            let all = lines.as_array().expect("a list").iter().enumerate();
            all.map(|(at, line)| (at.to_string(), line.clone())).collect::<Table>().into()
        };
        let text = lines.as_ref().map_or("{".into(), |lines| keyed(lines).to_string());
        place.write(&format!("state/spent/{repo}.json"), &text);
        for budget in &budgets {
            for run in ["", ID, "demo-other"] {
                cases.push(json!({"repo": repo, "config": {"budget": budget}, "run": run, "started": time(&started)}));
            }
        }
    }
    // Each line of the fixed answers is how many in a row got one answer, then the answer.
    let lines = include_str!("fixed/budgets.txt").lines().map(|line| line.split_once('\t').expect("<count> <answer>"));
    let fixed: Vec<Value> = lines
        .flat_map(|(count, one)| std::iter::repeat_n(serde_json::from_str(one).expect("JSON"), count.parse().expect("a count")))
        .collect();
    assert_eq!(fixed.len(), cases.len(), "the table changed");
    let mut reasons = std::collections::BTreeSet::new();
    for (case, theirs) in cases.iter().zip(&fixed) {
        let (repo, id) = (case["repo"].as_str().expect("a name"), case["run"].as_str().expect("an id"));
        let ledger = Ledger::of(&place.computer, repo);
        let run = (!id.is_empty()).then_some((id, &started));
        let over = Budget::of(table(&case["config"])).expect("a budget").allows(&ledger, run);
        let over = over.err().map_or_else(String::new, |fault| fault.to_string());
        let over = over.replace(&place.computer.state.display().to_string(), "@STATE@");
        assert_eq!(json!(over), theirs["over"], "{case}");
        let spent = ledger.spent(&started, (!id.is_empty()).then_some(id)).ok();
        assert_eq!(
            spent.map(|spent| json!([spent.usd, spent.unknown])).unwrap_or_default().to_string().replace(".0,", ","),
            theirs["spent"].to_string().replace(".0,", ","),
            "{case}"
        );
        reasons.insert(over.split(" (").next().unwrap_or("").to_string());
    }
    // The cases reach each answer: none, both budgets, no cost at all, and one for the damaged ledger.
    assert_eq!(reasons.len(), 5, "{reasons:?}");
}

#[test]
fn computers_that_write_the_ledger_at_once_lose_no_line() {
    const COUNT: usize = 150;
    let place = Place::new();
    let write = |computer: &Computer| {
        let ledger = Ledger::of(computer, "demo");
        for _ in 0..COUNT {
            let session = ledger.begin("zoe", ID, Duration::from_secs(60)).expect("it is written");
            ledger.end(session, Some(0.01)).expect("it is written");
        }
    };
    std::thread::scope(|all| {
        for computer in [place.again(), place.again(), place.again()] {
            all.spawn(move || write(&computer));
        }
    });
    let text = fs::read_to_string(place.path("state/spent/demo.json")).expect("a ledger");
    let lines: Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(table(&lines).values().filter(|line| line["ended"] == true).count(), 3 * COUNT);
    let spent = Ledger::of(&place.computer, "demo").spent(&(&Zoned::now() - SignedDuration::from_hours(1)), Some(ID)).expect("a sum");
    assert_eq!((spent.usd, spent.unknown), (4.5, false));
    // Version 0.3.22 reads each line: the same keys and values, written with the same signs.
    let fixed = include_str!("fixed/ledger-line.json").trim_end();
    let one = table(&lines).values().next().expect("a line");
    let of =
        |line: &Value| table(line).iter().map(|(key, value)| (key.clone(), value.clone())).collect::<std::collections::BTreeMap<_, _>>();
    let ours: Value = serde_json::from_str(&without_times(&one.to_string())).expect("JSON");
    assert_eq!(of(&ours), of(&serde_json::from_str(fixed).expect("JSON")));
    let first = text.split_once(": ").and_then(|(_, rest)| rest.split_once('}')).map(|(line, _)| format!("{line}}}")).expect("a line");
    assert_eq!(without_times(&first).len(), fixed.len(), "another form: {first}");
}

#[test]
fn a_damaged_ledger_or_budget_never_counts_as_nothing_spent() {
    let place = Place::new();
    let ledger = Ledger::of(&place.computer, "demo");
    let of = |budget: Value| Budget::of(table(&json!({"budget": budget})));
    let line = |key: &str, value: Value| {
        let mut line = json!({"agent": "zoe", "by": "", "at": time(&Zoned::now()), "usd": 1, "ended": true});
        line[key] = value;
        json!({"a": line}).to_string()
    };
    let wrong =
        [("at", json!("")), ("at", json!("soon")), ("at", json!(3)), ("usd", json!(-5)), ("usd", json!("1")), ("agent", json!(null))];
    let wrong: Vec<String> = wrong.into_iter().map(|(key, value)| line(key, value)).collect();
    for text in ["", "{", "[]", "3", "null", r#"{"a": 1}"#, r#"{"a": {}}"#, "\u{0}"].into_iter().chain(wrong.iter().map(String::as_str)) {
        place.write("state/spent/demo.json", text);
        let fault = of(json!({"daily_usd": 5})).expect("a budget").allows(&ledger, None).expect_err(text).to_string();
        assert!(fault.contains("cannot be read") && fault.contains("spent/demo.json"), "{text}: {fault}");
        assert_eq!(of(json!({})).expect("no budget").allows(&ledger, None), Ok(()), "{text}");
        // A session that starts or ends now does not write over what the person must see.
        let session = ledger.begin("zoe", "", Duration::from_secs(9)).expect("without a budget it runs");
        ledger.end(session, None).expect("and ends");
        assert_eq!(fs::read_to_string(place.path("state/spent/demo.json")).expect("it is there"), text);
    }
    for (budget, name) in [(json!({"daily_usd": "5"}), "daily_usd"), (json!({"run_usd": true}), "run_usd"), (json!(5), "[budget]")] {
        assert!(of(budget.clone()).is_err_and(|fault| fault.to_string().contains(name)), "{budget}");
    }
}

/// The lines go after 14 days, and those that count stay.
#[test]
fn old_lines_leave_the_ledger() {
    let place = Place::new();
    let line = |days: i64| json!({"agent": "zoe", "by": "", "at": time(&(&Zoned::now() - SignedDuration::from_hours(24 * days))), "usd": 1, "ended": true});
    place.write("state/spent/demo.json", &json!({"old": line(15), "new": line(13)}).to_string());
    let ledger = Ledger::of(&place.computer, "demo");
    let session = ledger.begin("zoe", ID, Duration::from_secs(60)).expect("it is written");
    ledger.end(session, None).expect("it is written");
    let text = fs::read_to_string(place.path("state/spent/demo.json")).expect("a ledger");
    assert!(text.contains(r#""new""#) && !text.contains(r#""old""#), "{text}");
    let spent = ledger.spent(&(&Zoned::now() - SignedDuration::from_hours(1)), None).expect("a sum");
    assert_eq!((spent.usd, spent.unknown), (1.0, false), "a cut session counts at the highest cost of its agent");
}

/// Version 0.3.22 reads the record of a run, and this crate reads one that it wrote.
#[test]
fn the_record_of_a_run_has_the_form_of_the_version_before() {
    let place = Place::new();
    let started: Zoned = Zoned::now();
    let session = Session {
        agent: "zoe".into(),
        outcome: "success".into(),
        line: "Did it.".into(),
        started: Some(time(&started)),
        ended: Some(time(&started)),
        cost_usd: Some(0.126),
    };
    let way = Way::Start { run: 1, of: 2, since: String::new() };
    let lines = ["zoe: success (Did it.)".to_string()];
    let ended = Ended { started: &started, outcome: Outcome::Success, lines: &lines, way: Some(&way), sessions: &[session] };
    let ours = runs::write(&place.computer, ID, &ended).expect("it is written");
    let fixed = include_str!("fixed/meta.json");
    let text = fs::read_to_string(ours.join("meta.json")).expect("a record");
    assert_eq!(without_times(&text), fixed);

    // One that it wrote, a minute before.
    let before = ours.with_file_name("20000101-000000");
    fs::create_dir(&before).expect("a folder");
    fs::write(before.join("meta.json"), fixed.replace("@WHEN@", "2000-01-01T00:00:00")).expect("a record");
    let all = runs::of(&place.computer, ID);
    let [theirs, last] = &all[..] else { panic!("two records: {all:?}") };
    assert_eq!((theirs, last), (&before, &ours));
    assert_eq!(runs::record(theirs).expect("whole").expect("one").text("summary"), lines[0]);
}
