//! A run for one goal: `restless --only-goal`, and a team that a supervisor sends to a goal.
use contract::github::{bot, owner};
use contract::stage::{Stage, Step, config, does, refused};
use contract::world::Running;
use contract::{World, world};
use serde_json::{Value, json};

const GOAL: &str = "Local app";
const SQUAD: &str = "agents = [\"builder\", \"reviewer\"]\nmax_rounds = 3\n";
const PLANNED: &str = "agents = [\"planner\", \"builder\", \"reviewer\"]\nmax_rounds = 3\n";

fn milestone(number: u64, title: &str, by: Value, state: &str) -> Value {
    json!({"id": 100 + number, "number": number, "title": title, "description": "Done when: it works.", "state": state,
           "html_url": format!("https://github.com/acme/demo/milestone/{number}"), "open_issues": 1, "closed_issues": 0, "creator": by})
}

/// A squad `one` of these agents, the goals #3 and #4, and no issue.
fn stage(mut world: World, squad: &str) -> Stage {
    world.set("PULSAR_LOOK", "1");
    world.set("PULSAR_BACKOFF", "1");
    world.set("PULSAR_OFF_GRACE", "30");
    let stage = Stage::new(world);
    stage.world.constellation("one", squad);
    stage.world.sync();
    goals(&stage, &[milestone(3, GOAL, owner(), "open"), milestone(4, "Attacks", owner(), "open")]);
    listed(&stage, &[]);
    stage
}

fn goals(stage: &Stage, all: &[Value]) {
    for one in all {
        stage.world.github.answer(&format!("GET /repos/acme/demo/milestones/{}", one["number"]), 200, one.clone());
    }
    stage.world.github.answer("GET /repos/acme/demo/milestones", 200, json!(all));
}

/// An issue of the goal with this number.
fn task(stage: &Stage, number: u64, goal: u64, labels: &[&str]) -> Value {
    let mut issue = stage.issue(number, bot(), labels);
    issue["milestone"] = json!({"number": goal, "title": if goal == 3 { GOAL } else { "Attacks" }});
    stage.world.github.answer(&format!("GET /repos/acme/demo/issues/{number}"), 200, issue.clone());
    issue
}

fn closed(stage: &Stage, number: u64, goal: u64) -> Value {
    let mut issue = task(stage, number, goal, &[]);
    issue["state"] = "closed".into();
    issue["closed_at"] = "2999-01-01T00:00:00Z".into();
    stage.world.github.answer(&format!("GET /repos/acme/demo/issues/{number}"), 200, issue.clone());
    issue
}

fn listed(stage: &Stage, issues: &[Value]) {
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!(issues));
}

fn run(world: &World, more: &[&str]) -> Running {
    world.start(&[&["restless", "one", "--hours", "1", "--only-goal", GOAL], more].concat())
}

fn agents(world: &World) -> Vec<String> {
    world.sessions().iter().map(|session| session["agent"].as_str().unwrap_or("").to_string()).collect()
}

fn said(call: &Value) -> String {
    format!("{}{}{}", call["result"]["out"], call["result"]["err"], call["refusal"])
}

fn call(command: &str) -> Value {
    json!({"tool": "Bash", "input": {"command": command}})
}

/// A call that waits until the case writes the file `name`.
fn waits(world: &World, name: &str) -> Value {
    call(&format!("until [ -e '{}' ]; do sleep 0.05; done", world.path(name).display()))
}

fn ends(world: &World, run: Running, why: &str) -> String {
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let line = world.runs("demo-one").last().and_then(|run| run["summary"].as_str().map(str::to_string)).expect("a record");
    assert!(line.lines().count() == 1 && line.contains(&format!("goal #3 \"{GOAL}\"")) && line.contains(why), "{line}");
    assert!(line.contains("It cost $"), "{line}");
    line
}

/// Covers: `restless`
#[test]
fn the_runner_refuses_each_task_of_another_goal_and_a_critical_one() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    let five = task(&stage, 5, 3, &["ready-for-agent"]);
    let six = task(&stage, 6, 4, &["ready-for-agent"]);
    let seven = task(&stage, 7, 3, &["ready-for-agent", "Prio:CRITICAL"]);
    listed(&stage, &[five, six.clone(), seven.clone()]);
    let other = "agents/pulsar/builder/issue-6";
    let take = |what: &str| stage.by_hand(json!({"do": "take", "what": what}));
    let text = "Fixes #6: it.\n\nFor the person: It works.\n\nNo effect claimed: a case.";
    let steps: Vec<Step> = vec![
        refused(take("6")),
        refused(take("7")),
        does(take("5")),
        stage.commits("agents/pulsar/builder/issue-5", "five.txt"),
        does("pulsar push"),
        stage.commits(other, "six.txt"),
        refused("pulsar push"),
        refused(stage.by_hand(json!({"do": "pull", "branch": other, "title": "Six", "body": text}))),
        does(format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go").display())),
    ];
    let calls: Vec<Value> = steps
        .iter()
        .map(|step| {
            let (Step::Does(act) | Step::Refused(act)) = step;
            json!({"tool": "Bash", "input": {"command": act.command}, "inside": act.inside})
        })
        .collect();
    world.plays("builder", json!([{"calls": calls, "report": "Did it."}]));
    let mut run = run(world, &[]);
    run.until("the session of the builder", || (!world.sessions().is_empty()).then_some(()));
    listed(&stage, &[closed(&stage, 5, 3), six, seven]);
    world.write("go", "");
    let line = ends(world, run, "the goal has nothing left to do");
    assert!(line.contains("It finished #5."), "{line}");
    assert_eq!(agents(world), ["builder", "reviewer"], "one pass of the line, and no planner");
    assert!(!stage.refs().iter().any(|line| line.contains(other)), "#6 reached GitHub");
    let calls = world.sessions()[0]["calls"].clone();
    for (at, step) in steps.iter().enumerate() {
        let passed = calls[at]["allowed"] == true && calls[at]["result"]["ok"] == true;
        assert_eq!(passed, matches!(step, Step::Does(_)), "call {at}: {:#}", calls[at]);
    }
    for at in [0, 1] {
        assert!(said(&calls[at]).contains("for goal #3 alone"), "{:#}", calls[at]);
    }
    let prompt = world.sessions()[0]["prompt"].as_str().expect("a prompt").to_string();
    assert!(prompt.contains("goal #3 \"Local app\" alone"), "{prompt}");
}

#[test]
fn the_reviewer_of_the_run_decides_no_change_of_another_goal() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    let (five, six) = (stage.work(5), stage.work(6));
    let open = [task(&stage, 5, 3, &["in-review"]), task(&stage, 6, 4, &["in-review"])];
    stage.pulls(&[&five, &six]);
    listed(&stage, &open);
    let commands = [
        format!("git checkout -q --detach {}", six.sha),
        "printf 'Read it.' > .pulsar-run/say.md".into(),
        "pulsar verdict 6 --approve --text .pulsar-run/say.md".into(),
    ];
    let mut calls: Vec<Value> = commands.iter().map(|command| call(command)).collect();
    calls.push(call(&format!("git checkout -q --detach {}", five.sha)));
    calls.push(call("pulsar verdict 5 --approve --text .pulsar-run/say.md"));
    calls.push(waits(world, "go"));
    world.plays("reviewer", json!([{"calls": calls, "report": "Did it."}]));
    let mut run = run(world, &[]);
    run.until("the session of the reviewer", || agents(world).contains(&"reviewer".to_string()).then_some(()));
    stage.pulls(&[&six]);
    listed(&stage, &[closed(&stage, 5, 3), open[1].clone()]);
    world.write("go", "");
    let line = ends(world, run, "nothing left");
    assert!(line.contains("It finished #5."), "{line}");
    assert_eq!(agents(world), ["builder", "reviewer"]);
    let verdict = world.sessions()[1]["calls"][2].clone();
    assert!(said(&verdict).contains("for goal #3 alone"), "{verdict:#}");
    assert!(stage.sent("POST", &format!("/statuses/{}", six.sha)).is_empty());
}

#[test]
fn a_red_target_and_a_critical_issue_alone_start_no_session() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    let open = [task(&stage, 7, 3, &["ready-for-agent", "Prio:CRITICAL"]), task(&stage, 6, 4, &["ready-for-agent"])];
    listed(&stage, &open);
    let tip = stage.tip(contract::stage::TARGET);
    let red = json!({"total_count": 1, "check_runs": [{"name": "tests", "status": "completed", "conclusion": "failure"}]});
    world.github.answer(&format!("GET /repos/acme/demo/commits/{tip}/check-runs"), 200, red);
    ends(world, run(world, &[]), "the goal has nothing left to do");
    assert!(world.sessions().is_empty(), "{:?}", agents(world));
}

#[test]
fn the_planner_of_the_run_cuts_tasks_for_its_goal_and_the_run_ends_with_nothing_left() {
    let stage = stage(world!(&config()), PLANNED);
    let world = &stage.world;
    world.plays("planner", json!([{"report": "nothing to do"}]));
    ends(world, run(world, &[]), "the goal has nothing left to do");
    assert_eq!(agents(world), ["planner"], "one round, to cut the tasks of the goal");
    let prompt = world.sessions()[0]["prompt"].as_str().expect("a prompt").to_string();
    assert!(prompt.contains("cuts tasks for this goal alone"), "{prompt}");
}

#[test]
fn a_run_for_a_goal_that_waits_for_the_person_says_so() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    listed(&stage, &[task(&stage, 5, 3, &["ready-for-human"])]);
    ends(world, run(world, &[]), "done or waits for the person");
    assert!(world.sessions().is_empty());
}

#[test]
fn a_run_that_stays_wakes_for_a_new_task_of_its_goal_and_for_no_other() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    let mut run = run(world, &["--stay"]);
    let note = world.path("state/active/demo-one.json");
    run.until("the run to wait", || std::fs::read_to_string(&note).unwrap_or_default().contains("a new task of the goal").then_some(()));
    let six = task(&stage, 6, 4, &["ready-for-agent"]);
    listed(&stage, std::slice::from_ref(&six));
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert!(world.sessions().is_empty(), "a task of another goal woke it");
    world.plays("builder", json!([{"calls": [waits(world, "go")], "report": "nothing to do"}]));
    listed(&stage, &[six, task(&stage, 5, 3, &["ready-for-agent"])]);
    run.until("the session of the builder", || (!world.sessions().is_empty()).then_some(()));
    goals(&stage, &[milestone(3, GOAL, owner(), "closed")]);
    world.write("go", "");
    ends(world, run, "its goal is closed");
    assert_eq!(agents(world), ["builder", "reviewer"]);
}

/// A goal that is closed, not there, made by the agents' app or `Issueless` starts nothing.
#[test]
fn a_goal_that_is_not_the_persons_own_and_open_starts_nothing() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    let all =
        [milestone(3, GOAL, owner(), "closed"), milestone(4, "Made by an app", bot(), "open"), milestone(1, "Issueless", bot(), "open")];
    goals(&stage, &all);
    for (name, why) in [("3", "is closed"), ("9", "no such goal"), ("Made by an app", "an app made"), ("Issueless", "pulsar's own")] {
        let ran = world.pulsar(&["restless", "one", "--hours", "1", "--only-goal", name]);
        assert!(ran.code != Some(0) && ran.err.contains(why), "{name}: {ran:?}");
    }
    assert!(world.sessions().is_empty());
}

#[test]
fn the_option_goes_with_no_task_and_no_preference() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    for more in [["--task", "5"], ["--prefer", "Attacks"], ["--goal", "ZEBRA first"]] {
        let ran = world.pulsar(&[&["restless", "one", "--hours", "1", "--only-goal", "3"][..], &more].concat());
        assert!(ran.code == Some(2) && ran.err.contains("cannot be used with"), "{ran:?}");
    }
    assert!(world.sessions().is_empty());
}

/// A script with an empty variable gives an empty name. It is no run without a limit.
#[test]
fn an_empty_name_starts_nothing() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    listed(&stage, &[task(&stage, 6, 4, &["ready-for-agent"])]);
    for who in [&["one"][..], &["--team", "builder,reviewer"]] {
        let ran = world.pulsar(&[&["restless"][..], who, &["--hours", "1", "--only-goal", ""]].concat());
        assert!(ran.code != Some(0) && ran.err.contains("no such goal"), "{who:?}: {ran:?}");
    }
    assert!(world.sessions().is_empty());
}

/// A task that another squad or the person closed is not this run's work.
#[test]
fn the_last_line_names_no_task_that_the_run_did_not_work_on() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    let mut run = run(world, &["--stay"]);
    let note = world.path("state/active/demo-one.json");
    run.until("the run to wait", || std::fs::read_to_string(&note).unwrap_or_default().contains("a new task of the goal").then_some(()));
    listed(&stage, &[closed(&stage, 5, 3)]);
    goals(&stage, &[milestone(3, GOAL, owner(), "closed")]);
    let line = ends(world, run, "its goal is closed");
    assert!(line.contains("It finished no task."), "{line}");
}

#[test]
fn a_task_that_was_closed_as_not_planned_is_not_finished() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    let five = task(&stage, 5, 3, &["ready-for-agent"]);
    listed(&stage, &[five]);
    let claim = stage.commits("agents/pulsar/builder/issue-5", "five.txt");
    let (Step::Does(claim) | Step::Refused(claim)) = claim;
    let calls =
        [json!({"tool": "Bash", "input": {"command": claim.command}, "inside": claim.inside}), call("pulsar push"), waits(world, "go")];
    world.plays("builder", json!([{"calls": calls, "report": "Did it."}]));
    let mut run = run(world, &[]);
    run.until("the session of the builder", || (!world.sessions().is_empty()).then_some(()));
    let mut dropped = closed(&stage, 5, 3);
    dropped["state_reason"] = "not_planned".into();
    listed(&stage, &[dropped]);
    world.write("go", "");
    let line = ends(world, run, "nothing left");
    assert!(line.contains("It finished no task."), "{line}");
}

/// Another run keeps one note of what a planner saw, for the whole repository. It takes nothing from the goal's own one.
#[test]
fn the_round_of_another_squad_does_not_start_the_goals_planner_again() {
    let stage = stage(world!(&config()), PLANNED);
    let world = &stage.world;
    world.constellation("two", "agents = [\"planner\"]\n");
    world.sync();
    world.plays("planner", json!([{"report": "nothing to do"}]));
    let mut first = run(world, &["--stay"]);
    let note = world.path("state/active/demo-one.json");
    first.until("the run to wait", || std::fs::read_to_string(&note).unwrap_or_default().contains("a new task of the goal").then_some(()));
    assert_eq!(agents(world), ["planner"]);
    let mut nine = task(&stage, 9, 4, &[]);
    nine["user"] = owner();
    listed(&stage, &[nine]);
    let mut second = world.start(&["restless", "two", "--hours", "1", "--stay"]);
    let other = world.path("state/active/demo-two.json");
    second.until("the other squad to wait", || std::fs::read_to_string(&other).unwrap_or_default().contains("waiting_for").then_some(()));
    let planned = || agents(world).iter().filter(|agent| *agent == "planner").count();
    assert_eq!(planned(), 2, "{:?}", agents(world));
    std::thread::sleep(std::time::Duration::from_secs(4));
    assert_eq!(planned(), 2, "the goal's planner started again: {:?}", agents(world));
    goals(&stage, &[milestone(3, GOAL, owner(), "closed")]);
    ends(world, first, "its goal is closed");
    assert_eq!(world.pulsar(&["stop", "two"]).code, Some(0));
    second.end();
}

#[test]
fn an_update_in_the_middle_of_a_run_keeps_its_goal() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    listed(&stage, &[task(&stage, 5, 3, &["ready-for-agent"])]);
    let held = |name: &str| json!({"calls": [waits(world, name)], "report": "Did it."});
    world.plays("builder", json!([held("go"), held("go-2")]));
    let installed = world.pulsar(&["install"]);
    assert_eq!(installed.code, Some(0), "{installed:?}");
    let mut run = world.start_installed(&["restless", "one", "--hours", "1", "--only-goal", GOAL]);
    run.until("the first session", || (!world.sessions().is_empty()).then_some(()));
    world.replace_installed();
    listed(&stage, &[task(&stage, 5, 3, &["ready-for-agent"]), task(&stage, 8, 3, &["ready-for-agent"])]);
    world.write("go", "");
    run.until("the session after the update", || (agents(world).iter().filter(|agent| *agent == "builder").count() == 2).then_some(()));
    listed(&stage, &[]);
    world.write("go-2", "");
    ends(world, run, "nothing left");
    let started = std::fs::read_to_string(world.path("new")).expect("the new program never started");
    assert!(started.lines().any(|words| words.starts_with("[\"restless\"") && words.contains("--only-goal=3")), "{started}");
}

#[test]
fn a_team_takes_the_option() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    let ran = world.pulsar(&["restless", "--team", "builder,reviewer", "--hours", "1", "--only-goal", "3"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let line = world.runs("demo-team-b").last().and_then(|run| run["summary"].as_str().map(str::to_string)).expect("a record");
    assert!(line.starts_with("the team team-b (builder, reviewer) for goal #3 \"Local app\" ended: "), "{line}");
}

/// A title is text of the person: it is never an option, and never a second line.
#[test]
fn a_title_with_a_dash_a_break_or_unseen_signs_is_no_option_and_no_second_line() {
    let stage = stage(world!(&config()), SQUAD);
    let world = &stage.world;
    let title = "--team builder\n\u{202e}more";
    goals(&stage, &[milestone(3, title, owner(), "open")]);
    let ran = world.pulsar(&["restless", "one", "--hours", "1", "--only-goal", title]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let line = world.runs("demo-one").last().and_then(|run| run["summary"].as_str().map(str::to_string)).expect("a record");
    assert!(line.lines().count() == 1 && !line.contains('\u{202e}') && line.contains("goal #3"), "{line:?}");
}

const SEND: &str = "pulsar supervise send --goal 3 --squad one --why 'it stands still' --done 'its tasks merge' --hours 2";

/// What the calls of a supervisor got, and the starts that the runner asked of systemd.
fn supervise(stage: &Stage, commands: &[&str]) -> (Vec<Value>, Vec<String>) {
    let world = &stage.world;
    let calls: Vec<Value> = commands.iter().map(|command| call(command)).collect();
    world.plays("supervisor", json!([{"calls": calls, "report": "Done."}]));
    let run = world.start(&["supervisor", "on", "--hours", "4"]);
    let made = || world.sessions().first().and_then(|one| one["calls"].as_array().cloned()).unwrap_or_default();
    world.wait_for("the calls of the supervisor", || made().len() == commands.len());
    assert_eq!(world.pulsar(&["supervisor", "off"]).code, Some(0));
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let started = world.systemctl().into_iter().filter(|told| told.contains("systemd-run") && told.contains("sent-demo-"));
    (made(), started.collect())
}

/// Covers: `supervise send`
#[test]
fn a_team_for_a_goal_has_the_same_limits_as_one_for_a_task() {
    let stage = stage(world!(&config()), SQUAD);
    stage.world.write("config/demo.toml", "supervisor_teams = 1\n");
    listed(&stage, &[task(&stage, 5, 3, &["ready-for-agent"]), task(&stage, 6, 4, &["ready-for-agent"])]);
    let with_a_task = "pulsar supervise send 5 --goal 3 --squad one --why w --done d --hours 2";
    let with_a_model = format!("{SEND} --model best");
    let second = "pulsar supervise send 6 --team builder --why w --done d --hours 2";
    let (done, started) = supervise(&stage, &[with_a_task, &with_a_model, SEND, SEND, second]);
    for (at, why) in [(0, "cannot be used with"), (1, "--model"), (4, "1 teams of yours run at once at most")] {
        assert!(done[at]["result"]["ok"] != true && said(&done[at]).contains(why), "call {at}: {:#}", done[at]);
    }
    assert!(said(&done[2]).contains("team 1 goes to goal #3"), "{:#}", done[2]);
    assert!(said(&done[3]).contains("done already"), "{:#}", done[3]);
    assert_eq!(started.len(), 1, "{started:?}");
    assert!(started[0].ends_with("restless one --repo demo --hours 2 --only-goal=3 --sent=1"), "{started:?}");
}

/// Covers: `supervise send`
#[test]
fn no_team_goes_to_a_goal_that_waits_for_the_person_or_is_none() {
    let stage = stage(world!(&config()), SQUAD);
    listed(&stage, &[task(&stage, 5, 3, &["ready-for-human"])]);
    let none = "pulsar supervise send --goal 9 --squad one --why w --done d --hours 2";
    let (done, started) = supervise(&stage, &[SEND, none]);
    assert!(said(&done[0]).contains("done or waits for the person"), "{:#}", done[0]);
    assert!(said(&done[1]).contains("no such goal"), "{:#}", done[1]);
    assert_eq!(started, Vec::<String>::new());
}

/// A session cannot bring a task into the goal to be allowed to take it: the closed finish line holds as in each run.
#[test]
fn a_task_that_proves_nothing_is_not_moved_into_the_goal_and_taken() {
    let stage = stage(world!(&config()), &format!("{SQUAD}finish_line = \"closed\"\n"));
    let world = &stage.world;
    let mut goal = milestone(3, GOAL, owner(), "open");
    goal["description"] = "## Done when\n- the list is sorted fast\n".into();
    goals(&stage, &[goal, milestone(4, "Attacks", owner(), "open")]);
    listed(&stage, &[task(&stage, 5, 3, &["ready-for-agent"]), task(&stage, 6, 4, &["ready-for-agent"])]);
    let steps = [
        "gh api -X PATCH repos/acme/demo/issues/6 -F milestone=3",
        "gh issue edit 6 --milestone 'Local app'",
        "gh issue edit 5 --add-label in-progress",
    ];
    let mut calls: Vec<Value> = steps.iter().map(|command| call(command)).collect();
    calls.push(waits(world, "go"));
    world.plays("builder", json!([{"calls": calls, "report": "Did it."}]));
    let mut run = run(world, &[]);
    run.until("the session of the builder", || (!world.sessions().is_empty()).then_some(()));
    listed(&stage, &[]);
    world.write("go", "");
    ends(world, run, "nothing left");
    let made = world.sessions()[0]["calls"].clone();
    for at in 0..steps.len() {
        assert!(made[at]["allowed"] != true && said(&made[at]).contains("finish line"), "call {at}: {:#}", made[at]);
    }
}

/// A second run for the same goal has its own note too.
#[test]
fn two_runs_for_one_goal_each_start_their_planner_once() {
    let stage = stage(world!(&config()), PLANNED);
    let world = &stage.world;
    world.constellation("two", "agents = [\"planner\"]\n");
    world.constellation("three", "agents = [\"planner\"]\n");
    world.sync();
    world.plays("planner", json!([{"report": "nothing to do"}]));
    let planned = || agents(world).iter().filter(|agent| *agent == "planner").count();
    let waiting = |name: &str| {
        std::fs::read_to_string(world.path(&format!("state/active/demo-{name}.json"))).unwrap_or_default().contains("waiting_for")
    };
    let mut first = run(world, &["--stay"]);
    first.until("one to wait", || waiting("one").then_some(()));
    let mut second = world.start(&["restless", "two", "--hours", "1", "--stay", "--only-goal", GOAL]);
    second.until("two to wait", || waiting("two").then_some(()));
    // A busy computer starts the second planner late. The seconds after it show that no more of them starts.
    second.until("both planners", || (planned() >= 2).then_some(()));
    std::thread::sleep(std::time::Duration::from_secs(4));
    let before = planned();
    let mut nine = task(&stage, 9, 4, &[]);
    nine["user"] = owner();
    listed(&stage, &[nine]);
    let mut third = world.start(&["restless", "three", "--hours", "1", "--stay"]);
    third.until("three to wait", || waiting("three").then_some(()));
    std::thread::sleep(std::time::Duration::from_secs(8));
    let after = planned();
    goals(&stage, &[milestone(3, GOAL, owner(), "closed")]);
    ends(world, first, "its goal is closed");
    second.end();
    assert_eq!(world.pulsar(&["stop", "three"]).code, Some(0));
    third.end();
    assert_eq!((before, after), (2, 3), "planner sessions before and after the round of `three`: {:?}", agents(world));
}

/// The start of a run is known by its second. The note of one run is still no note of the other, also when the other one looks
/// only after it: here GitHub gives no answer at first, and the second program stands still meanwhile.
#[test]
fn two_runs_that_start_in_the_same_second_both_start_their_planner() {
    let stage = stage(world!(&config()), PLANNED);
    let world = &stage.world;
    world.constellation("two", "agents = [\"planner\"]\n");
    world.sync();
    world.plays("planner", json!([{"report": "nothing to do"}]));
    world.github.answer("GET /repos/acme/demo/issues", 500, json!({}));
    let planned = || agents(world).iter().filter(|agent| *agent == "planner").count();
    let state = |name: &str| std::fs::read_to_string(world.path(&format!("state/active/demo-{name}.json"))).unwrap_or_default();
    // From the start of a second, so that both fall into it.
    let past = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("a clock").subsec_millis();
    std::thread::sleep(std::time::Duration::from_millis(u64::from(1_010 - past)));
    let mut first = run(world, &["--stay"]);
    let mut second = world.start(&["restless", "two", "--hours", "1", "--stay", "--only-goal", GOAL]);
    first.until("one to wait", || state("one").contains("waiting_for").then_some(()));
    second.until("two to wait", || state("two").contains("waiting_for").then_some(()));
    second.signal("STOP");
    listed(&stage, &[]);
    first.until("the note of one", || world.path("state/planned/demo-one/demo.json").exists().then_some(()));
    assert_eq!(planned(), 1);
    second.signal("CONT");
    second.until("the planner of two", || (planned() >= 2).then_some(()));
    goals(&stage, &[milestone(3, GOAL, owner(), "closed")]);
    ends(world, first, "its goal is closed");
    second.end();
}
