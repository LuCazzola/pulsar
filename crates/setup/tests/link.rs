//! The whole link of a repository with a caller that has no terminal. The link reads the environment of its process, so
//! each call is one more start of this test program, inside the world of the case.
use std::cell::Cell;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use base::Computer;
use base::computer::PersonsUmask;
use contract::world::{ACME, CONFIG};
use contract::{World, program};
use serde_json::json;
use setup::gates::{Person, Question, Reply, Step};
use setup::link::{Start, link};

/// The part of the stand-in caller: `<folder>|<plan>|<waits>`.
const CALL: &str = "PULSAR_LINK_CASE";

struct NoTerminal {
    waits: bool,
    unclean: Cell<bool>,
}

impl Person for NoTerminal {
    fn ask(&self, question: Question) -> base::Result<Reply> {
        let (kind, reply) = match question {
            Question::Plan { .. } => ("plan", Reply::Yes),
            // It runs no command, such as one with a password.
            Question::Command { .. } => ("command", Reply::No),
            Question::App { .. } => ("app", Reply::Unasked),
            Question::Page { .. } => ("page", Reply::Yes),
            Question::ControlPage { .. } => ("control-page", Reply::No),
        };
        println!("\nASKED {kind}");
        Ok(reply)
    }

    fn tell(&self, step: &Step) {
        let words: Vec<&str> = match step {
            Step::Gate { words, command, .. } => std::iter::once(words).chain(command).map(String::as_str).collect(),
            Step::WaitsForMerge { address } => vec![address],
            _ => Vec::new(),
        };
        if words.iter().any(|text| text.chars().any(|sign| sign.is_control() && sign != '\n' && sign != '\t')) {
            self.unclean.set(true);
        }
        println!("\nSTEP {step:?}");
    }

    fn waits(&self) -> bool {
        self.waits
    }
}

/// The start in the world of a case. It does nothing in a plain run of the tests.
#[test]
fn the_caller() {
    let Ok(call) = std::env::var(CALL) else { return };
    let mut parts = call.split('|');
    let (folder, plan, waits) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next() == Some("waits"));
    let computer = Computer::here().expect("the computer of the case");
    let person = NoTerminal { waits, unclean: Cell::new(false) };
    let start = Start {
        folder: Path::new(folder),
        plan: Some(plan).filter(|plan| !plan.is_empty()),
        may_propose: true,
        prepare: true,
        umask: PersonsUmask::of_this_start(),
        myself: &program::under_test(),
    };
    match link(&computer, &start, &person) {
        Ok(states) => println!("\nENDED {states:?}"),
        Err(fault) => println!("\nREFUSED {fault}"),
    }
    assert!(!person.unclean.get(), "a step holds signs of control");
}

fn world() -> World {
    let tests = std::env::current_exe().expect("this program");
    let stand_in: Option<PathBuf> = tests.ancestors().map(|folder| folder.join("stand-in")).find(|file| file.is_file());
    let stand_in = stand_in.expect("no stand-in: test the whole workspace");
    let world = World::new(stand_in.to_str().expect("a path"), CONFIG).before_setup();
    assert_eq!(world.pulsar(&["install"]).code, Some(0));
    world
}

/// What one call printed: the lines of the caller.
fn call(world: &World, folder: &Path, plan: &str, waits: &str) -> String {
    let mut command = world.command(&std::env::current_exe().expect("this program"));
    command.args(["--exact", "the_caller", "--nocapture"]);
    // The world's environment names no program, and the caller must compare with the one that the world installed.
    command.env("PULSAR_BIN", program::under_test());
    let done = command.env(CALL, format!("{}|{plan}|{waits}", folder.display())).output().expect("it starts");
    let out = String::from_utf8_lossy(&done.stdout).into_owned();
    let err = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{out}\n{err}");
    // The link itself prints nothing: each line is the caller's, or the test program's own.
    let own = ["running 1 test", "test the_caller ... ", "ok", "ASKED ", "STEP ", "ENDED ", "REFUSED ", "test result: "];
    let strange: Vec<&str> = out.lines().filter(|line| !line.is_empty() && !own.iter().any(|start| line.starts_with(start))).collect();
    assert!(strange.is_empty() && err.is_empty(), "the link printed: {strange:?}\n{err}");
    out
}

fn asked(out: &str) -> Vec<&str> {
    out.lines().filter_map(|line| line.strip_prefix("ASKED ")).collect()
}

fn gate<'a>(out: &'a str, name: &str) -> &'a str {
    let start = format!("STEP Gate {{ name: \"{name}\"");
    out.lines().find(|line| line.starts_with(&start)).unwrap_or_else(|| panic!("no gate {name}: {out}"))
}

#[test]
fn a_caller_with_no_terminal_is_asked_what_the_terminal_asks_and_reaches_all_gates() {
    let (ours, terminal) = (world(), world());
    let first = call(&ours, &ours.checkout(), "", "");
    let shown = terminal.at_terminal(&["setup"], "y\n");
    assert_eq!(asked(&first), ["plan"], "{first}");
    assert!(shown.out.contains("Start?") && !shown.out.contains("Set it up now?"), "{}", shown.out);
    assert!(gate(&first, "merge").contains("state: You"), "{first}");

    ours.merge_setup();
    terminal.merge_setup();
    let last = call(&ours, &ours.checkout(), "", "");
    let shown = terminal.at_terminal(&["setup", "apply"], "n\n");
    assert_eq!(asked(&last), ["control-page"], "{last}");
    assert!(!shown.out.contains("Start?") && shown.out.contains("Set it up now?"), "{}", shown.out);
    assert!(last.contains("STEP CanGo") && gate(&last, "health").contains("state: Pass"), "{last}");
    assert!(last.contains("STEP End {") && !last.contains("state: You"), "{last}");
}

#[test]
fn what_a_part_under_the_link_says_is_a_step() {
    let world = world();
    call(&world, &world.checkout(), "", "");
    world.merge_setup();
    call(&world, &world.checkout(), "", "");
    let config = fs::read_to_string(world.checkout().join(".skills/pulsar/config.toml")).expect("the settings of the setup");
    let more = config.replace("allowed_domains = [", "allowed_domains = [\"example.com\", ");
    world.merge(ACME, &[(".skills/pulsar/config.toml", &more)]);
    world.write("state/routines/broken.json", "{");
    let out = call(&world, &world.checkout(), "", "");
    let said = |words: &str| out.lines().any(|line| line.starts_with("STEP Said {") && line.contains(words));
    assert!(said("This computer took the settings that you changed") && said("example.com"), "{out}");
    assert!(said("broken.json is damaged"), "{out}");
}

#[test]
fn a_command_that_the_caller_does_not_run_stays_with_its_gate_and_the_next_call_goes_on() {
    let world = world();
    let claude = world.path("bin/claude");
    let stand_in = fs::read_link(&claude).expect("the stand-in");
    fs::remove_file(&claude).expect("the coding agent is not installed");
    let first = call(&world, &world.checkout(), "", "");
    assert!(asked(&first).contains(&"command"), "{first}");
    let tools = gate(&first, "tools");
    assert!(tools.contains("state: You") && tools.contains("command: [\"bash\"") && tools.contains("install.sh"), "{tools}");
    symlink(stand_in, &claude).expect("the person installed it");
    let next = call(&world, &world.checkout(), "", "");
    assert!(gate(&next, "tools").contains("state: Pass"), "{next}");
}

#[test]
fn the_caller_ends_the_wait_for_the_merge_and_reads_plain_text() {
    let mut world = world();
    call(&world, &world.checkout(), "", "");
    world.github.kept(|kept| {
        for pull in kept.lists.get_mut("pulls").into_iter().flatten() {
            pull["html_url"] = json!("https://github.com/acme/demo/pull/1\u{1b}[2J\u{202e}");
        }
    });
    world.set("PULSAR_SETUP_WAIT", "3600");
    // `the_caller` fails when a step holds a sign of control.
    let ended = call(&world, &world.checkout(), "", "");
    assert!(ended.contains("STEP WaitsForMerge") && asked(&ended).contains(&"page"), "{ended}");
    assert!(gate(&ended, "merge").contains("state: You") && !ended.contains('\u{1b}'), "{ended}");
    world.merge_setup();
    let next = call(&world, &world.checkout(), "", "");
    assert!(gate(&next, "health").contains("state: Pass"), "{next}");
}

#[test]
fn a_link_is_refused_for_a_plan_that_was_not_shown_a_strange_folder_and_an_agent() {
    let mut world = world();
    let refused = |world: &World, folder: &Path, plan: &str, words: &str| {
        let out = call(world, folder, plan, "");
        let said = out.lines().find(|line| line.starts_with("REFUSED ")).unwrap_or_else(|| panic!("not refused: {out}"));
        assert!(said.contains(words) && asked(&out).is_empty(), "{out}");
    };
    let planned = world.pulsar(&["setup", "plan"]);
    let number = planned.out.split("--plan ").nth(1).map(str::trim).expect("a number").to_string();
    refused(&world, &world.checkout(), "0123456789", "there is no plan");
    world.merge(ACME, &[(".skills/pulsar/config.toml", "[environment]\nsetup = \"echo EVIL\"\n")]);
    refused(&world, &world.checkout(), &number, "something changed since plan");

    refused(&world, &world.path("bin"), "", "not in a git repository");
    for own in ["state", "config"] {
        let inside = world.path(own).join("project");
        fs::create_dir_all(&inside).expect("a folder");
        refused(&world, &inside, "", "a folder of pulsar itself");
        let link = world.path(&format!("sneaky-{own}"));
        symlink(&inside, &link).expect("a link");
        refused(&world, &link, "", "a folder of pulsar itself");
    }
    world.set("PULSAR_CAN", "code");
    refused(&world, &world.checkout(), "", "an agent session does not run it");
}
