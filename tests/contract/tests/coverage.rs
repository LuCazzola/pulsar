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

#[test]
fn each_command_and_each_lock_has_a_line() {
    let help = world!().pulsar(&["--help"]);
    let listed = help.out.split_once('{').and_then(|(_, rest)| rest.split_once('}')).expect("the commands in `--help`").0;
    let commands: BTreeSet<String> = listed.split(',').map(|name| name.split_whitespace().collect()).collect();
    assert_eq!(names(&rows(TABLE, |heading| heading == "Commands")), commands);

    let safety = std::fs::read_to_string(program::repository().join("docs/safety.md")).expect("docs/safety.md");
    for heading in ["The locks", "A job in its box"] {
        let locks = rows(&safety, |one| one == heading);
        assert!(!locks.is_empty(), "docs/safety.md has no table under `{heading}`");
        assert_eq!(names(&rows(TABLE, |one| one == heading)), names(&locks), "{heading}");
    }
}

#[test]
fn each_line_names_a_case_that_is_there_or_says_why_not() {
    for folder in ["tests", "attacks", "found"] {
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
            let here = Path::new(env!("CARGO_MANIFEST_DIR"));
            let there = ["tests", "attacks", "found"].iter().any(|folder| {
                let text = std::fs::read_to_string(here.join(folder).join(format!("{}.rs", &found[1]))).unwrap_or_default();
                text.contains(&format!("fn {}()", &found[2]))
            });
            assert!(there, "{name}: there is no case {}", &found[0]);
        }
    }
}
