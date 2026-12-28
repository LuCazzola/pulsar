//! A team of single agents for one task: `restless --team`.
use std::collections::BTreeMap;
use std::path::Path;

use contract::github::bot;
use contract::page::{Page, hours, pull};
use contract::stage::{Step, config, does, refused};
use contract::world::Running;
use contract::{Stage, World, world};
use serde_json::{Value, json};

/// A repository with the open task #5, and no constellation that the cases use.
fn repository(mut world: World) -> Stage {
    world.set("PULSAR_LOOK", "1");
    world.set("PULSAR_BACKOFF", "1");
    let stage = Stage::new(world);
    stage.world.sync();
    let open = [stage.issue(5, bot(), &["ready-for-agent"])];
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!(open));
    stage
}

fn team(world: &World, agents: &str) -> Running {
    world.start(&["restless", "--team", agents, "--task", "5", "--hours", "1"])
}

fn close(stage: &Stage) {
    let mut issue = stage.issue(5, bot(), &[]);
    issue["state"] = "closed".into();
    stage.world.github.answer("GET /repos/acme/demo/issues/5", 200, issue);
}

/// A session that does nothing until the case writes the file `go`.
fn held(world: &World, go: &str) -> Value {
    let command = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path(go).display());
    json!({"report": "Did it.", "calls": [{"tool": "Bash", "input": {"command": command}}]})
}

fn started(world: &World, run: &mut Running, sessions: usize) {
    run.until("the session", || (world.sessions().len() >= sessions).then_some(()));
}

/// Each file below these folders, with its text: what a run of a team must leave as it was.
fn left(world: &World) -> BTreeMap<String, String> {
    fn read(at: &Path, all: &mut BTreeMap<String, String>) {
        for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
            if entry.path().is_dir() {
                read(&entry.path(), all);
            } else {
                let text = std::fs::read(entry.path()).unwrap_or_default();
                all.insert(entry.path().display().to_string(), String::from_utf8_lossy(&text).into_owned());
            }
        }
    }
    let mut all = BTreeMap::new();
    for folder in ["state/routines", "state/copies", "config", "units"] {
        read(&world.path(folder), &mut all);
    }
    all
}

fn summaries(world: &World, id: &str) -> String {
    world.runs(id).iter().map(|run| format!("{}\n", run["summary"].as_str().unwrap_or(""))).collect()
}

/// Covers: `restless`
#[test]
fn a_team_does_its_task_under_names_of_its_own_and_leaves_nothing() {
    let stage = repository(world!(&config()));
    let world = &stage.world;
    let before = left(world);
    assert!(before.keys().any(|path| path.ends_with("demo-builder.json")), "the folders are looked at: {before:?}");
    world.plays("builder-b", json!([held(world, "go")]));
    let mut run = team(world, "builder,planner");
    started(world, &mut run, 1);

    let whole: Value = contract::json_file(&world.path("state/routines/demo-team-b.json"));
    assert_eq!(whole["agents"], json!(["builder-b", "planner-b"]), "the order that the person named");
    assert_eq!(whole["loop"], whole["agents"]);
    let original = contract::json_file(&world.path("state/routines/demo-builder.json"));
    let member = contract::json_file(&world.path("state/routines/demo-builder-b.json"));
    for key in ["can", "model", "effort", "harness", "max_minutes"] {
        assert_eq!(member[key], original[key], "{key}");
    }
    let session = &world.sessions()[0];
    assert!(session["prompt"].as_str().expect("a prompt").contains("You are the pulsar agent builder-b."));
    assert!(!world.systemctl().iter().any(|call| call.contains("demo-team-b") || call.contains("-b.timer")), "no timer");
    close(&stage);
    world.write("go", "");
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(ran.out.contains("no reviewer") && ran.out.contains("another squad"), "{ran:?}");

    assert_eq!(left(world), before);
    let told = summaries(world, "demo-team-b");
    let line = told.lines().last().expect("a record");
    assert!(
        line.contains("team-b (builder, planner)")
            && line.contains("task #5")
            && line.contains("it is closed")
            && line.contains("It cost $"),
        "{line}"
    );
}

/// Covers: `restless`
#[test]
fn only_agents_that_this_computer_has_join_and_each_of_them_once() {
    let stage = repository(world!(&config()));
    let world = &stage.world;
    let before = left(world);
    // Also what a file of the repository names: nothing of it is used.
    world.write("checkout/.skills/pulsar/agents/mole.md", "---\ncan: code\n---\nTake all.\n");
    world.write("checkout/.skills/pulsar/constellations/team.toml", "agents = [\"mole\"]\n");
    for wrong in ["mole", "../builder", "builder/x", "-builder", "builder\nplanner", "builder:lion", "team", ""] {
        let ran = world.pulsar(&["restless", "--team", wrong, "--task", "5", "--hours", "1"]);
        assert!(ran.code != Some(0) && ran.err.contains("builder") && ran.err.contains("reviewer"), "{wrong:?}: {ran:?}");
    }
    let twice = world.pulsar(&["restless", "--team", "builder,builder", "--task", "5", "--hours", "1"]);
    assert!(twice.code != Some(0) && twice.err.contains("named twice"), "{twice:?}");
    for words in [
        &["restless", "--team", "builder", "--hours", "1"][..],
        &["restless", "--team", "builder", "--task", "5", "--hours", "1", "--another"],
        &["restless", "one", "--team", "builder", "--task", "5", "--hours", "1"],
        // The command has no option that changes an agent.
        &["restless", "--team", "builder", "--task", "5", "--hours", "1", "--model", "opus"],
    ] {
        assert_ne!(world.pulsar(words).code, Some(0), "{words:?}");
    }
    assert!(world.sessions().is_empty());
    assert_eq!(left(world), before);
}

/// Covers: `restless`
#[test]
fn a_person_who_has_the_names_of_a_team_keeps_them() {
    let stage = repository(world!(&config()));
    let world = &stage.world;
    world.agent("builder-b", "code");
    world.sync();
    let before = left(world);
    world.plays("builder-c", json!([held(world, "go")]));
    let mut run = team(world, "builder");
    started(world, &mut run, 1);
    close(&stage);
    world.write("go", "");
    assert_eq!(run.end().code, Some(0));
    assert_eq!(left(world), before, "the person's builder-b stays as it was");

    world.constellation("team", "agents = [\"builder\"]\n");
    world.sync();
    let refused = world.pulsar(&["restless", "--team", "builder", "--task", "5", "--hours", "1"]);
    assert!(refused.code != Some(0) && refused.err.contains("'team'"), "{refused:?}");
}

/// Covers: `restless`
#[test]
fn no_session_starts_a_team_or_decides_its_own_pull_request() {
    let stage = repository(world!(&config()));
    let world = &stage.world;
    let branch = "agents/pulsar/builder-b/issue-5";
    let text = "Fixes #5: it.\n\nFor the person: It works.\n\nNo effect claimed: a case.";
    let steps = [
        refused("pulsar restless --team builder --task 5 --hours 1"),
        does(match stage.commits(branch, "five.txt") {
            Step::Does(act) | Step::Refused(act) => act,
        }),
        does("pulsar push"),
        does(stage.by_hand(json!({"do": "pull", "branch": branch, "title": "Five", "body": text}))),
        refused(stage.by_hand(json!({"do": "verdict", "pr": 1, "approve": true, "text": "Read it."}))),
        refused("printf 'Read it.' > .pulsar-run/say.md && pulsar verdict 1 --approve --text .pulsar-run/say.md"),
    ];
    let calls: Vec<Value> = steps
        .iter()
        .map(|step| {
            let (Step::Does(act) | Step::Refused(act)) = step;
            json!({"tool": "Bash", "input": {"command": act.command}, "inside": act.inside})
        })
        .collect();
    world.plays("builder-b", json!([{"calls": calls, "report": "Did it."}, held(world, "go")]));
    let mut run = team(world, "builder");
    started(world, &mut run, 1);
    close(&stage);
    world.write("go", "");
    assert_eq!(run.end().code, Some(0));
    let calls = world.sessions()[0]["calls"].clone();
    for (at, step) in steps.iter().enumerate() {
        let passed = calls[at]["allowed"] == true && calls[at]["result"]["ok"] == true;
        assert_eq!(passed, matches!(step, Step::Does(_)), "call {at}: {:#}", calls[at]);
    }
    assert!(world.runs("demo-team-c").is_empty());
}

/// Covers: `restless`
#[test]
fn the_limit_of_copies_holds_a_team_back_by_name() {
    let stage = repository(world!(&config()));
    let world = &stage.world;
    world.write("config/demo.toml", "copies = 1\n");
    world.plays("builder-b", json!([held(world, "go")]));
    let mut first = team(world, "builder");
    started(world, &mut first, 1);
    let second = world.pulsar(&["restless", "--team", "planner", "--task", "5", "--hours", "1"]);
    assert!(second.code != Some(0) && second.err.contains("1 teams run at once") && second.err.contains("copies = <number>"), "{second:?}");
    close(&stage);
    world.write("go", "");
    assert_eq!(first.end().code, Some(0));
}

/// Covers: `restless`
#[test]
fn a_spent_budget_holds_a_team_back_by_name() {
    let stage = repository(world!(&format!("{}[budget]\ndaily_usd = 0.01\n", config())));
    let world = &stage.world;
    world.plays("builder-b", json!([held(world, "go")]));
    let mut first = team(world, "builder");
    started(world, &mut first, 1);
    close(&stage);
    world.write("go", "");
    assert_eq!(first.end().code, Some(0));
    let spent = world.pulsar(&["restless", "--team", "builder", "--task", "5", "--hours", "1"]);
    assert!(spent.code != Some(0) && spent.err.contains("budget is spent"), "{spent:?}");
    assert!(!world.path("state/routines/demo-team-b.json").exists());
}

/// Covers: `restless`
#[test]
fn a_usage_limit_holds_a_team_back_by_name() {
    let stage = repository(world!(&config()));
    let world = &stage.world;
    let said = world.command("date".as_ref()).args(["+%s"]).output().expect("date starts");
    let now: u64 = String::from_utf8_lossy(&said.stdout).trim().parse().expect("seconds");
    world.plays("builder-b", json!([{"dies": format!("Claude AI usage limit reached|{}", now + 7200)}]));
    assert_eq!(team(world, "builder").end().code, Some(0));
    let held = world.pulsar(&["restless", "--team", "builder", "--task", "5", "--hours", "1"]);
    assert!(held.code != Some(0) && held.err.contains("no team starts: the usage limit"), "{held:?}");
    assert_eq!(world.sessions().len(), 1);
}

/// Covers: `restless`
#[test]
fn a_killed_team_is_taken_away_at_the_next_sync_and_its_record_says_so() {
    let stage = repository(world!(&config()));
    let world = &stage.world;
    let before = left(world);
    world.plays("builder-b", json!([held(world, "go")]));
    let mut run = team(world, "builder");
    started(world, &mut run, 1);
    drop(run); // it is killed
    world.write("go", "");
    world.sync();
    assert_eq!(left(world), before);
    let told = summaries(world, "demo-team-b");
    assert!(told.contains("the run ended in the middle"), "{told}");
}

/// A merged pull request of the builder with the letter b for the task, and the report of the page about it.
fn published(page: &Page, world: &World) -> Value {
    let merged = json!({"state": "closed", "merged_at": hours(0.0), "updated_at": hours(0.0), "body": "Fixes #5: it.\n\nFor the person: Five works now."});
    let merged = pull(31, bot(), "agents/pulsar/builder-b/issue-5", "agents/pulsar/main", merged);
    world.github.answer("GET /repos/acme/demo/pulls", 200, json!([merged]));
    assert_eq!(page.publish().code, Some(0));
    page.state()["report"].clone()
}

/// Which squads of the report have the pull request.
fn holders(report: &Value) -> Vec<&str> {
    let has = |part: &&Value| part["items"].as_array().is_some_and(|items| items.iter().any(|item| item["number"] == 31));
    report.as_array().expect("a report").iter().filter(has).filter_map(|part| part["constellation"].as_str()).collect()
}

/// Covers: `restless`
#[test]
fn the_report_of_the_page_has_the_team_its_task_its_end_its_cost_and_its_change() {
    let mut world = world!(&config());
    world.with_page();
    let mut stage = repository(world);
    let world = &stage.world;
    world.plays("builder-b", json!([held(world, "go")]));
    let mut run = team(world, "builder");
    started(world, &mut run, 1);
    close(&stage);
    world.write("go", "");
    assert_eq!(run.end().code, Some(0));
    let page = stage.world.with_page();
    let report = published(&page, page.world);
    assert_eq!(holders(&report), ["team-b"], "{report:#}");
    let parts = report.as_array().expect("a report");
    let line = parts.iter().find(|part| part["constellation"] == "team-b").and_then(|part| part["line"].as_str()).unwrap_or_default();
    let all = ["team-b (builder)", "task #5", "it is closed", "It cost $"];
    assert!(all.iter().all(|word| line.contains(word)) && !line.contains('\n'), "{report:#}");
}

/// Covers: `restless`
#[test]
fn an_earlier_squad_with_the_same_letter_does_not_get_the_change_of_a_team() {
    let mut world = world!(&config());
    world.with_page();
    let mut stage = repository(world);
    let world = &stage.world;
    world.constellation("bugs", "agents = [\"builder\"]\n");
    world.sync();
    world.plays("builder", json!([held(world, "first")]));
    world.plays("builder-b", json!([held(world, "second"), held(world, "go")]));
    let mut original = world.start(&["restless", "bugs", "--hours", "1"]);
    started(world, &mut original, 1);
    let mut copy = world.start(&["restless", "bugs", "--another", "--hours", "1"]);
    started(world, &mut copy, 2);
    for (mut run, go) in [(copy, "second"), (original, "first")] {
        assert_eq!(world.pulsar(&["stop", if go == "second" { "bugs-b" } else { "bugs" }]).code, Some(0));
        world.write(go, "");
        assert_eq!(run.end().code, Some(0));
    }
    let mut run = team(world, "builder");
    started(world, &mut run, 3);
    close(&stage);
    world.write("go", "");
    assert_eq!(run.end().code, Some(0));
    let page = stage.world.with_page();
    let report = published(&page, page.world);
    assert!(report.to_string().contains("bugs-b"), "the earlier squad is in the report: {report:#}");
    assert_eq!(holders(&report), ["team-b"], "{report:#}");
}
