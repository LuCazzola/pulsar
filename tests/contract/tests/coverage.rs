//! Each command and each lock has a case, and the cases that are named are there and run. `COVERAGE.md` has the rows. A case
//! names what it covers with a line `/// Covers: <command or lock>` above it, so that a new case changes no row.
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

/// A name without the backticks around all of it.
fn bare(name: &str) -> &str {
    let inner = name.strip_prefix('`').and_then(|rest| rest.strip_suffix('`'));
    inner.filter(|inner| !inner.contains('`')).unwrap_or(name)
}

/// The first cells, each of which stands there once.
fn names(rows: &[(String, String)]) -> BTreeSet<String> {
    let names: BTreeSet<String> = rows.iter().map(|(name, _)| bare(name).to_string()).collect();
    assert_eq!(names.len(), rows.len(), "a line stands there twice");
    names
}

const LOCKS: [&str; 2] = ["The locks", "A job in its box"];
const FOLDERS: [&str; 3] = ["tests", "attacks", "found"];

/// Each file of cases: its folder, its name without `.rs`, and its text.
fn case_files() -> Vec<(String, String, String)> {
    let mut found = Vec::new();
    for folder in FOLDERS {
        for file in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(folder)).expect("a folder of cases") {
            let path = file.expect("a file of cases").path();
            let name = path.file_name().expect("a name").to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue; // a tool's own folder, and no file of cases
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            found.push((folder.to_string(), name.trim_end_matches(".rs").to_string(), text));
        }
    }
    found
}

/// Each line `/// Covers: <name>`: the name and the case below it. A line with no case below is a fault.
fn covered(files: &[(String, String, String)]) -> (Vec<(String, String)>, Vec<String>) {
    let (mut found, mut faults) = (Vec::new(), Vec::new());
    for (_, file, text) in files {
        let (mut waiting, mut test) = (Vec::new(), false);
        for line in text.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix("/// Covers:") {
                waiting.push(bare(name.trim()).to_string());
            } else if line == "#[test]" {
                test = true;
            } else if !waiting.is_empty() && !line.starts_with("///") && (!line.starts_with("#[") || line.starts_with("#[ignore")) {
                let case = line.strip_prefix("fn ").and_then(|rest| rest.split_once('(')).map(|(case, _)| case);
                match case.filter(|_| test) {
                    Some(case) => found.extend(waiting.drain(..).map(|name| (name, format!("`{file}::{case}`")))),
                    None => faults.extend(waiting.drain(..).map(|name| format!("{file}.rs: `Covers: {name}` stands above no case"))),
                }
                test = false;
            } else if waiting.is_empty() && !line.starts_with("#[") && !line.starts_with("//") {
                test = false;
            }
        }
        faults.extend(waiting.into_iter().map(|name| format!("{file}.rs: `Covers: {name}` stands above no case")));
    }
    (found, faults)
}

/// Each command and lock that has no case, and each name that is neither.
fn uncovered(
    table: &str,
    safety: &str,
    files: &[(String, String, String)],
    listed: &BTreeSet<String>,
    exists: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let (covered, mut faults) = covered(files);
    let mut commands = names(&rows(table, |heading| heading == "Commands"));
    let mut others: BTreeSet<String> = covered.into_iter().map(|(name, _)| name).collect();
    for heading in LOCKS {
        let locks = names(&rows(safety, |one| one == heading));
        if locks.is_empty() {
            faults.push(format!("docs/safety.md has no table under `{heading}`"));
        }
        let mut has = names(&rows(table, |one| one == heading));
        has.extend(others.iter().filter(|name| locks.contains(*name)).cloned());
        others.retain(|name| !locks.contains(name));
        faults.extend(locks.difference(&has).map(|lock| format!("{heading}: no case for `{lock}`")));
        faults.extend(has.difference(&locks).map(|lock| format!("{heading}: docs/safety.md has no lock `{lock}`")));
    }
    commands.extend(others);
    faults.extend(listed.difference(&commands).map(|command| format!("no case for the command `{command}`")));
    let unknown = commands.iter().filter(|command| !exists(command));
    faults.extend(unknown.map(|command| format!("there is no command or lock `{command}`")));
    faults
}

/// Each row that names neither a case, a task nor a reason, and each named case that is not there.
fn unfound(table: &str, files: &[(String, String, String)]) -> Vec<String> {
    let case = Regex::new(r"`(\w+)::(\w+)`").expect("a pattern");
    let task = Regex::new(r"#\d+").expect("a pattern");
    let mut faults = Vec::new();
    for (name, covered) in rows(table, |_| true) {
        if !(case.is_match(&covered) || task.is_match(&covered) || covered.starts_with("None: ")) {
            faults.push(format!("{name}: {covered}"));
        }
        for found in case.captures_iter(&covered) {
            let function = format!("fn {}()", &found[2]);
            if !files.iter().any(|(_, file, text)| *file == found[1] && text.contains(&function)) {
                faults.push(format!("{name}: there is no case {}", &found[0]));
            }
        }
    }
    faults
}

/// The commands that a `--help` text lists. `help` itself is none.
fn listed(help: &str) -> BTreeSet<String> {
    let below = help.split_once("\nCommands:\n").map_or("", |(_, rest)| rest);
    let lines = below.lines().take_while(|line| !line.is_empty());
    let names = lines.filter_map(|line| line.strip_prefix("  ")?.split_whitespace().next());
    names.filter(|name| !["compare", "help", "role-guard"].contains(name)).map(str::to_string).collect()
}

#[test]
fn each_command_and_each_lock_has_a_line() {
    let world = world!();
    let help = world.pulsar(&["--help"]).out;
    let listed = listed(&help);
    assert!(listed.len() > 30, "the commands in `--help`: {listed:?}");
    let safety = std::fs::read_to_string(program::repository().join("docs/safety.md")).expect("docs/safety.md");
    // A hook or a timer's command is not in the `--help` of each program, and its line must name one that is there.
    let exists = |command: &str| {
        let words: Vec<&str> = command.split(' ').chain(["--help"]).collect();
        world.pulsar(&words).code == Some(0)
    };
    let faults = uncovered(TABLE, &safety, &case_files(), &listed, &exists);
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn each_line_names_a_case_that_is_there_or_says_why_not() {
    let files = case_files();
    for (folder, name, _) in &files {
        let line = format!("mod {name};");
        assert!(name == "all" || ALL.lines().any(|one| one == line), "tests/all.rs does not name {folder}/{name}, so it does not run");
    }
    let faults = unfound(TABLE, &files);
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn a_planted_fault_of_each_kind_is_found() {
    let table = "## Commands\n\n| `run` | `one::a` |\n\n## The locks\n\n| Old | `one::a` |\n\n## A job in its box\n\n| Box | `one::a` |\n";
    let safety = "## The locks\n\n| Old | x |\n| New `ssh` | x |\n\n## A job in its box\n\n| Box | x |\n";
    let listed: BTreeSet<String> = ["run", "restless"].map(String::from).into();
    let exists = |command: &str| listed.contains(command);
    let file = |text: &str| vec![("tests".to_string(), "one".to_string(), format!("#[test]\nfn a() {{}}\n{text}"))];
    let faults = |text: &str| uncovered(table, safety, &file(text), &listed, &exists);
    // The lines are put together, so that no line of this file is read as one of its own.
    let case = |name: &str, rest: &str| format!("/// {}: {name}\n{rest}", "Covers");
    let test = "#[test]\n#[cfg(unix)]\nfn b() {}\n";
    let whole = case("`restless`", test) + &case("New `ssh`", test);
    assert_eq!(faults(&whole), Vec::<String>::new());

    let one = |text: String, words: &str| {
        let found = faults(&(whole.clone() + &text));
        assert!(found.len() == 1 && found[0].contains(words), "{words}: {found:?}");
    };
    assert_eq!(faults(&case("New `ssh`", test)), ["no case for the command `restless`"]);
    assert_eq!(faults(&case("restless", test)), ["The locks: no case for `New `ssh``"]);
    one(case("no-such", test), "there is no command or lock `no-such`");
    one(case("run", "fn helper() {}\n"), "stands above no case");
    one(case("run", "#[test]\n#[ignore]\nfn c() {}\n"), "stands above no case");
    one(case("run", ""), "stands above no case");

    assert_eq!(unfound(table, &file("")), Vec::<String>::new());
    let gone = unfound("## Commands\n\n| `run` | `one::gone` |\n| `set` | later |\n", &file(""));
    assert_eq!(gone, ["`run`: there is no case `one::gone`", "`set`: later"]);
}
