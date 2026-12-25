//! Known differences: `pulsar verify` of the Python program hides a refused folder and the error of a failed check (#1).
//!
//! The case fails on the day when Python does it too. Then it moves to `tests/setup.rs`.
use contract::world::{ACME, CONFIG};
use contract::{program, world};

/// The first check fails with its error on an early line, and says at its end that all is well. The second one passes.
#[test]
fn a_refused_folder_and_the_error_of_a_failed_check_are_shown() {
    let config = |more: &str| {
        format!("{}\n[checks]\nfirst = \"sh check.sh\"\nlast = \"true\"\n", CONFIG.replace("[limits]", &format!("{more}\n[limits]")))
    };
    let world = world!(&config("")).with_reporter();
    world.program("socat", "exit 0");
    let script = "echo 'uvx: not found' >&2\necho 'PULSAR-CHECK 1 0 1 ok'\necho 'pass  sh check.sh'\nexit 3\n";
    world.merge(ACME, &[("check.sh", script), (".gitignore", ".env\n")]);
    world.sync();
    let python = program::that_does("verify") == program::python();

    let ran = world.pulsar(&["verify", "."]);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert_eq!((ran.lines_with(&["FAIL", "sh check.sh", "exit 3"]).len(), ran.lines_with(&["pass  true"]).len()), (1, 1), "{ran:?}");
    assert_ne!(ran.out.contains("uvx: not found"), python, "{ran:?}");
    // The login test runs after a failed check too, and its token is worth nothing afterwards.
    assert_eq!(ran.lines_with(&["pass  in a session, "]).len(), 9 + usize::from(python), "{ran:?}");
    assert_ne!(ran.out.contains("not tested: the runner pushes a work branch"), python, "{ran:?}");
    assert!(world.github.open_tokens().is_empty(), "{ran:?}");

    // Settings that this computer accepted, with two folders that no session gets.
    world.merge(ACME, &[(".skills/pulsar/config.toml", &config("allow_read = [\"~/.local/bin\"]\nallow_write = [\"~/.ssh\"]"))]);
    let accept = world.at_terminal(&["accept"], "y\n");
    let before = world.sessions().len();
    let ran = world.pulsar(&["verify", "."]);
    let named = |list: &str, path: &str| format!("{}{}", ran.out, ran.err).contains(&format!("sandbox.{list}: {path} opens "));
    let shown = (named("allow_read", "~/.local/bin"), named("allow_write", "~/.ssh"), world.sessions().len() == before);
    assert_eq!(ran.code, Some(1), "{accept:?} {ran:?}");
    assert_eq!(shown, (!python, !python, !python), "{accept:?} {ran:?}");
}
