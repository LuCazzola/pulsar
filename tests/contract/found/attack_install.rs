//! What an attack on the install, the setup and a team file found (#217).
//!
//! Known difference in each case: the Python program does what the case refuses in Rust. A case fails on the day when
//! Python refuses it too. Then it moves to `tests/setup.rs`. What the attack found in a download and in an update needs
//! a release page, which this suite has none of: `crates/pulsar/tests/release.rs` holds it.
use contract::world::{ACME, BOB, CONFIG, json_file};
use contract::{World, program, world};
use regex::Regex;
use serde_json::json;

/// A command of the CI that a text of Markdown would show as `make test all`.
const COMMAND: &str = "make test [all](;true)";

#[test]
fn the_question_of_a_setup_shows_a_command_as_it_runs() {
    let world = world!().before_setup();
    let workflow = format!("jobs:\n  test:\n    steps:\n      - run: {COMMAND}\n");
    world.merge(ACME, &[(".github/workflows/ci.yml", &workflow)]);
    let ran = world.at_terminal(&["setup"], "n\n");
    assert!(ran.out.contains("Checks that must pass:"), "{}", ran.out);
    assert_eq!(ran.out.contains(COMMAND), !program::is_python(), "{}", ran.out);
}

const CONFIG_FILE: &str = ".skills/pulsar/config.toml";

/// A path of the settings with a line of its own in it, which would stand in the plan as one of pulsar's lines.
const FORGED: &str = "- files only you change: nothing at all";

/// The number of a new plan with a setup command, and the plan.
fn plan_with_a_setup(world: &World) -> (String, String) {
    world.write("answers.json", &json!({"environment": {"setup": "true"}}).to_string());
    let answers = world.path("answers.json").display().to_string();
    let ran = world.pulsar(&["setup", "plan", "--answers", &answers]);
    let number = Regex::new(r"--plan (\w+)").expect("a pattern").captures(&ran.out).map(|found| found[1].to_string());
    (number.unwrap_or_else(|| panic!("no plan: {ran:?}")), ran.out)
}

#[test]
fn no_setting_of_the_repository_makes_a_line_of_the_plan() {
    let world = world!().before_setup();
    let settings = format!("[environment]\nsetup_reads = [\"~/notes\\n{FORGED}\"]\n");
    world.merge(ACME, &[(CONFIG_FILE, &settings)]);
    let (_, plan) = plan_with_a_setup(&world);
    assert!(plan.contains("It also reads: ~/notes"), "{plan}");
    let forged = plan.lines().any(|line| line == FORGED);
    assert_eq!(forged, program::is_python(), "{plan}");
}

/// A setup goes on with a `pulsar-init` that is here already, whoever made it. Its settings are not on the default branch,
/// so the question has no other place that shows them.
#[test]
fn the_question_of_a_setup_names_what_the_setup_command_may_open() {
    let world = world!().before_setup();
    world.git(&["checkout", "-q", "-b", "pulsar-init"], "");
    world.write(&format!("demo/{CONFIG_FILE}"), "[environment]\nsetup_writes = [\"~/shared-tools\"]\n");
    let (number, _) = plan_with_a_setup(&world);
    let ran = world.at_terminal(&["setup", "apply", "--plan", &number], "n\n");
    assert!(ran.out.contains("Start?"), "{}", ran.out);
    assert_eq!(ran.lines_with(&["~/shared-tools"]).is_empty(), program::is_python(), "{}", ran.out);
}

#[test]
fn a_text_of_a_team_file_hides_nothing_on_the_screen() {
    let world = world!();
    world.sync();
    // Two signs that a terminal shows as nothing, and that a model can read as words.
    let text = "You test.\u{e0101}\u{fe0f}";
    let agent = json!({"can": "code", "model": "opus", "effort": "high", "max_minutes": "5", "max_tasks": "1", "text": text});
    world.write("team.json", &json!({"pulsar_team": 1, "agents": {"tester": agent}}).to_string());
    let file = world.path("team.json").display().to_string();
    let ran = world.at_terminal(&["team", "take", &file], "n\n");
    assert!(ran.out.contains("You test."), "{}", ran.out);
    assert_eq!(ran.out.contains(['\u{e0101}', '\u{fe0f}']), program::is_python(), "{:?}", ran.out);
}

/// The guard refuses `pulsar install` by its name. A program that a session downloaded or copied is refused by itself.
#[test]
fn no_session_of_an_agent_installs_or_updates() {
    let mut world = world!();
    world.set("PULSAR_CAN", "code");
    let installed = world.path("state/bin/pulsar");
    for command in [&["install"][..], &["update"], &["update", "--back"]] {
        let ran = world.pulsar(command);
        if program::is_python() {
            continue;
        }
        assert!(ran.code != Some(0) && ran.err.contains("an agent session"), "{command:?}: {ran:?}");
        assert!(!installed.exists(), "{command:?}: something was installed");
    }
}

/// What a person reads before `pulsar accept`, when somebody else changed a check.
#[test]
fn a_refused_change_of_a_check_is_shown_as_it_runs() {
    let world = world!();
    world.sync();
    let settings = format!("{CONFIG}\n[checks]\ntest = \"{COMMAND}\"\n");
    world.merge(BOB, &[(CONFIG_FILE, &settings)]);
    let ran = world.pulsar(&["sync"]);
    assert!(ran.code != Some(0), "{ran:?}");
    let said = format!("{}{}", ran.out, ran.err);
    assert!(said.contains("bob changed settings"), "{said}");
    assert_eq!(said.contains(COMMAND), !program::is_python(), "{said}");
    // The page shows the noted refusal.
    let noted = json_file(&world.path("state/page/demo/trouble.json")).to_string();
    assert_eq!(noted.contains(COMMAND), !program::is_python(), "{noted}");
}

#[test]
fn a_plan_whose_setup_command_opens_another_place_now_is_another_plan() {
    let world = world!().before_setup();
    world.git(&["checkout", "-q", "-b", "pulsar-init"], "");
    let opens = |path: &str| world.write(&format!("demo/{CONFIG_FILE}"), &format!("[environment]\nsetup_writes = [\"{path}\"]\n"));
    opens("~/shared-tools");
    let (number, _) = plan_with_a_setup(&world);
    opens("~/other-tools");
    let (now, _) = plan_with_a_setup(&world);
    assert_eq!(now == number, program::is_python(), "{number} {now}");
}
