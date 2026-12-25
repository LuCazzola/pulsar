//! Found by the attack on the guards (#190, #187): a setting that decides whether a merge waits for the CI.
use contract::stage::config;
use contract::{program, world};

const SETTINGS: &str = ".skills/pulsar/config.toml";
const WAITS: &str = "[ci]\nruns_checks = true\n";

/// Somebody else merges the change. It starts nothing until the person says yes, and then it is accepted for good.
#[test]
fn a_change_of_runs_checks_waits_for_the_persons_yes_in_rust() {
    let before = format!("{}{WAITS}", config());
    let world = world!(&before);
    world.sync();
    // The kept acceptance does not name the setting, as one from before 0.4.0: its value is the one of its own commit.
    let kept = std::fs::read_to_string(world.path("state/setup/demo.accepted.json")).expect("an acceptance");
    assert!(!kept.contains("runs_checks"), "{kept}");
    world.merge(contract::world::BOB, &[(SETTINGS, &config())]);
    let ran = world.pulsar(&["sync"]);
    if program::is_python() {
        assert_eq!(ran.code, Some(0), "{ran:?}");
        return;
    }
    assert!(ran.code != Some(0) && format!("{}{}", ran.out, ran.err).contains("ci.runs_checks: true -> nothing"), "{ran:?}");
    let yes = world.at_terminal(&["accept"], "y\n");
    assert_eq!(yes.code, Some(0), "{yes:?}");
    world.sync();
}
