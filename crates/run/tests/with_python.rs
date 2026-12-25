//! Python and Rust work on one ledger and on one list of records. This goes away with the Python program.
mod helpers;

use std::fs;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use base::runs::{self, Ended, Outcome, Session, Way, time};
use base::{Computer, Table};
use helpers::{ID, Place, repository};
use jiff::{SignedDuration, Zoned};
use run::spend::{Budget, Ledger};
use serde_json::{Value, json};

/// Start Python's part on the state folder of the place.
fn start(place: &Place, mut given: Value) -> Child {
    given["repository"] = json!(repository());
    let script = repository().join("crates/run/tests/like_python.py");
    let mut python = Command::new("python3");
    python.arg(script).env("PULSAR_HOME", &place.computer.state).env("PULSAR_CONFIG", &place.computer.config);
    let mut child = python.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("Python starts");
    child.stdin.take().expect("its input").write_all(given.to_string().as_bytes()).expect("it reads");
    child
}

fn end(child: Child) -> Value {
    let done = child.wait_with_output().expect("it ends");
    assert!(done.status.success(), "Python failed");
    serde_json::from_slice(&done.stdout).expect("JSON")
}

fn table(value: &Value) -> &Table {
    value.as_object().expect("a table")
}

#[test]
fn the_same_ledger_gives_the_same_sum_and_the_same_reason() {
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
    let theirs = end(start(&place, json!({"part": "budgets", "cases": cases})));
    let mut reasons = std::collections::BTreeSet::new();
    for (case, theirs) in cases.iter().zip(theirs.as_array().expect("a list")) {
        let (repo, id) = (case["repo"].as_str().expect("a name"), case["run"].as_str().expect("an id"));
        let ledger = Ledger::of(&place.computer, repo);
        let run = (!id.is_empty()).then_some((id, &started));
        let over = Budget::of(table(&case["config"])).expect("a budget").allows(&ledger, run);
        let over = over.err().map_or_else(String::new, |fault| fault.to_string());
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
fn two_programs_that_write_the_ledger_at_once_lose_no_line() {
    const COUNT: usize = 150;
    let place = Place::new();
    let python = start(&place, json!({"part": "sessions", "count": COUNT}));
    let write = |computer: &Computer| {
        let ledger = Ledger::of(computer, "demo");
        for _ in 0..COUNT {
            let session = ledger.begin("rust", ID, Duration::from_secs(60)).expect("it is written");
            ledger.end(session, Some(0.01)).expect("it is written");
        }
    };
    std::thread::scope(|all| {
        for computer in [place.again(), place.again()] {
            all.spawn(move || write(&computer));
        }
    });
    end(python);
    let lines: Value = serde_json::from_str(&fs::read_to_string(place.path("state/spent/demo.json")).expect("a ledger")).expect("JSON");
    let of = |agent: &str| table(&lines).values().filter(|line| line["agent"] == agent && line["ended"] == true).count();
    assert_eq!((of("python"), of("rust")), (COUNT, 2 * COUNT));
    let spent = Ledger::of(&place.computer, "demo").spent(&(&Zoned::now() - SignedDuration::from_hours(1)), Some(ID)).expect("a sum");
    assert_eq!((spent.usd, spent.unknown), (4.5, false));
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

/// Both programs write the record of the same run, and `logs` of Python reads both.
#[test]
fn each_program_reads_the_record_of_the_other() {
    let place = Place::new();
    let started: Zoned = Zoned::now();
    end(start(&place, json!({"part": "record", "started": time(&started)})));
    let session = Session {
        agent: "zoe".into(),
        outcome: "success".into(),
        line: "Did it.".into(),
        started: Some(time(&started)),
        ended: Some(time(&started)),
        cost_usd: Some(0.126),
    };
    let way = Way::Start { run: 1, of: 2 };
    let lines = ["zoe: success (Did it.)".to_string()];
    let ended = Ended { started: &started, outcome: Outcome::Success, lines: &lines, way: Some(&way), sessions: &[session] };
    let ours = runs::write(&place.computer, ID, &ended).expect("it is written");

    let all = runs::of(&place.computer, ID);
    let [theirs, last] = &all[..] else { panic!("two records: {all:?}") };
    assert_eq!(last, &ours);
    let meta = |run: &std::path::Path| {
        let mut meta: Value = serde_json::from_str(&fs::read_to_string(run.join("meta.json")).expect("a record")).expect("JSON");
        assert!(meta["ended"].as_str().is_some_and(|ended| ended >= meta["started"].as_str().expect("a time")));
        meta["ended"].take();
        meta
    };
    assert_eq!(meta(theirs), meta(&ours));
    assert_eq!(runs::record(theirs).expect("whole").expect("one").text("summary"), lines[0]);

    let routine = Value::Object(place.squad().0);
    place.write("state/routines/demo-squad.json", &routine.to_string());
    let logs = Command::new("python3")
        .arg(repository().join("bin/pulsar"))
        .args(["logs", ID])
        .env("PULSAR_HOME", &place.computer.state)
        .env("PULSAR_CONFIG", &place.computer.config)
        .output()
        .expect("Python starts");
    let out = String::from_utf8_lossy(&logs.stdout);
    assert!(
        logs.status.success() && out.matches("    zoe: success (Did it.)").count() == 2,
        "{out}{}",
        String::from_utf8_lossy(&logs.stderr)
    );
}
