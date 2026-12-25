//! `compare-state`, the command that the owner runs once on a real state folder, and the two `--help` texts.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};

use contract::compare::{KNOWN, Known, compare};
use contract::{Ran, World, program, world};
use regex::Regex;

const SECRET: &str = "s3cr3t-that-no-copy-has";
const COMMAND: &str = env!("CARGO_BIN_EXE_compare-state");

/// The state folder of 0.3.22 with the two folders that the command gets.
fn computer() -> (World, PathBuf, PathBuf) {
    let world = world!();
    contract::earlier::state_of_0_3_22(&world);
    let [state, settings] = ["state", "config"].map(|folder| world.path(folder));
    (world, state, settings)
}

/// The command as the owner types it.
fn run(world: &World, programs: [&Path; 2]) -> Ran {
    let mut command = world.command(Path::new(COMMAND));
    // From the folder of the case, so a path that counts from there is good too.
    let done = command.current_dir(world.path("")).args(["state", "config"]).args(programs).output().expect("it starts");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    Ran { code: done.status.code(), out: text(&done.stdout), err: text(&done.stderr) }
}

/// A program of the case that stands for one of the two.
fn fake(world: &World, name: &str, script: &str) -> PathBuf {
    world.program(name, script);
    world.path("bin").join(name)
}

/// Each file and link under `folder`, with its time and what it holds.
fn all(folder: &Path) -> BTreeMap<PathBuf, (i64, i64, Vec<u8>)> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for path in fs::read_dir(&folder).expect("a folder").map(|entry| entry.expect("an entry").path()) {
            let about = fs::symlink_metadata(&path).expect("it is there");
            let holds = if about.is_file() { fs::read(&path).expect("a file") } else { Vec::new() };
            if about.is_dir() {
                folders.push(path.clone());
            }
            found.insert(path, (about.mtime(), about.mtime_nsec(), holds));
        }
    }
    found
}

#[test]
fn only_the_listed_files_are_copied_and_no_link_is_followed() {
    let (world, state, _) = computer();
    // In each other kind of file.
    for file in [
        "config/demo.app.env",
        "config/demo.app.pem",
        "config/page.json",
        "config/other.env",
        "config/demo/key",
        "state/app/demo.json",
        "state/accounts/demo/claude/.credentials.json",
        "state/jobs/1/job.json",
        "state/active/demo-squad.json",
        "state/runs/demo-squad/20261222-020001/stderr.log",
        "state/runs/demo-squad/20261222-020001/answers/token",
        "state/repos/demo/base/not-committed",
        "state/repos/demo-zoe/work/src/key.json",
        "state/setup/plans/1.json",
        "secret",
    ] {
        world.write(file, SECRET);
    }
    world.git(&["-C", &state.join("repos/demo/base").display().to_string(), "config", "http.extraheader", SECRET], "");
    // And behind a link, at names that the list has.
    let secret = world.path("secret");
    for link in ["config/leak.toml", "state/routines/leak.json", "state/runs/demo-zoe/20261222-093000/answers.json"] {
        symlink(&secret, world.path(link)).expect("a link");
    }
    fs::create_dir(world.path("state/runs/demo-max")).expect("a folder");
    fs::create_dir(world.path("state/runs/demo-max/20261222-020001")).expect("a folder");
    symlink(&secret, world.path("state/runs/demo-max/20261222-020001/meta.json")).expect("a link");
    world.write("elsewhere/agents/leak.md", SECRET);
    symlink(world.path("elsewhere"), world.path("config/linked")).expect("a link to a folder");
    fs::hard_link(&secret, world.path("config/demo/methods/hard.md")).expect("another name of the key");

    // Each says what it can reach, and in its own words, so each line shows as a difference. It lists its own folders,
    // and searches the whole temporary folder, with the first copy and what was read of the clone.
    let looks = |word: &str| {
        let list = r#"cd "$PULSAR_HOME/.." && find state config -type f -o -type l"#;
        format!(r#"{{ {list}; grep -R {SECRET} "$PULSAR_HOME/../.."; }} | sed "s/^/{word} /""#)
    };
    let old = fake(&world, "old", &looks("old"));
    let new = fake(&world, "new", &looks("new"));
    let ran = run(&world, [&old, &new]);
    assert!(!ran.out.contains(SECRET) && !ran.err.contains(SECRET), "{ran:?}");
    let copied: BTreeSet<&str> = ran.out.lines().filter_map(|line| line.trim_start().strip_prefix("Rust:   new ")).collect();
    let wanted = [
        "config/demo.toml",
        "config/demo/agents/max.md",
        "config/demo/agents/zoe.md",
        "config/demo/constellations/squad.toml",
        "config/demo/methods/tiger.md",
        "state/paused/demo",
        "state/routines/demo-max.json",
        "state/routines/demo-squad.json",
        "state/routines/demo-zoe.json",
        "state/runs/demo-squad/20261222-020001/meta.json",
        "state/runs/demo-squad/20261223-020001/meta.json",
        "state/runs/demo-zoe/20261222-093000/meta.json",
        "state/setup/demo.accepted.json",
        "state/setup/demo.json",
        "state/setup/demo.team.json",
    ];
    assert_eq!(copied, BTreeSet::from(wanted), "{}", ran.out);
    for link in ["config/leak.toml", "config/linked", "state/routines/leak.json", "config/demo/methods/hard.md", "020001/meta.json"] {
        assert!(!ran.lines_with(&["left out, it is a link: ", link]).is_empty(), "{link}: {}", ran.out);
    }
    // And with the two programs themselves.
    let ran = run(&world, [&program::before(), &program::under_test()]);
    assert!(!ran.out.contains(SECRET) && !ran.err.contains(SECRET), "{ran:?}");
}

#[test]
fn it_writes_in_no_given_folder_and_reaches_no_service() {
    let (world, state, settings) = computer();
    // A run that died left this. `status` of the program writes a record for it, in its copy alone.
    world.write("state/active/demo-squad.json", r#"{"agent": "zoe"}"#);
    let called = world.path("called").display().to_string();
    for name in ["systemctl", "systemd-run", "gh", "claude", "loginctl", "ssh"] {
        world.program(name, &format!("echo {name} \"$@\" >> '{called}'; exit 1"));
    }
    let before = [all(&state), all(&settings)];
    let ran = run(&world, [&program::before(), &program::under_test()]);
    assert_eq!((ran.code, ran.out.lines().last()), (Some(0), Some("the same")), "{ran:?}");
    assert!(ran.out.contains("compared: pulsar status demo\n"), "{}", ran.out);
    let part =
        "not in the comparison of `status`: what needs GitHub (the tasks of each line, the open pull requests), and who is at work\n";
    assert!(ran.out.contains(part), "{}", ran.out);
    assert_eq!([all(&state), all(&settings)], before);
    assert!(!world.path("called").exists(), "{}", fs::read_to_string(world.path("called")).unwrap_or_default());
    assert!(world.github.requests().is_empty(), "GitHub was asked");
}

#[test]
fn a_difference_shows_both_lines_side_by_side_and_counts() {
    let (world, state, settings) = computer();
    let old = fake(&world, "old", r#"echo same; echo "old $1"; echo end; [ "$1" != list ] || echo more"#);
    let new = fake(&world, "new", r#"echo same; echo "new $1"; echo end; [ "$1" != status ] || exit 3"#);
    let ran = run(&world, [&old, &new]);
    let list = "\ndifference in `pulsar list`\n  Python: old list\n  Rust:   new list\n";
    let more = "\ndifference in `pulsar list`\n  Python: more\n  Rust:   (no line)\n";
    let end = "\ndifference in `pulsar status demo`\n  Python: (no line)\n  Rust:   (ends with code 3)\n";
    assert!([list, more, end].iter().all(|text| ran.out.contains(text)), "{}", ran.out);
    // list: 2, status: 2, doctor: 1, and each of the 3 routines: 1.
    assert_eq!((ran.code, ran.out.lines().last()), (Some(1), Some("8 differences")), "{ran:?}");

    // One that `COVERAGE.md` names is shown with its words, and does not count.
    const NAMED: &[Known] = &[
        Known { command: "list", line: " list", coverage: "the words of the table" },
        Known { command: "list", line: "more", coverage: "other words" },
    ];
    let report = compare(&state, &settings, &old, &new, NAMED).expect("compared");
    assert_eq!(report.count(), 6, "{}", report.text());
    let named = "\ndifference in `pulsar list` (known, COVERAGE.md: \"the words of the table\")\n  Python: old list\n";
    assert!(report.text().contains(named), "{}", report.text());
    let table = include_str!("../COVERAGE.md");
    KNOWN.iter().for_each(|known| assert!(table.contains(known.coverage), "COVERAGE.md has no `{}`", known.coverage));
}

#[test]
fn of_doctor_the_word_of_each_item_of_this_computer_is_compared() {
    let (world, state, settings) = computer();
    let says = |lines: &str| format!(r#"[ "$1" != doctor ] || printf '%s\n' {lines}"#);
    let old = fake(
        &world,
        "old",
        &says("'pass  runner installed: here' 'note  constellation squad: on' 'FAIL  labels: none' '1 failed: labels'"),
    );
    let new = fake(&world, "new", &says("'pass  runner installed' 'FAIL  constellation squad: off' 'pass  labels' 'a fault'"));
    let report = compare(&state, &settings, &old, &new, &[]).expect("compared");
    let sides: Vec<_> = report.differences.iter().map(|one| (one.python.as_deref(), one.rust.as_deref())).collect();
    assert_eq!(sides, [(Some("note  constellation squad"), Some("FAIL  constellation squad")), (None, Some("a fault"))]);
}

#[test]
fn lines_that_both_have_are_no_difference_wherever_they_stand() {
    let (world, state, settings) = computer();
    let old = fake(&world, "old", r"printf '%s\n' one a b two c d e three");
    let new = fake(&world, "new", r"printf '%s\n' a b TWO c d new e");
    let report = compare(&state, &settings, &old, &new, &[]).expect("compared");
    let list: Vec<_> = report.differences.iter().filter(|one| one.command == "list").collect();
    let sides: Vec<_> = list.iter().map(|one| (one.python.as_deref(), one.rust.as_deref())).collect();
    let wanted = [(Some("one"), None), (Some("two"), Some("TWO")), (None, Some("new")), (Some("three"), None)];
    assert_eq!(sides, wanted, "{}", report.text());
}

/// No record of a run is deleted, so `logs` of an old computer is long. A table of each line of one program times each
/// line of the other would take 3 GB here.
#[test]
fn a_long_output_takes_little_memory() {
    let (world, _, _) = computer();
    let old = fake(&world, "old", "seq 20000");
    let new = fake(&world, "new", "seq 20000 | sed '10000s/.*/other/'");
    let limited = r#"ulimit -v 1000000; exec "$0" state config "$@""#; // in KB
    let mut command = world.command(Path::new("/bin/sh"));
    command.current_dir(world.path("")).args(["-c", limited, COMMAND]).args([&old, &new]);
    let done = command.output().expect("it starts");
    let out = String::from_utf8_lossy(&done.stdout);
    let one = "  Python: 10000\n  Rust:   other\n";
    assert!(out.contains(one) && out.ends_with("differences\n"), "{:?}\n{out}", done.status);
}

#[test]
fn without_a_clone_status_is_not_called_the_same() {
    let (world, state, _) = computer();
    fs::remove_dir_all(state.join("repos")).expect("the clone");
    let ran = run(&world, [&program::before(), &program::under_test()]);
    assert_eq!((ran.code, ran.out.lines().last()), (Some(1), Some("1 difference")), "{ran:?}");
    assert!(ran.out.contains("not compared: pulsar status demo: the state folder has no clone of it\n"), "{}", ran.out);
    assert!(!ran.out.contains("not in the comparison of `status`"), "{}", ran.out);
}

#[test]
fn the_copy_goes_away_also_after_a_fault() {
    let (mut world, state, _) = computer();
    let kept = world.path("copies");
    fs::create_dir(&kept).expect("a folder");
    world.set("TMPDIR", &kept.display().to_string());
    let old = fake(&world, "old", "exit 0");
    let broken = fake(&world, "broken", "");
    fs::write(&broken, "#!/no/such/shell\n").expect("a program that does not start");
    let ran = run(&world, [&old, &broken]);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert!(ran.out.starts_with("not compared: ") && ran.out.contains("broken"), "{ran:?}");
    assert_eq!(all(&kept).len(), 0, "a copy stays");
    // A fault before a program starts: a folder that holds no routine.
    fs::remove_dir_all(state.join("routines")).expect("the routines");
    let ran = run(&world, [&old, &old]);
    assert_eq!((ran.code, ran.out.contains("no routine")), (Some(1), true), "{ran:?}");
    assert_eq!(all(&kept).len(), 0, "a copy stays");
}

/// What Python's `--help` names and the Rust program dropped on purpose. `COVERAGE.md` gives the reason of each.
const RUST_DROPPED: &[&str] = &["login-guard --harness", "session-guard --harness", "talk-guard --harness"];

/// The `--help` text of a command, on wide lines.
fn help(world: &World, program: &Path, words: &[String]) -> Option<String> {
    let done = world.command(program).args(words).arg("--help").env("COLUMNS", "1000").output().expect("it starts");
    done.status.success().then(|| String::from_utf8_lossy(&done.stdout).into_owned())
}

/// The options that a text names at the start of its lines.
fn options(text: &str) -> BTreeSet<String> {
    let line = Regex::new(r"(?m)^ {2,6}(-[A-Za-z]\b|--[a-z][a-z-]*)(?:[ ,]+(--[a-z][a-z-]*))?").expect("a pattern");
    let names = line.captures_iter(text).flat_map(|found| [found.get(1), found.get(2)]).flatten();
    names.map(|name| name.as_str().to_string()).filter(|name| name != "--help" && name != "-h").collect()
}

/// What Python has at `words` and below, and Rust lacks: a command, or an option as `<command> <option>`.
fn lacks(world: &World, words: &[String], text: &str, found: &mut Vec<String>) {
    // argparse writes the commands below one as `{a,b}` in the part of the arguments.
    let below = Regex::new(r"(?m)^positional arguments:\n(?: {2}\S.*\n)*? {2}\{([^}]*)\}").expect("a pattern");
    let mut here = help(world, &program::under_test(), words).expect("Rust has it");
    let names = below.captures(text).map(|found| found[1].to_string()).unwrap_or_default();
    for name in names.split(',').filter(|name| !name.is_empty()) {
        let words: Vec<String> = words.iter().cloned().chain([name.to_string()]).collect();
        let theirs = help(world, &program::python(), &words).expect("Python has it");
        let Some(ours) = help(world, &program::under_test(), &words) else {
            found.push(words.join(" "));
            continue;
        };
        // A choice of an argument gives the text of its command again. Rust can have a command for it, with the options.
        if theirs == text {
            here += &ours;
        } else {
            lacks(world, &words, &theirs, found);
        }
    }
    let ours = options(&here);
    found.extend(options(text).difference(&ours).map(|option| format!("{} {option}", words.join(" ")).trim().to_string()));
}

#[test]
fn the_help_of_rust_lacks_only_what_is_listed_here() {
    let world = world!();
    if program::is_python() || !program::python().is_file() {
        return; // the program under test is Python, or Python is gone: there is nothing to compare
    }
    let text = help(&world, &program::python(), &[]).expect("Python");
    let mut found = Vec::new();
    lacks(&world, &[], &text, &mut found);
    found.sort();
    assert_eq!(found, RUST_DROPPED, "bring what is new, or drop it here and in COVERAGE.md with its reason");
    let table = include_str!("../COVERAGE.md");
    for dropped in RUST_DROPPED {
        assert!(table.contains(&format!("`{dropped}`")), "COVERAGE.md does not name `{dropped}` as dropped");
    }
}

#[test]
fn the_reader_of_a_help_text_sees_the_options_of_both_programs() {
    let python = "options:\n  -h, --help  show\n  -n N\n  --name NAME  a few words\n  --yes-no [EFFECT ...]  what\n";
    let rust = "Options:\n  -n <N>                 [default: 5]\n      --name <NAME>      A few words\n      --yes-no [<E>...]  what\n  -h, --help             Print help\n";
    assert_eq!(options(python), options(rust));
    assert_eq!(options(python).into_iter().collect::<Vec<_>>(), ["--name", "--yes-no", "-n"]);
}
