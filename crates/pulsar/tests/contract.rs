//! The outside cases that this program passes already, run on it. `PULSAR_BIN` can name another program, as in the CI, which
//! tests the one in Python. So this starts Cargo once more, with the program that Cargo just built.
//!
//! Each step of the move adds its cases in `cases/`. When the program is whole, `PULSAR_BIN` names it in the CI, and this
//! goes away.
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

const NO_CASE: &str = "no case is named here";

/// The cases that `folder` names, as `<subject>::<case>`. The file `<subject>.txt` has one case of its subject on each line.
/// No list names the files, so two branches that each add a subject change no line in common. A line that begins with `#` is a
/// remark, such as why a case is in that folder.
fn cases(folder: &Path) -> Result<BTreeSet<String>, String> {
    let fault = |path: &Path, why: &dyn std::fmt::Display| format!("{}: {why}", path.display());
    let mut cases = BTreeSet::new();
    for file in std::fs::read_dir(folder).map_err(|error| fault(folder, &error))? {
        let path = file.map_err(|error| fault(folder, &error))?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let subject = name.strip_suffix(".txt").ok_or_else(|| fault(&path, &"this is no `<subject>.txt`"))?;
        let text = std::fs::read_to_string(&path).map_err(|error| fault(&path, &error))?;
        if text.is_empty() {
            return Err(fault(&path, &NO_CASE));
        }
        for case in text.lines().filter(|line| !line.starts_with('#')) {
            if !cases.insert(format!("{subject}::{case}")) {
                return Err(fault(&path, &format!("`{case}` is named twice")));
            }
        }
    }
    if cases.is_empty() { Err(fault(folder, &NO_CASE)) } else { Ok(cases) }
}

/// Those of `cases` that the output of Cargo does not show as passed. Cargo takes a name that no test has without a word.
fn not_run<'a>(cases: &'a BTreeSet<String>, output: &str) -> Vec<&'a String> {
    let passed: BTreeSet<&str> = output.lines().filter_map(|line| line.strip_prefix("test ")?.strip_suffix(" ... ok")).collect();
    cases.iter().filter(|case| !passed.contains(case.as_str())).collect()
}

#[test]
fn the_program_passes_its_outside_cases() {
    passes("tests/cases", &[]);
}

/// Cases that the Rust run cannot pass yet, so `run` is Python's here. The one of `locks` sets a clock on the wall that
/// Rust does not read (#147).
#[test]
fn the_program_passes_its_outside_cases_around_a_run_of_python() {
    passes("tests/cases_with_pythons_run", &[("CONTRACT_PYTHONS_RUN", "1")]);
}

/// A new case of the outside suite is in no list until somebody names it, and then nothing runs it on this program.
#[test]
fn each_outside_case_is_in_a_list() {
    let mut listed = listed_in("tests/cases");
    listed.extend(listed_in("tests/cases_with_pythons_run"));
    let done = suite().args(["--", "--list"]).output().expect("Cargo starts");
    let (out, err) = (String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(done.status.success(), "{out}\n{err}");
    let unlisted = unlisted(&listed, &out);
    assert!(unlisted.is_empty(), "name each in tests/cases/, or in tests/cases_with_pythons_run/ with the reason: {unlisted:#?}");
}

/// The cases in the output of `--list` that are not in `listed`.
fn unlisted<'a>(listed: &BTreeSet<String>, list: &'a str) -> Vec<&'a str> {
    let all = list.lines().filter_map(|line| line.strip_suffix(": test"));
    all.filter(|case| !listed.contains(*case)).collect()
}

fn listed_in(folder: &str) -> BTreeSet<String> {
    cases(&Path::new(env!("CARGO_MANIFEST_DIR")).join(folder)).unwrap_or_else(|fault| panic!("{fault}"))
}

/// Cargo on the outside suite, with this program as the one under test.
fn suite() -> Command {
    let mut cargo = Command::new(env!("CARGO"));
    cargo.args(["test", "--locked", "-p", "contract", "--test", "all"]).env("PULSAR_BIN", env!("CARGO_BIN_EXE_pulsar"));
    cargo
}

fn passes(folder: &str, env: &[(&str, &str)]) {
    let cases = listed_in(folder);
    let mut cargo = suite();
    cargo.envs(env.iter().copied());
    cargo.args(["--", "--exact"]).args(&cases);
    let done = cargo.output().expect("Cargo starts");
    let (out, err) = (String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(done.status.success(), "{out}\n{err}");
    let missing = not_run(&cases, &out);
    assert!(missing.is_empty(), "these did not run: {missing:?}\n{out}");
}

/// What `cases` says of a folder with these files.
fn cases_of(files: &[(&str, &str)]) -> Result<BTreeSet<String>, String> {
    let folder = tempfile::tempdir().expect("a folder");
    for (name, text) in files {
        std::fs::write(folder.path().join(name), text).expect("a file of cases");
    }
    cases(folder.path())
}

#[test]
fn each_file_of_the_folder_adds_its_cases() {
    let found = cases_of(&[("desk.txt", "one\ntwo\n"), ("page.txt", "one\n")]).expect("cases");
    assert_eq!(found.iter().map(String::as_str).collect::<Vec<_>>(), ["desk::one", "desk::two", "page::one"]);
}

#[test]
fn a_line_that_begins_with_a_sharp_is_a_remark() {
    let found = cases_of(&[("desk.txt", "# why\none\n")]).expect("cases");
    assert_eq!(found.iter().map(String::as_str).collect::<Vec<_>>(), ["desk::one"]);
}

#[test]
fn a_folder_or_a_file_without_a_case_is_a_fault() {
    assert!(cases_of(&[]).is_err_and(|fault| fault.ends_with("no case is named here")));
    assert!(cases_of(&[("desk.txt", "one\n"), ("page.txt", "")]).is_err_and(|fault| fault.ends_with("page.txt: no case is named here")));
}

#[test]
fn a_case_that_is_named_twice_is_a_fault() {
    let fault = cases_of(&[("desk.txt", "one\ntwo\none\n")]).expect_err("a fault");
    assert!(fault.ends_with("desk.txt: `one` is named twice"), "{fault}");
}

#[test]
fn a_file_with_another_ending_is_a_fault() {
    assert!(cases_of(&[("desk.txt", "one\n"), ("page.text", "one\n")]).is_err_and(|fault| fault.contains("page.text")));
}

#[test]
fn a_case_that_did_not_run_is_found() {
    let cases = cases_of(&[("desk.txt", "one\ntwo\n\nthree\n")]).expect("cases");
    let output = "test desk::one ... ok\ntest desk::two_more ... ok\ntest desk::three ... ignored\n";
    assert_eq!(not_run(&cases, output), ["desk::", "desk::three", "desk::two"]);
}

#[test]
fn a_case_that_is_in_no_list_is_found() {
    let listed = cases_of(&[("desk.txt", "one\n")]).expect("cases");
    assert_eq!(unlisted(&listed, "desk::one: test\ndesk::two: test\n\n2 tests, 0 benchmarks\n"), ["desk::two"]);
}
