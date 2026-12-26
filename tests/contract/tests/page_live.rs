//! The control page in Chrome and the Rust program, together: what the page sends is what the program does.
//! `tests/page/together.mjs` plays the person at the page. It reads the state from the state repository, and leaves each
//! request in a folder. This case pushes it there as the owner, and the program looks. It needs no Python.
//!
//! It also runs the page's own suite, `tests/page/`, and fails when a case of it is skipped.
//! `node tests/page/suite.mjs` starts both, on each computer that has Chrome.
use std::collections::BTreeSet;
use std::io::Write;
use std::process::{Command, Stdio};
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

#[allow(dead_code)] // the probe
fn the_suite_of_the_page() {
    let began = Instant::now();
    let mut node = Command::new("node");
    node.args(["--test", "tests/page/"]).current_dir(program::repository()).stdin(Stdio::null());
    let done = node.output().expect("node starts");
    let said = String::from_utf8_lossy(&done.stdout);
    let count = |word: &str| {
        let line = said.lines().find_map(|line| line.trim_start_matches(|c: char| !c.is_alphanumeric()).strip_prefix(word));
        line.and_then(|rest| rest.trim().parse::<u32>().ok())
    };
    show(said.lines().filter(|line| line.trim_start().starts_with("# ")).collect::<Vec<_>>().join("\n").as_bytes());
    show(format!("\nnode --test tests/page/ took {:.1} s\n", began.elapsed().as_secs_f64()).as_bytes());
    if !done.status.success() {
        show(&done.stdout);
        show(&done.stderr);
    }
    assert!(done.status.success(), "a case of tests/page/ failed");
    assert!(count("pass ").is_some_and(|passed| passed >= 17), "too few cases ran: {said}");
    assert_eq!([count("fail "), count("skipped "), count("todo ")], [Some(0); 3], "a case was skipped: {said}");
}

#[test]
fn the_page_in_chrome_and_the_rust_program_do_an_answer_and_a_setting() {
    if !chrome() {
        return;
    }
    let mut seen = String::new();
    for round in 1..=3 {
        for folder in ["tests/page_before/", "tests/page/"] {
            let began = Instant::now();
            let mut node = Command::new("node");
            node.args(["--test", folder]).current_dir(program::repository()).stdin(Stdio::null());
            let done = node.output().expect("node starts");
            let said = String::from_utf8_lossy(&done.stdout);
            let lines: Vec<&str> = said.lines().collect();
            let counts: Vec<&str> =
                lines.iter().filter(|l| ["# tests", "# pass", "# fail", "# skipped"].iter().any(|w| l.starts_with(w))).copied().collect();
            seen += &format!("round {round} {folder} {:.1} s {counts:?}\n", began.elapsed().as_secs_f64());
            for (n, line) in lines.iter().enumerate() {
                let line_ = line.trim_start();
                if line_.starts_with("ok ") || line_.starts_with("not ok ") {
                    let time = lines.get(n + 2).map_or("", |l| l.trim());
                    if round == 1 {
                        seen += &format!("  {line_} [{time}]\n");
                    }
                    if line_.starts_with("not ok") {
                        for more in lines.iter().skip(n + 1).take(30).take_while(|l| !l.contains("stack:")) {
                            seen += &format!("    | {}\n", more.trim().chars().take(220).collect::<String>());
                        }
                    }
                }
            }
        }
    }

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
                let body = std::fs::read_to_string(entry.path()).expect("the request");
                page.push(&owner(), &[(page.place_of(id), body)]);
                page.look();
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = node.kill();
    let done = node.wait_with_output().expect("node ends");
    show(&done.stdout);
    show(&done.stderr);
    assert!(
        done.status.success(),
        "the page did not get what it expects: {}\n{}\nPROBE\n{seen}",
        String::from_utf8_lossy(&done.stdout),
        String::from_utf8_lossy(&done.stderr)
    );

    assert_eq!(sent.len(), 2, "one request for the answer and one for the setting");
    let requests = page.world.github.requests();
    let comments: Vec<_> = requests.iter().filter(|r| r.method == "POST" && r.path.ends_with("/issues/5/comments")).collect();
    assert_eq!(comments.len(), 1, "the answer is one comment on #5");
    assert!(comments[0].body["body"].as_str().is_some_and(|body| body.contains("Answer: yes")), "{}", comments[0].body);
    assert!(!requests.iter().any(|r| r.method == "PUT" && r.path.ends_with("/merge")), "nothing was merged");
    panic!("PROBE\n{}{seen}", String::from_utf8_lossy(&done.stdout));
}
