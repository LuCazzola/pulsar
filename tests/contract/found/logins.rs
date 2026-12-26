//! Known differences: `pulsar verify` of the Python program hands logins of the person to the setup command and to the
//! session of its checks.
//!
//! The case fails on the day when Python does not do it either. Then it moves to `tests/setup.rs`.
use contract::world::{ACME, CONFIG};
use contract::{program, world};

/// The variables that lead to a login of the person.
const LOGINS: [&str; 8] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "SSH_AUTH_SOCK",
    "GIT_ASKPASS",
    "SSH_ASKPASS",
    "GIT_SSH_COMMAND",
    "DBUS_SESSION_BUS_ADDRESS",
];
const HARMLESS: [&str; 2] = ["GIT_AUTHOR_NAME", "HTTPS_PROXY"];

#[test]
fn the_setup_and_the_checks_of_verify_get_no_login_of_the_person() {
    let config =
        format!("{CONFIG}\n[environment]\nsetup = \"sh setup.sh\"\nsetup_sandbox = false\n[checks]\nsaw-none = \"test ! -s leaked.txt\"\n");
    let mut world = world!(&config).with_reporter();
    world.program("socat", "exit 0");
    let setup = format!("env | grep -E '^({})=' > leaked.txt || true\n", LOGINS.join("|"));
    world.merge(ACME, &[("setup.sh", &setup)]);
    world.sync();
    for name in LOGINS {
        world.set(name, if name.ends_with("TOKEN") { "a-key-of-the-person" } else { "/login-of-the-person" });
    }
    for name in HARMLESS {
        world.set(name, "http://harmless.example");
    }
    world.set("NO_PROXY", "*"); // the proxy is not there, and the program reaches GitHub without it
    let python = program::is_python();

    let ran = world.pulsar(&["verify", "."]);
    let sessions = world.sessions();
    let checks = sessions.first().unwrap_or_else(|| panic!("no session: {ran:?}"));
    let env = checks["env"].as_object().expect("its variables");
    let found: Vec<&str> = LOGINS.into_iter().filter(|name| env.contains_key(*name)).collect();
    // Python takes out those with a token or a socket by their names. The setup box takes the desktop's bus out too.
    let kept = ["GIT_ASKPASS", "SSH_ASKPASS", "GIT_SSH_COMMAND", "DBUS_SESSION_BUS_ADDRESS"];
    assert_eq!(found, if python { kept.to_vec() } else { vec![] }, "{ran:?}");
    // The check passes only when the setup command saw none of them.
    assert_eq!(ran.lines_with(&["pass  test ! -s leaked.txt"]).len(), usize::from(!python), "{ran:?}");
    for name in HARMLESS {
        assert_eq!(env[name], "http://harmless.example", "{name}");
    }
}
