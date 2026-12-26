//! The first commands of a person: `sync`, `list`, `status`, `logs`, `set`, `pause` with `resume`, and what a terminal shows of them.
use contract::github::{bot, stranger};
use contract::world::{ACME, CONFIG};
use contract::{Stage, World, json_file, world};
use serde_json::{Value, json};

/// A repository whose timers are there.
fn synced() -> World {
    let world = world!().with_reporter();
    let ran = world.pulsar(&["sync"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    world
}

/// The record of a run that ended, as `pulsar run` leaves it.
fn ran_before(world: &World, id: &str, stamp: &str, outcome: &str, summary: &str) {
    let record = json!({"id": id, "started": "2026-12-23T07:00:00", "ended": "2026-12-23T07:10:00", "outcome": outcome, "session_id": format!("session-{stamp}"),
                        "summary": summary, "sessions": [], "cost_usd": 1.5});
    world.write(&format!("state/runs/{id}/{stamp}/meta.json"), &record.to_string());
}

#[test]
fn sync_makes_the_timers_that_the_team_asks_for() {
    let world = synced();
    let routine = json_file(&world.path("state/routines/demo-morning.json"));
    assert_eq!(
        (&routine["repo"], &routine["agents"], &routine["target"]),
        (&json!("demo"), &json!(["reporter"]), &json!("agents/pulsar/main"))
    );
    let timer = std::fs::read_to_string(world.path("units/pulsar-demo-morning.timer")).expect("the timer");
    assert!(timer.lines().any(|line| line == "OnCalendar=*-*-* 07:00:00 Europe/Rome"), "{timer}");
    let told = world.systemctl();
    assert!(told.iter().any(|call| call.contains("enable --now pulsar-demo-morning.timer")), "{told:?}");
    assert!(!world.path("units/pulsar-demo-reporter.timer").exists(), "an agent with no time of its own has no timer");
    let collect = world.git(&["-C", &world.path("demo.git").display().to_string(), "rev-parse", "agents/pulsar/main"], "");
    assert_eq!(collect, world.main(), "the branch that the agents' work merges into starts at the default branch");

    // The person takes the constellation away, and its timer goes too.
    std::fs::remove_file(world.path("config/demo/constellations/morning.toml")).expect("it was there");
    assert_eq!(world.pulsar(&["sync"]).code, Some(0));
    assert!(!world.path("units/pulsar-demo-morning.timer").exists() && !world.path("state/routines/demo-morning.json").exists());
    let told = world.systemctl();
    assert!(told.iter().any(|call| call.contains("disable --now pulsar-demo-morning.timer")), "{told:?}");
}

#[test]
fn list_shows_each_routine_with_its_time_and_its_last_result() {
    let world = synced();
    ran_before(&world, "demo-morning", "20261222-070000", "success", "fine");
    ran_before(&world, "demo-morning", "20261223-070000", "budget", "spent");
    let ran = world.pulsar(&["list"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(ran.lines_with(&["demo-morning", "*-*-* 07:00:00 Europe/Rome", "budget", "2026-12-23T07:00:00"]).len(), 1, "{}", ran.out);
    assert_eq!(ran.lines_with(&["demo-reporter"]).len(), 1, "{}", ran.out);
}

#[test]
fn status_shows_the_settings_that_the_agents_run_with() {
    let world = synced();
    let ran = world.pulsar(&["status"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(ran.lines_with(&["morning", "*-*-* 07:00:00 Europe/Rome"]).len(), 1, "{}", ran.out);
    assert_eq!(ran.lines_with(&["reporter", "opus", "5 min"]).len(), 1, "{}", ran.out);
    // A setting on this computer alone counts, and the line says so.
    assert_eq!(world.pulsar(&["set", "reporter.model", "haiku"]).code, Some(0));
    let ran = world.pulsar(&["status", "demo"]);
    assert_eq!(ran.lines_with(&["reporter", "haiku", "5 min"]).len(), 1, "{}", ran.out);
    assert_ne!(world.pulsar(&["status", "nobody-knows"]).code, Some(0));
}

#[test]
fn logs_show_the_last_runs_and_their_reports() {
    let world = synced();
    ran_before(&world, "demo-morning", "20261221-070000", "success", "the first");
    ran_before(&world, "demo-morning", "20261222-070000", "error", "the second\nwith two lines");
    ran_before(&world, "demo-morning", "20261223-070000", "success", "the third");
    let ran = world.pulsar(&["logs", "demo-morning", "-n", "2"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(ran.lines_with(&["20261222-070000", "error", "session-20261222-070000"]).len(), 1, "{}", ran.out);
    let place = |text: &str| ran.out.find(text);
    assert!(place("with two lines") < place("the third") && place("with two lines").is_some(), "{}", ran.out);
    assert_eq!(place("the first"), None, "two runs were asked for");
    assert_ne!(world.pulsar(&["logs", "demo-nothing"]).code, Some(0));
}

#[test]
fn pause_holds_one_repository_until_resume() {
    let world = synced();
    let (note, on) = (world.path("state/paused/demo"), world.pulsar(&["list"]).out);
    let ran = world.pulsar(&["pause", "acme/demo"]);
    assert_eq!((ran.code, note.is_file()), (Some(0), true), "{ran:?}");
    assert_ne!(world.pulsar(&["list"]).out, on, "`list` does not show the pause");
    // A name that is not known pauses nothing, and says so.
    assert_ne!(world.pulsar(&["pause", "other"]).code, Some(0));
    assert!(!world.path("state/paused/other").exists());
    // With no name it is the repository of the folder.
    assert_eq!((world.pulsar(&["resume"]).code, note.exists()), (Some(0), false));
    assert_eq!(world.pulsar(&["list"]).out, on);
}

/// A task counts for the line of its label, while nobody works on it. The line is the same from both programs.
#[test]
fn status_counts_the_ready_tasks_of_each_line() {
    let world = world!().with_reporter();
    world.agent("max", "code");
    let lines =
        "first = [\"reporter\"]\n[branches.build]\nagents = [\"max\"]\n[branches.study]\nmark = \"explore\"\nagents = [\"reporter\"]\n";
    world.constellation("squad", lines);
    world.constellation("mend", "[branches.repairs]\nmark = \"repair\"\nagents = [\"max\"]\n");
    world.sync();
    assert_eq!(world.pulsar(&["set", "mend.enabled", "off"]).code, Some(0));
    let stage = Stage::on(world);
    let owner = contract::github::owner;
    let mut assigned = stage.issue(8, owner(), &["ready-for-agent"]);
    assigned["assignees"] = json!([owner()]);
    let all = json!([
        stage.issue(1, owner(), &["ready-for-agent"]),
        stage.issue(2, bot(), &["changes-requested", "bug"]),
        stage.issue(3, owner(), &["in-progress"]), // another computer holds it
        stage.issue(4, stranger(), &["ready-for-agent"]),
        stage.issue(5, bot(), &["explore", "in-review"]),
        stage.issue(6, owner(), &["repair", "ready-for-agent"]), // its constellation is off
        stage.issue(7, owner(), &["blocked"]),
        assigned,
        stage.issue(9, owner(), &["in-review"]),
    ]);
    let world = &stage.world;
    world.github.answer("GET /repos/acme/demo/issues", 200, all);
    world.lock_elsewhere("issue-3");
    let ran = world.pulsar(&["status"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(ran.lines_with(&["ready tasks"]), ["ready tasks: 2 for build, 1 for study, 1 for repairs"], "{}", ran.out);
    assert_eq!(ran.lines_with(&["1 with the label repair wait"]).len(), 1, "{}", ran.out);

    world.github.answer("GET /repos/acme/demo/issues", 500, json!({"message": "down"}));
    let ran = world.pulsar(&["status"]);
    assert_eq!((ran.code, ran.lines_with(&["ready tasks"]).len()), (Some(0), 0), "{ran:?}");
    assert_eq!(ran.lines_with(&["tasks of each line", "not read"]).len(), 1, "{}", ran.out);
    for rest in ["mend: off", "no setting waits in an open pull request"] {
        assert_eq!(ran.lines_with(&[rest]).len(), 1, "{rest}: {}", ran.out);
    }
}

#[test]
fn set_refuses_what_the_coding_agent_does_not_have() {
    let world = synced();
    world.program("socat", "exit 0");
    let file = || std::fs::read_to_string(world.path("config/demo.toml")).unwrap_or_default();
    let refused = |args: &[&str], why: &str| {
        let before = (file(), json_file(&world.path("state/routines/demo-reporter.json")));
        let ran = world.pulsar(args);
        assert!(ran.code == Some(1) && ran.err.contains(why), "{args:?}: {ran:?}");
        assert_eq!((file(), json_file(&world.path("state/routines/demo-reporter.json"))), before, "{args:?} changed something");
    };
    let harness = ["set", "reporter.harness", "claude-code"];
    world.agent_program(json!({"login": {"loggedIn": false}}));
    refused(&harness, "no login in");
    refused(&["set", "morning.reporter.harness", "claude-code"], "no login in");
    refused(&["set", "reporter.harness", "nobody-knows"], "claude-code");
    world.agent_program(json!({}));
    let ran = world.pulsar(&harness);
    assert!(ran.code == Some(0) && file().contains("harness = \"claude-code\""), "{ran:?}");

    // A program that tells the models of its account, as the real one does.
    let model = |short: &str, id: &str| json!({"value": short, "resolvedModel": id, "displayName": short});
    let models = json!([model("opus", "claude-opus-7-1"), model("haiku", "claude-haiku-7")]);
    let answer =
        json!({"type": "control_response", "response": {"subtype": "success", "request_id": "models", "response": {"models": models}}});
    world.program("claude", &format!("cat > /dev/null; echo '{answer}'"));
    refused(&["set", "reporter.model", "nonsense"], "claude-opus-7-1, claude-haiku-7");
    refused(&["set", "reporter.effort", "endless"], "xhigh");
}

/// A change of a setting that fails at the sync, after the file of this computer was written, leaves that file as it was.
fn leaves_the_file(first: &[&str], failing: &[&str], said: &str) {
    let world = synced();
    let ran = world.pulsar(first);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let file = || std::fs::read(world.path("config/demo.toml")).expect("the file of this computer");
    let before = file();
    world.merge(ACME, &[(".skills/pulsar/config.toml", &CONFIG.replace("verified = ", "tried = "))]);
    let ran = world.pulsar(failing);
    let why = "the checks did not pass on this computer yet: run `pulsar setup` in the repository";
    assert_eq!((ran.code, ran.err.trim_end()), (Some(1), format!("pulsar: {said}: {why}").as_str()), "{ran:?}");
    assert_eq!(file(), before, "{failing:?} left its change");
}

#[test]
fn set_gives_the_old_file_back_when_the_change_fails() {
    let said = "nothing changed, reporter.max_minutes stays as it was";
    leaves_the_file(&["set", "reporter.model", "haiku"], &["set", "reporter.max_minutes", "9"], said);
}

#[test]
fn constellation_gives_the_old_file_back_when_the_change_fails() {
    let add = |name| ["constellation", "add", name, "reporter"];
    leaves_the_file(&add("one"), &add("two"), "nothing changed");
}

/// The marks have color where a person reads them, and each other output has no byte of it.
#[test]
fn only_a_terminal_gets_color() {
    let mut world = synced();
    let account = ["account", "--repo", "demo"];
    let plain = world.pulsar(&account);
    assert!(plain.code == Some(0) && plain.out.contains("\npass  logged in"), "{plain:?}");
    let lines = |out: &str| out.replace("\r\n", "\n");
    assert_eq!(lines(&world.at_terminal(&account, "").out), plain.out, "a terminal that does not say what it is");

    world.set("TERM", "xterm");
    let shown = world.at_terminal(&account, "").out;
    assert!(shown.contains("\x1b[1;32m[PASS]\x1b[0m  logged in"), "{shown:?}");
    assert_eq!(world.pulsar(&account).out, plain.out, "a pipe");
    let json = world.at_terminal(&["available", "--json"], "").out;
    assert!(!json.contains('\x1b') && serde_json::from_str::<Value>(&json).is_ok(), "{json:?}");
    let credentials = world.path("home/.claude/.credentials.json");
    std::fs::remove_file(&credentials).expect("the login");
    let shown = world.at_terminal(&account, "").out;
    assert!(shown.contains("\x1b[1;31m[FAIL]\x1b[0m  not logged in"), "{shown:?}");
    let fault = world.at_terminal(&["logs", "demo-nothing"], "").out;
    assert!(fault.contains("\x1b[1;31mpulsar:\x1b[0m "), "{fault:?}");
    world.write("home/.claude/.credentials.json", "{}");

    for (name, value) in [("TERM", "dumb"), ("NO_COLOR", "1")] {
        world.set("TERM", "xterm");
        world.set(name, value);
        assert_eq!(lines(&world.at_terminal(&account, "").out), plain.out, "{name}={value}");
    }
}
