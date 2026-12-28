//! A start for one task, of a team, or of a squad that stays, asked by the page.
use contract::github::{bot, stranger};
use contract::page::{Page, hours};
use contract::stage::{Stage, config};
use contract::{World, world};
use serde_json::{Value, json};

/// The squad `one`, and the open task #5 of the agents, #6 closed, #7 a stranger's and #8 a pull request.
fn repository(mut world: World) -> Stage {
    world.set("PULSAR_LOOK", "1");
    let stage = Stage::new(world);
    stage.world.constellation("one", "agents = [\"builder\"]\n");
    stage.world.sync();
    let open = [stage.issue(5, bot(), &["ready-for-agent"])];
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!(open));
    let mut closed = stage.issue(6, bot(), &["ready-for-agent"]);
    closed["state"] = "closed".into();
    let theirs = stage.issue(7, stranger(), &["ready-for-agent"]);
    let mut pull = stage.issue(8, bot(), &[]);
    pull["pull_request"] = json!({});
    for (number, issue) in [(6, closed), (7, theirs), (8, pull)] {
        stage.world.github.answer(&format!("GET /repos/acme/demo/issues/{number}"), 200, issue);
    }
    stage
}

/// What each start apart of a restless run was called with.
fn starts(world: &World) -> Vec<String> {
    world.systemctl().into_iter().filter(|told| told.contains("systemd-run") && told.contains(" restless ")).collect()
}

fn refused(page: &Page, kind: &str, keys: Value, why: &str) {
    let id = page.asks(kind, keys);
    page.look();
    let said = page.result(&id).expect("a result");
    assert!(!said.0 && said.1.contains(why), "{kind}, {why}: {said:?}");
}

fn task(number: u64) -> Value {
    json!({"constellation": "one", "task": number, "until": hours(8.0)})
}

fn team(agents: Value, number: u64) -> Value {
    json!({"agents": agents, "task": number, "until": hours(8.0)})
}

fn stay() -> Value {
    json!({"constellation": "one", "until": hours(8.0), "prefer": null})
}

/// Covers: `restless`
#[test]
fn each_way_starts_its_command_and_two_taps_name_one_unit() {
    let mut stage = repository(world!(&config()));
    let page = stage.world.with_page();
    let world = page.world;
    assert_eq!(page.publish().code, Some(0));
    for (kind, keys, words) in [
        ("restless-stay", stay(), ["restless one --repo demo --ends", "--stay"]),
        ("restless-task", task(5), ["restless one --repo demo --ends", "--task=5"]),
        ("team", team(json!(["builder", "reviewer"]), 5), ["restless --team=builder,reviewer --task=5", "--ends"]),
    ] {
        let before = starts(world).len();
        page.does(kind, keys.clone());
        page.does(kind, keys);
        let calls = starts(world)[before..].to_vec();
        let unit = |call: &String| call.split_whitespace().find(|word| word.contains("--unit=")).map(str::to_string);
        assert!(calls.len() == 2 && unit(&calls[0]) == unit(&calls[1]), "{kind}: {calls:#?}");
        assert!(words.iter().all(|word| calls[0].contains(word)), "{kind}: {calls:#?}");
    }
    // A unit that is there is what systemd refuses, and the page says so.
    world.program("systemd-run", "echo 'Unit pulsar-team.service already exists.' >&2; exit 1");
    refused(&page, "team", team(json!(["builder"]), 5), "starting already");
}

/// Covers: `restless`
#[test]
fn a_task_that_no_run_can_take_starts_nothing_and_says_why() {
    let mut stage = repository(world!(&config()));
    let page = stage.world.with_page();
    assert_eq!(page.publish().code, Some(0));
    for (number, why) in [(6, "#6 is closed"), (7, "#7 is a stranger's"), (8, "#8 is a pull request")] {
        refused(&page, "restless-task", task(number), why);
        refused(&page, "team", team(json!(["builder"]), number), why);
    }
    refused(&page, "restless-task", task(0), "task is not valid");
    assert!(starts(page.world).is_empty(), "{:#?}", starts(page.world));
}

/// Covers: `restless`
#[test]
fn a_team_of_other_names_than_the_agents_of_this_repository_starts_nothing() {
    let mut stage = repository(world!(&config()));
    let page = stage.world.with_page();
    assert_eq!(page.publish().code, Some(0));
    let bad =
        [json!([]), json!(["builder", "builder"]), json!(["a/b"]), json!([".."]), json!(["builder\n"]), json!(["-x"]), json!("builder")];
    for agents in bad {
        refused(&page, "team", team(agents, 5), "agents is not valid");
    }
    refused(&page, "team", team(json!(["nobody"]), 5), "no agent \"nobody\"");
    for extra in ["role", "model", "tool", "place"] {
        let mut keys = team(json!(["builder"]), 5);
        keys[extra] = "x".into();
        refused(&page, "team", keys, "wrong keys");
        let mut keys = task(5);
        keys[extra] = "x".into();
        refused(&page, "restless-task", keys, "wrong keys");
    }
    assert!(starts(page.world).is_empty(), "{:#?}", starts(page.world));
}

/// Covers: `restless`
#[test]
fn an_end_a_budget_and_a_pause_hold_each_start() {
    let mut stage = repository(world!(&format!("{}\n[budget]\ndaily_usd = 0.01\n", config())));
    let page = stage.world.with_page();
    let world = page.world;
    assert_eq!(page.publish().code, Some(0));
    let all = || [("restless-stay", stay()), ("restless-task", task(5)), ("team", team(json!(["builder"]), 5))];
    for (kind, mut keys) in all() {
        for (end, why) in [(-1.0, "over already"), (8.0 * 24.0, "within 7 days")] {
            keys["until"] = hours(end).into();
            refused(&page, kind, keys.clone(), why);
        }
    }
    // As the ledger writes a time: with no zone.
    let at = hours(1.0).trim_end_matches('Z').to_string();
    let spent = json!({"1": {"agent": "demo-builder", "by": "", "at": at, "usd": 1.0, "ended": true, "until": at}});
    world.write("state/spent/demo.json", &spent.to_string());
    for (kind, keys) in all() {
        refused(&page, kind, keys, "starts:");
    }
    assert_eq!(world.pulsar(&["pause"]).code, Some(0));
    for (kind, keys) in all() {
        refused(&page, kind, keys, "paused");
    }
    assert!(starts(world).is_empty(), "{:#?}", starts(world));
}

/// Covers: `restless`
#[test]
fn a_team_stands_on_the_page_with_its_task_and_stop_and_leaves_a_line_with_the_cost() {
    let mut stage = repository(world!(&config()));
    let page = stage.world.with_page();
    let world = page.world;
    let command = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go").display());
    world.plays("builder-b", json!([{"report": "nothing to do", "calls": [{"tool": "Bash", "input": {"command": command}}]}]));
    let mut run = world.start(&["restless", "--team", "builder", "--task", "5", "--hours", "1"]);
    run.until("the session", || (!world.sessions().is_empty()).then_some(()));
    assert_eq!(page.publish().code, Some(0));
    let state = page.state();
    let one = &state["teams"][0];
    assert_eq!((&one["id"], &one["agents"], &one["running"]["task"]), (&json!("team-b"), &json!(["builder"]), &json!(5)), "{state:#}");
    // The run publishes by itself too, so a look of the case can find the page busy: it looks until the stop has its answer.
    // The stop of an earlier team under this letter comes late, and leaves this run alone. Its own stop ends it.
    for (started, done, words) in
        [(json!("2000-01-01T00:00:00Z"), false, "has ended"), (one["running"]["run"].clone(), true, "stops after")]
    {
        let id = page.asks("copy-stop", json!({"constellation": "team-b", "started": started, "undo": false}));
        world.wait_for("the answer to the stop", || {
            page.look();
            page.publish();
            page.result(&id).is_some()
        });
        let said = page.result(&id).expect("a result");
        assert!(said.0 == done && said.1.contains(words), "{said:?}");
    }
    world.write("go", "");
    assert_eq!(run.end().code, Some(0));
    assert_eq!(page.publish().code, Some(0));
    let state = page.state();
    assert_eq!(state["teams"], json!([]));
    let last = state["runs"].as_array().expect("runs").iter().filter(|run| run["constellation"] == "team-b");
    let lines: Vec<&str> = last.filter_map(|run| run["line"].as_str()).collect();
    assert!(lines.iter().any(|line| line.contains("task #5") && line.contains("It cost $")), "{lines:#?}");
}

/// Covers: `restless`
#[test]
fn the_limit_of_copies_holds_a_second_team_back() {
    let mut stage = repository(world!(&config()));
    let issue = stage.issue(5, bot(), &["ready-for-agent"]);
    let page = stage.world.with_page();
    let world = page.world;
    assert_eq!(page.publish().code, Some(0)); // the computer writes its repository first
    let command = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go").display());
    world.plays("builder-b", json!([{"report": "nothing to do", "calls": [{"tool": "Bash", "input": {"command": command}}]}]));
    let mut run = world.start(&["restless", "--team", "builder", "--task", "5", "--hours", "1"]);
    run.until("the session", || (!world.sessions().is_empty()).then_some(()));
    // At the top of the file of the person, before its tables.
    let settings = std::fs::read_to_string(world.path("config/demo.toml")).unwrap_or_default();
    world.write("config/demo.toml", &format!("copies = 1\n{settings}"));
    let id = page.asks("team", team(json!(["reviewer"]), 5));
    world.wait_for("the answer", || {
        page.look();
        page.publish();
        page.result(&id).is_some()
    });
    let said = page.result(&id).expect("a result");
    assert!(!said.0 && said.1.contains("teams run at once at most"), "{said:?}");
    assert!(starts(world).is_empty(), "{:#?}", starts(world));
    // The task is closed, so the run of the team ends.
    let mut closed = issue;
    closed["state"] = "closed".into();
    world.github.answer("GET /repos/acme/demo/issues/5", 200, closed);
    world.write("go", "");
    assert_eq!(run.end().code, Some(0));
}
