//! `COVERAGE.md` has a line for each command and for each lock, and the cases that it names are there and run.
use std::collections::BTreeSet;
use std::path::Path;

use contract::{program, world};
use regex::Regex;

const TABLE: &str = include_str!("../COVERAGE.md");
/// The one program of all cases. Cargo runs no file that is not named in it.
const ALL: &str = include_str!("all.rs");

/// The first two cells of each row of the tables under the headings that `wanted` takes.
fn rows(text: &str, wanted: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    let (mut inside, mut found) = (false, Vec::new());
    for line in text.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            inside = wanted(heading);
        } else if let Some(row) = line.strip_prefix("| ").filter(|_| inside) {
            let mut cells = row.split(" | ").map(|cell| cell.trim_end_matches(" |").trim().to_string());
            found.extend(cells.next().zip(cells.next()));
        }
    }
    found.into_iter().filter(|(first, _)| first != "Lock" && first != "Command").collect()
}

/// The first cells, each of which stands there once.
fn names(rows: &[(String, String)]) -> BTreeSet<String> {
    let names: BTreeSet<String> = rows.iter().map(|(name, _)| name.trim_matches('`').to_string()).collect();
    assert_eq!(names.len(), rows.len(), "a line stands there twice");
    names
}

/// The commands that a `--help` text lists. What Python has as a script of its own, and `help` itself, are none.
fn listed(help: &str) -> BTreeSet<String> {
    // argparse writes them as `{a,b}`, and clap one in each line under `Commands:`.
    if let Some((names, _)) = help.split_once('{').and_then(|(_, rest)| rest.split_once('}')) {
        return names.split(',').map(|name| name.split_whitespace().collect()).collect();
    }
    let below = help.split_once("\nCommands:\n").map_or("", |(_, rest)| rest);
    let lines = below.lines().take_while(|line| !line.is_empty());
    let names = lines.filter_map(|line| line.strip_prefix("  ")?.split_whitespace().next());
    names.filter(|name| !["compare", "help", "role-guard"].contains(name)).map(str::to_string).collect()
}

#[test]
fn each_command_and_each_lock_has_a_line() {
    let world = world!();
    let help = world.pulsar(&["--help"]).out;
    let rows_of_commands = names(&rows(TABLE, |heading| heading == "Commands"));
    let listed = listed(&help);
    assert!(listed.len() > 30, "the commands in `--help`: {listed:?}");
    let missing: Vec<&String> = listed.difference(&rows_of_commands).collect();
    assert!(missing.is_empty(), "no line for: {missing:?}");
    // A hook or a timer's command is not in the `--help` of each program, and its line must name one that is there.
    for command in &rows_of_commands {
        let ran = world.pulsar(&[command, "--help"]);
        assert_eq!(ran.code, Some(0), "there is no command `{command}`: {ran:?}");
    }

    let safety = std::fs::read_to_string(program::repository().join("docs/safety.md")).expect("docs/safety.md");
    for heading in ["The locks", "A job in its box"] {
        let locks = rows(&safety, |one| one == heading);
        assert!(!locks.is_empty(), "docs/safety.md has no table under `{heading}`");
        assert_eq!(names(&rows(TABLE, |one| one == heading)), names(&locks), "{heading}");
    }
}

#[test]
fn each_line_names_a_case_that_is_there_or_says_why_not() {
    // `python/` goes with the Python program, as the cases in it do.
    for folder in ["tests", "attacks", "found", "python"].into_iter().filter(|folder| *folder != "python" || program::python().is_file()) {
        for file in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(folder)).expect("a folder of cases") {
            let name = file.expect("a file of cases").file_name().into_string().expect("a name");
            let line = format!("mod {};", name.trim_end_matches(".rs"));
            assert!(
                name == "all.rs" || ALL.lines().any(|one| one == line),
                "tests/all.rs does not name {folder}/{name}, so it does not run"
            );
        }
    }

    let case = Regex::new(r"`(\w+)::(\w+)`").expect("a pattern");
    let task = Regex::new(r"#\d+").expect("a pattern");
    for (name, covered) in rows(TABLE, |_| true) {
        assert!(case.is_match(&covered) || task.is_match(&covered) || covered.starts_with("None: "), "{name}: {covered}");
        for found in case.captures_iter(&covered) {
            // These go with the Python program: the step from it, and the case that needs its `run` (#147).
            let goes = &found[1] == "from_python" || &found[2] == "a_dead_computers_lock_is_taken_over_and_a_living_ones_is_not";
            if goes && !program::python().is_file() {
                continue;
            }
            let here = Path::new(env!("CARGO_MANIFEST_DIR"));
            let there = ["tests", "attacks", "found", "python"].iter().any(|folder| {
                let text = std::fs::read_to_string(here.join(folder).join(format!("{}.rs", &found[1]))).unwrap_or_default();
                text.contains(&format!("fn {}()", &found[2]))
            });
            assert!(there, "{name}: there is no case {}", &found[0]);
        }
    }
}
