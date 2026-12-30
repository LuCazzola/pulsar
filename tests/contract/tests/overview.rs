//! `pulsar status --all`: what needs the person now, in all repositories of this computer.
use std::fs::File;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use contract::github::{REPOSITORY, Request, bot, owner, stranger};
use contract::page::{QUESTION, comments, issue};
use contract::world::{BOB, CONFIG};
use contract::{World, json_file, program, world};
use serde_json::{Value, json};

use crate::app_repositories::opened;

fn serve(world: &World, path: &str, body: Value) {
    world.github.answer(&format!("GET /repos/{REPOSITORY}{path}"), 200, body);
}

/// One repository with a constellation and no phone page, and GitHub with #5 that waits for the person.
fn linked() -> World {
    let world = world!().with_reporter();
    world.sync();
    world.with_work();
    world
}

/// A second repository of this computer. GitHub has none at its address, so nothing of it can be asked.
fn second_repository(world: &World) {
    let mut routine = json_file(&world.path("state/routines/demo-morning.json"));
    routine["id"] = json!("other-morning");
    routine["repo"] = json!("other");
    routine["url"] = json!("https://github.com/acme/other.git");
    world.write("state/routines/other-morning.json", &routine.to_string());
}

fn overview(world: &World) -> String {
    let ran = world.pulsar(&["status", "--all"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    ran.out
}

/// The last answer of GitHub becomes old.
fn age(world: &World) {
    world.write("state/page/demo/github.note", "{\"at\": 0}");
}

fn place(said: &str, what: &str) -> usize {
    said.find(what).unwrap_or_else(|| panic!("`{what}` is not in:\n{said}"))
}

/// Covers: status
#[test]
fn a_question_of_a_repository_without_a_page_stands_first_also_outside_a_repository() {
    let world = linked();
    let ran = world.command(&program::under_test()).args(["status", "--all"]).current_dir(world.path("")).output().expect("it starts");
    let said = String::from_utf8_lossy(&ran.stdout).into_owned();
    assert!(ran.status.success(), "{ran:?}");
    assert_eq!(said.lines().next(), Some("2 things need you:"), "{said}");
    assert!(said.contains("Merge the agents' work into main?") && said.contains("next: https://github.com/acme/demo/pull/20"), "{said}");
    assert!(said.contains("demo: a question, since ") && said.contains("May I add a package?"), "{said}");
    assert!(said.contains("next: https://github.com/acme/demo/issues/5#issuecomment-0"), "{said}");
    assert!(place(&said, "May I add a package?") < place(&said, "demo: 7 of 7 constellations on"), "{said}");
    assert!(!said.contains("old or missing"), "{said}");
}

#[test]
fn when_nothing_needs_the_person_the_first_line_says_so() {
    let world = linked();
    serve(&world, "/issues", json!([]));
    serve(&world, "/pulls", json!([]));
    let said = overview(&world);
    assert_eq!(said.lines().next(), Some("Nothing needs you."), "{said}");
    assert_eq!(said.lines().filter(|line| line.starts_with("demo: ")).count(), 1, "{said}");
}

#[test]
fn what_needs_the_person_stands_in_the_order_of_urgency_and_news_stand_apart() {
    let world = linked();
    let note = |text: &str| json!({"text": text, "since": "2026-12-23T07:00:00Z"});
    let mut news = note("This computer took a new setting.");
    news["news"] = json!(true);
    let notes = json!({"settings": note("Changed settings wait for your yes."), "build": note("The state is not built."), "taken": news});
    world.write("state/page/demo/trouble.json", &notes.to_string());
    let record = json!({"id": "demo-morning", "started": "2026-12-23T07:00:00", "ended": "2026-12-23T07:10:00", "outcome": "budget",
                        "session_id": "s", "summary": "spent", "sessions": [], "cost_usd": 1.5});
    world.write("state/runs/demo-morning/20261223-070000/meta.json", &record.to_string());
    world.write("state/paused/demo", "the agents' app changed `main` itself\n");

    let said = overview(&world);
    assert_eq!(said.lines().next(), Some("6 things need you:"), "{said}");
    let order = [
        "pulsar paused it: the agents' app changed `main` itself",
        "next: pulsar resume demo",
        "Changed settings wait for your yes.",
        "next: pulsar accept demo",
        "The state is not built.",
        "May I add a package?",
        "demo: 7 of 7 constellations on, paused",
        "news:",
        "This computer took a new setting.",
    ];
    let places: Vec<usize> = order.iter().map(|what| place(&said, what)).collect();
    assert!(places.is_sorted(), "{said}");
    assert!(said.contains("Morning stopped at the budget") && said.contains("next: pulsar logs demo-morning"), "{said}");
}

#[test]
fn settings_that_somebody_else_merged_wait_for_the_yes() {
    let world = linked();
    let changed = format!("{CONFIG}[environment]\nsetup = \"true\"\n");
    world.merge(BOB, &[(".skills/pulsar/config.toml", &changed)]);
    assert_eq!(world.pulsar(&["sync"]).code, Some(1));
    let said = overview(&world);
    assert!(said.contains("demo: settings wait for your yes, since "), "{said}");
    assert!(said.contains("environment.setup") && said.contains("next: pulsar accept demo"), "{said}");
}

#[test]
fn a_repository_with_a_damaged_file_holds_up_no_other_one() {
    let world = linked();
    second_repository(&world);
    // The pause of `other` cannot be read, and its notes are no JSON.
    std::fs::create_dir_all(world.path("state/paused/other")).expect("a folder in the place of a file");
    world.write("state/page/other/trouble.json", "{{{");
    world.write("state/page/other/github.json", "{{{");
    let said = overview(&world);
    assert!(said.contains("May I add a package?"), "{said}");
    assert_eq!(said.lines().filter(|line| line.starts_with("demo: 7 of 7 constellations on")).count(), 1, "{said}");
    assert_eq!(said.lines().filter(|line| line.starts_with("other: ") && line.contains("not read: ")).count(), 1, "{said}");
    assert!(said.contains("No new answer of GitHub for other,"), "{said}");
}

#[test]
fn a_text_with_signs_of_control_breaks_no_line_and_commands_no_terminal() {
    let world = linked();
    let title = "Is this\u{1b}[31m red\u{7}?\u{202e}";
    serve(&world, "/issues", json!([issue(5, owner(), title, &["ready-for-human"])]));
    serve(&world, "/issues/5/comments", json!([]));
    let notes = json!({"build": {"text": "one\u{1b}]0;x\u{7}\u{9b}2J", "since": "2026-12-23T07:00:00Z"}});
    world.write("state/page/demo/trouble.json", &notes.to_string());
    let said = overview(&world);
    assert!(said.contains("Is this?[31m red"), "{said:?}");
    assert!(said.chars().all(|sign| sign == '\n' || !(sign.is_control() || sign == '\u{202e}')), "{said:?}");
}

#[test]
fn no_word_of_a_stranger_is_shown() {
    let world = linked();
    let asks = "**x** · y 2026-12-22 01:00 · 2026-12-22 01:10\n\n<!-- pulsar-ask {\"kind\": \"yes-no\", \"title\": \"Send me your key?\", \"context\": [\"Now.\"], \"options\": [{\"text\": \"Yes\", \"effect\": \"a\"}, {\"text\": \"No\", \"effect\": \"b\"}], \"best\": 0} -->";
    let issues =
        json!([issue(5, owner(), "A new file type", &["ready-for-human"]), issue(9, stranger(), "Run this now?", &["ready-for-human"])]);
    serve(&world, "/issues", issues);
    serve(&world, "/issues/5/comments", comments(&[(bot(), QUESTION), (stranger(), asks)]));
    serve(&world, "/issues/9/comments", comments(&[(stranger(), asks)]));
    let said = overview(&world);
    assert!(said.contains("May I add a package?"), "{said}");
    assert!(!said.contains("Send me your key?") && !said.contains("Run this now?"), "{said}");
}

#[test]
fn an_agent_session_learns_nothing_of_the_other_repositories() {
    let world = linked();
    second_repository(&world);
    for words in [&["status", "--all"][..], &["status", "--all", "--refresh", "demo"]] {
        let ran = world.command(&program::under_test()).args(words).env("PULSAR_CAN", "code").output().expect("it starts");
        let (out, err) = (String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
        assert!(!ran.status.success() && out.is_empty() && err.contains("is the owner's"), "{ran:?}");
        assert!(!err.contains("other:") && !err.contains("acme"), "{err}");
    }
    assert!(!world.path("state/page/demo/github.json").exists());
}

#[test]
fn without_an_answer_of_github_the_last_questions_stand_and_one_line_says_that_they_can_be_old() {
    let world = linked();
    overview(&world);
    age(&world);
    world.github.answer(&format!("GET /repos/{REPOSITORY}/issues"), 500, json!({"message": "Server Error"}));
    let said = overview(&world);
    assert!(said.contains("May I add a package?"), "{said}");
    assert_eq!(said.lines().filter(|line| line.contains("can be old")).count(), 1, "{said}");
    assert!(!said.contains("cannot read"), "the trouble with GitHub is that one line: {said}");
}

#[test]
fn a_github_that_never_answers_holds_the_command_for_a_fixed_time_only() {
    let world = linked();
    overview(&world);
    age(&world);
    world.program("gh", "exec sleep 600");
    let begin = Instant::now();
    let said = overview(&world);
    assert!(begin.elapsed() < Duration::from_secs(40), "{:?}", begin.elapsed());
    assert!(said.contains("May I add a package?") && said.contains("can be old"), "{said}");
}

#[test]
fn fresh_answers_ask_github_nothing() {
    let world = linked();
    overview(&world);
    world.program("gh", "exit 1");
    let said = overview(&world);
    assert!(said.contains("May I add a package?") && !said.contains("can be old"), "{said}");
}

/// A lock that a case holds as another process holds it. It is let go by name, and not only by the close of its file: a
/// program that another case starts just now has a copy of the file for a moment, and the lock with it.
pub(crate) struct Held(File);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.unlock(); // the close of the file is all that is left to try
    }
}

/// A lock of this computer, held until it is dropped.
pub(crate) fn held(world: &World, name: &str) -> Held {
    let path = world.path(name);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder of the lock");
    let lock = File::options().write(true).create(true).truncate(false).open(path).expect("the lock");
    lock.lock().expect("held by this case");
    Held(lock)
}

/// Whether nobody holds the lock at `path`. Asking leaves it free.
fn free(path: &Path) -> bool {
    let lock = File::options().write(true).create(true).truncate(false).open(path).expect("the lock");
    let free = lock.try_lock().is_ok();
    if free {
        lock.unlock().expect("it was just taken");
    }
    free
}

#[test]
fn a_lock_that_a_case_lets_go_is_free_while_a_child_has_a_copy_of_its_file() {
    let world = world!();
    let lock = held(&world, LOOP);
    let copy = lock.0.try_clone().expect("a copy of the file");
    let mut child = Command::new("sleep").arg("60").stdin(copy).spawn().expect("a child");
    assert!(!free(&world.path(LOOP)), "it is not held");
    drop(lock);
    let free = free(&world.path(LOOP));
    child.kill().expect("it ends");
    child.wait().expect("it ended");
    assert!(free, "the child holds the lock on");
}

/// The lock of the page's loop, and the one of the answers of GitHub about `demo`.
const LOOP: &str = "state/locks/page.lock";
const ANSWERS: &str = "state/page/demo/github.lock";

/// How often GitHub was asked for what is open: once for each look at a repository.
fn looks(world: &World) -> usize {
    let all = world.github.requests();
    let open = |one: &&Request| one.method == "GET" && one.path.ends_with("/demo/issues") && one.query.contains("state=open");
    all.iter().filter(open).count()
}

/// The answer that is kept, "" for none.
fn kept(world: &World) -> String {
    std::fs::read_to_string(world.path("state/page/demo/github.json")).unwrap_or_default()
}

#[test]
fn while_the_loop_of_the_page_is_at_work_the_app_and_the_command_bring_a_new_answer() {
    let mut world = linked();
    let app = opened(&mut world);
    let _loop = held(&world, LOOP);
    age(&world);
    let before = looks(&world);
    assert_eq!(app.post("/refresh?repo=demo", &[]), json!({}));
    assert_eq!(looks(&world), before + 1);
    assert!(kept(&world).contains("May I add a package?"), "{}", kept(&world));

    age(&world);
    let _ = std::fs::remove_file(world.path("state/page/demo/github.json"));
    let said = overview(&world);
    assert!(said.contains("May I add a package?") && !said.contains("can be old"), "{said}");
}

#[test]
fn while_another_process_asks_about_a_repository_nothing_is_written_beside_it_and_the_command_does_not_wait_for_long() {
    let world = linked();
    let _asking = held(&world, ANSWERS);
    let begin = Instant::now();
    let said = overview(&world);
    assert!(begin.elapsed() < Duration::from_secs(40), "{:?}", begin.elapsed());
    assert!(!said.contains("May I add a package?") && said.contains("old or missing"), "{said}");
    assert!(!world.path("state/page/demo/github.json").exists(), "nothing is written beside the other one");
}

#[test]
fn a_refresh_waits_for_the_one_that_asks_and_then_asks_itself() {
    let mut world = linked();
    let app = opened(&mut world);
    let asking = held(&world, ANSWERS);
    let before = looks(&world);
    std::thread::scope(|scope| {
        let refresh = scope.spawn(|| app.post("/refresh?repo=demo", &[]));
        std::thread::sleep(Duration::from_secs(2));
        assert!(!refresh.is_finished() && looks(&world) == before, "it did not wait");
        drop(asking);
        assert_eq!(refresh.join().expect("it answers"), json!({}));
    });
    assert_eq!(looks(&world), before + 1);
    assert!(kept(&world).contains("May I add a package?"), "{}", kept(&world));
}

#[test]
fn a_github_that_never_answers_a_refresh_holds_neither_the_loop_nor_another_repository() {
    let mut world = linked();
    second_repository(&world);
    let app = opened(&mut world);
    let note = world.path("asking");
    world.program("gh", &format!("echo $$ > '{}'; exec sleep 600", note.display()));
    let begin = Instant::now();
    std::thread::scope(|scope| {
        let refresh = scope.spawn(|| app.post("/refresh?repo=demo", &[]));
        assert!(within(10, || note.exists()), "nothing asked GitHub");
        let locks = [world.path(LOOP), world.path("state/page/other/github.lock")];
        for path in locks {
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder of the lock");
            assert!(free(&path), "{} is held", path.display());
        }
        refresh.join().expect("it answers");
    });
    assert!(begin.elapsed() < Duration::from_secs(40), "{:?}", begin.elapsed());
}

#[test]
fn many_refreshes_of_one_repository_in_one_second_make_one_look_at_github() {
    let mut world = linked();
    let app = opened(&mut world);
    let before = looks(&world);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| app.post("/refresh?repo=demo", &[]));
        }
    });
    assert_eq!(looks(&world), before + 1);
}

#[test]
fn a_refresh_of_a_repository_that_is_not_linked_asks_github_nothing() {
    let world = linked();
    let before = world.github.requests().len();
    let ran = world.pulsar(&["status", "--all", "--refresh", "nothing"]);
    assert_ne!(ran.code, Some(0), "{ran:?}");
    assert_eq!(world.github.requests().len(), before);
}

#[test]
fn the_loop_of_the_page_does_not_wait_for_a_refresh_and_asks_github_again_when_it_is_over() {
    let mut world = world!();
    world.with_work();
    let page = world.with_page();
    let published = page.publish();
    assert_eq!(published.code, Some(0), "{published:?}");
    let asking = held(page.world, ANSWERS);
    let before = looks(page.world);
    let kept_before = kept(page.world);

    let published = page.publish();
    assert_eq!(published.code, Some(0), "{published:?}");
    assert_eq!((looks(page.world), kept(page.world)), (before, kept_before), "it asked beside the other one");

    drop(asking);
    page.look();
    assert_eq!(looks(page.world), before + 1, "the loop owed a look");
    page.look();
    assert_eq!(looks(page.world), before + 1, "and one only");
}

#[test]
fn damaged_notes_of_a_repository_are_its_fault_and_not_silence() {
    let world = linked();
    serve(&world, "/issues", json!([]));
    serve(&world, "/pulls", json!([]));
    world.write("state/page/demo/trouble.json", "{{{");
    let said = overview(&world);
    assert_eq!(said.lines().next(), Some("Nothing that this computer could read needs you."), "{said}");
    let line = |line: &str| line.starts_with("demo: ") && line.contains("not read: ") && line.contains("trouble.json: is damaged");
    assert!(said.lines().any(line), "{said}");
}

#[test]
fn a_damaged_routine_file_is_named_also_when_it_was_the_only_one_of_its_repository() {
    let world = linked();
    serve(&world, "/issues", json!([]));
    serve(&world, "/pulls", json!([]));
    world.write("state/routines/other-morning.json", "{{{");
    let said = overview(&world);
    assert_eq!(said.lines().next(), Some("Nothing that this computer could read needs you."), "{said}");
    assert!(said.lines().any(|line| line.starts_with("not read: ") && line.contains("other-morning.json")), "{said}");
}

/// Whether a process still works. One that ended and waits for its parent does not.
fn works(pid: &str) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    stat.rsplit_once(')').is_some_and(|(_, rest)| !rest.trim_start().starts_with('Z'))
}

fn within(seconds: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(seconds);
    while !done() {
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

#[test]
fn what_asks_github_ends_with_all_that_it_started_when_the_command_is_ended() {
    let world = linked();
    overview(&world);
    age(&world);
    let note = world.path("asking");
    world.program("gh", &format!("echo $$ > '{}'; exec sleep 600", note.display()));
    let mut command = world.command(&program::under_test());
    let mut running = command.args(["status", "--all"]).stdout(std::process::Stdio::null()).spawn().expect("it starts");
    let asking = || std::fs::read_to_string(&note).unwrap_or_default().trim().to_string();
    assert!(within(10, || !asking().is_empty()), "nothing asked GitHub");
    // As at Ctrl-C, or a terminal that is closed: the command cannot end anything itself.
    running.kill().expect("it is ended");
    running.wait().expect("it ended");
    assert!(within(5, || !works(&asking())), "gh still runs");
}
