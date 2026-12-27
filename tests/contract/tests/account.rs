//! `pulsar account`: what the sessions of a repository cost, and until when a usage limit holds.
use std::fs;

use contract::world::CONFIG;
use contract::{World, world};
use serde_json::{Value, json};

const ACCOUNT: &[&str] = &["account", "--repo", "demo"];
const LEDGER: &str = "state/spent/demo.json";

/// `zoe` and `max` as the constellation `squad`, and `ann` alone. Each session costs half a dollar.
fn squad(config: &str) -> World {
    let world = world!(config);
    for name in ["zoe", "max", "ann"] {
        world.agent(name, "code");
    }
    world.constellation("squad", "agents = [\"zoe\", \"max\"]\n");
    world.sync();
    world
}

/// A session in the record of costs, at a time that counts as today.
fn line(by: &str, usd: Value, ended: bool) -> Value {
    json!({"agent": "zoe", "by": by, "at": "2999-01-01T00:00:00", "usd": usd, "ended": ended})
}

/// A session of `by` that told `usd`, this many days ago.
fn days_ago(world: &World, days: u32, by: &str, usd: Value) -> Value {
    let ran = world.command("date".as_ref()).args(["-d", &format!("{days} days ago"), "+%Y-%m-%dT%H:%M:%S"]).output();
    let mut line = line(by, usd, true);
    line["at"] = json!(String::from_utf8_lossy(&ran.expect("date starts").stdout).trim());
    line
}

fn said(world: &World) -> String {
    let ran = world.pulsar(ACCOUNT);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(ran.out.contains("\npass  logged in"), "{ran:?}");
    ran.out
}

#[test]
fn account_shows_what_was_spent_today_and_in_7_days_beside_the_budget() {
    let world = squad(&format!("{CONFIG}[budget]\ndaily_usd = 60\n"));
    let out = said(&world);
    assert!(out.contains("spent on demo: no session has run here yet. The budget of a day is $60.00"), "{out}");

    world.pulsar(&["run", "demo-squad"]);
    world.pulsar(&["run", "demo-ann"]);
    let out = said(&world);
    assert!(out.contains("spent on demo: $1.50 today of the budget of $60.00 a day, $1.50 in the last 7 days"), "{out}");
    assert!(out.contains("\n  squad: $1.00 today, $1.00 in the last 7 days"), "{out}");
    assert!(out.contains("\n  with no constellation (an agent alone, or an interview): $0.50 today, $0.50 in the last 7 days"), "{out}");
    assert!(out.contains("On a subscription, an amount is the price of the same use by the token, and no bill."), "{out}");
}

#[test]
fn account_keeps_today_the_last_7_days_and_what_is_older_apart() {
    let world = squad(CONFIG);
    let lines = json!({
        "a": line("demo-squad", json!(1), true),
        "b": days_ago(&world, 3, "demo-squad", json!(2)),
        "c": days_ago(&world, 8, "demo-squad", json!(4)),
    });
    world.write(LEDGER, &lines.to_string());
    let out = said(&world);
    assert!(out.contains("spent on demo: $1.00 today, $3.00 in the last 7 days"), "{out}");
    assert!(out.contains("\n  squad: $1.00 today, $3.00 in the last 7 days"), "{out}");
    assert!(!out.contains("told no cost"), "{out}");
}

/// A cut session tells no cost, and neither does one that still runs.
#[test]
fn account_says_when_a_sum_holds_a_session_that_told_no_cost() {
    let world = squad(CONFIG);
    for ended in [true, false] {
        let mut untold = line("demo-squad", Value::Null, ended);
        untold["until"] = json!("2999-01-02T00:00:00");
        world.write(LEDGER, &json!({"x": days_ago(&world, 12, "demo-squad", json!(20)), "y": untold}).to_string());
        let out = said(&world);
        assert!(out.contains("spent on demo: $20.00 today, $20.00 in the last 7 days"), "{ended}: {out}");
        assert!(out.contains("1 session of the last 7 days told no cost. It counts at the highest cost of an earlier one."), "{out}");
    }
    let lines = json!({
        "x": line("demo-squad", json!(2), true),
        "y": line("demo-squad", Value::Null, true),
        "z": line("", Value::Null, false),
    });
    world.write(LEDGER, &lines.to_string());
    let out = said(&world);
    assert!(out.contains("2 sessions of the last 7 days told no cost. Each counts at the highest cost of an earlier one."), "{out}");
}

#[test]
fn account_says_not_known_for_a_cost_that_nobody_knows() {
    let world = squad(CONFIG);
    // It ended and told nothing, and then: it still runs, and no earlier one tells what it can cost.
    for ended in [true, false] {
        world.write(LEDGER, &json!({"x": line("demo-squad", Value::Null, ended)}).to_string());
        let out = said(&world);
        assert!(out.contains("spent on demo: not known today, not known in the last 7 days"), "{ended}: {out}");
        assert!(out.contains("\n  squad: not known today, not known in the last 7 days"), "{ended}: {out}");
        assert!(!out.contains("budget"), "{out}");
    }
    // A session of 0 dollars tells no cost that another could count at.
    let mut other = line("demo-squad", Value::Null, true);
    other["agent"] = json!("max");
    let free = line("", json!(0), true);
    world.write(LEDGER, &json!({"x": other, "y": free}).to_string());
    assert!(said(&world).contains("spent on demo: not known today"));
}

/// Its name is data from a file: it makes no line of its own.
#[test]
fn a_constellation_id_in_the_record_of_costs_makes_no_line() {
    let world = squad(CONFIG);
    world.write(LEDGER, &json!({"x": line("demo-squad\n\u{1b}[2Kpass  forged", json!(2), true)}).to_string());
    let out = said(&world);
    assert!(out.contains("spent on demo: $2.00 today"), "{out}");
    assert!(!out.contains("forged") && !out.contains('\u{1b}'), "{out:?}");
}

#[test]
fn a_damaged_record_of_costs_or_note_of_the_wait_is_named_and_the_other_lines_come() {
    let world = squad(CONFIG);
    world.write(LEDGER, "{");
    let account = world.path("home/.claude").display().to_string();
    let note = format!("state/limits/{}", account.replace('%', "%25").replace('/', "%2F"));
    world.write(&note, "soon");
    let ran = world.pulsar(ACCOUNT);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(ran.out.contains("pass  logged in"), "{ran:?}");
    assert!(ran.err.contains("spent/demo.json") && ran.err.contains("Delete the file to start at 0"), "{ran:?}");
    assert!(ran.err.contains("state/limits/") && ran.err.contains("`pulsar resume`"), "{ran:?}");
}

#[test]
fn account_shows_until_when_a_usage_limit_holds_and_who_waits_for_it() {
    let world = squad(CONFIG);
    let routine = fs::read_to_string(world.path("state/routines/demo-zoe.json")).expect("a routine");
    for (repo, folder) in [("other", None), ("third", Some("home/.claude-two"))] {
        let text = routine.replace("\"demo-zoe\"", &format!("\"{repo}-zoe\"")).replace("\"demo\"", &format!("\"{repo}\""));
        world.write(&format!("state/routines/{repo}-zoe.json"), &text);
        if let Some(folder) = folder {
            world.write(&format!("{folder}/.credentials.json"), "{}");
            world.write(&format!("state/accounts/{repo}"), &format!("{}\n", world.path(folder).display()));
        }
    }
    assert!(!said(&world).contains("waits until"));
    let seconds = world.command("date".as_ref()).args(["+%s"]).output().expect("date starts").stdout;
    let now: i64 = String::from_utf8_lossy(&seconds).trim().parse().expect("seconds");
    world.plays("zoe", json!([{"dies": format!("Claude AI usage limit reached|{}", now + 3600)}]));
    world.pulsar(&["run", "demo-zoe"]);
    let out = said(&world);
    let line = out.lines().find(|line| line.starts_with("the account waits until ")).unwrap_or_else(|| panic!("{out}"));
    assert!(line.ends_with("a session reached the usage limit. Waiting for it here: demo, other"), "{line}");
}

#[test]
fn account_shows_nothing_of_a_token_in_the_folder_of_the_account() {
    let world = squad(CONFIG);
    let token = "sk-ant-oat01-PLANTED0123456789";
    world.write("home/.claude/.credentials.json", &json!({"claudeAiOauth": {"accessToken": token}}).to_string());
    world.write("home/.claude/settings.json", &json!({"env": {"ANTHROPIC_API_KEY": token}}).to_string());
    let ran = world.pulsar(ACCOUNT);
    assert!(!format!("{}{}", ran.out, ran.err).contains("PLANTED"), "{ran:?}");
}

#[test]
fn a_session_changes_no_account() {
    let mut world = squad(CONFIG);
    world.write("home/.claude-two/.credentials.json", "{}");
    let folder = world.path("home/.claude-two").display().to_string();
    world.set("PULSAR_CAN", "code");
    let ran = world.pulsar(&["account", &folder, "--repo", "demo"]);
    assert!(ran.code != Some(0) && ran.err.contains("the account is the owner's choice"), "{ran:?}");
    assert!(!world.path("state/accounts/demo").exists());
}
