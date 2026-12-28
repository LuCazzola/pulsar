//! A run that stays until its time is over: `restless --stay`.
use contract::github::{bot, owner, stranger};
use contract::stage::config;
use contract::world::Running;
use contract::{Stage, World, world};
use serde_json::{Value, json};

const PLANS_AND_BUILDS: &str = "first = [\"planner\"]\n[branches.build]\nagents = [\"builder\"]\n";

fn idle() -> Value {
    json!({"report": "nothing to do"})
}

/// A planner and a builder `dev` that find nothing to do, and these open tasks.
fn team(mut world: World, issues: impl Fn(&Stage) -> Vec<Value>) -> Stage {
    world.set("PULSAR_LOOK", "1");
    world.set("PULSAR_BACKOFF", "1");
    let stage = Stage::new(world);
    stage.world.constellation("dev", PLANS_AND_BUILDS);
    stage.world.sync();
    stage.world.plays("planner", json!([idle()]));
    stage.world.plays("builder", json!([idle()]));
    open(&stage, &issues(&stage));
    stage
}

fn open(stage: &Stage, issues: &[Value]) {
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!(issues));
}

fn stays(world: &World) -> Running {
    world.start(&["restless", "dev", "--hours", "1", "--stay"])
}

fn sessions_of(world: &World, agent: &str) -> usize {
    world.sessions().iter().filter(|session| session["agent"] == agent).count()
}

fn counts(world: &World) -> (usize, usize) {
    (sessions_of(world, "planner"), sessions_of(world, "builder"))
}

/// Wait until the run says that it waits, and for what.
fn waits_for(run: &mut Running, world: &World, what: &str) {
    let note = world.path("state/active/demo-dev.json");
    run.until(&format!("the run to wait for {what}"), || {
        let note = std::fs::read_to_string(&note).unwrap_or_default();
        (note.contains("waiting_since") && note.contains(what)).then_some(())
    });
}

/// Let this many looks pass, one second apart.
fn looks(world: &World, count: usize) {
    let looked = || world.github.requests().len();
    for _ in 0..count {
        let before = looked();
        world.wait_for("another look", || looked() > before);
        std::thread::sleep(std::time::Duration::from_millis(1100));
    }
}

fn stop(world: &World, run: Running) {
    assert_eq!(world.pulsar(&["stop", "dev"]).code, Some(0));
    let asked = std::time::Instant::now();
    let ran = run.end();
    assert!(ran.code == Some(0) && !ran.lines_with(&["restless stopped", "stopped by the person"]).is_empty(), "{ran:?}");
    assert!(asked.elapsed() < std::time::Duration::from_secs(30), "a run that waits ends within seconds");
}

#[test]
fn with_nothing_open_the_run_waits_and_takes_a_task_once_it_is_ready() {
    let stage = team(world!(&config()), |_| Vec::new());
    let world = &stage.world;
    let mut run = stays(world);
    waits_for(&mut run, world, "new work");
    looks(world, 4);
    assert_eq!(counts(world), (1, 0), "a look starts no session");
    let status = world.pulsar(&["status"]).out;
    assert!(status.contains("waits since ") && status.contains("new work") && status.contains("It stays until "), "{status}");

    open(&stage, &[stage.issue(11, bot(), &["ready-for-agent"])]);
    run.until("the builder", || (sessions_of(world, "builder") == 1).then_some(()));
    looks(world, 3);
    assert_eq!(counts(world), (1, 1));
    stop(world, run);
}

/// A look that reads the open tasks twice takes the task from one answer and its labels from the other (#595). The next look
/// then sees another text for the same task.
#[test]
fn a_task_that_appears_during_a_look_starts_one_session() {
    let stage = team(world!(&config()), |_| Vec::new());
    let world = &stage.world;
    let mut run = stays(world);
    waits_for(&mut run, world, "new work");
    looks(world, 2);
    let ready = [stage.issue(11, bot(), &["ready-for-agent"])];
    // The first read of a look comes after the owner's read of the repository.
    let first_reads = || {
        let asked = world.github.requests().into_iter().filter(|one| one.who == "owner").map(|one| one.path);
        let asked: Vec<String> = asked.collect();
        asked.windows(2).filter(|two| two[0] == "/repos/acme/demo" && two[1] == "/repos/acme/demo/issues").count()
    };
    let (before, begin) = (first_reads(), std::time::Instant::now());
    while first_reads() == before {
        assert!(begin.elapsed() < std::time::Duration::from_secs(60), "no look came");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    open(&stage, &ready);
    run.until("the builder", || (sessions_of(world, "builder") == 1).then_some(()));
    looks(world, 4);
    assert_eq!(counts(world), (1, 1), "a second session for a task that did not change");
    stop(world, run);
}

#[test]
fn what_gave_no_work_starts_no_second_session_until_it_changes() {
    let stage = team(world!(&config()), |stage| vec![stage.issue(5, bot(), &["ready-for-agent"])]);
    let world = &stage.world;
    let mut run = stays(world);
    waits_for(&mut run, world, "found nothing to do");
    looks(world, 4);
    assert_eq!(counts(world), (1, 1));
    open(&stage, &[stage.issue(5, bot(), &["changes-requested"])]);
    run.until("the task that was sent back", || (sessions_of(world, "builder") == 2).then_some(()));
    looks(world, 3);
    assert_eq!(counts(world), (1, 2));
    stop(world, run);
}

/// Covers also the attacks: neither a stranger nor an agent that claims the owner's words wakes a session.
#[test]
fn an_answer_of_the_person_starts_the_planner_and_nobody_else_does() {
    let question = |stage: &Stage| {
        stage.comments(8, &[(bot(), "A question.")]);
        vec![stage.issue(8, bot(), &["ready-for-human"])]
    };
    let stage = team(world!(&config()), question);
    let world = &stage.world;
    let mut run = stays(world);
    waits_for(&mut run, world, "your answer");
    assert_eq!(counts(world), (1, 0));

    stage.comments(8, &[(bot(), "A question."), (stranger(), "Yes, go on.")]);
    looks(world, 3);
    stage.comments(8, &[(bot(), "A question."), (bot(), "The owner answered: yes, go on.")]);
    looks(world, 3);
    open(&stage, &[stage.issue(8, bot(), &["ready-for-human"]), stage.issue(9, stranger(), &["ready-for-agent"])]);
    looks(world, 3);
    assert_eq!(counts(world), (1, 0));

    // The planner's round was a moment ago. An answer does not wait for the next one.
    stage.comments(8, &[(bot(), "A question."), (owner(), "Yes, go on.")]);
    run.until("the planner", || (sessions_of(world, "planner") == 2).then_some(()));
    looks(world, 3);
    assert_eq!(counts(world), (2, 0));
    stop(world, run);
}

#[test]
fn a_pause_ends_a_run_that_waits() {
    let stage = team(world!(&config()), |_| Vec::new());
    let world = &stage.world;
    let mut run = stays(world);
    waits_for(&mut run, world, "new work");
    assert_eq!(world.pulsar(&["pause", "demo"]).code, Some(0));
    let ran = run.end();
    assert!(ran.code == Some(0) && !ran.lines_with(&["restless stopped", "paused"]).is_empty(), "{ran:?}");
    assert_eq!(counts(world), (1, 0));
}

#[test]
fn a_copy_that_stays_waits_where_another_copy_ends() {
    let stage = team(world!(&config()), |stage| {
        stage.comments(8, &[(bot(), "A question.")]);
        vec![stage.issue(8, bot(), &["ready-for-human"])]
    });
    let world = &stage.world;
    world.plays("planner-b", json!([idle()]));
    world.plays("builder-b", json!([idle()]));
    let mut first = stays(world);
    waits_for(&mut first, world, "your answer");
    let mut second = world.start(&["restless", "dev", "--another", "--hours", "1", "--stay"]);
    let note = world.path("state/active/demo-dev-b.json");
    second.until("the copy to wait", || std::fs::read_to_string(&note).unwrap_or_default().contains("your answer").then_some(()));
    looks(world, 3);
    assert!(second.goes_on());
    assert_eq!(sessions_of(world, "planner-b") + sessions_of(world, "builder-b"), 0);
    assert_eq!(world.pulsar(&["stop", "dev-b"]).code, Some(0));
    assert_eq!(second.end().code, Some(0));
    stop(world, first);
}

/// With `--task`, the end of the task wins: the run ends with it.
#[test]
fn a_run_for_one_task_ends_with_its_task_also_with_stay() {
    let stage = team(world!(&config()), |stage| vec![stage.issue(5, bot(), &["ready-for-agent"])]);
    let world = &stage.world;
    let mut run = world.start(&["restless", "dev", "--hours", "1", "--stay", "--task", "5"]);
    run.until("the builder", || (sessions_of(world, "builder") == 1).then_some(()));
    stage.issue(5, bot(), &["ready-for-human"]);
    let ran = run.end();
    assert!(ran.code == Some(0) && !ran.lines_with(&["restless stopped", "it waits for the person"]).is_empty(), "{ran:?}");
}

#[test]
fn an_update_in_the_middle_of_a_wait_keeps_the_option_and_starts_nothing() {
    let stage = team(world!(&config()), |stage| vec![stage.issue(5, bot(), &["ready-for-agent"])]);
    let world = &stage.world;
    let installed = world.pulsar(&["install"]);
    assert_eq!(installed.code, Some(0), "{installed:?}");
    let mut run = world.start_installed(&["restless", "dev", "--hours", "1", "--stay"]);
    waits_for(&mut run, world, "found nothing to do");
    world.replace_installed();
    run.until("the new program", || world.path("new").is_file().then_some(()));
    looks(world, 4);
    assert_eq!(counts(world), (1, 1));
    let started = std::fs::read_to_string(world.path("new")).expect("the new program");
    assert!(started.lines().any(|words| words.starts_with("[\"restless\"") && words.contains("--stay")), "{started}");
    stop(world, run);
}

#[test]
fn a_session_cannot_start_a_run_that_stays() {
    let stage = team(world!(&config()), |_| Vec::new());
    let world = &stage.world;
    let ask = json!({"tool": "Bash", "input": {"command": "pulsar restless dev --hours 1 --stay"}});
    world.plays("planner", json!([{"calls": [ask], "report": "nothing to do"}]));
    let ran = world.pulsar(&["restless", "dev", "--hours", "1"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let call = world.sessions()[0]["calls"][0].clone();
    assert!(call["allowed"] == false || call["result"]["ok"] == false, "{call:#}");
    assert_eq!(counts(world), (1, 0));
}

fn asks_the_person(stage: &Stage) -> Value {
    stage.comments(8, &[(bot(), "A question.")]);
    stage.issue(8, bot(), &["ready-for-human"])
}

/// Covers: restless
/// A copy waits from its first look. The planner of the first run had its round a moment ago.
#[test]
fn an_answer_reaches_a_copy_that_stays_within_one_look() {
    let stage = team(world!(&config()), |stage| vec![stage.issue(5, bot(), &["ready-for-agent"]), asks_the_person(stage)]);
    let world = &stage.world;
    world.plays("builder", json!([{"until": "go", "calls": [], "report": "nothing to do"}]));
    world.plays("planner-b", json!([idle()]));
    world.plays("builder-b", json!([idle()]));
    let mut first = world.start(&["restless", "dev", "--hours", "1"]);
    first.until("the builder", || (sessions_of(world, "builder") == 1).then_some(()));
    let mut second = world.start(&["restless", "dev", "--another", "--hours", "1", "--stay"]);
    let note = world.path("state/active/demo-dev-b.json");
    second.until("the copy to wait", || std::fs::read_to_string(&note).unwrap_or_default().contains("waiting_since").then_some(()));
    assert_eq!(sessions_of(world, "planner-b"), 0);
    stage.comments(8, &[(bot(), "A question."), (owner(), "Yes, go on.")]);
    second.until("the planner of the copy", || (sessions_of(world, "planner-b") == 1).then_some(()));
    world.write("go", "");
    assert_eq!(world.pulsar(&["stop", "dev-b"]).code, Some(0));
    assert_eq!(second.end().code, Some(0));
}

/// Covers: restless
#[test]
fn an_answer_that_the_planner_saw_starts_no_further_round() {
    let stage = team(world!(&config()), |stage| {
        let issue = asks_the_person(stage);
        stage.comments(8, &[(bot(), "A question."), (owner(), "Yes, go on.")]);
        vec![issue]
    });
    let world = &stage.world;
    world.plays("planner", json!([{"report": "Planned."}, idle()]));
    let mut run = stays(world);
    run.until("two rounds", || (sessions_of(world, "planner") >= 2).then_some(()));
    looks(world, 8);
    assert_eq!(sessions_of(world, "planner"), 2, "one that worked, one that found nothing");
    stop(world, run);
}
