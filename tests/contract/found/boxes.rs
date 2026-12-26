//! Known differences: the boxes of the Rust program hold what those of the Python program let through (#182).
//!
//! These cases fail on the day when Python does it too. Then they move to `tests/held.rs`.
use std::path::Path;

use contract::world::{CONFIG, folder_for_boxes};
use contract::{World, program, world};

fn python() -> bool {
    program::is_python()
}

/// Settings whose setup command runs `script` before the session of the reporter.
fn setup_of(script: &str, boxed: bool) -> String {
    format!("{CONFIG}[environment]\nsetup = \"{script}\"\nsetup_roles = [\"code\"]\nsetup_sandbox = {boxed}\n")
}

/// The names of tools and of containers for their logins, and the settings of git that sign in.
#[test]
fn a_key_in_a_variable_of_a_tool_reaches_no_session() {
    let mut world = world!().with_reporter();
    for name in ["DOCKER_AUTH_CONFIG", "npm_config__authToken", "GITHUBTOKEN"] {
        world.set(name, "the-key");
    }
    for (name, value) in [
        ("GIT_CONFIG_COUNT", "2"),
        ("GIT_CONFIG_KEY_0", "http.https://example.org/.extraheader"),
        ("GIT_CONFIG_VALUE_0", "the-key"),
        ("GIT_CONFIG_KEY_1", "user.signingkey"),
        ("GIT_CONFIG_VALUE_1", "kept"),
    ] {
        world.set(name, value);
    }
    assert_eq!(world.pulsar(&["sync"]).code, Some(0));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    let sessions = world.sessions();
    let [session] = &sessions[..] else { panic!("one session: {ran:?}") };
    let env = session["env"].as_object().expect("its variables");
    let keys: Vec<&String> = env.iter().filter(|(_, value)| value.as_str() == Some("the-key")).map(|(name, _)| name).collect();
    assert_eq!(keys.len(), if python() { 4 } else { 0 }, "{keys:?}");
    // The other setting of git stays, and git finds it: the numbers have no gap.
    let mine = world
        .command(Path::new("git"))
        .envs(env.iter().filter_map(|(name, value)| Some((name, value.as_str()?))))
        .args(["config", "user.signingkey"])
        .output();
    assert_eq!(String::from_utf8_lossy(&mine.expect("git starts").stdout).trim(), "kept");
}

/// The addresses that tools take with a login in them, under any name, also where git takes its settings.
#[test]
fn a_key_in_an_address_reaches_no_session() {
    let mut world = world!().with_reporter();
    let given = [
        ("PIP_INDEX_URL", "https://me:the-key@pypi.example/simple"),
        ("GOPROXY", "https://the-key@go.example"),
        ("REDIS_URL", "redis://:the-key@cache:6379"),
        ("YARN_NPM_AUTH_IDENT", "me:the-key"),
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "url.https://the-key@example.org/.insteadOf"),
        ("GIT_CONFIG_VALUE_0", "https://example.org/"),
    ];
    for (name, value) in given {
        world.set(name, value);
    }
    // Not the one for HTTPS: the runner itself would go through it.
    world.set("FTP_PROXY", "http://me:of-the-proxy@proxy.example:3128");
    assert_eq!(world.pulsar(&["sync"]).code, Some(0));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    let sessions = world.sessions();
    let [session] = &sessions[..] else { panic!("one session: {ran:?}") };
    let env = session["env"].as_object().expect("its variables");
    let keys: Vec<&String> =
        env.iter().filter(|(_, value)| value.as_str().is_some_and(|value| value.contains("the-key"))).map(|(name, _)| name).collect();
    assert_eq!(keys.len(), if python() { 5 } else { 0 }, "{keys:?}");
    assert_eq!(env["FTP_PROXY"], "http://me:of-the-proxy@proxy.example:3128");
}

/// One start of the reporter after this setup command, with no box: what it changed is looked at all the same.
fn after_setup(script: &str) -> (World, contract::Ran) {
    let world = world!(&setup_of(script, false)).with_reporter();
    assert_eq!(world.pulsar(&["sync"]).code, Some(0));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    (world, ran)
}

#[test]
fn a_setup_that_names_another_store_of_git_starts_no_session() {
    let (world, ran) = after_setup("mkdir -p .git/objects/info && echo /elsewhere > .git/objects/info/alternates");
    assert_eq!(world.sessions().len(), usize::from(python()), "{ran:?}");
    // A setup that only adds an object of its own goes on.
    let (world, ran) = after_setup("echo built | git hash-object -w --stdin");
    assert_eq!(world.sessions().len(), 1, "{ran:?}");
}

/// A file of 1 TB takes no room on the disk. To read it takes the better part of an hour, so Python is not asked.
#[test]
fn a_setup_that_leaves_a_file_too_large_to_read_starts_no_session() {
    if python() {
        return;
    }
    let (world, ran) = after_setup("truncate -s 1T .git/huge");
    assert!(world.sessions().is_empty() && ran.code != Some(0), "{ran:?}");
    let record = world.runs("demo-reporter").pop().expect("a record").to_string();
    assert!(record.contains("more than 4 GB") || ran.out.contains("more than 4 GB"), "{record} {ran:?}");
}

/// The person hides a folder above their home folder, such as the one of all homes. The setup command does not see in it.
/// The case has its folder where one with boxes has it, when cargo's folder for tests is `place`.
fn hidden_above_the_home_folder(place: &str) {
    // Every folder of such a case lies in this one, so it is above the home folder of the case.
    let above = folder_for_boxes(place);
    let settings = setup_of("cat ../../../../../beside > seen.txt; ls ~ >/dev/null && echo built > built.txt", true)
        .replace("deny_read = [\"~\"]", &format!("deny_read = [\"~\", \"{}\"]", above.display()));
    let world = World::with_boxes(place, env!("CARGO_BIN_EXE_stand-in"), &settings).with_reporter();
    assert!(world.path("home").starts_with(&above), "{} does not hide the home folder", above.display());
    world.write("beside", "of a neighbour");
    assert_eq!(world.pulsar(&["sync"]).code, Some(0));
    let ran = world.pulsar(&["run", "demo-reporter"]);
    let sessions = world.sessions();
    let [session] = &sessions[..] else { panic!("one session: {ran:?} {:?}", world.runs("demo-reporter")) };
    let work = Path::new(session["work"].as_str().expect("its folder"));
    let read = |name: &str| std::fs::read_to_string(work.join(name)).unwrap_or_default();
    assert_eq!(read("built.txt"), "built\n", "the box is of no use: {ran:?}");
    assert_eq!(read("seen.txt"), if python() { "of a neighbour" } else { "" });
}

#[test]
fn a_folder_above_the_home_folder_is_hidden_from_the_setup() {
    if program::box_for("boxes::a_folder_above_the_home_folder_is_hidden_from_the_setup") {
        hidden_above_the_home_folder(env!("CARGO_TARGET_TMPDIR"));
    }
}

/// The same with cargo's folder under `/tmp`, as in a checkout there, wherever this checkout is.
#[test]
fn a_folder_above_the_home_folder_is_hidden_from_the_setup_of_a_checkout_under_tmp() {
    if program::box_for("boxes::a_folder_above_the_home_folder_is_hidden_from_the_setup_of_a_checkout_under_tmp") {
        let under_tmp = tempfile::tempdir_in("/tmp").expect("a folder under /tmp");
        hidden_above_the_home_folder(under_tmp.path().to_str().expect("its name is text"));
    }
}

/// What a place says beside its answer goes to a file on this disk, and a question can take hours. The Python program has
/// no limit for it either, so it is not asked: the case would fill the disk.
#[test]
fn a_place_that_floods_the_disk_beside_its_answer_is_told_to_the_person() {
    if python() {
        return;
    }
    let world = world!();
    // `-G` and `-O` ask the person's own `ssh` alone. Every other call reaches the place.
    world.program("ssh", "case \" $* \" in *\" -G \"*|*\" -O \"*) exit 0 ;; esac\nexec yes >&2");
    world.sync();
    let add =
        ["place", "add", "far", "--project", "acme/demo", "--ssh", "zofia@big", "--folder", "~/jobs", "--hours", "0.2", "--box", "bwrap"];
    let ran = world.at_terminal(&add, "");
    assert!(ran.code != Some(0) && ran.out.contains("says too much beside its answer"), "{ran:?}");
}
