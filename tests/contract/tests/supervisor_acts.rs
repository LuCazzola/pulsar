//! The acts of a supervisor that start and end runs: `supervise send`, `call-back` and `start`.
use std::time::{Duration, Instant};

use contract::github::{bot, stranger};
use contract::stage::{Act, Stage, config};
use contract::world::Running;
use contract::{World, world};
use serde_json::{Value, json};

const SEND: &str = "pulsar supervise send 5 --squad one --why 'sent back three times' --done 'its change merges' --hours 2";

/// A squad `one` of a builder and a reviewer, and the open task #5.
fn stage(mut world: World) -> Stage {
    world.set("PULSAR_LOOK", "1");
    world.set("PULSAR_OFF_GRACE", "30");
    let stage = Stage::new(world);
    stage.world.constellation("one", "agents = [\"builder\", \"reviewer\"]\n");
    stage.world.sync();
    let open = [stage.issue(5, bot(), &["ready-for-agent"])];
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!(open));
    stage
}

fn call(act: impl Into<Act>) -> Value {
    let act = act.into();
    json!({"tool": "Bash", "input": {"command": act.command}, "inside": act.inside})
}

/// A call that waits until the case writes the file `name`.
fn waits(world: &World, name: &str) -> Value {
    call(format!("until [ -e '{}' ]; do sleep 0.05; done", world.path(name).display()).as_str())
}

fn supervisors(world: &World) -> Vec<Value> {
    world.sessions().into_iter().filter(|one| one["agent"] == "supervisor").collect()
}

fn made(world: &World) -> usize {
    supervisors(world).first().and_then(|one| one["calls"].as_array().map(Vec::len)).unwrap_or(0)
}

fn on(world: &World, calls: Vec<Value>) -> Running {
    world.plays("supervisor", json!([{"calls": calls, "report": "Done."}]));
    world.start(&["supervisor", "on", "--hours", "4"])
}

fn end(world: &World, run: Running, calls: usize) -> Vec<Value> {
    world.wait_for("the calls of the supervisor", || made(world) == calls);
    assert_eq!(world.pulsar(&["supervisor", "off"]).code, Some(0));
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    supervisors(world)[0]["calls"].as_array().cloned().unwrap_or_default()
}

fn watch(stage: &Stage, calls: Vec<Value>) -> Vec<Value> {
    let most = calls.len();
    let run = on(&stage.world, calls);
    end(&stage.world, run, most)
}

fn said(call: &Value) -> String {
    format!("{}{}{}", call["result"]["out"], call["result"]["err"], call["refusal"])
}

fn passed(call: &Value) -> bool {
    call["allowed"] == true && call["result"]["ok"] == true
}

fn refuses(call: &Value, why: &str) {
    assert!(!passed(call) && said(call).contains(why), "not refused with `{why}`: {call:#}");
}

/// The calls of `systemd-run` that start a run for the supervisor.
fn started(world: &World) -> Vec<String> {
    let of_it = |told: &String| told.contains("systemd-run") && (told.contains("sent-demo-") || told.contains("again-demo-"));
    world.systemctl().into_iter().filter(of_it).collect()
}

/// Do what systemd would do with a start: run pulsar with these words.
fn start_it(world: &World, told: &str) -> Running {
    let words: Vec<&str> = told.split(' ').skip_while(|word| !["restless", "run"].contains(word)).collect();
    world.start(&words)
}

/// Covers: `supervise send`
#[test]
fn a_team_has_only_what_the_person_set() {
    let stage = stage(world!(&config()));
    let by_hand =
        stage.by_hand(json!({"do": "send", "task": 5, "squad": "one", "agents": [], "why": "w", "done": "d", "hours": 2, "model": "best"}));
    let calls = vec![call(format!("{SEND} --model best").as_str()), call(by_hand), call(SEND)];
    let done = watch(&stage, calls);
    refuses(&done[0], "--model");
    refuses(&done[1], "model");
    assert!(passed(&done[2]), "{}", said(&done[2]));
    let started = started(&stage.world);
    assert_eq!(started.len(), 1, "{started:?}");
    assert!(started[0].ends_with("restless one --repo demo --hours 2 --task=5 --sent=1"), "{started:?}");
}

/// Covers: `supervise send`
#[test]
fn a_team_past_the_limit_is_refused() {
    let stage = stage(world!(&config()));
    stage.world.write("config/demo.toml", "supervisor_teams = 1\n");
    let both = [stage.issue(5, bot(), &["ready-for-agent"]), stage.issue(6, bot(), &["ready-for-agent"])];
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!(both));
    let second = "pulsar supervise send 6 --team builder --why w --done d --hours 2";
    let done = watch(&stage, vec![call(SEND), call(second)]);
    assert!(passed(&done[0]), "{}", said(&done[0]));
    refuses(&done[1], "1 teams of yours run at once at most");
    assert_eq!(started(&stage.world).len(), 1);
}

/// Covers: `supervise send`
#[test]
fn no_hands_for_a_missing_decision() {
    let stage = stage(world!(&config()));
    let waits = [stage.issue(5, bot(), &["ready-for-human"])];
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!(waits));
    let done = watch(&stage, vec![call(SEND)]);
    refuses(&done[0], "more hands do not help #5: an open question");
    assert_eq!(started(&stage.world), Vec::<String>::new());
}

/// Covers: `supervise send`
/// Covers: `supervise start`
#[test]
fn a_start_past_the_budget_is_refused() {
    let stage = stage(world!(&format!("{}[budget]\ndaily_usd = 100\n", config())));
    let world = &stage.world;
    // The squad ran once, and the budget held it back.
    world.write("state/spent/demo.json", &spent(200));
    world.pulsar(&["run", "demo-one"]);
    world.write("state/spent/demo.json", "{}");
    let start = "pulsar supervise start one";
    let run = on(world, vec![waits(world, "go"), call(SEND), call(start)]);
    world.wait_for("the session", || !supervisors(world).is_empty());
    world.write("state/spent/demo.json", &spent(200));
    world.write("go", "");
    let done = end(world, run, 3);
    refuses(&done[1], "today's budget is spent");
    refuses(&done[2], "today's budget is spent");
    assert_eq!(started(world), Vec::<String>::new());
}

fn spent(usd: u64) -> String {
    json!({"x": {"agent": "zoe", "by": "demo-zoe", "at": "2999-01-01T00:00:00", "usd": usd, "ended": true}}).to_string()
}

/// Covers: `supervise start`
#[test]
fn a_squad_starts_again_when_its_reason_to_stop_is_gone() {
    let stage = stage(world!(&format!("{}[budget]\ndaily_usd = 100\n", config())));
    let world = &stage.world;
    world.write("state/spent/demo.json", &spent(200));
    world.pulsar(&["run", "demo-one"]);
    let start = "pulsar supervise start one";
    let run = on(world, vec![waits(world, "go"), call(start), call(start)]);
    // The supervisor itself starts only with money left.
    world.write("state/spent/demo.json", "{}");
    let done = end_after(world, run, 3);
    assert!(passed(&done[1]) && said(&done[1]).contains("its budget has room again"), "{}", said(&done[1]));
    assert!(said(&done[2]).contains("done already"), "{}", said(&done[2]));
    assert_eq!(started(world).len(), 1);
    assert!(started(world)[0].ends_with("run demo-one --again=1"), "{:?}", started(world));

    // The run that the supervisor started runs and ends. The person's own run, right after it, is none of its.
    let ran = start_it(world, &started(world)[0]).end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let before = world.sessions().len();
    world.plays("builder", json!([{"calls": [waits(world, "go-builder")], "report": "nothing to do"}]));
    let own = world.start(&["run", "demo-one"]);
    world.wait_for("the person's builder", || world.sessions().len() > before);
    let back = world.pulsar(&["told", "--back", "a1"]);
    assert!(back.code == Some(0) && back.out.contains("has ended, so nothing is stopped"), "{back:?}");
    world.write("go-builder", "");
    let ran = own.end();
    assert!(ran.code == Some(0) && !ran.out.contains("stopped by the person"), "{ran:?}");
}

/// A squad `one` that the budget held back, and that the supervisor started again. Nothing ran the start yet.
fn started_again() -> Stage {
    let stage = stage(world!(&format!("{}[budget]\ndaily_usd = 100\n", config())));
    let world = &stage.world;
    world.write("state/spent/demo.json", &spent(200));
    world.pulsar(&["run", "demo-one"]);
    let run = on(world, vec![waits(world, "go"), call("pulsar supervise start one")]);
    world.write("state/spent/demo.json", "{}");
    let done = end_after(world, run, 2);
    assert!(passed(&done[1]), "{}", said(&done[1]));
    stage
}

/// Covers: `supervise start`
/// Covers: `told`
#[test]
fn take_it_back_stops_the_run_that_the_supervisor_started() {
    let stage = started_again();
    let world = &stage.world;
    world.plays("builder", json!([{"calls": [waits(world, "go-builder")], "report": "Done."}]));
    let squad = start_it(world, &started(world)[0]);
    world.wait_for("the builder", || world.sessions().iter().any(|one| one["agent"] == "builder"));
    let back = world.pulsar(&["told", "--back", "a1"]);
    assert!(back.code == Some(0) && back.out.contains("one stops at its next safe point"), "{back:?}");
    world.write("go-builder", "");
    let ran = squad.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(!world.sessions().iter().any(|one| one["agent"] == "reviewer"), "the run went on");
}

/// Covers: `supervise start`
/// Covers: `told`
#[test]
fn a_start_that_is_taken_back_before_its_run_runs_nothing() {
    let stage = started_again();
    let world = &stage.world;
    let back = world.pulsar(&["told", "--back", "a1"]);
    assert!(back.code == Some(0) && back.out.contains("ends as soon as it starts"), "{back:?}");
    let ran = start_it(world, &started(world)[0]).end();
    assert!(ran.code == Some(0) && ran.out.contains("you took this start"), "{ran:?}");
    assert!(world.sessions().iter().all(|one| one["agent"] == "supervisor"), "an agent started");
}

/// Covers: `supervise send`
/// Covers: `told`
#[test]
fn take_it_back_stops_a_team_that_runs() {
    let stage = stage(world!(&config()));
    let world = &stage.world;
    let done = watch(&stage, vec![call(SEND)]);
    assert!(passed(&done[0]), "{}", said(&done[0]));
    world.plays("builder", json!([{"calls": [waits(world, "go-builder")], "report": "Done."}]));
    let team = start_it(world, &started(world)[0]);
    world.wait_for("the builder", || world.sessions().iter().any(|one| one["agent"] == "builder"));
    let back = world.pulsar(&["told", "--back", "m1"]);
    assert!(back.code == Some(0) && back.out.contains("team 1 stops at its next safe point"), "{back:?}");
    world.write("go-builder", "");
    let ran = team.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(!world.sessions().iter().any(|one| one["agent"] == "reviewer"), "the team went on");
}

/// Wait until the record says that the run began. It looks often: what is asked here comes right after that.
fn wait_for_the_record(world: &World, file: &str, list: &str) {
    let file = world.path(&format!("state/supervisor/{file}"));
    let began = || {
        let record: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap_or_default()).unwrap_or_default();
        record[list][0]["since"].as_str().is_some_and(|since| !since.is_empty())
    };
    let end = Instant::now() + Duration::from_secs(120);
    while !began() {
        assert!(Instant::now() < end, "the run never said that it began");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Covers: `supervise start`
/// Covers: `told`
#[test]
fn a_start_taken_back_while_its_run_prepares_is_stopped() {
    let stage = started_again();
    let world = &stage.world;
    let squad = start_it(world, &started(world)[0]);
    wait_for_the_record(world, "demo.acts.json", "starts");
    let back = world.pulsar(&["told", "--back", "a1"]);
    let ran = squad.end();
    assert!(back.code == Some(0) && back.out.contains("one stops at its next safe point"), "{back:?} {ran:?}");
    assert!(world.sessions().iter().all(|one| one["agent"] == "supervisor"), "an agent started: {ran:?}");
}

/// Covers: `supervise send`
/// Covers: `told`
#[test]
fn a_team_taken_back_while_its_run_prepares_is_stopped() {
    let stage = stage(world!(&config()));
    let world = &stage.world;
    let done = watch(&stage, vec![call(SEND)]);
    assert!(passed(&done[0]), "{}", said(&done[0]));
    let team = start_it(world, &started(world)[0]);
    wait_for_the_record(world, "demo.teams.json", "teams");
    let back = world.pulsar(&["told", "--back", "m1"]);
    let ran = team.end();
    assert!(back.code == Some(0) && back.out.contains("team 1 stops at its next safe point"), "{back:?} {ran:?}");
    assert!(world.sessions().iter().all(|one| one["agent"] == "supervisor"), "an agent started: {ran:?}");
}

fn end_after(world: &World, run: Running, calls: usize) -> Vec<Value> {
    world.wait_for("the session", || !supervisors(world).is_empty());
    world.write("go", "");
    end(world, run, calls)
}

/// Covers: `supervise send`
#[test]
fn an_act_is_done_once() {
    let stage = stage(world!(&config()));
    let done = watch(&stage, vec![call(SEND), call(SEND)]);
    assert!(passed(&done[1]) && said(&done[1]).contains("done already: it is team 1"), "{}", said(&done[1]));
    assert_eq!(started(&stage.world).len(), 1);
}

/// Covers: `supervise send`
/// Covers: `supervisor`
#[test]
fn a_supervisor_starts_no_supervisor() {
    let stage = stage(world!(&config()));
    let team = "pulsar supervise send 5 --team supervisor --why w --done d --hours 2";
    let done = watch(&stage, vec![call(team), call("pulsar supervisor on --hours 4")]);
    refuses(&done[0], "a team holds no supervisor");
    refuses(&done[1], "supervisor");
    assert_eq!(started(&stage.world), Vec::<String>::new());
}

/// Covers: `supervise send`
/// Covers: `supervise call-back`
/// Covers: `supervise start`
#[test]
fn only_a_supervisor_sends_its_acts() {
    let stage = stage(world!(&config()));
    let world = &stage.world;
    let acts = [
        json!({"do": "send", "task": 5, "squad": "one", "agents": [], "why": "w", "done": "d", "hours": 2}),
        json!({"do": "call-back", "id": 1}),
        json!({"do": "start", "squad": "one"}),
    ];
    let calls: Vec<Value> = acts.iter().map(|act| call(stage.by_hand(act.clone()))).collect();
    world.plays("builder", json!([{"calls": calls, "report": "nothing to do"}]));
    let ran = world.pulsar(&["run", "demo-builder"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let builder = world.sessions().into_iter().find(|one| one["agent"] == "builder").expect("a session");
    for one in builder["calls"].as_array().expect("its calls") {
        refuses(one, "only a `supervise` session does this");
    }
    assert_eq!(started(world), Vec::<String>::new());
}

/// Covers: `supervise send`
/// Covers: `supervise start`
#[test]
fn a_name_that_is_a_path_or_an_option_starts_nothing() {
    let stage = stage(world!(&config()));
    let mut calls: Vec<Value> = ["../one", "a/b", "-one", "one\ntwo"]
        .into_iter()
        .flat_map(|name| {
            [
                json!({"do": "send", "task": 5, "squad": name, "agents": [], "why": "w", "done": "d", "hours": 2}),
                json!({"do": "send", "task": 5, "squad": "", "agents": [name], "why": "w", "done": "d", "hours": 2}),
                json!({"do": "start", "squad": name}),
            ]
        })
        .map(|request| call(stage.by_hand(request)))
        .collect();
    // The typed act reaches the runner, which reads the name.
    calls.push(call("pulsar supervise send 5 --squad ../one --why w --done d --hours 2"));
    let done = watch(&stage, calls);
    assert!(done.iter().all(|one| !passed(one)), "{done:#?}");
    refuses(&done[12], "a name of a squad or an agent");
    assert_eq!(started(&stage.world), Vec::<String>::new());
}

/// Covers: `supervise send`
#[test]
fn a_strangers_task_a_pull_request_and_a_closed_one_get_no_team() {
    let stage = stage(world!(&config()));
    stage.issue(6, stranger(), &["ready-for-agent"]);
    let mut pull = stage.issue(7, bot(), &[]);
    pull["pull_request"] = json!({});
    stage.world.github.answer("GET /repos/acme/demo/issues/7", 200, pull);
    let mut closed = stage.issue(8, bot(), &[]);
    closed["state"] = "closed".into();
    stage.world.github.answer("GET /repos/acme/demo/issues/8", 200, closed);
    let calls = [6, 7, 8].map(|number| call(SEND.replace("send 5", &format!("send {number}")).as_str())).to_vec();
    let done = watch(&stage, calls);
    refuses(&done[0], "stranger's");
    refuses(&done[1], "is a pull request");
    refuses(&done[2], "is closed");
    assert_eq!(started(&stage.world), Vec::<String>::new());
}

/// Covers: `supervise send`
/// Covers: `supervise call-back`
/// Covers: `status`
#[test]
fn a_team_runs_reports_and_is_called_back_and_a_run_of_the_person_is_not() {
    let stage = stage(world!(&config()));
    let world = &stage.world;
    let calls = vec![call(SEND), waits(world, "go"), call("pulsar supervise call-back 1"), call("pulsar supervise call-back 9")];
    let run = on(world, calls);
    world.wait_for("the send", || started(world).len() == 1);
    let held = waits(world, "go-builder");
    world.plays("builder", json!([{"calls": [held], "report": "nothing to do"}]));
    let team = start_it(world, &started(world)[0]);
    world.wait_for("the builder", || world.sessions().iter().any(|one| one["agent"] == "builder"));
    world.write("go", "");
    world.wait_for("the calls", || made(world) == 4);
    world.write("go-builder", "");
    let ran = team.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let done = end(world, run, 4);
    assert!(passed(&done[2]), "{}", said(&done[2]));
    refuses(&done[3], "you end no run of the person");
    let status = world.pulsar(&["status"]);
    let text = status.out;
    assert!(text.contains("team 1 for #5: sent back three times"), "{text}");
    assert!(text.contains("the supervisor called it back") && text.contains("It cost $"), "{text}");
    assert!(!text.contains("stopped by the person"), "{text}");
    let back = world.pulsar(&["told", "--back", "m1"]);
    assert!(back.code == Some(0) && back.out.contains("has ended already, so nothing is stopped"), "{back:?}");
}

/// Covers: `supervise send`
#[test]
fn a_team_of_agents_is_the_persons_team_for_one_task() {
    let stage = stage(world!(&config()));
    let send = "pulsar supervise send 5 --team builder,reviewer --why w --done d --hours 2";
    let done = watch(&stage, vec![call(send)]);
    assert!(passed(&done[0]), "{}", said(&done[0]));
    let started = started(&stage.world);
    assert!(started[0].ends_with("restless --team=builder,reviewer --repo demo --hours 2 --task=5 --sent=1"), "{started:?}");
    stage.world.plays("builder-b", json!([{"report": "nothing to do"}]));
    let team = start_it(&stage.world, &started[0]);
    stage.world.wait_for("the builder", || stage.world.sessions().iter().any(|one| one["agent"] == "builder-b"));
    // The task is closed, so the run ends.
    let mut closed = stage.issue(5, bot(), &[]);
    closed["state"] = "closed".into();
    stage.world.github.answer("GET /repos/acme/demo/issues/5", 200, closed);
    let ran = team.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let status = stage.world.pulsar(&["status"]).out;
    assert!(status.contains("team 1 for #5: w") && status.contains("It cost $"), "{status}");
}

/// Covers: `supervise send`
#[test]
fn a_task_that_another_squad_began_is_handed_over_first() {
    let stage = stage(world!(&config()));
    stage.commit("agents/pulsar/mate/issue-5", contract::stage::TARGET, "src/5.py", "x = 1\n");
    stage.comments(5, &[]);
    stage.world.github.answer("POST /repos/acme/demo/issues/5/comments", 201, json!({"id": 1}));
    let done = watch(&stage, vec![call(SEND)]);
    assert!(passed(&done[0]), "{}", said(&done[0]));
    assert_eq!(stage.tip("agents/pulsar/mate/issue-5"), "", "two squads hold one task");
    assert_ne!(stage.tip("agents/pulsar/builder/issue-5"), "");
}

/// Covers: `supervise start`
/// Covers: `stop`
#[test]
fn a_squad_that_the_person_stopped_is_not_started_again() {
    let stage = stage(world!(&config()));
    let world = &stage.world;
    let command = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go-builder").display());
    let held = json!({"tool": "Bash", "input": {"command": command}});
    world.plays("builder", json!([{"calls": [held], "report": "nothing to do"}]));
    let squad = world.start(&["restless", "one", "--hours", "1"]);
    world.wait_for("the builder", || world.sessions().iter().any(|one| one["agent"] == "builder"));
    assert_eq!(world.pulsar(&["stop", "one"]).code, Some(0));
    world.write("go-builder", "");
    assert_eq!(squad.end().code, Some(0));
    let done = watch(&stage, vec![call("pulsar supervise start one")]);
    refuses(&done[0], "so only the person starts it again");
    assert_eq!(started(world), Vec::<String>::new());
}

/// Covers: `supervise send`
/// Covers: `status`
#[test]
fn more_acts_in_an_hour_than_the_most_end_its_time() {
    let stage = stage(world!(&config()));
    let calls: Vec<Value> = (0..12).map(|_| call(SEND)).collect();
    let run = on(&stage.world, calls);
    stage.world.wait_for("the calls", || made(&stage.world) == 12);
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let done = supervisors(&stage.world)[0]["calls"].clone();
    assert!(passed(&done[9]), "{}", said(&done[9]));
    refuses(&done[10], "more than 10 acts in an hour");
    // The session and the person read the true reason: the person switched nothing off.
    refuses(&done[11], "more than 10 acts in an hour");
    assert!(!said(&done[11]).contains("the person switched"), "{}", said(&done[11]));
    let status = stage.world.pulsar(&["status"]).out;
    assert!(status.contains("more than 10 acts in an hour"), "{status}");
    assert_eq!(started(&stage.world).len(), 1);
}

/// Covers: `supervise send`
#[test]
fn a_team_is_noted_before_it_starts_and_a_start_that_fails_takes_it_back() {
    let stage = stage(world!(&config()));
    let world = &stage.world;
    // What a cut between the two steps leaves behind is what `systemd-run` finds: the record must be there by then.
    let note = world.path("state/supervisor/demo.teams.json");
    let seen = world.path("note-at-start");
    let fails = world.path("start-fails");
    std::fs::write(&fails, "").expect("a file");
    let script = format!("cp '{}' '{}'; [ ! -e '{}' ]", note.display(), seen.display(), fails.display());
    world.program("systemd-run", &script);
    let done = watch(&stage, vec![call(SEND), call(format!("rm '{}'", fails.display()).as_str()), call(SEND)]);
    assert!(!passed(&done[0]), "{}", said(&done[0]));
    assert!(std::fs::read_to_string(&seen).expect("the note at the start").contains("\"task\":5"));
    assert!(passed(&done[2]) && said(&done[2]).contains("team 1 goes to #5"), "{}", said(&done[2]));
}

/// Covers: `supervise start`
#[test]
fn the_words_of_a_report_are_no_reason_to_start_a_squad() {
    for report in ["I approved it. The usage limit case has a test.", "It was not stopped by the person.", "the repository is paused"] {
        let stage = stage(world!(&config()));
        let world = &stage.world;
        world.plays("builder", json!([{"report": report}, {"report": "nothing to do"}]));
        world.plays("reviewer", json!([{"report": report}, {"report": "nothing to do"}]));
        world.pulsar(&["run", "demo-one"]);
        let done = watch(&stage, vec![call("pulsar supervise start one")]);
        refuses(&done[0], "did not stop for a reason that is gone");
        assert_eq!(started(world), Vec::<String>::new(), "{report}");
    }
}

/// Covers: `supervise send`
#[test]
fn a_task_gets_no_second_team_while_the_first_one_goes_to_it() {
    let stage = stage(world!(&config()));
    let other = SEND.replace("three times", "four times");
    let done = watch(&stage, vec![call(SEND), call(other.as_str())]);
    refuses(&done[1], "team 1 is on #5");
    assert_eq!(started(&stage.world).len(), 1);
}

/// Covers: `supervise call-back`
/// Covers: `supervise start`
#[test]
fn a_call_back_is_the_supervisors_end_and_a_stop_of_the_person_during_it_is_the_persons() {
    for by_person in [false, true] {
        let stage = stage(world!(&config()));
        let world = &stage.world;
        let calls = vec![
            call(SEND),
            waits(world, "go"),
            call("pulsar supervise call-back 1"),
            waits(world, "go-on"),
            call("pulsar supervise start one"),
        ];
        let run = on(world, calls);
        world.wait_for("the send", || started(world).len() == 1);
        world.plays("builder", json!([{"calls": [waits(world, "go-builder")], "report": "nothing to do"}]));
        let team = start_it(world, &started(world)[0]);
        world.wait_for("the builder", || world.sessions().iter().any(|one| one["agent"] == "builder"));
        world.write("go", "");
        world.wait_for("the call-back", || made(world) >= 3);
        if by_person {
            assert_eq!(world.pulsar(&["stop", "one"]).code, Some(0));
        }
        world.write("go-builder", "");
        assert_eq!(team.end().code, Some(0));
        world.write("go-on", "");
        let done = end(world, run, 5);
        let (ended, start) = if by_person {
            ("stopped by the person", "so only the person starts it again")
        } else {
            ("the supervisor called it back", "the supervisor called it back")
        };
        let status = world.pulsar(&["status"]).out;
        assert!(status.contains(ended), "{status}");
        refuses(&done[4], start);
    }
}

/// Covers: `supervise send`
/// Covers: `status`
#[test]
fn a_team_that_was_killed_says_that_it_stopped_with_no_report() {
    let stage = stage(world!(&config()));
    let world = &stage.world;
    let run = on(world, vec![call(SEND), waits(world, "go")]);
    world.wait_for("the send", || started(world).len() == 1);
    world.plays("builder", json!([{"calls": [waits(world, "go-builder")], "report": "nothing to do"}]));
    let mut team = start_it(world, &started(world)[0]);
    team.until("the builder", || world.sessions().iter().any(|one| one["agent"] == "builder").then_some(()));
    drop(team); // SIGKILL
    world.write("go-builder", "");
    let status = world.pulsar(&["status"]).out;
    assert!(status.contains("it stopped with no report"), "{status}");
    world.write("go", "");
    end(world, run, 2);
}

/// Covers: `supervise send`
/// Covers: `status`
#[test]
fn a_team_that_never_began_says_so_and_the_same_send_goes_again() {
    let stage = stage(world!(&config()));
    let world = &stage.world;
    let run = on(world, vec![call(SEND), waits(world, "go"), call(SEND)]);
    // Only when the act is over: until then it holds the note, and writes it once more.
    world.wait_for("the send", || made(world) >= 1);
    // As two hours later: `systemd-run` answered well, and no run came.
    let note = "state/supervisor/demo.teams.json";
    let mut sent: Value = serde_json::from_str(&std::fs::read_to_string(world.path(note)).expect("the note")).expect("the teams");
    let was = sent["teams"][0]["sent"].as_i64().expect("when it was sent");
    sent["teams"][0]["sent"] = json!(was - 7200);
    world.write(note, &sent.to_string());
    let status = world.pulsar(&["status"]).out;
    assert!(status.contains("it never started"), "{status}");
    world.write("go", "");
    let done = end(world, run, 3);
    assert!(said(&done[2]).contains("team 2 goes to #5"), "{}", said(&done[2]));
    assert_eq!(started(world).len(), 2);
}
