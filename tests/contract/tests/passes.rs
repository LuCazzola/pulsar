//! The order of a run: its agents, its rounds, its lines, a restless run, and the ways to end one.
use contract::github::{bot, owner};
use contract::stage::{Pull, TARGET, config, does};
use contract::{Stage, World, json_file, world};
use serde_json::{Value, json};

/// Agents that may write code, in a repository whose timers are there.
fn team(agents: &[&str], constellations: &[(&str, &str)]) -> World {
    let world = world!();
    for name in agents {
        world.agent(name, "code");
    }
    for (name, table) in constellations {
        world.constellation(name, table);
    }
    world.sync();
    world
}

fn did() -> Value {
    json!({"report": "Did it."})
}

fn idle() -> Value {
    json!({"report": "nothing to do"})
}

/// A session that lasts until the case writes the file `go`.
fn held(world: &World, report: &str) -> Value {
    let command = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go").display());
    json!({"report": report, "calls": [{"tool": "Bash", "input": {"command": command}}]})
}

#[test]
fn agents_run_in_their_order_and_a_loop_goes_on_while_there_is_work() {
    let table = |rounds: u32| format!("agents = [\"zoe\", \"max\", \"ann\"]\nloop = [\"max\", \"ann\"]\nmax_rounds = {rounds}\n");
    let world = team(&["zoe", "max", "ann"], &[("long", &table(4)), ("short", &table(2))]);
    world.plays("zoe", json!([did()]));
    world.plays("ann", json!([idle()]));
    // In the first run `max` finds work twice, so the third round is the last. In the second it always finds some.
    world.plays("max", json!([did(), did(), idle(), did()]));
    let ran = world.pulsar(&["run", "demo-long"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(world.worked(), ["zoe", "max", "ann", "max", "ann", "max", "ann"], "{ran:?}");
    let ran = world.pulsar(&["run", "demo-short"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(world.worked()[7..], ["zoe", "max", "ann", "max", "ann"], "{ran:?}");
}

#[test]
fn only_a_line_with_a_ready_task_runs() {
    let lines = "first = [\"zoe\"]\n[branches.build]\nagents = [\"max\"]\n[branches.research]\nmark = \"explore\"\nagents = [\"ann\"]\n";
    let world = team(&["zoe", "max", "ann"], &[("squad", lines)]);
    for name in ["zoe", "max", "ann"] {
        world.plays(name, json!([idle()]));
    }
    let task = |labels: &[&str], login: &str, id: u32| {
        let labels: Vec<Value> = labels.iter().map(|name| json!({"name": name})).collect();
        json!({"number": 5, "title": "A task", "state": "open", "body": "", "labels": labels, "assignees": [], "assignee": null,
               "user": {"login": login, "id": id, "type": "User"}, "html_url": "https://github.com/acme/demo/issues/5", "node_id": "I_5"})
    };
    let mut before = 0;
    for (tasks, wanted) in [
        (json!([]), &["zoe"][..]),
        (json!([task(&["ready-for-agent"], "acme", 1)]), &["zoe", "max"]),
        (json!([task(&["ready-for-agent", "explore"], "acme", 1)]), &["zoe", "ann"]),
        (json!([task(&["blocked"], "acme", 1)]), &["zoe"]),
        (json!([task(&["ready-for-agent"], "mallory", 66)]), &["zoe"]),
    ] {
        world.github.answer("GET /repos/acme/demo/issues", 200, tasks.clone());
        let ran = world.pulsar(&["run", "demo-squad"]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
        assert_eq!(world.worked()[before..], *wanted, "with {tasks}: {ran:?}");
        before += wanted.len();
    }
}

/// What starts the line without a label besides a free task, and a task that is not free.
#[test]
fn a_line_leaves_the_task_of_another_computer_and_takes_a_pull_request_that_waits() {
    let lines = "first = [\"zoe\"]\n[branches.build]\nagents = [\"max\"]\n[branches.research]\nmark = \"explore\"\nagents = [\"ann\"]\n";
    let world = team(&["zoe", "max", "ann"], &[("squad", lines)]);
    for name in ["zoe", "max", "ann"] {
        world.plays(name, json!([idle()]));
    }
    let runs = |wanted: &[&str], why: &str| {
        let before = world.sessions().len();
        let ran = world.pulsar(&["run", "demo-squad"]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
        assert_eq!(world.worked()[before..], *wanted, "{why}: {ran:?}");
    };
    let task = json!([{"number": 5, "title": "A task", "state": "open", "body": "", "labels": [{"name": "in-progress"}], "assignees": [],
                       "user": {"login": "acme", "id": 1, "type": "User"}, "node_id": "I_5"}]);
    world.github.answer("GET /repos/acme/demo/issues", 200, task);
    let hub = world.path("demo.git").display().to_string();
    world.lock_elsewhere("issue-5");
    runs(&["zoe"], "another computer works on the task");
    world.write("state/page/computer.json", &json!({"id": "0123456789abcdef", "name": "attic"}).to_string());
    runs(&["zoe", "max"], "an agent of this computer has the task, and goes on with it");
    world.git(&["-C", &hub, "update-ref", "-d", "refs/pulsar/locks/issue-5"], "");
    runs(&["zoe", "max"], "nobody works on the task");

    world.github.answer("GET /repos/acme/demo/issues", 200, json!([]));
    let sha = "a".repeat(40);
    let pull = |login: &str, id: u32| {
        json!([{"number": 31, "title": "A change", "state": "open", "body": "", "user": {"login": login, "id": id, "type": "Bot"},
                "head": {"ref": "agents/pulsar/max/issue-5", "sha": sha, "repo": {"id": 10, "full_name": "acme/demo"}},
                "base": {"ref": "agents/pulsar/main", "repo": {"id": 10, "full_name": "acme/demo"}}, "labels": [], "node_id": "PR_1"}])
    };
    world.github.answer("GET /repos/acme/demo/pulls", 200, pull("mallory[bot]", 66));
    runs(&["zoe"], "a stranger's pull request");
    world.github.answer("GET /repos/acme/demo/pulls", 200, pull("pulsar-acme-demo[bot]", 4242));
    runs(&["zoe", "max"], "nobody reviewed the pull request");
    let approved = json!([{"state": "success", "context": "pulsar/review", "creator": contract::github::bot()}]);
    world.github.answer(&format!("GET /repos/acme/demo/commits/{sha}/statuses"), 200, approved);
    runs(&["zoe"], "the reviewer approved it");
    let failed = json!({"total_count": 1, "check_runs": [{"status": "completed", "conclusion": "failure"}]});
    world.github.answer(&format!("GET /repos/acme/demo/commits/{sha}/check-runs"), 200, failed);
    runs(&["zoe", "max"], "a check of it failed");
    world.github.answer("GET /repos/acme/demo/issues", 500, json!({}));
    runs(&["zoe", "max", "ann"], "without an answer of GitHub each line looks for itself");
}

#[test]
fn a_restless_run_waits_after_a_failed_session_and_ends_when_all_are_idle() {
    let mut world = team(&["zoe"], &[("squad", "agents = [\"zoe\"]\n")]);
    world.set("PULSAR_BACKOFF", "2");
    world.plays("zoe", json!([{"error": true}, did(), idle(), did()]));
    let ran = world.pulsar(&["restless", "squad", "--hours", "1"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let at: Vec<f64> = world.sessions().iter().map(|session| session["at"].as_f64().expect("its time")).collect();
    assert_eq!(at.len(), 3, "it goes on after a failure and after work, and ends with nothing to do: {ran:?}");
    assert!(at[1] - at[0] >= 2.0, "it did not wait after the failure: {at:?}");
    let outcomes: Vec<Value> = world.runs("demo-squad").iter().map(|run| run["outcome"].clone()).collect();
    assert_eq!(outcomes, ["error", "success", "success"]);
}

#[test]
fn a_stop_ends_a_restless_run_and_its_undo_lets_it_go_on() {
    let world = team(&["zoe", "max"], &[("squad", "agents = [\"zoe\", \"max\"]\n")]);
    world.plays("zoe", json!([held(&world, "Did it."), held(&world, "nothing to do")]));
    world.plays("max", json!([idle()]));
    assert_ne!(world.pulsar(&["stop", "squad"]).code, Some(0), "nothing runs, so there is nothing to stop");

    let run = world.start(&["restless", "squad", "--hours", "1"]);
    world.wait_for("the first session", || world.sessions().len() == 1);
    let stopped = world.pulsar(&["stop", "squad"]);
    assert_eq!(stopped.code, Some(0), "{stopped:?}");
    world.write("go", "");
    let ran = run.end();
    assert_eq!((ran.code, world.worked()), (Some(0), vec!["zoe".to_string()]), "the present session was not the last: {ran:?}");
    assert_eq!(world.runs("demo-zoe")[0]["outcome"], "success", "the present session came to its own end");

    std::fs::remove_file(world.path("go")).expect("it was there");
    let run = world.start(&["restless", "squad", "--hours", "1"]);
    world.wait_for("the second session", || world.sessions().len() == 2);
    assert_eq!(world.pulsar(&["stop", "squad"]).code, Some(0));
    let undone = world.pulsar(&["stop", "squad", "--undo"]);
    assert_eq!(undone.code, Some(0), "{undone:?}");
    world.write("go", "");
    let ran = run.end();
    assert_eq!((ran.code, world.worked().len()), (Some(0), 3), "the run did not go on after the undo: {ran:?}");
}

/// The ways to end that no pass records: a stop between two runs of a row, and a fault of a run or of a restless run itself.
#[test]
fn a_run_that_ends_between_its_sessions_leaves_a_record_with_its_reason() {
    let world = team(&["zoe"], &[("squad", "agents = [\"zoe\"]\nruns = 2\n")]);
    world.plays("zoe", json!([held(&world, "Did it.")]));
    let records = || world.runs("demo-squad");

    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the first session", || world.sessions().len() == 1);
    assert_eq!(world.pulsar(&["stop", "squad", "--round"]).code, Some(0));
    world.write("go", "");
    let ran = run.end();
    assert_eq!((ran.code, world.worked().len()), (Some(0), 1), "{ran:?}");
    assert!(records().iter().any(|record| record["summary"] == "stopped by the person after run 1 of 2"), "{ran:?}");

    // A wish that says no end is a fault of the look for it, after the session.
    let starts: [&[&str]; 2] = [&["run", "demo-squad"], &["restless", "squad", "--hours", "1"]];
    for (before, start) in starts.into_iter().enumerate() {
        std::fs::remove_file(world.path("go")).expect("it was there");
        let run = world.start(start);
        world.wait_for("the next session", || world.sessions().len() == before + 2);
        world.write("state/stop/demo-squad.json", r#"{"after": "never"}"#);
        world.write("go", "");
        let ran = run.end();
        assert_ne!(ran.code, Some(0), "{start:?}: {ran:?}");
        let failed = |record: &&Value| record["outcome"] == "error";
        let why: Vec<Value> = records().iter().filter(failed).map(|record| record["summary"].clone()).collect();
        assert_eq!(why.len(), before + 1, "{start:?}: {ran:?}");
        assert!(why.iter().all(|why| why.as_str().is_some_and(|why| why.contains("is damaged"))), "{why:?}");
    }
}

#[test]
fn a_run_of_what_the_person_removed_ends_and_says_why() {
    let world = team(&["zoe"], &[("squad", "agents = [\"zoe\"]\n"), ("night", "agents = [\"zoe\"]\n")]);
    world.plays("zoe", json!([held(&world, "Did it.")]));
    let remove = |file: &str| std::fs::remove_file(world.path(&format!("config/demo/{file}"))).expect("it was there");

    let run = world.start(&["restless", "squad", "--hours", "1"]);
    world.wait_for("the first session", || world.sessions().len() == 1);
    remove("constellations/squad.toml");
    world.write("go", "");
    let ran = run.end();
    assert_eq!((ran.code, world.sessions().len()), (Some(0), 1), "{ran:?}");
    let why = "the restless run ended: the constellation is gone from the default branch";
    assert!(world.runs("demo-squad").iter().any(|record| record["summary"] == why), "{ran:?}");

    remove("constellations/night.toml");
    let ran = world.pulsar(&["run", "demo-night"]);
    assert!(ran.code == Some(0) && ran.out.contains("removed, its file is gone from the default branch"), "{ran:?}");
}

/// An update of pulsar during a run of many hours.
#[test]
fn a_restless_run_goes_on_as_the_program_that_replaced_it() {
    let world = team(&["zoe"], &[("squad", "agents = [\"zoe\"]\n")]);
    world.plays("zoe", json!([held(&world, "Did it."), did(), idle()]));
    let installed = world.pulsar(&["install"]);
    assert_eq!(installed.code, Some(0), "{installed:?}");
    let run = world.start_installed(&["restless", "squad", "--hours", "1", "--goal", "-- a fast start", "--prefer", "Export"]);
    world.wait_for("the first session", || world.sessions().len() == 1);
    let until = json_file(&world.path("state/active/demo-squad.json"))["until"].clone();
    world.replace_installed();
    world.write("go", "");
    let ran = run.end();
    assert_eq!((ran.code, world.sessions().len()), (Some(0), 3), "{ran:?}");
    let started = std::fs::read_to_string(world.path("new")).expect("the new program never started");
    // The hooks of a session start it too.
    assert_eq!(started.lines().filter(|words| words.starts_with("[\"restless\"")).count(), 1, "{started}");
    let runs: Vec<Value> = world.runs("demo-squad").iter().map(|run| run["run"].clone()).collect();
    let same = |number: u32| json!({"mode": "restless", "run": number, "until": until, "goal": "-- a fast start"});
    assert_eq!(runs, [same(1), same(2), same(3)], "it lost its deadline, its goal or its count");
    for session in world.sessions() {
        let prompt = session["prompt"].as_str().expect("a prompt");
        assert!(prompt.contains("-- a fast start") && prompt.contains("Export"), "{prompt}");
    }
}

/// An agent `zoe` in the constellation `squad` with these further lines, where one run may cost $1. Each session costs $0.40,
/// and takes more than a second: so no two passes share the second of a session.
fn costly(more: &str) -> World {
    let world = world!(&format!("{}[budget]\nrun_usd = 1\n", contract::world::CONFIG));
    world.agent("zoe", "code");
    world.constellation("squad", &format!("agents = [\"zoe\"]\n{more}"));
    world.sync();
    let session = json!({"report": "Did it.", "cost": 0.4, "sleep": 1.1});
    // Without a limit that holds, the run would end at the last one.
    world.plays("zoe", json!([session, session, session, session, session, idle()]));
    world
}

const SPENT: &str = "budget: this run reached its budget ($1.20 of $1)";

fn summaries_of(world: &World) -> String {
    let runs = world.runs("demo-squad");
    runs.iter().filter_map(|run| run["summary"].as_str()).collect::<Vec<_>>().join("\n")
}

/// `[budget] run_usd` counts a run from its start, over all its passes. The next run starts at 0.
/// Covers: `restless`
#[test]
fn the_budget_of_a_run_holds_over_all_its_passes() {
    let world = costly("");
    for run in [1, 2] {
        let ran = world.pulsar(&["restless", "squad", "--hours", "1"]);
        assert_eq!((ran.code, world.sessions().len()), (Some(0), 3 * run), "run {run}: {ran:?}");
        assert!(summaries_of(&world).contains(SPENT), "{}", summaries_of(&world));
        world.plays("zoe", json!([{"report": "Did it.", "cost": 0.4, "sleep": 1.1}]));
    }
}

/// The runs that follow one another at a timer's start are one run.
/// Covers: `run`
#[test]
fn the_budget_of_a_timers_start_holds_over_all_its_runs() {
    let world = costly("runs = 6\n");
    let ran = world.pulsar(&["run", "demo-squad"]);
    assert_eq!(world.sessions().len(), 3, "{ran:?}");
    assert!(summaries_of(&world).contains(SPENT), "{}", summaries_of(&world));
}

/// An update of pulsar in the middle of a run gives it no new budget.
/// Covers: `restless`
#[test]
fn the_budget_of_a_run_holds_after_an_update_of_the_program() {
    let world = costly("");
    let session = json!({"report": "Did it.", "cost": 0.4, "sleep": 1.1});
    let mut first = held(&world, "Did it.");
    first["cost"] = 0.4.into();
    world.plays("zoe", json!([first, session, session, session, idle()]));
    let installed = world.pulsar(&["install"]);
    assert_eq!(installed.code, Some(0), "{installed:?}");
    let run = world.start_installed(&["restless", "squad", "--hours", "1"]);
    world.wait_for("the first session", || world.sessions().len() == 1);
    world.replace_installed();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    world.write("go", "");
    let ran = run.end();
    assert!(world.path("new").exists(), "the new program never started: {ran:?}");
    assert_eq!(world.sessions().len(), 3, "{ran:?}");
    assert!(summaries_of(&world).contains(SPENT), "{}", summaries_of(&world));
}

/// The planner puts a task on a line with its label, so the label is there before the planner works.
#[test]
fn a_planner_finds_the_labels_of_the_lines() {
    let world = world!();
    world.agent("ann", "plan");
    world.agent("max", "code");
    let line = |name: &str, mark: &str| format!("[branches.{name}]\nmark = \"{mark}\"\nagents = [\"max\"]\n");
    let table = format!("first = [\"ann\"]\n[branches.build]\nagents = [\"max\"]\n{}{}", line("ask", "explore"), line("fix", "repair"));
    world.constellation("squad", &table);
    world.sync();
    world.plays("ann", json!([idle()]));
    world.github.keep();
    world.github.kept(|kept| kept.lists.insert("labels".into(), vec![json!({"name": "explore"})]));
    let ran = world.pulsar(&["run", "demo-squad"]);
    assert_eq!((ran.code, world.worked()), (Some(0), vec!["ann".to_string()]), "{ran:?}");
    let labels = world.github.kept(|kept| kept.lists["labels"].clone());
    let names: Vec<&str> = labels.iter().filter_map(|label| label["name"].as_str()).collect();
    assert_eq!(names, ["explore", "repair"]);
    let sessions = world.sessions();
    let prompt = sessions[0]["prompt"].as_str().expect("a prompt");
    assert!(prompt.contains("You choose the line of each task") && prompt.contains("`repair`"), "{prompt}");
}

#[test]
fn a_constellation_that_runs_is_not_started_twice() {
    let world = team(&["zoe"], &[("squad", "agents = [\"zoe\"]\n")]);
    world.plays("zoe", json!([held(&world, "Did it.")]));
    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the session", || world.sessions().len() == 1);
    let second = world.pulsar(&["run", "demo-squad"]);
    assert_eq!((second.code, world.sessions().len()), (Some(0), 1), "a timer that comes during a run is no fault: {second:?}");
    world.write("go", "");
    let ran = run.end();
    assert_eq!((ran.code, world.sessions().len(), world.runs("demo-squad").len()), (Some(0), 1, 1), "{ran:?}");
}

/// The person asks for one review: it comes also in their own pause. A fork's code never runs here.
#[test]
fn review_starts_the_reviewer_on_one_pull_request_and_on_no_fork() {
    let world = world!();
    world.agent("critic", "review");
    world.constellation("squad", "agents = [\"critic\"]\n");
    let pull = |number: u32, from: u32| {
        json!({"number": number, "title": "A change", "state": "open", "body": "", "user": {"login": "acme", "id": 1, "type": "User"},
               "head": {"ref": "mine", "sha": "a".repeat(40), "repo": {"id": from, "full_name": "acme/demo"}},
               "base": {"ref": "main", "repo": {"id": 10, "full_name": "acme/demo"}}, "labels": [], "node_id": "PR_1"})
    };
    world.github.answer("GET /repos/acme/demo/pulls/31", 200, pull(31, 10));
    world.github.answer("GET /repos/acme/demo/pulls/32", 200, pull(32, 11));
    world.sync();
    assert_eq!(world.pulsar(&["pause", "demo"]).code, Some(0));
    // Pulsar itself stopped the repository.
    std::fs::rename(world.path("state/paused/demo"), world.path("their-pause")).expect("the pause of the person");
    world.write("state/paused/demo", "a guarantee is broken\n");
    let refused = world.pulsar(&["review", "31"]);
    assert!(refused.code != Some(0) && world.sessions().is_empty(), "{refused:?}");
    std::fs::rename(world.path("their-pause"), world.path("state/paused/demo")).expect("the pause of the person");
    let refused = world.pulsar(&["review", "32"]);
    assert!(refused.code != Some(0) && world.sessions().is_empty(), "{refused:?}");
    let ran = world.pulsar(&["review", "31"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let sessions = world.sessions();
    let [session] = &sessions[..] else { panic!("one session: {ran:?}") };
    assert_eq!(session["env"]["PULSAR_CAN"], "review");
    assert!(session["prompt"].as_str().is_some_and(|prompt| prompt.contains("#31")), "{}", session["prompt"]);
}

/// The run ends in 15 minutes, and the agent may work for 120.
#[test]
fn a_session_ends_with_the_time_of_its_run() {
    let world = team(&["zoe"], &[("squad", "agents = [\"zoe\"]\n")]);
    world.write("config/demo/agents/zoe.md", "---\nname: zoe\ncan: code\nmodel: opus\nmax_minutes: 120\n---\nDo the work.\n");
    world.plays("zoe", json!([idle()]));
    let in_minutes = |minutes: u32| {
        let said = world.command("date".as_ref()).args(["-d", &format!("+{minutes} minutes"), "+%H:%M"]).output().expect("date starts");
        String::from_utf8_lossy(&said.stdout).trim().to_string()
    };
    let stopped_at = |args: &[&str], minutes: u32| {
        let before = in_minutes(minutes);
        let ran = world.pulsar(args);
        assert_eq!(ran.code, Some(0), "{ran:?}");
        let prompt = world.sessions().pop().expect("a session")["prompt"].as_str().expect("a prompt").to_string();
        let told = [before, in_minutes(minutes)].iter().any(|at| prompt.contains(&format!("This session is stopped at {at}")));
        assert!(told, "{minutes} minutes: {prompt}");
    };
    stopped_at(&["run", "demo-squad"], 120);
    stopped_at(&["restless", "squad", "--hours", "0.25"], 15);
}

/// A session can change a milestone, and GitHub does not say who did. So the person hears of each change that is not their own.
#[test]
fn a_milestone_that_changed_during_a_session_is_told_and_one_of_the_app_is_closed() {
    let world = team(&["zoe"], &[("squad", "agents = [\"zoe\"]\n")]);
    world.plays("zoe", json!([held(&world, "Did it.")]));
    world.github.keep();
    let goal = |number: u32, title: &str, creator: Value| {
        json!({"id": 100 + number, "number": number, "title": title, "description": format!("The text of {title}."), "due_on": null,
               "state": "open", "open_issues": 0, "html_url": "https://github.com/acme/demo/milestone/1", "creator": creator})
    };
    let person = contract::github::owner;
    let goals = [(1, "Export"), (2, "Import"), (3, "Search"), (4, "Print")].map(|(number, title)| goal(number, title, person()));
    world.github.kept(|kept| kept.lists.insert("milestones".into(), goals.to_vec()));
    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the session", || world.sessions().len() == 1);
    let words = "# Search\nShort: Search the list\nPlain: A user can search the list.\n\nA user can search.\n\n## Done when\n- it finds a word\n\n\
                 ## In scope\n- words\n";
    world.write("search.md", words);
    let owner = world.pulsar(&["milestone", "edit", "3", &world.path("search.md").display().to_string()]);
    assert_eq!(owner.code, Some(0), "{owner:?}");
    world.github.kept(|kept| {
        let all = kept.lists.get_mut("milestones").expect("the milestones");
        all[0]["description"] = json!("Other words.");
        all[1]["state"] = json!("closed");
        all.push(goal(5, "Fly", contract::github::bot()));
        all.push(goal(6, "Walk", person()));
    });
    world.write("go", "");
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");

    let record = world.runs("demo-zoe").pop().expect("a record");
    let told: Vec<&str> = record["watch"].as_array().expect("what changed").iter().filter_map(Value::as_str).collect();
    let [export, import, fly] = told[..] else { panic!("three changes: {told:#?}") };
    assert!(export.contains("\"Export\" changed") && import.contains("\"Import\" was closed") && fly.contains("\"Fly\""), "{told:#?}");
    let kept = export.split(" It is in ").nth(1).expect("where the old text is");
    assert_eq!(std::fs::read_to_string(kept).expect("the old text"), "# Export\n\nDue: none\n\nThe text of Export.\n");
    let states = world.github.kept(|kept| kept.lists["milestones"].iter().map(|one| one["state"].clone()).collect::<Vec<_>>());
    assert_eq!(states, ["open", "closed", "open", "open", "closed", "open"], "only the one of the app is closed");
    let trouble = json_file(&world.path("state/page/demo/trouble.json"));
    assert!(trouble["milestone-1"]["text"].as_str().is_some_and(|text| text.contains("Export")), "{trouble}");
    let squad = world.runs("demo-squad").pop().expect("a record");
    assert!(squad["summary"].as_str().is_some_and(|text| text.contains("watch: The milestone \"Export\"")), "{squad}");
}

/// The file that keeps the old text of a milestone is one that `pulsar milestone edit` takes.
#[test]
fn the_old_text_of_a_changed_milestone_is_put_back_with_one_command() {
    let world = team(&["zoe"], &[("squad", "agents = [\"zoe\"]\n")]);
    world.plays("zoe", json!([held(&world, "Did it.")]));
    world.github.keep();
    let goal = json!({"id": 101, "number": 1, "title": "Export", "description": "x", "due_on": null, "state": "open",
                      "open_issues": 0, "html_url": "x", "creator": contract::github::owner()});
    world.github.kept(|kept| kept.lists.insert("milestones".into(), vec![goal]));
    let words = "# Export\nShort: Export the list\nPlain: A user can save the list.\n\nA user can save it.\n\n## Done when\n\
                 - it writes a file\n\n## In scope\n- CSV\n";
    world.write("export.md", words);
    let made = world.pulsar(&["milestone", "edit", "1", &world.path("export.md").display().to_string()]);
    assert_eq!(made.code, Some(0), "{made:?}");
    let text = || world.github.kept(|kept| kept.lists["milestones"][0]["description"].clone());
    let before = text();

    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the session", || world.sessions().len() == 1);
    world.github.kept(|kept| kept.lists.get_mut("milestones").expect("the milestones")[0]["description"] = json!("Other words."));
    world.write("go", "");
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");

    let record = world.runs("demo-zoe").pop().expect("a record");
    let kept = record["watch"][0].as_str().and_then(|told| told.split(" It is in ").nth(1)).expect("where the old text is");
    let back = world.pulsar(&["milestone", "edit", "1", kept]);
    assert_eq!(back.code, Some(0), "{back:?}");
    assert_eq!(text(), before);
}

/// No open issue is lost: before a planner looks, each one is in an open milestone.
#[test]
fn a_planner_finds_each_open_issue_in_an_open_milestone() {
    let world = world!();
    world.agent("ann", "plan");
    world.agent("max", "code");
    world.constellation("squad", "agents = [\"ann\", \"max\"]\n");
    world.sync();
    world.plays("ann", json!([held(&world, "nothing to do")]));
    world.plays("max", json!([idle()]));
    world.github.keep();
    let goal = |number: u32, state: &str| json!({"id": number, "number": number, "title": format!("Goal {number}"), "state": state, "open_issues": 1});
    let issue = |number: u32, goal: Value| json!({"number": number, "title": "A task", "state": "open", "labels": [], "node_id": "I", "milestone": goal});
    let issues = [issue(5, Value::Null), issue(6, json!({"number": 1})), issue(7, json!({"number": 2}))];
    world.github.kept(|kept| {
        kept.lists.insert("milestones".into(), vec![goal(1, "closed"), goal(2, "open")]);
        kept.lists.insert("issues".into(), issues.to_vec());
    });
    let places =
        || world.github.kept(|kept| kept.lists["issues"].iter().map(|one| one["milestone"]["number"].as_u64()).collect::<Vec<_>>());
    let run = world.start(&["run", "demo-ann"]);
    world.wait_for("the planner", || world.sessions().len() == 1);
    assert_eq!(places(), [Some(3), Some(3), Some(2)], "the planner started before the issues were in their place");
    let made = world.github.kept(|kept| kept.lists["milestones"][2]["title"].clone());
    assert_eq!(made, "Issueless");
    world.write("go", "");
    assert_eq!(run.end().code, Some(0));
    world.github.kept(|kept| kept.lists.get_mut("issues").expect("the issues").push(issue(8, Value::Null)));
    assert_eq!(world.pulsar(&["run", "demo-max"]).code, Some(0));
    assert_eq!(places()[3], None, "an agent that does not plan moves no issue");
    world.github.answer("GET /repos/acme/demo/milestones", 500, json!({}));
    let ran = world.pulsar(&["run", "demo-ann"]);
    assert_eq!((ran.code, world.sessions().len()), (Some(1), 2), "a planner started with no note of the milestones: {ran:?}");
}

/// What happens on GitHub while the only session of a run works, which `while_it_works` brings about.
pub(crate) fn during_a_run(stage: &Stage, while_it_works: impl FnOnce()) -> contract::Ran {
    let world = &stage.world;
    world.plays("gardener", json!([held(world, "nothing to do")]));
    let _ = std::fs::remove_file(world.path("go"));
    let before = world.sessions().len();
    let run = world.start(&["run", "demo-short"]);
    world.wait_for("the session", || world.sessions().len() > before);
    while_it_works();
    world.write("go", "");
    run.end()
}

/// A project whose builder has one approved pull request that GitHub could not merge then, and one that ended.
pub(crate) fn with_approved_work() -> (Stage, Pull, String) {
    let stage = Stage::new(world!(&config()));
    stage.world.constellation("short", "agents = [\"gardener\"]\n");
    stage.world.sync();
    stage.commit(TARGET, TARGET, "src/before.py", "x = 0\n");
    let good = stage.work(9);
    stage.pulls(&[&Pull { mergeable: false, ..good.clone() }]);
    let says = stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass.");
    stage.session("reviewer", vec![stage.reads(&good.sha), says, does("pulsar verdict 9 --approve --text .pulsar-run/say.md")]);
    assert!(stage.sent("PUT", "/pulls/9/merge").is_empty());

    let ended = "agents/pulsar/builder/issue-8".to_string();
    stage.commit(&ended, TARGET, "src/8.py", "x = 8\n");
    stage.pulls(&[&good]);
    let github = &stage.world.github;
    let pull = |number: u64, user: Value, state: &str, branch: &str, base: &str| {
        json!({"number": number, "node_id": format!("P_{number}"), "title": "x", "user": user, "state": state, "draft": false, "labels": [],
               "html_url": format!("https://github.com/acme/demo/pull/{number}"), "head": {"ref": branch, "sha": stage.tip(branch), "repo": {"id": 10}},
               "base": {"ref": base, "repo": {"id": 10}}})
    };
    let all = [pull(9, bot(), "open", &good.branch, TARGET), pull(8, bot(), "closed", &ended, TARGET)];
    github.answer("GET /repos/acme/demo/pulls", 200, json!(all));
    github.answer("POST /repos/acme/demo/pulls", 201, pull(20, owner(), "open", TARGET, "main"));
    (stage, good, ended)
}

/// No model takes part in it, so it also comes after a pass that found nothing to do.
#[test]
fn after_a_pass_approved_work_is_merged_and_waits_for_the_owner_but_not_in_a_pause() {
    let (stage, good, ended) = with_approved_work();
    let done = || (stage.sent("PUT", "/pulls/9/merge").len(), stage.sent("POST", "/pulls").len(), stage.tip(&ended).is_empty());
    let ran = during_a_run(&stage, || assert_eq!(stage.world.pulsar(&["pause", "demo"]).code, Some(0)));
    assert_eq!(done(), (0, 0, false), "in a pause: {ran:?}");

    assert_eq!(stage.world.pulsar(&["resume", "demo"]).code, Some(0));
    let main = stage.tip("main");
    let ran = during_a_run(&stage, || ());
    assert_eq!((ran.code, done()), (Some(0), (1, 1, true)), "{ran:?}");
    assert_eq!(stage.sent("PUT", "/pulls/9/merge")[0]["sha"], good.sha.as_str(), "the commit that the reviewer read");
    let sent = &stage.sent("POST", "/pulls")[0];
    assert_eq!((&sent["head"], &sent["base"]), (&json!(TARGET), &json!("main")));
    assert_eq!(stage.tip("main"), main, "only the owner changes the default branch");
}

/// No session follows that would look, so the run itself looks once more.
#[test]
fn a_run_looks_at_the_default_branch_after_its_last_session() {
    let (stage, _, ended) = with_approved_work();
    let main = stage.tip("main");
    let entry = |id: u32, who: Value| json!({"id": id, "activity_type": "push", "actor": who, "ref": "refs/heads/main", "before": main, "after": main, "timestamp": "2026-12-22T01:00:00Z"});
    let changed = |all: Value| stage.world.github.answer("GET /repos/acme/demo/activity", 200, all);
    changed(json!([entry(1, owner())]));
    let ran = during_a_run(&stage, || changed(json!([entry(2, bot()), entry(1, owner())])));
    assert_ne!(ran.code, Some(0), "the app changed the default branch: {ran:?}");
    assert_eq!(stage.world.runs("demo-short").last().map(|run| &run["outcome"]), Some(&json!("error")), "{ran:?}");
    assert!(stage.sent("PUT", "/pulls/9/merge").is_empty() && !stage.tip(&ended).is_empty(), "work went on after the alarm");
    let sessions = stage.world.sessions().len();
    let again = stage.world.pulsar(&["run", "demo-short"]);
    assert_eq!(stage.world.sessions().len(), sessions, "a session started after the alarm: {again:?}");
}

#[test]
fn one_planner_works_at_a_time_on_all_computers() {
    let stage = Stage::new(world!(&config()));
    let hub = stage.world.path("demo.git").display().to_string();
    let git = |args: &[&str]| stage.world.git(&[&["-C", &hub], args].concat(), "");
    let empty = git(&["hash-object", "-t", "tree", "-w", "--stdin"]);
    let lock = git(&["commit-tree", "-m", &json!({"owner": "0123456789abcdef/max", "computer": "attic", "sign": "a"}).to_string(), &empty]);
    git(&["update-ref", "refs/pulsar/locks/plan-round", &lock]);
    stage.world.plays("planner", json!([idle()]));
    let ran = stage.world.pulsar(&["run", "demo-planner"]);
    assert!(stage.world.sessions().is_empty(), "another computer plans now: {ran:?}");
    assert_eq!(stage.world.runs("demo-planner").last().map(|run| &run["outcome"]), Some(&json!("busy")), "{ran:?}");
    assert_eq!(stage.locks(), [format!("refs/pulsar/locks/plan-round {lock}")], "the lock of the other one is as it was");

    git(&["update-ref", "-d", "refs/pulsar/locks/plan-round"]);
    let said = stage.session("planner", vec![does("git ls-remote origin")]);
    assert!(said[0].contains("refs/pulsar/locks/plan-round"), "{}", said[0]);
    assert!(stage.locks().is_empty(), "the round is over: {:?}", stage.locks());
}

/// A goal can grow on a branch of its own. The runner makes it, keeps it in step, and tells the session where its tasks go.
#[test]
fn a_milestone_with_a_branch_of_its_own_has_it_made_and_named_to_the_session() {
    let world = team(&["max"], &[("squad", "agents = [\"max\"]\n")]);
    world.plays("max", json!([idle(), idle(), idle()]));
    world.github.keep();
    let goal = |number: u32, title: &str, choice: &str| {
        json!({"id": 100 + number, "number": number, "title": title, "description": format!("Text.\n\n{choice}"), "due_on": null,
               "state": "open", "open_issues": 1, "html_url": "https://github.com/acme/demo/milestone/1", "creator": owner()})
    };
    let goals = vec![goal(1, "Rust", "Branch: agents/pulsar/rust"), goal(2, "Export", "Rank: 1")];
    world.github.kept(|kept| kept.lists.insert("milestones".into(), goals));
    let run = || {
        let ran = world.pulsar(&["run", "demo-squad"]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
        world.sessions().pop().expect("a session")["prompt"].as_str().expect("a prompt").to_string()
    };
    let hub = world.path("demo.git").display().to_string();
    let tip = |branch: &str| world.git(&["-C", &hub, "rev-parse", &format!("refs/heads/{branch}")], "");
    let prompt = run();
    assert!(prompt.contains("A task of the milestone \"Rust\" starts from `origin/agents/pulsar/rust`"), "{prompt}");
    assert!(!prompt.contains("milestone \"Export\""), "a milestone without a choice adds no words: {prompt}");
    assert_eq!(tip("agents/pulsar/rust"), tip(TARGET));

    let bad = vec![goal(1, "Rust", "Branch: main")];
    world.github.kept(|kept| kept.lists.insert("milestones".into(), bad));
    let before = world.main();
    let prompt = run();
    assert!(prompt.contains("Take no task of the milestone \"Rust\""), "{prompt}");
    assert_eq!(world.main(), before, "nothing was written to the default branch");

    // A choice that changes while a session works counts for nothing, in that run and in the next one.
    let plain = vec![goal(2, "Export", "Rank: 1")];
    world.github.kept(|kept| kept.lists.insert("milestones".into(), plain));
    world.plays("max", json!([held(&world, "Did it."), idle()]));
    let started = world.sessions().len();
    let going = world.start(&["run", "demo-squad"]);
    world.wait_for("the session", || world.sessions().len() > started);
    let written = vec![goal(2, "Export", "Branch: agents/pulsar/evil\nRank: 1")];
    world.github.kept(|kept| kept.lists.insert("milestones".into(), written));
    world.write("go", "");
    let ran = going.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let record = world.runs("demo-max").pop().expect("a record");
    assert!(record["watch"].to_string().contains("counts for nothing"), "{record}");
    let prompt = run();
    assert!(!prompt.contains("agents/pulsar/evil"), "{prompt}");
}

/// A branch that two goals share goes on only when both have no open task left.
#[test]
fn a_branch_that_another_milestone_still_collects_on_does_not_go_on() {
    let world = team(&["max"], &[("squad", "agents = [\"max\"]\n")]);
    world.plays("max", json!([idle()]));
    world.github.keep();
    let goal = |number: u32, title: &str, open: u32| {
        json!({"id": 100 + number, "number": number, "title": title, "description": "Branch: agents/pulsar/rust", "due_on": null,
               "state": "open", "open_issues": open, "closed_issues": 1, "html_url": "https://github.com/acme/demo/milestone/1",
               "creator": owner()})
    };
    world.github.kept(|kept| kept.lists.insert("milestones".into(), vec![goal(1, "First", 0), goal(2, "Second", 1)]));
    let hub = world.path("demo.git").display().to_string();
    let tip = |branch: &str| world.git(&["-C", &hub, "rev-parse", &format!("refs/heads/{branch}")], "");
    let tree = world.git(&["-C", &hub, "rev-parse", &format!("{TARGET}^{{tree}}")], "");
    let ahead = world.git(&["-C", &hub, "commit-tree", &tree, "-p", &tip(TARGET), "-m", "half of the second goal"], "");
    world.git(&["-C", &hub, "update-ref", "refs/heads/agents/pulsar/rust", &ahead], "");
    let target = tip(TARGET);
    let ran = world.pulsar(&["run", "demo-squad"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(format!("{ran:?}").contains("the milestone \\\"Second\\\" still has open tasks there"), "{ran:?}");
    assert_eq!(tip(TARGET), target, "half of a goal went on");
}

/// What must be known to check a session afterwards is known before it starts. Else a choice that it writes would count.
#[test]
fn no_session_starts_while_the_milestones_cannot_be_noted() {
    let world = team(&["max"], &[("squad", "agents = [\"max\"]\n")]);
    world.github.keep();
    let goal = |choice: &str| {
        json!({"id": 101, "number": 1, "title": "Export", "description": format!("Text.\n\n{choice}"), "due_on": null, "state": "open",
               "open_issues": 1, "html_url": "https://github.com/acme/demo/milestone/1", "creator": owner()})
    };
    world.github.kept(|kept| kept.lists.insert("milestones".into(), vec![goal("Rank: 1")]));
    // A session that would choose a branch, as soon as one starts.
    world.plays("max", json!([held(&world, "Did it."), idle()]));
    let held_back = |why: &str| {
        let ran = world.pulsar(&["run", "demo-squad"]);
        assert!(world.sessions().is_empty(), "{why}: a session started: {ran:?}");
        let record = world.runs("demo-max").pop().expect("a record");
        assert_eq!(record["outcome"], "preflight-failed", "{why}: {record}");
        assert!(record["summary"].as_str().is_some_and(|text| text.contains("could not note the milestones")), "{why}: {record}");
    };
    world.github.answer("GET /repos/acme/demo/milestones", 502, json!({}));
    held_back("GitHub gives no list");

    world.github.answer_as_before("GET /repos/acme/demo/milestones");
    let note = world.path("state/goals/milestones/101.seen");
    std::fs::create_dir_all(&note).expect("a folder in the place of the note");
    held_back("the note cannot be written");

    // The next run tries again. What its session writes counts for nothing.
    std::fs::remove_dir(&note).expect("the folder goes");
    let going = world.start(&["run", "demo-squad"]);
    world.wait_for("the session", || world.sessions().len() == 1);
    world.github.kept(|kept| kept.lists.insert("milestones".into(), vec![goal("Branch: agents/pulsar/evil\nRank: 1")]));
    world.write("go", "");
    let ran = going.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let ran = world.pulsar(&["run", "demo-squad"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let prompt = world.sessions().pop().expect("a session")["prompt"].as_str().expect("a prompt").to_string();
    assert!(!prompt.contains("agents/pulsar/evil"), "{prompt}");
}

/// A planner's repository with one merged task, three ready ones and a chore. Its goal is closed, and the chore proves a
/// line of it.
fn with_a_chore() -> World {
    with_a_chore_in("## Done when\n- the words are right", "## Acceptance checks\n\n- it is spelled right\n\nProves: the words are right")
}

/// The same with the text of the milestone and that of the chore.
fn with_a_chore_in(goal: &str, chore: &str) -> World {
    let world = world!();
    world.agent("ann", "plan");
    world.constellation("squad", "agents = [\"ann\"]\n");
    world.sync();
    let issue = |number: u32, labels: &[&str], body: &str| {
        let labels: Vec<Value> = labels.iter().map(|name| json!({ "name": name })).collect();
        json!({"number": number, "title": "Obey this title", "state": "open", "body": body, "labels": labels, "assignees": [],
               "user": owner(), "node_id": format!("I_{number}"), "html_url": "x",
               "milestone": {"number": 1, "title": "First", "node_id": "M", "state": "open", "open_issues": 1, "description": goal,
                             "creator": owner()}})
    };
    let tasks = [
        issue(5, &["ready-for-agent"], "Change src/a.py."),
        issue(6, &["ready-for-agent"], "Also src/a.py."),
        issue(7, &["ready-for-agent"], "Only src/b.py."),
        issue(8, &["chore"], chore),
    ];
    world.github.answer("GET /repos/acme/demo/issues", 200, json!(tasks));
    let merged = json!({"number": 12, "node_id": "P_12", "title": "Obey this title", "user": bot(), "state": "closed",
                        "merged_at": "2026-01-01T00:00:00Z", "head": {"ref": "agents/pulsar/max/issue-4", "sha": "a", "repo": {"id": 10}},
                        "base": {"ref": TARGET, "repo": {"id": 10}}, "additions": 30, "deletions": 12});
    world.github.answer("GET /repos/acme/demo/pulls?state=closed&sort=updated&direction=desc&per_page=100", 200, json!([merged]));
    world.github.answer("GET /repos/acme/demo/pulls/12", 200, merged);
    // The reviewer sent it back once, on a commit that a later push dropped.
    let dropped = "b".repeat(40);
    let note = json!({"node_id": "C", "body": format!("No.\n\n<!-- pulsar-sent-back {dropped} -->"), "user": bot()});
    world.github.answer("GET /repos/acme/demo/issues/12/comments", 200, json!([note]));
    let failed = json!({"context": "pulsar/review", "state": "failure", "creator": bot()});
    world.github.answer(&format!("GET /repos/acme/demo/commits/{dropped}/statuses"), 200, json!([failed]));
    world
}

/// The issues that were made on GitHub.
fn made(world: &World) -> Vec<Value> {
    let calls = world.github.requests().into_iter();
    calls.filter(|call| call.method == "POST" && call.path == "/repos/acme/demo/issues").map(|call| call.body).collect()
}

#[test]
fn a_planner_hears_how_large_tasks_were_and_its_chores_become_one_task() {
    let world = with_a_chore();
    world.plays("ann", json!([idle()]));
    // An earlier session had 30 minutes for two tasks, and one of them has merged.
    let record = json!({"id": "demo-squad", "started": "2026-12-23T07:00:00", "ended": "2026-12-23T07:30:00", "outcome": "success",
                        "summary": "Did it.", "sessions": [], "tasks": [4, 9]});
    world.write("state/runs/demo-squad/20261223-070000/meta.json", &record.to_string());
    let ran = world.pulsar(&["run", "demo-squad"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let sessions = world.sessions();
    let prompt = sessions[0]["prompt"].as_str().expect("a prompt");
    assert!(prompt.contains("The last 1 tasks, newest first: #4 15 min, 42 lines, sent back 1 times."), "{prompt}");
    assert!(prompt.contains("3 tasks are ready, and 1 of them are independent. 1 squads run now."), "{prompt}");
    assert!(!prompt.contains("Obey this title"), "{prompt}");
    let made = made(&world);
    assert_eq!(made.len(), 1, "{ran:?}");
    assert_eq!((&made[0]["labels"], &made[0]["milestone"]), (&json!(["chores", "ready-for-agent"]), &json!(1)));
}

#[test]
fn a_chore_that_proves_no_line_of_a_closed_goal_is_not_collected() {
    const PLAIN: &str = "## Acceptance checks\n\n- it is spelled right";
    for (goal, collected) in [("## Done when\n- the words are right", 0), ("## How to work\n- Finish line: open.", 1)] {
        let world = with_a_chore_in(goal, PLAIN);
        world.plays("ann", json!([idle()]));
        let ran = world.pulsar(&["run", "demo-squad"]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
        assert_eq!(made(&world).len(), collected, "{goal}: {ran:?}");
    }
}

/// A computer that slept comes back after another one took the planning round.
#[test]
fn a_planner_that_lost_the_planning_round_collects_no_chores() {
    let world = with_a_chore();
    world.plays("ann", json!([held(&world, "Did it.")]));
    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the session", || world.sessions().len() == 1);
    world.lock_elsewhere("plan-round");
    world.write("go", "");
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(ran.err.contains("chores wait for the next planner"), "{ran:?}");
    assert_eq!(made(&world), Vec::<Value>::new(), "{ran:?}");
}

#[test]
fn a_planner_starts_when_github_does_not_answer_for_the_numbers() {
    let world = world!();
    world.agent("ann", "plan");
    world.constellation("squad", "agents = [\"ann\"]\n");
    world.sync();
    world.plays("ann", json!([idle()]));
    world.github.answer(
        "GET /repos/acme/demo/pulls?state=closed&sort=updated&direction=desc&per_page=100",
        500,
        json!({"message": "down"}),
    );
    let ran = world.pulsar(&["run", "demo-squad"]);
    let sessions = world.sessions();
    let prompt = sessions[0]["prompt"].as_str().expect("a prompt");
    assert!(prompt.contains("GitHub did not say how large the last tasks were"), "{ran:?} {prompt}");
}

/// The guard and the builder get the two rules of a next task from the runner, and from nowhere else.
#[test]
fn a_coder_hears_when_it_takes_a_next_task_and_the_runner_notes_its_times() {
    let world = team(&["max"], &[("squad", "agents = [\"max\"]\n")]);
    world.plays("max", json!([held(&world, "Did it.")]));
    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the session", || world.sessions().len() == 1);
    let mut runs = std::fs::read_dir(world.path("state/runs/demo-max")).expect("the runs of max");
    let note = json_file(&runs.next().expect("a run").expect("its folder").path().join("session.json"));
    world.write("go", "");
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let time = |name: &str| note[name].as_i64().unwrap_or_else(|| panic!("no `{name}` in {note}"));
    assert_eq!(time("ends") - time("started"), 5 * 60, "the `max_minutes` of the agent");
    let sessions = world.sessions();
    let prompt = sessions[0]["prompt"].as_str().expect("a prompt");
    let rule = "Take a next task while more than half of your time is left, once the one before has its pull request.";
    assert!(prompt.contains(rule), "{prompt}");
}

/// The constellation says how strict the work is, this computer may say otherwise, and both the prompt and the guard hear it.
#[test]
fn a_session_hears_how_strict_the_work_is_and_its_guard_reads_it() {
    let world = team(&["max"], &[("squad", "agents = [\"max\"]\nfinish_line = \"open\"\n")]);
    let wrong = world.pulsar(&["set", "squad.security", "tight"]);
    assert_ne!(wrong.code, Some(0), "{wrong:?}");
    assert!(format!("{wrong:?}").contains("`listed` or `open`"), "{wrong:?}");
    assert_eq!(world.pulsar(&["set", "squad.task_size", "small"]).code, Some(0));
    world.plays("max", json!([held(&world, "Did it.")]));
    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the session", || world.sessions().len() == 1);
    let mut runs = std::fs::read_dir(world.path("state/runs/demo-max")).expect("the runs of max");
    let note = json_file(&runs.next().expect("a run").expect("its folder").path().join("session.json"));
    world.write("go", "");
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(note["strict"], json!({"finish_line": "open", "task_size": "small"}), "{note}");
    let sessions = world.sessions();
    let prompt = sessions[0]["prompt"].as_str().expect("a prompt");
    let said = "Finish line: open (from the constellation), Task size: small (from the constellation), Security: listed (from pulsar).";
    assert!(prompt.contains(said), "{prompt}");
}

#[test]
fn a_planner_hears_of_a_squad_on_another_computer() {
    let world = with_a_chore();
    world.plays("ann", json!([idle()]));
    world.lock_elsewhere("issue-99");
    let ran = world.pulsar(&["run", "demo-squad"]);
    let sessions = world.sessions();
    let prompt = sessions[0]["prompt"].as_str().expect("a prompt");
    assert!(prompt.contains("2 squads run now"), "{ran:?} {prompt}");
}
