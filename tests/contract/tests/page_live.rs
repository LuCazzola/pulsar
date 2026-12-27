//! The control page in Chrome and the Rust program, together: what the page sends is what the program does.
//! `tests/page/together.mjs` plays the person at the page. It reads the state from the state repository, and leaves each
//! request in a folder. This case pushes it there as the owner, and the program looks. It needs no Python.
//!
//! It also runs the page's own suite, each `*.test.mjs` of `tests/page/`, and fails when a case of it is skipped or a file
//! runs none.
//! `node tests/page/suite.mjs` starts both, on each computer that has Chrome.
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use contract::github::owner;
use contract::{program, world};

/// Whether Chrome starts here. A case that was asked for, or that GitHub runs, fails without it. The machines of GitHub
/// for arm64 have none, so there the output names the case as not run.
fn chrome() -> bool {
    let named = std::env::var("CHROME").ok();
    let names = named.iter().map(String::as_str).chain(["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"]);
    let starts = |name: &str| Command::new(name).arg("--version").output().is_ok_and(|done| done.status.success());
    if names.take(if named.is_some() { 1 } else { usize::MAX }).any(starts) {
        return true;
    }
    let required =
        std::env::var_os("PULSAR_PAGE").is_some() || std::env::var_os("GITHUB_ACTIONS").is_some() && cfg!(target_arch = "x86_64");
    assert!(!required, "Chrome is missing: the page's suite needs Chrome or Chromium. CHROME=<path> names one");
    let _ = writeln!(std::io::stderr(), "NOT RUN page_live: no Chrome starts on this computer");
    false
}

/// What `node` said, also when the test passes: cargo hides what `println!` writes, and not this.
fn show(text: &[u8]) {
    let _ = std::io::stdout().write_all(text);
}

/// How many cases of this file passed, and what is wrong with it: a case that did not pass, or no case at all.
fn outcome(file: &Path) -> (u32, Option<String>) {
    let mut node = Command::new("node");
    node.args(["--test-reporter=tap"]).arg(file).current_dir(program::repository()).stdin(Stdio::null());
    let done = node.output().expect("node starts");
    let said = String::from_utf8_lossy(&done.stdout);
    let count = |word: &str| {
        let line = said.lines().find_map(|line| line.strip_prefix("# ")?.strip_prefix(word));
        line.and_then(|rest| rest.trim().parse::<u32>().ok())
    };
    let passed = count("pass ").unwrap_or(0);
    if done.status.success() && passed > 0 && [count("fail "), count("skipped "), count("todo ")] == [Some(0); 3] {
        return (passed, None);
    }
    // The CI shows a session only the end of its log, so the failed cases go into the message: the start of each, with its
    // error. A case of a suite is indented, and stands before the suite's own line, which says only a count.
    let lines: Vec<&str> = said.lines().collect();
    let is_failed = |line: &str| line.trim_start().starts_with("not ok");
    let start = |at: usize| lines[at..lines.len().min(at + 24)].iter().copied();
    let failed: Vec<&str> = (0..lines.len()).filter(|at| is_failed(lines[*at])).flat_map(start).take(90).collect();
    let counts = ["pass ", "fail ", "skipped ", "todo "].map(|word| format!("{word}{:?}", count(word))).join(", ");
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let why = if failed.is_empty() { String::from_utf8_lossy(&done.stderr).into_owned() } else { failed.join("\n") };
    (passed, Some(format!("{name}: not each of its cases ran and passed ({counts}, {})\n{why}", done.status)))
}

/// Run each `*.test.mjs` of this folder, each in a `node` of its own, so that the same files run on each version of Node.
/// Gives how many files there are, how many cases passed, and the files with a case that did not.
fn suite_in(folder: &Path) -> (usize, u32, Vec<String>) {
    let entries = std::fs::read_dir(folder).expect("the folder of the page's suite");
    let mut files: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    files.retain(|path| path.to_string_lossy().ends_with(".test.mjs"));
    files.sort();
    // As many at once as `node --test` takes: a Chrome for each core is too many.
    let workers = std::thread::available_parallelism().map_or(1, |cores| cores.get().saturating_sub(1).max(1));
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let outcome = outcome(file);
                    done.lock().expect("no panic held it").push((file, outcome));
                }
            });
        }
    });
    let mut done = done.into_inner().expect("no panic held it");
    done.sort_by_key(|(file, _)| *file);
    let passed = done.iter().map(|(_, (passed, _))| passed).sum();
    (files.len(), passed, done.into_iter().filter_map(|(_, (_, fault))| fault).collect())
}

fn the_suite_of_the_page() {
    let began = Instant::now();
    let (files, passed, faults) = suite_in(&program::repository().join("tests/page"));
    let version = Command::new("node").arg("--version").output().expect("node starts");
    let version = String::from_utf8_lossy(&version.stdout);
    let time = began.elapsed().as_secs_f64();
    let said = format!("\ntests/page/: {passed} cases of {files} files passed on Node {} in {time:.1} s\n", version.trim());
    show(said.as_bytes());
    assert!(faults.is_empty(), "these files of tests/page/ failed:\n{}", faults.join("\n"));
    assert!(passed >= 37, "too few cases ran: {said}");
}

/// A file of the suite that does not run fails the suite, whatever the reason, and is named. It needs Node alone.
#[test]
fn a_file_of_the_page_whose_cases_do_not_run_fails_and_is_named() {
    if Command::new("node").arg("--version").output().is_err() {
        assert!(std::env::var_os("GITHUB_ACTIONS").is_none(), "Node is missing");
        let _ = writeln!(std::io::stderr(), "NOT RUN page_live: no Node starts on this computer");
        return;
    }
    let folder = tempfile::tempdir().expect("a folder");
    let test = "import {test} from 'node:test';\n";
    for (name, text) in [
        ("good", format!("{test}test('one', () => {{}});\n")),
        ("empty", "// no case\n".into()),
        ("skipped", format!("{test}test('one', {{skip: true}}, () => {{}});\n")),
        ("ends-early", format!("{test}process.exit(0);\ntest('one', () => {{}});\n")),
        ("does-not-load", "import './nothing.mjs';\n".into()),
        ("failing", format!("{test}test('one', () => {{ throw new Error('made up'); }});\n")),
    ] {
        std::fs::write(folder.path().join(format!("{name}.test.mjs")), text).expect("a file");
    }
    let (files, passed, faults) = suite_in(folder.path());
    assert_eq!((files, passed), (6, 1), "{faults:?}");
    let named: Vec<&str> = faults.iter().filter_map(|fault| fault.split_once(".test.mjs:").map(|(name, _)| name)).collect();
    assert_eq!(named, ["does-not-load", "empty", "ends-early", "failing", "skipped"], "{faults:#?}");
}

#[test]
fn the_page_in_chrome_and_the_rust_program_do_an_answer_and_a_setting() {
    if !chrome() {
        return;
    }
    the_suite_of_the_page();

    let mut world = world!();
    world.with_work();
    let page = world.with_page();
    let published = page.publish();
    assert_eq!(published.code, Some(0), "{published:?}");
    let spool = page.world.path("spool");
    std::fs::create_dir_all(&spool).expect("a folder of the case");

    let mut node = Command::new("node");
    node.arg("tests/page/together.mjs").arg(page.world.path("state.git")).arg(&page.place).arg(&spool);
    node.current_dir(program::repository()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut node = node.spawn().expect("node starts");
    let (mut sent, end) = (BTreeSet::new(), Instant::now() + Duration::from_secs(90));
    while node.try_wait().expect("node runs").is_none() && Instant::now() < end {
        for entry in std::fs::read_dir(&spool).expect("the folder").flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_suffix(".json") else { continue };
            if sent.insert(id.to_string()) {
                let body = std::fs::read(entry.path()).expect("the request");
                page.push_bytes(&owner(), &[(page.place_of(id), body)]);
                page.look();
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = node.kill();
    let done = node.wait_with_output().expect("node ends");
    show(&done.stdout);
    show(&done.stderr);
    assert!(done.status.success(), "the page did not get what it expects: {}", String::from_utf8_lossy(&done.stderr));

    assert_eq!(sent.len(), 2, "one request for the answer and one for the setting");
    let requests = page.world.github.requests();
    let comments: Vec<_> = requests.iter().filter(|r| r.method == "POST" && r.path.ends_with("/issues/5/comments")).collect();
    assert_eq!(comments.len(), 1, "the answer is one comment on #5");
    assert!(comments[0].body["body"].as_str().is_some_and(|body| body.contains("Answer: yes")), "{}", comments[0].body);
    assert!(!requests.iter().any(|r| r.method == "PUT" && r.path.ends_with("/merge")), "nothing was merged");
}
