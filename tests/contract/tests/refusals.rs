//! Each case in `attacks/` notices a program that refuses nothing. A case that passes with one proves no lock.
use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::Command;

use contract::world::PATIENCE;
use regex::Regex;

/// It takes every command, does nothing, and says that all went well.
const NOTHING: &str = "/bin/true";

/// The names of the files in `attacks/`, which are the first part of the names of their cases.
fn subjects() -> BTreeSet<String> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("attacks");
    let files = std::fs::read_dir(folder).expect("the folder of the attacks").map(|file| file.expect("a file of cases").path());
    files.map(|file| file.file_stem().expect("a name").to_str().expect("a plain name").to_string()).collect()
}

/// This test program with these words: whether it passed, its standard output, and its standard error.
fn suite(words: &[&str]) -> (bool, String, String) {
    let mut again = Command::new(std::env::current_exe().expect("this test"));
    let done = again.args(words).env("PULSAR_BIN", NOTHING).env(PATIENCE, "5").output().expect("the suite starts again");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    (done.status.success(), text(&done.stdout), text(&done.stderr))
}

/// What the first group of `pattern` finds in each place of the text.
fn found<'text>(pattern: &str, text: &'text str) -> BTreeSet<&'text str> {
    let pattern = Regex::new(pattern).expect("a pattern");
    pattern.captures_iter(text).map(|found| found.get(1).expect("a group").as_str()).collect()
}

/// The case starts this test program again, with all the attacks and a program that does nothing. It finds them by itself.
#[test]
fn each_attack_case_fails_with_a_program_that_does_nothing() {
    let (listed, list, err) = suite(&["--list", "--format", "terse"]);
    assert!(listed, "{err}");
    let subjects = subjects();
    let mut cases = found(r"(?m)^(\S+): test$", &list);
    cases.retain(|case| case.split_once("::").is_some_and(|(subject, _)| subjects.contains(subject)));
    for subject in &subjects {
        assert!(cases.iter().any(|case| case.starts_with(&format!("{subject}::"))), "attacks/{subject}.rs has no case");
    }

    let words: Vec<&str> = ["--exact"].into_iter().chain(cases.iter().copied()).collect();
    let (_, out, err) = suite(&words);
    // A case that never met the program fails too, and proves nothing.
    assert!(!err.contains("src/program.rs:") && !out.contains("src/program.rs:"), "the harness did not start the program:\n{out}\n{err}");
    let not_run = found(r"(?m)^NOT RUN (\w+::\w+)", &err);
    for case in &not_run {
        let _ = writeln!(std::io::stderr(), "NOT RUN {case} with a program that does nothing"); // cargo hides what `println!` writes
    }
    let failed = found(r"(?m)^test (\S+) \.\.\. FAILED$", &out);
    let passed: Vec<&&str> = cases.iter().filter(|case| !failed.contains(*case) && !not_run.contains(*case)).collect();
    assert!(passed.is_empty(), "these cases do not fail with {NOTHING}, so they prove no refusal: {passed:#?}\n{out}\n{err}");
}
