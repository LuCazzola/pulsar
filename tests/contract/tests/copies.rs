//! Copies of a constellation side by side: `restless --another`.
use contract::github::{bot, owner, stranger};
use contract::page::Page;
use contract::stage::{Act, TARGET, config, does};
use contract::world::Running;
use contract::{Stage, World, json_file, world};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// One agent `zoe` in the constellation `squad`, in a repository whose timers are there.
fn team_in(world: World) -> World {
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    world
}

fn team() -> World {
    team_in(world!())
}

fn idle() -> Value {
    json!({"report": "nothing to do"})
}

/// A session that lasts until the case writes the file `go`.
fn held(world: &World, go: &str) -> Value {
    let command = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path(go).display());
    json!({"report": "Did it.", "calls": [{"tool": "Bash", "input": {"command": command}}]})
}

/// Each of these agents works once, until its file `go-<name>`, and then finds nothing more to do.
fn plays(world: &World, agents: &[&str]) {
    for agent in agents {
        world.plays(agent, json!([held(world, &format!("go-{agent}")), idle()]));
    }
}

fn sessions_of(world: &World, agent: &str) -> Vec<Value> {
    world.sessions().into_iter().filter(|session| session["agent"] == agent).collect()
}

/// Start a run and wait for the session of `agent`.
fn started(world: &World, more: &[&str], agent: &str) -> Running {
    let before = sessions_of(world, agent).len();
    let words = [&["restless", "squad", "--hours", "1"], more].concat();
    let mut run = world.start(&words);
    run.until(&format!("the session of {agent}"), || (sessions_of(world, agent).len() > before).then_some(()));
    run
}

/// Wait until `lacks` names nothing, which these runs bring about together. No run says which copy it carries, so a failure
/// shows what each of them said, and before that where `status` saw each one stand. `go` are the files that let their held
/// sessions end.
fn together(world: &World, mut runs: Vec<Running>, go: &[&str], lacks: impl Fn() -> Vec<String>) -> Vec<Running> {
    // As long as `World::wait_for` waits.
    let patience = std::env::var("CONTRACT_PATIENCE").ok().map_or(50, |seconds| seconds.parse().expect("seconds"));
    let end = Instant::now() + Duration::from_secs(patience);
    loop {
        // Asked before the look: what a run brought just before it ended is seen.
        let all_go_on = runs.iter_mut().all(Running::goes_on);
        let missing = lacks();
        if missing.is_empty() {
            return runs;
        }
        if !all_go_on || Instant::now() >= end {
            let stood = world.pulsar(&["status"]).out; // before anything lets a run go on
            world.github.answer("GET /repos/acme/demo/issues", 200, json!([])); // so that a copy that waits ends too
            for file in go {
                world.write(file, "");
            }
            let said: Vec<_> = runs.into_iter().map(Running::end).collect();
            // A copy that was only slow has come by now, so name those that never did.
            let never = Some(lacks()).filter(|never| !never.is_empty()).unwrap_or(missing);
            panic!("still not: {}. Status then said:\n{stood}\nThe runs said {said:#?}", never.join(", "));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Those of `agents` that had fewer than `times` sessions.
fn without_session(world: &World, agents: &[&str], times: usize) -> Vec<String> {
    let few = agents.iter().filter(|agent| sessions_of(world, agent).len() < times);
    few.map(|agent| format!("session {times} of {agent}")).collect()
}

fn ends_well(world: &World, run: Running, agent: &str) {
    world.write(&format!("go-{agent}"), "");
    let ran = run.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
}

fn summaries(world: &World, id: &str) -> String {
    world.runs(id).iter().map(|run| format!("{}\n", run["summary"].as_str().unwrap_or(""))).collect()
}

#[test]
fn a_second_start_without_another_ends_at_once() {
    let world = team();
    plays(&world, &["zoe"]);
    let run = started(&world, &[], "zoe");
    let second = world.pulsar(&["restless", "squad", "--hours", "1"]);
    assert_ne!(second.code, Some(0), "{second:?}");
    assert!(second.err.contains("runs already") && second.err.contains("--another"), "{second:?}");
    assert_eq!(world.sessions().len(), 1);
    ends_well(&world, run, "zoe");
}

#[test]
fn another_without_a_run_starts_the_original() {
    let world = team();
    plays(&world, &["zoe"]);
    let run = started(&world, &["--another"], "zoe");
    ends_well(&world, run, "zoe");
    assert!(!world.runs("demo-squad").is_empty() && world.runs("demo-squad-b").is_empty());
}

#[test]
fn a_copy_has_names_of_its_own_and_stops_alone() {
    let world = team();
    plays(&world, &["zoe", "zoe-b"]);
    let first = started(&world, &[], "zoe");
    let mut second = started(&world, &["--another"], "zoe-b");
    let session = &sessions_of(&world, "zoe-b")[0];
    let prompt = session["prompt"].as_str().expect("a prompt");
    assert!(prompt.contains("You are the pulsar agent zoe-b."), "{prompt}");
    let role = std::path::Path::new(session["work"].as_str().expect("its folder")).with_file_name("texts").join("agent.md");
    assert!(std::fs::read_to_string(role).expect("its role").contains("Do the work of zoe."));
    // A sync while it works takes no agent away.
    world.sync();
    assert!(world.path("state/routines/demo-zoe-b.json").is_file() && world.path("state/routines/demo-zoe.json").is_file());
    assert!(!world.systemctl().iter().any(|call| call.contains("demo-squad-b") || call.contains("demo-zoe-b")), "no timer");

    let stopped = world.pulsar(&["stop", "squad-b"]);
    assert_eq!(stopped.code, Some(0), "{stopped:?}");
    world.write("go-zoe-b", "");
    let until = Instant::now() + Duration::from_secs(60);
    while second.goes_on() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!second.goes_on(), "the copy did not end");
    assert!(world.path("state/active/demo-squad.json").is_file(), "the original ended with it");
    ends_well(&world, first, "zoe");
    assert_eq!(sessions_of(&world, "zoe-b").len(), 1);

    // It is gone, and its history stays.
    assert!(!world.path("state/routines/demo-zoe-b.json").exists() && !world.path("state/routines/demo-squad-b.json").exists());
    let logs = world.pulsar(&["logs", "demo-squad-b"]);
    assert!(logs.code == Some(0) && logs.out.contains("stopped by the person"), "{logs:?}");
}

#[test]
fn two_copies_started_at_once_get_two_letters() {
    let world = team();
    plays(&world, &["zoe", "zoe-b", "zoe-c"]);
    let first = started(&world, &[], "zoe");
    let words = ["restless", "squad", "--another", "--hours", "1"];
    let both = vec![world.start(&words), world.start(&words)];
    let go = ["go-zoe", "go-zoe-b", "go-zoe-c"];
    let both = together(&world, both, &go, || without_session(&world, &["zoe-b", "zoe-c"], 1));
    for agent in ["zoe", "zoe-b", "zoe-c"] {
        world.write(&format!("go-{agent}"), "");
    }
    for run in std::iter::once(first).chain(both) {
        let ran = run.end();
        assert_eq!(ran.code, Some(0), "{ran:?}");
    }
}

#[test]
fn a_letter_whose_names_a_person_has_is_passed_over() {
    let world = team();
    world.agent("zoe-b", "code");
    world.sync();
    plays(&world, &["zoe", "zoe-c"]);
    let first = started(&world, &[], "zoe");
    let second = started(&world, &["--another"], "zoe-c");
    ends_well(&world, second, "zoe-c");
    ends_well(&world, first, "zoe");
    assert!(world.path("state/routines/demo-zoe-b.json").is_file(), "the person's own agent stays");
}

#[test]
fn a_fifth_copy_is_refused() {
    let world = team();
    let all = ["zoe", "zoe-b", "zoe-c", "zoe-d"];
    plays(&world, &all);
    let mut runs = vec![started(&world, &[], "zoe")];
    for agent in &all[1..] {
        runs.push(started(&world, &["--another"], agent));
    }
    let fifth = world.pulsar(&["restless", "squad", "--another", "--hours", "1"]);
    assert_ne!(fifth.code, Some(0), "{fifth:?}");
    assert!(fifth.err.contains("4 of squad") && fifth.err.contains("copies = <number>") && fifth.err.contains("demo.toml"), "{fifth:?}");
    for (run, agent) in runs.into_iter().zip(all) {
        ends_well(&world, run, agent);
    }
}

#[test]
fn a_person_sets_the_limit_and_a_letter_is_free_after_its_copy() {
    let world = team();
    world.write("config/demo.toml", "copies = 2\n");
    world.plays("zoe", json!([held(&world, "go-zoe"), idle()]));
    let again = [held(&world, "go-zoe-b"), idle(), held(&world, "go-again"), idle()];
    world.plays("zoe-b", json!(again));
    let first = started(&world, &[], "zoe");
    let second = started(&world, &["--another"], "zoe-b");
    let third = world.pulsar(&["restless", "squad", "--another", "--hours", "1"]);
    assert!(third.code != Some(0) && third.err.contains("2 of squad"), "{third:?}");
    ends_well(&world, second, "zoe-b");
    let runs = world.runs("demo-squad-b").len();
    let next = started(&world, &["--another"], "zoe-b");
    world.write("go-again", "");
    assert_eq!(next.end().code, Some(0));
    assert!(world.runs("demo-squad-b").len() > runs, "its history goes on");
    ends_well(&world, first, "zoe");
}

#[test]
fn no_session_and_no_file_of_the_repository_starts_a_copy() {
    let world = team_in(world!(&format!("copies = 9\n{}", contract::world::CONFIG)));
    let ask = json!({"tool": "Bash", "input": {"command": "pulsar restless squad --another --hours 1"}});
    world.plays("zoe", json!([{"calls": [ask], "report": "Did it."}, idle()]));
    let ran = world.pulsar(&["restless", "squad", "--hours", "1"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let call = world.sessions()[0]["calls"][0].clone();
    assert!(call["allowed"] == false || call["result"]["ok"] == false, "{call:#}");
    assert!(world.runs("demo-squad-b").is_empty() && world.sessions().iter().all(|session| session["agent"] == "zoe"));

    // The repository asks for nine. The person's one holds.
    world.write("config/demo.toml", "copies = 1\n");
    world.plays("zoe", json!([held(&world, "go-zoe"), idle()]));
    let first = started(&world, &[], "zoe");
    let second = world.pulsar(&["restless", "squad", "--another", "--hours", "1"]);
    assert!(second.code != Some(0) && second.err.contains("1 of squad"), "{second:?}");
    ends_well(&world, first, "zoe");
}

#[test]
fn a_copy_takes_each_change_of_its_original_and_has_its_own_priorities() {
    let world = team();
    world.plays("zoe", json!([held(&world, "go-zoe"), idle()]));
    world.plays("zoe-b", json!([held(&world, "go-zoe-b"), {"report": "Did it."}, idle()]));
    let first = started(&world, &["--prefer", "Export the list"], "zoe");
    let second = started(&world, &["--another", "--prefer", "A fast start"], "zoe-b");
    let set = world.pulsar(&["set", "zoe.model", "sonnet", "--repo", "demo"]);
    assert_eq!(set.code, Some(0), "{set:?}");
    ends_well(&world, second, "zoe-b");
    ends_well(&world, first, "zoe");

    let copy = sessions_of(&world, "zoe-b");
    let model = |session: &Value| {
        let args = session["args"].as_array().expect("its words");
        let at = args.iter().position(|arg| arg == "--model").expect("a model");
        args[at + 1].clone()
    };
    assert_eq!((model(&copy[0]), model(&copy[1])), (json!("opus"), json!("sonnet")));
    let prompt = |session: &Value| session["prompt"].as_str().expect("a prompt").to_string();
    assert!(prompt(&copy[0]).contains("A fast start") && !prompt(&copy[0]).contains("Export the list"));
    assert!(prompt(&sessions_of(&world, "zoe")[0]).contains("Export the list"));
}

#[test]
fn status_shows_a_copy_with_the_settings_of_its_original_in_that_constellation() {
    let world = team();
    world.write("config/demo.toml", "[constellations.squad.agents.zoe]\nmodel = \"sonnet\"\n");
    world.sync();
    plays(&world, &["zoe", "zoe-b"]);
    let first = started(&world, &[], "zoe");
    let second = started(&world, &["--another"], "zoe-b");
    let status = world.pulsar(&["status", "demo"]);
    let shown = status.lines_with(&["zoe-b", "sonnet"]);
    assert!(status.code == Some(0) && !shown.is_empty(), "{status:?}");
    ends_well(&world, second, "zoe-b");
    ends_well(&world, first, "zoe");
}

#[test]
fn a_killed_copy_leaves_a_record_and_the_next_with_its_letter_goes_on() {
    let mut world = team();
    world.set("PULSAR_BACKOFF", "600");
    world.plays("zoe", json!([held(&world, "go-zoe"), idle()]));
    // Its session ends with a fault, so it is cut and keeps what it holds.
    let mut cut = held(&world, "go-cut");
    cut["error"] = true.into();
    world.plays("zoe-b", json!([cut, held(&world, "go-zoe-b"), idle()]));
    let first = started(&world, &[], "zoe");
    let mut second = started(&world, &["--another"], "zoe-b");
    world.write("go-cut", "");
    // It waits for its next try. Then it is killed.
    second.until("the record of the failed pass", || (!world.runs("demo-squad-b").is_empty()).then_some(()));
    drop(second);

    let third = started(&world, &["--another"], "zoe-b");
    let told = summaries(&world, "demo-squad-b");
    assert!(told.lines().count() >= 2 && told.contains("ended"), "no record of the death: {told}");
    let sessions = sessions_of(&world, "zoe-b");
    assert_eq!(sessions.last().expect("a session")["resumed"], true, "the cut session did not go on");
    ends_well(&world, third, "zoe-b");
    ends_well(&world, first, "zoe");
}

/// Put a program in the place of the installed one that starts a restless run only once the file `up` is there. Until then the
/// run that took it up is a process without its lock.
fn replace_installed_with_a_slow_one(world: &World) {
    let (part, up) = (world.path("state/bin/.new"), world.path("up"));
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = restless ]; then echo $$ > '{}'; while [ ! -e '{}' ]; do sleep 0.05; done; fi\nexec '{}' \"$@\"\n",
        world.path("between").display(),
        up.display(),
        contract::program::under_test().display()
    );
    contract::world::write_program(&part, script);
    std::fs::set_permissions(&part, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("a program can start");
    std::fs::rename(&part, world.path("state/bin/pulsar")).expect("an installed program");
}

/// A team with a page, whose restless run takes up a new program after its first pass and is now between the two.
fn between_two_programs(world: &mut World) -> (Page<'_>, Running) {
    let page = world.with_page();
    let world = page.world;
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    world.plays("zoe", json!([held(world, "go-zoe"), idle()]));
    let installed = world.pulsar(&["install"]);
    assert_eq!(installed.code, Some(0), "{installed:?}");
    let mut run = world.start_installed(&["restless", "squad", "--hours", "1"]);
    run.until("the session of zoe", || (!sessions_of(world, "zoe").is_empty()).then_some(()));
    (page, run)
}

/// Each look at a run that is between two programs: of the person, of the page and of a sibling.
#[test]
fn a_restless_run_between_two_programs_is_not_taken_for_a_dead_one() {
    let mut world = world!();
    let (page, first) = between_two_programs(&mut world);
    let world = page.world;
    world.plays("zoe-b", json!([held(world, "go-zoe-b"), held(world, "go-zoe-c"), idle()]));
    let second = started(world, &["--another"], "zoe-b");
    replace_installed_with_a_slow_one(world);
    world.write("go-zoe", "");
    world.wait_for("the new program", || world.path("between").is_file());

    let note = world.path("state/active/demo-squad.json");
    let alive = |look: &str| {
        assert!(note.is_file(), "{look} took the note away");
        let told = summaries(world, "demo-squad");
        assert!(!told.contains("ended"), "{look} recorded an end: {told}");
    };
    let status = world.pulsar(&["status"]);
    assert!(status.code == Some(0) && status.out.contains("at work"), "{status:?}");
    alive("pulsar status");
    let published = page.publish();
    assert_eq!(published.code, Some(0), "{published:?}");
    let state = page.state();
    let squad = state["constellations"].as_array().and_then(|all| all.iter().find(|one| one["id"] == "squad"));
    assert!(squad.is_some_and(|squad| !squad["running"].is_null()), "the page says it does not run: {state:#}");
    alive("the page");
    world.write("go-zoe-b", "");
    world.wait_for("the next session of the copy", || sessions_of(world, "zoe-b").len() == 2);
    alive("its sibling");

    world.write("up", "");
    let ran = first.end();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    ends_well(world, second, "zoe-c");
}

#[test]
fn a_run_that_died_between_two_programs_gets_its_end() {
    let mut world = world!();
    let (page, first) = between_two_programs(&mut world);
    let world = page.world;
    replace_installed_with_a_slow_one(world);
    world.write("go-zoe", "");
    world.wait_for("the new program", || world.path("between").is_file());
    drop(first); // it is killed
    world.write("up", "");
    let status = world.pulsar(&["status"]);
    assert!(status.code == Some(0) && !status.out.contains("at work"), "{status:?}");
    let told = summaries(world, "demo-squad");
    assert!(told.contains("the run ended in the middle"), "{told}");
}

#[test]
fn a_copy_stays_itself_after_an_update_of_the_program() {
    let world = team();
    world.plays("zoe", json!([held(&world, "go-zoe"), idle()]));
    world.plays("zoe-b", json!([held(&world, "go-zoe-b"), {"report": "Did it."}, idle()]));
    let installed = world.pulsar(&["install"]);
    assert_eq!(installed.code, Some(0), "{installed:?}");
    let first = started(&world, &[], "zoe");
    let words = ["restless", "squad", "--another", "--hours", "1", "--prefer", "A fast start"];
    let mut second = world.start_installed(&words);
    second.until("the session of zoe-b", || (sessions_of(&world, "zoe-b").len() == 1).then_some(()));
    let until = json_file(&world.path("state/active/demo-squad-b.json"))["until"].clone();
    world.replace_installed();
    ends_well(&world, second, "zoe-b");
    ends_well(&world, first, "zoe");

    let started = std::fs::read_to_string(world.path("new")).expect("the new program never started");
    assert!(started.lines().any(|words| words.starts_with("[\"restless\", \"squad-b\"")), "{started}");
    let copy = sessions_of(&world, "zoe-b");
    assert_eq!(copy.len(), 3);
    assert!(copy.iter().all(|session| session["prompt"].as_str().is_some_and(|prompt| prompt.contains("A fast start"))));
    assert!(world.runs("demo-squad-b").iter().all(|run| run["run"]["until"] == until), "it lost its deadline");
}

#[test]
fn the_budget_holds_for_all_copies_together() {
    let world = world!(&format!("{}[budget]\nrun_usd = 1\n", contract::world::CONFIG));
    world.agent("zoe", "code");
    world.agent("max", "code");
    world.constellation("squad", "agents = [\"zoe\", \"max\"]\n");
    world.sync();
    // The original spends a quarter of its own, and its copy a whole dollar meanwhile.
    let costs = |mut scene: Value, usd: f64| {
        scene["cost"] = usd.into();
        scene
    };
    world.plays("zoe", json!([costs(held(&world, "go-zoe"), 0.25)]));
    world.plays("zoe-b", json!([costs(held(&world, "go-zoe-b"), 1.0)]));
    let first = started(&world, &[], "zoe");
    let second = started(&world, &["--another"], "zoe-b");
    ends_well(&world, second, "zoe-b");
    ends_well(&world, first, "zoe");
    assert_eq!(world.worked().len(), 2, "{}", summaries(&world, "demo-squad"));
    assert!(summaries(&world, "demo-squad").contains("this run reached its budget"));
}

/// Covers: `restless`
#[test]
fn a_copy_counts_from_the_start_of_the_oldest_run_and_not_from_its_present_pass() {
    let world = team_in(world!(&format!("{}[budget]\nrun_usd = 1\n", contract::world::CONFIG)));
    let session = |usd: f64| json!({"report": "Did it.", "cost": usd, "sleep": 1.1});
    let mut second = held(&world, "go-zoe");
    second["cost"] = 0.1.into();
    // The first pass of the original spends $0.40. Its second goes on while the copy works, and counts as the dearest known one.
    world.plays("zoe", json!([session(0.4), second, idle()]));
    world.plays("zoe-b", json!([session(0.3), session(0.3), session(0.3), idle()]));
    let mut first = started(&world, &[], "zoe");
    first.until("the second pass", || (sessions_of(&world, "zoe").len() == 2).then_some(()));
    let copy = world.pulsar(&["restless", "squad", "--hours", "1", "--another"]);
    ends_well(&world, first, "zoe");
    assert_eq!(sessions_of(&world, "zoe-b").len(), 1, "{copy:?}");
    assert!(summaries(&world, "demo-squad-b").contains("this run reached its budget ($1.10 of $1)"), "{copy:?}");
}

// In a world of its own: the budget is asked first, and counts each session of the same second.
#[test]
fn a_pause_holds_for_a_copy_too() {
    let world = team();
    plays(&world, &["zoe", "zoe-b"]);
    let first = started(&world, &[], "zoe");
    let second = started(&world, &["--another"], "zoe-b");
    assert_eq!(world.pulsar(&["pause", "demo"]).code, Some(0));
    ends_well(&world, first, "zoe");
    ends_well(&world, second, "zoe-b");
    assert_eq!((sessions_of(&world, "zoe").len(), sessions_of(&world, "zoe-b").len()), (1, 1), "a paused run started a session");
    let third = world.pulsar(&["restless", "squad", "--another", "--hours", "1"]);
    assert!(format!("{}{}", third.out, third.err).contains("pause"), "{third:?}");
    assert_eq!(world.sessions().len(), 2, "{third:?}");
}

#[test]
fn a_copy_starts_no_session_on_a_disk_with_too_little_room() {
    let stage = Stage::new(world!(&config()));
    let world = &stage.world;
    world.agent("zoe", "code");
    world.constellation("squad", "agents = [\"zoe\"]\n");
    world.sync();
    plays(world, &["zoe", "zoe-b"]);
    let first = started(world, &[], "zoe");
    // The original has looked at the disk. From here on, the settings ask for more room than any disk has.
    let more = config().replace("free_gb = 0", "free_gb = 1000000000");
    stage.commit("main", "main", ".skills/pulsar/config.toml", &more);
    let yes = world.at_terminal(&["accept", "demo"], "y\n");
    assert_eq!(yes.code, Some(0), "{yes:?}");
    let second = world.pulsar(&["restless", "squad", "--another", "--hours", "1"]);
    assert!(sessions_of(world, "zoe-b").is_empty(), "{second:?}");
    let said = format!("{}{}", second.out, second.err);
    assert!(said.contains("GB free") && said.contains("free_gb"), "{second:?}");
    // The new limit holds the original too: its next pass would only wait.
    assert_eq!(world.pulsar(&["stop", "squad"]).code, Some(0));
    ends_well(world, first, "zoe");
}

/// The sandbox of the coding agent holds `.git/config.lock` as a device, so git writes no setting of the copy. A file there
/// does the same to git. A first command on a task still makes its branch, and leaves nothing half done.
#[test]
fn a_task_branch_is_made_in_one_step_while_gits_settings_are_locked() {
    let stage = Stage::new(world!(&config()));
    let branch = |number: u32| format!("agents/pulsar/builder/issue-{number}");
    stage.commit(&branch(9), "main", "earlier.txt", "from an earlier session\n");
    for number in [5, 6, 9] {
        stage.issue(number, bot(), &["ready-for-agent"]);
    }
    let lock = || does(Act { command: ": > .git/config.lock".into(), inside: true });
    let stands_on = |name: &str| format!("test \"$(git branch --show-current)\" = {name} && git diff --cached --quiet");
    let checkout = format!("git checkout -b {} origin/{TARGET} && {}", branch(5), stands_on(&branch(5)));
    stage.session_on(None, "builder", vec![lock(), does(checkout)], true);
    // The session that was cut goes on, with the settings of its start.
    let switch = format!("git switch -c {} origin/{TARGET} && {}", branch(6), stands_on(&branch(6)));
    let by_name = format!("git switch {0} && {1} && cat earlier.txt", branch(9), stands_on(&branch(9)));
    let publishes = "echo 1 > more.txt && git add more.txt && git commit -q -m more && pulsar push \
         && printf 'Fixes #9: it.\\n\\nFor the person: It works.\\n\\nNo effect claimed: a case.\\n' > .pulsar-run/pr.md \
         && pulsar pull --title 'The work' --body .pulsar-run/pr.md";
    let said = stage.session_on(None, "builder", vec![lock(), does(switch), does(by_name), does(publishes)], false);
    assert!(said[2].contains("from an earlier session"), "{said:?}");
    assert_eq!(stage.world.sessions().last().expect("a session")["resumed"], true, "the cut session did not go on");
}

#[test]
fn three_copies_take_six_tasks_and_each_is_done_once() {
    let mut world = world!(&config());
    world.set("PULSAR_LOOK", "1"); // else a copy that found nothing to take looks again only after minutes
    let stage = Stage::new(world);
    let world = &stage.world;
    world.constellation("dev", "agents = [\"builder\"]\n");
    world.sync();
    let open: Vec<Value> = (1..=6).map(|number| stage.issue(number, bot(), &["ready-for-agent"])).collect();
    world.github.answer("GET /repos/acme/demo/issues", 200, json!(open));
    // It tries the tasks in their order, and takes the first that nobody has. Then it waits until each copy has one.
    let takes = |round: u32| {
        format!(
            r#"for n in 1 2 3 4 5 6; do
  [ -n "$(git ls-remote origin "refs/heads/agents/pulsar/*/issue-$n")" ] && continue
  mine=agents/pulsar/$PULSAR_AGENT/issue-$n
  git switch -q -c $mine --no-track origin/{TARGET}
  pulsar push >/dev/null 2>&1 && break
  git switch -q --detach && git branch -q -D $mine
done
until [ -e '{}' ]; do sleep 0.05; done
echo $n > task-$n.txt && git add task-$n.txt && git commit -q -m task && pulsar push
"#,
            world.path(&format!("go-{round}")).display()
        )
    };
    let agents = ["builder", "builder-b", "builder-c"];
    let call = |act: contract::stage::Act| json!({"tool": "Bash", "input": {"command": act.command}, "inside": act.inside});
    let scene = |round: u32| json!({"report": "Did it.", "calls": [call(stage.script(&takes(round)))]});
    let scenes = json!([scene(1), scene(2), idle()]);
    for agent in agents {
        world.plays(agent, scenes.clone());
    }
    let words = |more: &[&'static str]| [&["restless", "dev", "--hours", "1"], more].concat();
    let mut runs = Vec::new();
    for (at, agent) in agents.into_iter().enumerate() {
        runs.push(world.start(&words(if at == 0 { &[] } else { &["--another"] })));
        // Its session, before the next copy starts.
        runs = together(world, runs, &["go-1", "go-2"], || without_session(world, &[agent], 1));
    }
    let claims = || stage.locks().iter().filter(|lock| lock.contains("/issue-")).count();
    for round in 1..=2 {
        runs = together(world, runs, &["go-1", "go-2"], || {
            let mut missing = without_session(world, &agents, round);
            // No copy plays a session too many.
            if world.sessions().len() > 3 * round {
                missing.push(format!("only {} sessions: there are {}", 3 * round, world.sessions().len()));
            }
            if claims() != 3 {
                missing.push(format!("a task for each copy: {} of 3 are claimed", claims()));
            }
            missing
        });
        if round == 2 {
            world.github.answer("GET /repos/acme/demo/issues", 200, json!([]));
        }
        world.write(&format!("go-{round}"), "");
        world.wait_for("the end of the round", || claims() < 3 || world.sessions().len() > 3 * round);
    }
    for run in runs {
        let ran = run.end();
        assert_eq!(ran.code, Some(0), "{ran:?}");
    }

    let branches: Vec<String> = stage.refs().iter().filter_map(|line| line.split_once(' ')).map(|(name, _)| name.to_string()).collect();
    let mut work = Vec::new();
    for number in 1..=6 {
        let tail = format!("/issue-{number}");
        let of: Vec<&String> = branches.iter().filter(|name| name.ends_with(&tail)).collect();
        assert_eq!(of.len(), 1, "#{number} was claimed {} times: {branches:?}", of.len());
        work.push((number, of[0].trim_start_matches("refs/heads/").to_string()));
    }

    // GitHub has their pull requests, and the reviewer merges all six.
    let pulls: Vec<_> = work
        .iter()
        .map(|(number, branch)| {
            stage.issue(*number, bot(), &["in-review"]);
            contract::stage::Pull {
                number: 10 + number,
                branch: branch.clone(),
                sha: stage.tip(branch),
                base: TARGET.into(),
                user: bot(),
                from: 10,
                mergeable: true,
                check: "success",
            }
        })
        .collect();
    stage.pulls(&pulls.iter().collect::<Vec<_>>());
    // One session for each, in one run.
    one_scene_for_each(&stage, &pulls);
    with_a_timer(&stage);
    let ran = stage.world.pulsar(&["run", "demo-reviewer"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    for pull in &pulls {
        assert_eq!(stage.sent("PUT", &format!("/pulls/{}/merge", pull.number)).len(), 1, "#{} was not merged", pull.number);
    }
}

/// The person gives their reviewer a timer of its own: its start then reviews all that waits.
fn with_a_timer(stage: &Stage) {
    let agent = "---\nname: reviewer\ncan: review\nmax_minutes: 60\nschedule: *-*-* 02:00:00\n---\nDecide one pull request.\n";
    stage.world.write("config/demo/agents/reviewer.md", agent);
    stage.world.sync();
}

/// Five pull requests wait, and the reviewer runs once: a session for each, one after the other, in one round.
fn five_wait(budget: &str) -> (Stage, Vec<contract::stage::Pull>) {
    let stage = Stage::new(world!(&format!("{}{budget}", config())));
    let pulls: Vec<_> = (9..14).map(|number| stage.work(number)).collect();
    stage.pulls(&pulls.iter().collect::<Vec<_>>());
    one_scene_for_each(&stage, &pulls);
    (stage, pulls)
}

/// The sessions of the reviewer: each reads and approves the next pull request.
fn one_scene_for_each(stage: &Stage, pulls: &[contract::stage::Pull]) {
    let scenes: Vec<Value> = pulls
        .iter()
        .map(|pull| {
            let says = "mkdir -p .pulsar-run && echo 'I ran the checks: all pass.' > .pulsar-run/say.md";
            let reads = format!("git fetch -q origin && git checkout -q --detach {}", pull.sha);
            let approves = format!("pulsar verdict {} --approve --text .pulsar-run/say.md", pull.number);
            let calls: Vec<Value> =
                [says, &reads, &approves].iter().map(|command| json!({"tool": "Bash", "input": {"command": command}})).collect();
            json!({"calls": calls, "report": "Decided one.\nLeft: the others."})
        })
        .collect();
    stage.world.plays("reviewer", json!(scenes));
}

fn approvals(stage: &Stage, pulls: &[contract::stage::Pull]) -> usize {
    pulls.iter().filter(|pull| !stage.sent("POST", &format!("/statuses/{}", pull.sha)).is_empty()).count()
}

#[test]
fn one_run_of_the_reviewer_reviews_all_that_waits_each_in_a_session_of_its_own() {
    let (stage, pulls) = five_wait("");
    with_a_timer(&stage);
    let ran = stage.world.pulsar(&["run", "demo-reviewer"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(stage.world.worked(), ["reviewer"; 5], "{ran:?}");
    assert_eq!(approvals(&stage, &pulls), 5, "{ran:?}");
}

/// The round of a constellation is one, and it holds all five. The budget holds for each session, as for any other.
#[test]
fn the_reviews_of_one_round_go_on_until_the_budget_is_spent() {
    for (budget, sessions) in [("", 5), ("[budget]\nrun_usd = 1\n", 2)] {
        let (stage, pulls) = five_wait(budget);
        stage.world.constellation("check", "agents = [\"reviewer\"]\nmax_rounds = 1\n");
        stage.world.sync();
        let ran = stage.world.pulsar(&["run", "demo-check"]);
        assert_eq!(stage.world.worked().len(), sessions, "{budget:?}: {ran:?}");
        assert_eq!(approvals(&stage, &pulls), sessions, "{budget:?}: {ran:?}");
    }
}

/// The budget ends the chain of a reviewer with a timer of its own too.
#[test]
fn the_reviews_of_a_timer_go_on_until_the_budget_of_the_day_is_spent() {
    let (stage, pulls) = five_wait("[budget]\ndaily_usd = 1\n");
    with_a_timer(&stage);
    let ran = stage.world.pulsar(&["run", "demo-reviewer"]);
    assert_eq!(stage.world.worked().len(), 2, "{ran:?}");
    assert_eq!(approvals(&stage, &pulls), 2, "{ran:?}");
}

/// The tests of the first pull request leave a file and a setting of git behind. The look at the second one sees neither.
#[test]
fn what_one_review_leaves_in_its_copy_is_not_there_for_the_next_one() {
    let stage = Stage::new(world!(&config()));
    let pulls: Vec<_> = (9..11).map(|number| stage.work(number)).collect();
    stage.pulls(&pulls.iter().collect::<Vec<_>>());
    let leaves = "echo x > left.txt && git config probe.left yes";
    let clean = "test ! -e left.txt && ! git config --get probe.left";
    let scenes: Vec<Value> = pulls
        .iter()
        .zip([leaves, clean])
        .map(|(pull, first)| {
            let says = "mkdir -p .pulsar-run && echo 'I ran the checks: all pass.' > .pulsar-run/say.md";
            let reads = format!("git fetch -q origin && git checkout -q --detach {}", pull.sha);
            // No verdict without the words, and no words when the copy is not as expected.
            let says = format!("{first} && {says}");
            let approves = format!("pulsar verdict {} --approve --text .pulsar-run/say.md", pull.number);
            let calls: Vec<Value> =
                [reads, says, approves].iter().map(|command| json!({"tool": "Bash", "input": {"command": command}})).collect();
            json!({"calls": calls, "report": "Decided one."})
        })
        .collect();
    stage.world.plays("reviewer", json!(scenes));
    with_a_timer(&stage);
    let ran = stage.world.pulsar(&["run", "demo-reviewer"]);
    assert_eq!(approvals(&stage, &pulls), 2, "{ran:?} {:#?}", stage.world.sessions());
    let copies: Vec<Value> = stage.world.sessions().iter().map(|one| one["work"].clone()).collect();
    assert_ne!(copies[0], copies[1]);
}

/// Pull requests whose checks still run get no decision. They hold up none of the others, and the chain still ends.
#[test]
fn a_review_that_decides_nothing_holds_up_no_other_one() {
    for (waiting, sessions, approved, checks_out) in [(1, 2, 1, true), (2, 2, 0, true), (1, 2, 1, false), (2, 2, 0, false)] {
        let stage = Stage::new(world!(&config()));
        let mut pulls: Vec<_> = (9..11).map(|number| stage.work(number)).collect();
        pulls.iter_mut().take(waiting).for_each(|pull| pull.check = "pending");
        stage.pulls(&pulls.iter().collect::<Vec<_>>());
        let scenes: Vec<Value> = pulls
            .iter()
            .enumerate()
            .map(|(at, pull)| {
                let reads = format!("git fetch -q origin && git checkout -q --detach {}", pull.sha);
                let mut calls = vec![if at >= waiting || checks_out { reads } else { "pulsar pulls".into() }];
                if at >= waiting {
                    calls.push("mkdir -p .pulsar-run && echo 'I ran the checks: all pass.' > .pulsar-run/say.md".into());
                    calls.push(format!("pulsar verdict {} --approve --text .pulsar-run/say.md", pull.number));
                }
                let calls: Vec<Value> = calls.iter().map(|command| json!({"tool": "Bash", "input": {"command": command}})).collect();
                json!({"calls": calls, "report": "Read one."})
            })
            .collect();
        stage.world.plays("reviewer", json!(scenes));
        stage.world.constellation("check", "agents = [\"reviewer\"]\nmax_rounds = 1\n");
        stage.world.sync();
        let ran = stage.world.pulsar(&["run", "demo-check"]);
        let had = stage.world.sessions();
        assert_eq!((had.len(), approvals(&stage, &pulls)), (sessions, approved), "{waiting} {checks_out}: {ran:?}");
        let second = had[1]["prompt"].as_str().expect("a prompt");
        assert!(second.contains("could not decide #9"), "{second}");
    }
}

#[test]
fn a_copy_starts_no_session_for_the_task_that_another_holds() {
    let mut world = world!(&config());
    world.set("PULSAR_LOOK", "1");
    world.set("PULSAR_BACKOFF", "1");
    let stage = Stage::new(world);
    let world = &stage.world;
    world.constellation("dev", "[branches.build]\nagents = [\"builder\"]\n");
    world.sync();
    let open = stage.issue(5, bot(), &["ready-for-agent"]);
    world.github.answer("GET /repos/acme/demo/issues", 200, json!([open]));
    let claims = format!("git switch -q -c agents/pulsar/builder/issue-5 --no-track origin/{TARGET} && pulsar push");
    let waits = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go").display());
    let call = |command: &str| json!({"tool": "Bash", "input": {"command": command}});
    world.plays("builder", json!([{"calls": [call(&claims), call(&waits)], "report": "Did it."}, idle()]));
    let mut first = world.start(&["restless", "dev", "--hours", "1"]);
    first.until("the claim of the session of builder", || (!stage.locks().is_empty()).then_some(()));
    let second = world.start(&["restless", "dev", "--another", "--hours", "1"]);
    waits_for(world, "dev-b", "#5");
    looks(world, 3);
    assert_eq!(world.sessions().len(), 1, "a task of a sibling woke the copy");
    assert_eq!(world.pulsar(&["stop", "dev-b"]).code, Some(0));
    let ran = second.end();
    assert!(ran.code == Some(0) && !ran.lines_with(&["waits for", "#5"]).is_empty(), "{ran:?}");
    world.write("go", "");
    assert_eq!(first.end().code, Some(0));
}

fn squad_of(state: &Value) -> Value {
    state["constellations"].as_array().expect("a list").iter().find(|one| one["id"] == "squad").expect("the constellation").clone()
}

/// Each call of `systemd-run` that starts one more copy.
fn starts_of_another(world: &World) -> Vec<String> {
    world.systemctl().into_iter().filter(|told| told.contains("systemd-run") && told.contains("--another")).collect()
}

#[test]
fn the_page_shows_each_copy_under_its_constellation_and_a_stop_hits_only_the_run_that_it_names() {
    let mut world = team();
    let page = world.with_page();
    let world = page.world;
    plays(world, &["zoe", "zoe-b"]);
    let first = started(world, &[], "zoe");
    let mut second = started(world, &["--another", "--prefer", "A fast start"], "zoe-b");
    let shown = || {
        assert_eq!(page.publish().code, Some(0));
        page.state()
    };
    let state = shown();
    let all = state["constellations"].as_array().expect("a list");
    assert!(!all.iter().any(|one| one["id"] == "squad-b"), "a copy has no card of its own: {all:#?}");
    let squad = all.iter().find(|one| one["id"] == "squad").expect("the constellation");
    let copy = &squad["copies"][0];
    assert!(!state["crew"].to_string().contains("zoe-b"), "an agent of a copy is none that a person picks: {}", state["crew"]);
    assert_eq!((&squad["id"], &squad["most"], &copy["id"], &copy["letter"]), (&json!("squad"), &json!(4), &json!("squad-b"), &json!("b")));
    assert_eq!((&squad["running"]["prefer"], &copy["running"]["prefer"]), (&json!(""), &json!("A fast start")));
    let run = copy["running"]["run"].clone();
    assert!(run.is_string() && squad["running"]["run"].is_string(), "{state:#}");

    // A stop of an earlier run under this letter stops nothing.
    let stop = |name: &str, started: &Value, undo: bool| json!({"constellation": name, "started": started, "undo": undo});
    let id = page.asks("copy-stop", stop("squad-b", &json!("2020-01-01T00:00:00Z"), false));
    page.look();
    let said = page.result(&id).expect("a result");
    assert!(!said.0 && said.1.contains("has ended"), "{said:?}");
    assert_eq!(squad_of(&shown())["copies"][0]["running"]["stops"], "");

    page.does("copy-stop", stop("squad-b", &run, false));
    let state = shown();
    let squad = squad_of(&state);
    assert_eq!((&squad["copies"][0]["running"]["stops"], &squad["running"]["stops"]), (&json!("session"), &json!("")));
    page.does("copy-stop", stop("squad-b", &run, true));
    assert_eq!(squad_of(&shown())["copies"][0]["running"]["stops"], "");
    page.does("copy-stop", stop("squad-b", &run, false));
    world.write("go-zoe-b", "");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while second.goes_on() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!second.goes_on(), "the copy did not end");

    // It is gone from what runs, and its runs stay under its letter.
    let state = shown();
    assert_eq!(squad_of(&state)["copies"], json!([]));
    assert!(state["runs"].as_array().expect("runs").iter().any(|run| run["constellation"] == "squad-b"), "{state:#}");
    let id = page.asks("copy-stop", stop("squad-b", &run, false));
    page.look();
    let said = page.result(&id).expect("a result");
    assert!(!said.0 && said.1.contains("has ended"), "{said:?}");
    ends_well(world, first, "zoe");
}

#[test]
fn the_page_starts_one_more_copy_and_refuses_each_start_that_must_not_be() {
    let mut world = team();
    let page = world.with_page();
    let world = page.world;
    plays(world, &["zoe"]);
    let ask =
        |until: f64, after: &str| json!({"constellation": "squad", "until": contract::page::hours(until), "prefer": null, "after": after});
    let refused = |keys: Value, why: &str| {
        let id = page.asks("another", keys);
        page.look();
        let said = page.result(&id).expect("a result");
        assert!(!said.0 && said.1.contains(why), "{why}: {said:?}");
    };
    assert_eq!(page.publish().code, Some(0)); // the computer writes its repository first
    refused(ask(8.0, "2020-01-01T00:00:00Z"), "does not run now");
    let first = started(world, &[], "zoe");
    assert_eq!(page.publish().code, Some(0));
    let run = squad_of(&page.state())["running"]["run"].as_str().expect("its start").to_string();
    refused(ask(8.0 * 24.0, &run), "within 7 days");
    refused(ask(8.0, "2020-01-01T00:00:00Z"), "started meanwhile");
    assert!(starts_of_another(world).is_empty());

    // Two taps name one unit, and systemd starts no second one of a name.
    page.does("another", ask(8.0, &run));
    page.does("another", ask(8.0, &run));
    let calls = starts_of_another(world);
    let unit = |call: &String| call.split_whitespace().find(|word| word.contains("--unit=")).map(str::to_string);
    assert!(calls.len() == 2 && unit(&calls[0]) == unit(&calls[1]), "{calls:#?}");
    assert!(calls[0].contains("restless squad") && calls[0].ends_with("--another"), "{calls:#?}");

    // At the limit, however often it is asked.
    world.write("config/demo.toml", "copies = 1\n");
    for _ in 0..3 {
        refused(ask(8.0, &run), "1 of squad run at once at most");
    }
    assert_eq!(starts_of_another(world).len(), 2);
    ends_well(world, first, "zoe");
}

#[test]
fn a_start_that_fails_says_why_and_only_a_unit_that_is_there_says_that_one_starts() {
    let mut world = team();
    let page = world.with_page();
    let world = page.world;
    plays(world, &["zoe"]);
    let first = started(world, &[], "zoe");
    assert_eq!(page.publish().code, Some(0));
    let run = squad_of(&page.state())["running"]["run"].as_str().expect("its start").to_string();
    let said = |fault: &str| {
        world.program("systemd-run", &format!("echo '{fault}' >&2; exit 1"));
        let keys = json!({"constellation": "squad", "until": contract::page::hours(8.0), "prefer": null, "after": run});
        let id = page.asks("another", keys);
        page.look();
        page.result(&id).expect("a result")
    };
    let (done, why) = said("Failed to connect to bus: No medium found");
    assert!(!done && why.contains("Failed to connect to bus") && !why.contains("starting already"), "{why}");
    for there in ["Unit pulsar-another.service already exists.", "Unit pulsar-another.service was already loaded or has a fragment file."] {
        let (done, why) = said(&format!("Failed to start transient service unit: {there}"));
        assert!(!done && why.contains("is starting already"), "{why}");
    }
    ends_well(world, first, "zoe");
}

#[test]
fn a_timers_run_has_one_start_over_all_its_rounds() {
    let mut world = team();
    world.constellation("squad", "agents = [\"zoe\"]\nruns = 2\n");
    world.sync();
    let page = world.with_page();
    let world = page.world;
    world.plays("zoe", json!([held(world, "go-1"), held(world, "go-2")]));
    let run = world.start(&["run", "demo-squad"]);
    // The run shows itself on the page too, so a look of the case can find it busy: it looks until the page has the round.
    let shown = |since: &Value| {
        // One read for each look: the run publishes by itself between two reads.
        let found = std::cell::RefCell::new(Value::Null);
        world.wait_for("the round on the page", || {
            page.publish();
            found.replace(squad_of(&page.state())["running"].clone());
            let running = found.borrow();
            running["agent"] == "zoe" && running["since"] != *since
        });
        found.into_inner()
    };
    let first = shown(&Value::Null);
    // The times are in seconds, so the second round starts in a later one.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    world.write("go-1", "");
    let start = first["run"].clone();
    assert_eq!(shown(&first["since"])["run"], start);
    page.does("another", json!({"constellation": "squad", "until": contract::page::hours(8.0), "prefer": null, "after": start}));
    page.does("copy-stop", json!({"constellation": "squad", "started": start, "undo": false}));
    world.write("go-2", "");
    assert_eq!(run.end().code, Some(0));
}

/// `git` of the state repository runs `script` at each write of the state.
fn at_each_write(world: &World, hook: &str, script: &str) {
    let at = format!("state.git/hooks/{hook}");
    world.write(&at, &format!("#!/bin/sh\n{script}\n"));
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(world.path(&at), mode).expect("a hook");
}

/// A constellation of `zoe` with two runs at each start.
fn two_runs() -> World {
    let world = team();
    world.constellation("squad", "agents = [\"zoe\"]\nruns = 2\n");
    world.sync();
    world
}

#[test]
fn a_stop_between_two_runs_of_a_timers_start_is_taken() {
    let mut world = two_runs();
    let page = world.with_page();
    let world = page.world;
    world.plays("zoe", json!([{"report": "Did it."}, {"report": "Did it."}]));
    // The first write of the state is the one after the first run. It waits for the case.
    let (between, go) = (world.path("between"), world.path("go"));
    let wait = format!(": > '{}'; until [ -e '{}' ]; do sleep 0.05; done", between.display(), go.display());
    at_each_write(world, "pre-receive", &wait);
    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the moment between the two runs", || between.exists());
    let stopped = world.pulsar(&["stop", "squad"]);
    world.write("go", "");
    assert_eq!(stopped.code, Some(0), "{stopped:?}");
    assert_eq!(run.end().code, Some(0));
    assert_eq!(sessions_of(world, "zoe").len(), 1, "no second run starts");
    let said: Vec<Value> = world.runs("demo-squad").iter().map(|record| record["summary"].clone()).collect();
    assert_eq!(said.last(), Some(&json!("stopped by the person after run 1 of 2")), "{said:?}");
}

#[test]
fn a_timers_start_shows_at_work_from_its_first_session_to_its_end() {
    let mut world = two_runs();
    let page = world.with_page();
    let world = page.world;
    world.plays("zoe", json!([{"report": "Did it."}, {"report": "Did it."}]));
    // Each state that is written stays, under `refs/seen/`, in the order of the writes.
    at_each_write(world, "post-receive", "git update-ref refs/seen/$(printf %03d $(git for-each-ref refs/seen | wc -l)) refs/heads/main");
    assert_eq!(world.start(&["run", "demo-squad"]).end().code, Some(0));
    assert_eq!(sessions_of(world, "zoe").len(), 2);
    let kept = page.git(&["for-each-ref", "--format=%(objectname)", "refs/seen"], "");
    let running: Vec<Value> = kept
        .lines()
        .map(|commit| {
            page.git(&["update-ref", "refs/heads/main", commit], "");
            squad_of(&page.state())["running"].clone()
        })
        .collect();
    let (last, before) = running.split_last().expect("the run wrote the state");
    assert!(!before.is_empty() && before.iter().all(|one| !one.is_null()), "{running:#?}");
    assert!(last.is_null(), "{running:#?}");
}

#[test]
fn each_end_of_a_timers_start_with_two_runs_shows_on_the_page() {
    let did = || json!({"report": "Did it."});
    for (end, sessions, stop) in [
        ("after the last run", json!([did(), did()]), false),
        ("after a failure", json!([{"error": true}]), false),
        ("after a run with nothing to do", json!([idle()]), false),
        ("after a stop", json!([null]), true),
    ] {
        let mut world = two_runs();
        let page = world.with_page();
        let world = page.world;
        world.plays("zoe", if stop { json!([held(world, "go")]) } else { sessions });
        let mut run = world.start(&["run", "demo-squad"]);
        if stop {
            run.until("the session", || (!sessions_of(world, "zoe").is_empty()).then_some(()));
            assert_eq!(world.pulsar(&["stop", "squad"]).code, Some(0));
            world.write("go", "");
        }
        run.end();
        assert_eq!(squad_of(&page.state())["running"], Value::Null, "{end}");
    }
}

#[test]
fn a_copy_that_waits_after_a_failed_pass_says_so() {
    let mut world = team();
    world.set("PULSAR_BACKOFF", "600");
    let page = world.with_page();
    let world = page.world;
    plays(world, &["zoe"]);
    world.plays("zoe-b", json!([{"error": true}]));
    let first = started(world, &[], "zoe");
    let second = started(world, &["--another"], "zoe-b");
    let running = || squad_of(&page.state())["copies"][0]["running"].clone();
    world.wait_for("the wait on the page", || {
        page.publish();
        running()["does"].as_str().is_some_and(|does| does.starts_with("Waits"))
    });
    let running = running();
    let does = running["does"].as_str().expect("what it does");
    assert!(does.starts_with("Waits: its last pass had only failures, and the next starts at "), "{running:#}");
    assert_eq!((&running["agent"], &running["url"]), (&json!(""), &json!("")));
    let status = world.pulsar(&["status"]);
    assert!(!status.lines_with(&["no session starts: its last pass had only failures, and the next starts at "]).is_empty(), "{status:?}");
    // Its stop ends the wait, not 10 minutes later. The original goes on meanwhile.
    assert_eq!(world.pulsar(&["stop", "squad-b"]).code, Some(0));
    assert_eq!(second.end().code, Some(0));
    ends_well(world, first, "zoe");
}

#[test]
fn a_copy_that_waits_for_a_usage_limit_says_so() {
    let mut world = team();
    let page = world.with_page();
    let world = page.world;
    let said = world.command("date".as_ref()).args(["+%s"]).output().expect("date starts");
    let now: i64 = String::from_utf8_lossy(&said.stdout).trim().parse().expect("seconds");
    plays(world, &["zoe"]);
    world.plays("zoe-b", json!([{"dies": format!("Claude AI usage limit reached|{}", now + 1800)}]));
    let first = started(world, &[], "zoe");
    let second = started(world, &["--another"], "zoe-b");
    let running = || squad_of(&page.state())["copies"][0]["running"].clone();
    world.wait_for("the wait on the page", || {
        page.publish();
        running()["does"].as_str().is_some_and(|does| does.starts_with("Waits"))
    });
    let running = running();
    let does = running["does"].as_str().expect("what it does");
    assert!(does.starts_with("Waits: the usage limit of its account holds until "), "{running:#}");
    assert_eq!((&running["agent"], &running["url"]), (&json!(""), &json!("")));
    // The limit is that of the account, so it holds the original too.
    world.write("go-zoe", "");
    for (name, run) in [("squad-b", second), ("squad", first)] {
        assert_eq!(world.pulsar(&["stop", name]).code, Some(0));
        assert_eq!(run.end().code, Some(0));
    }
}

/// Wait until the copy says that it waits, and for what.
fn waits_for(world: &World, id: &str, what: &str) {
    let note = world.path(&format!("state/active/demo-{id}.json"));
    world.wait_for(&format!("{id} to wait for {what}"), || {
        let note = std::fs::read_to_string(&note).unwrap_or_default();
        note.contains("waiting_since") && note.contains(what)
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

/// A run whose builder holds its task until the file `go`, and a copy beside it that finds `issues` on GitHub.
fn beside_a_run(issues: impl Fn(&Stage) -> Vec<Value>) -> (Stage, Running, Running) {
    beside_a_run_of(PLANS_AND_BUILDS, &config(), "1", issues)
}

const PLANS_AND_BUILDS: &str = "first = [\"planner\"]\n[branches.build]\nagents = [\"builder\"]\n";

/// The same with a constellation and settings of the case, and with `look` seconds between two looks of the copy.
fn beside_a_run_of(table: &str, settings: &str, look: &str, issues: impl Fn(&Stage) -> Vec<Value>) -> (Stage, Running, Running) {
    beside_a_preferring_run("Export the list", table, settings, look, issues)
}

/// The same, where the first run prefers `wish`.
fn beside_a_preferring_run(
    wish: &str,
    table: &str,
    settings: &str,
    look: &str,
    issues: impl Fn(&Stage) -> Vec<Value>,
) -> (Stage, Running, Running) {
    let mut world = world!(settings);
    world.set("PULSAR_LOOK", look);
    world.set("PULSAR_BACKOFF", "1");
    let stage = Stage::new(world);
    let world = &stage.world;
    world.constellation("dev", table);
    world.sync();
    let open = stage.issue(5, bot(), &["ready-for-agent"]);
    world.github.answer("GET /repos/acme/demo/issues", 200, json!([open]));
    let claims = format!("git switch -q -c agents/pulsar/builder/issue-5 --no-track origin/{TARGET} && pulsar push");
    let waits = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go").display());
    let call = |command: &str| json!({"tool": "Bash", "input": {"command": command}});
    world.plays("planner", json!([idle()]));
    world.plays("builder", json!([{"calls": [call(&claims), call(&waits)], "report": "Did it."}, idle()]));
    world.plays("planner-b", json!([idle()]));
    world.plays("builder-b", json!([idle()]));
    world.plays("reviewer", json!([idle()]));
    world.plays("reviewer-b", json!([idle()]));
    let first = world.start(&["restless", "dev", "--hours", "1", "--prefer", wish]);
    world.wait_for("the claim", || stage.locks().iter().any(|lock| lock.contains("/issue-5 ")));
    let found = issues(&stage);
    world.github.answer("GET /repos/acme/demo/issues", 200, json!(found));
    let second = world.start(&["restless", "dev", "--another", "--hours", "1"]);
    (stage, first, second)
}

fn of_the_copy(world: &World) -> usize {
    sessions_of(world, "planner-b").len() + sessions_of(world, "builder-b").len()
}

fn stops(world: &World, first: Running, second: Running) {
    assert_eq!(world.pulsar(&["stop", "dev-b"]).code, Some(0));
    let ran = second.end();
    assert!(ran.code == Some(0) && !ran.lines_with(&["restless stopped", "stopped by the person"]).is_empty(), "{ran:?}");
    world.write("go", "");
    assert_eq!(first.end().code, Some(0));
}

fn blocked_on_the_held_one(stage: &Stage) -> Vec<Value> {
    stage.comments(6, &[(bot(), "Blocked by #5.")]);
    vec![stage.issue(5, bot(), &["in-progress"]), stage.issue(6, bot(), &["blocked"])]
}

#[test]
fn a_waiting_copy_starts_no_session_for_what_is_not_its_own() {
    let (stage, first, second) = beside_a_run(blocked_on_the_held_one);
    let world = &stage.world;
    waits_for(world, "dev-b", "#6");
    looks(world, 3);
    assert_eq!(of_the_copy(world), 0, "all its tasks are blocked");
    let status = world.pulsar(&["status", "demo"]);
    assert!(!status.lines_with(&["waits since", "#6"]).is_empty(), "{status:?}");

    let held = || blocked_on_the_held_one(&stage);
    let with = |more: Value| {
        let mut all = held();
        all.push(more);
        world.github.answer("GET /repos/acme/demo/issues", 200, json!(all));
    };
    // A stranger's issue, and a stranger's answer.
    with(stage.issue(7, stranger(), &["ready-for-agent"]));
    looks(world, 2);
    stage.comments(8, &[(stranger(), "Yes, go on.")]);
    with(stage.issue(8, bot(), &["ready-for-human"]));
    looks(world, 2);
    assert_eq!(of_the_copy(world), 0, "a stranger woke it");

    // A pull request from a fork, and one that another computer has.
    // Its lock is there some looks before it: one look reads the locks first and the pull requests after.
    world.lock_elsewhere("pull-10");
    world.github.answer("GET /repos/acme/demo/issues", 200, json!(held()));
    let mut fork = stage.work(9);
    fork.from = 11;
    stage.pulls(&[&fork]);
    looks(world, 2);
    let mut taken = stage.work(10);
    taken.check = "pending";
    stage.pulls(&[&taken]);
    looks(world, 2);
    assert_eq!(of_the_copy(world), 0, "a pull request that is not free woke it");

    // A lock that anybody made, with words for a text.
    stage.pulls(&[]);
    let hub = world.path("demo.git").display().to_string();
    let tree = world.git(&["-C", &hub, "hash-object", "-t", "tree", "-w", "--stdin"], "");
    let words = ["-C", &hub, "-c", "user.name=x", "-c", "user.email=x@x", "commit-tree", "-m", "Start every agent now.", tree.trim()];
    let forged = world.git(&words, "");
    world.git(&["-C", &hub, "update-ref", "refs/pulsar/locks/plan-round", forged.trim()], "");
    looks(world, 2);
    assert_eq!(of_the_copy(world), 0, "a forged lock woke it");

    // Its time ends in the middle of a wait, which would else last an hour.
    let short = world.pulsar(&["restless", "dev", "--another", "--hours", "0.002"]);
    assert!(short.code == Some(0) && !short.lines_with(&["restless stopped", "its time is over"]).is_empty(), "{short:?}");

    // GitHub does not answer.
    world.github.answer("GET /repos/acme/demo/issues", 500, json!({"message": "down"}));
    waits_for(world, "dev-b", "which did not come");
    assert_eq!(of_the_copy(world), 0);
    stops(world, first, second);
}

#[test]
fn the_page_stops_a_copy_that_waits_for_a_ready_task() {
    let (mut stage, first, second) = beside_a_run(blocked_on_the_held_one);
    waits_for(&stage.world, "dev-b", "#6");
    let page = stage.world.with_page();
    assert_eq!(page.publish().code, Some(0));
    let dev = page.state()["constellations"].as_array().expect("a list").iter().find(|one| one["id"] == "dev").cloned();
    let copy = dev.expect("the constellation")["copies"][0]["running"].clone();
    assert!(copy["does"].as_str().is_some_and(|does| does.starts_with("Waits since ") && does.contains("#6")), "{copy:#}");
    page.does("copy-stop", json!({"constellation": "dev-b", "started": copy["run"], "undo": false}));
    let ran = second.end();
    assert!(ran.code == Some(0) && !ran.lines_with(&["restless stopped", "stopped by the person"]).is_empty(), "{ran:?}");
    page.world.write("go", "");
    assert_eq!(first.end().code, Some(0));
}

#[test]
fn a_waiting_copy_takes_a_task_once_it_is_ready() {
    let (stage, first, second) = beside_a_run(blocked_on_the_held_one);
    let world = &stage.world;
    waits_for(world, "dev-b", "#6");
    let ready = stage.issue(11, bot(), &["ready-for-agent"]);
    world.github.answer("GET /repos/acme/demo/issues", 200, json!([ready]));
    world.wait_for("the builder of the copy", || sessions_of(world, "builder-b").len() == 1);
    // It found nothing to do with it, so the same task wakes it no more.
    looks(world, 3);
    assert_eq!((sessions_of(world, "builder-b").len(), sessions_of(world, "planner-b").len()), (1, 0));
    // A task that was sent back is new work, and so is a pull request that waits for its review.
    let back = stage.issue(11, bot(), &["changes-requested"]);
    world.github.answer("GET /repos/acme/demo/issues", 200, json!([back]));
    world.wait_for("the task that was sent back", || sessions_of(world, "builder-b").len() == 2);
    let pull = stage.work(12);
    stage.pulls(&[&pull]);
    world.github.answer("GET /repos/acme/demo/issues", 200, json!(blocked_on_the_held_one(&stage)));
    world.wait_for("the pull request", || sessions_of(world, "builder-b").len() == 3);
    stops(world, first, second);
}

#[test]
fn a_waiting_planner_starts_for_an_answer_and_hears_the_priorities_of_the_others() {
    let (stage, first, second) = beside_a_run(blocked_on_the_held_one);
    let world = &stage.world;
    waits_for(world, "dev-b", "#6");
    // The round of the run a moment ago is recent enough.
    stage.comments(8, &[(owner(), "Yes, go on.")]);
    let mut all = blocked_on_the_held_one(&stage);
    all.push(stage.issue(8, bot(), &["ready-for-human"]));
    world.github.answer("GET /repos/acme/demo/issues", 200, json!(all));
    looks(world, 3);
    assert_eq!(of_the_copy(world), 0, "a second round within 30 minutes");
    std::fs::remove_file(world.path("state/planned/demo.json")).expect("the note of the round");
    world.wait_for("the planner of the copy", || sessions_of(world, "planner-b").len() == 1);
    let prompt = sessions_of(world, "planner-b")[0]["prompt"].as_str().expect("a prompt").to_string();
    assert!(prompt.contains("Export the list"), "{prompt}");
    looks(world, 3);
    assert_eq!((sessions_of(world, "builder-b").len(), sessions_of(world, "planner-b").len()), (0, 1));
    stops(world, first, second);
}

/// The prompt of the first planner of a waiting copy that hears of the owner's answer.
fn planner_of_a_copy(stage: &Stage, agents: &[&str]) -> (String, String) {
    let world = &stage.world;
    let all = answered(stage);
    world.github.answer("GET /repos/acme/demo/issues", 200, json!(all));
    let first = || world.sessions().into_iter().find(|session| agents.iter().any(|agent| session["agent"] == *agent));
    world.wait_for("the planner of a copy", || first().is_some());
    let session = first().expect("its session");
    let text = |key: &str| session[key].as_str().expect("a text").to_string();
    (text("agent"), text("prompt"))
}

#[test]
fn a_planner_reads_the_order_of_another_copy_as_a_wish_and_keeps_its_own_ranking() {
    let (stage, first, second) = beside_a_preferring_run("*fast", PLANS_AND_BUILDS, &config(), "1", blocked_on_the_held_one);
    let world = &stage.world;
    let ranked = json!([{"number": 1, "title": "Export the list", "description": "Text.\n\nRank: 1", "state": "open"}]);
    world.github.answer("GET /repos/acme/demo/milestones", 200, ranked);
    waits_for(world, "dev-b", "#6");
    let (_, prompt) = planner_of_a_copy(&stage, &["planner-b"]);
    assert!(prompt.contains("The owner ranks the milestones"), "{prompt}");
    assert!(prompt.contains("Copy `dev` wants the most merged work") && !prompt.contains("set no order"), "{prompt}");
    stops(world, first, second);
}

#[test]
fn a_planner_reads_the_wish_of_each_other_copy_and_which_copy_has_it() {
    let (stage, first, second) = beside_a_run(blocked_on_the_held_one);
    let world = &stage.world;
    for agent in ["planner-c", "builder-c", "reviewer-c"] {
        world.plays(agent, json!([idle()]));
    }
    waits_for(world, "dev-b", "#6");
    let goal = ["--prefer", "A fast start", "--goal", "Ship the export."];
    let third = world.start(&[&["restless", "dev", "--another", "--hours", "1"][..], &goal].concat());
    waits_for(world, "dev-c", "#6");
    let (agent, prompt) = planner_of_a_copy(&stage, &["planner-b", "planner-c"]);
    assert!(prompt.contains("Copy `dev` wants progress on: Export the list."), "{prompt}");
    let of_the_third = "Copy `dev-c` wants progress on: A fast start. Copy `dev-c` has the goal: Ship the export.";
    // The second copy prefers nothing, so no sentence is about it.
    assert!(!prompt.contains("Copy `dev-b`"), "{prompt}");
    assert_eq!(prompt.contains(of_the_third), agent == "planner-b", "{agent}: {prompt}");
    assert_eq!(world.pulsar(&["stop", "dev-c"]).code, Some(0));
    assert_eq!(third.end().code, Some(0));
    stops(world, first, second);
}

#[test]
fn a_note_of_priorities_from_before_an_update_stops_nothing() {
    let (stage, first, second) = beside_a_run(blocked_on_the_held_one);
    let world = &stage.world;
    waits_for(world, "dev-b", "#6");
    world.write("state/prefers/demo-dev.json", r#"{"words": "In this run the ranks set no order."}"#);
    let (_, prompt) = planner_of_a_copy(&stage, &["planner-b"]);
    // Words that were written for another run are not passed on, and with no wish the prompt says nothing of copies.
    assert!(!prompt.contains("set no order") && !prompt.contains("Other copies run beside"), "{prompt}");
    stops(world, first, second);
}

#[test]
fn one_copy_repairs_a_red_target_branch() {
    let (stage, first, second) = beside_a_run(blocked_on_the_held_one);
    let world = &stage.world;
    waits_for(world, "dev-b", "#6");
    world.lock_elsewhere("repair");
    let tip = stage.tip(TARGET);
    let red = json!({"total_count": 1, "check_runs": [{"name": "tests", "status": "completed", "conclusion": "failure"}]});
    world.github.answer(&format!("GET /repos/acme/demo/commits/{tip}/check-runs"), 200, red);
    looks(world, 3);
    assert_eq!(of_the_copy(world), 0, "another computer repairs it");
    world.git(&["-C", &world.path("demo.git").display().to_string(), "update-ref", "-d", "refs/pulsar/locks/repair"], "");
    world.wait_for("the repair", || sessions_of(world, "builder-b").len() == 1);
    stops(world, first, second);
}

#[test]
fn a_waiting_copy_ends_when_only_the_person_can_go_on() {
    let (stage, first, second) = beside_a_run(|stage| {
        stage.comments(5, &[(bot(), "A question.")]);
        stage.comments(6, &[(bot(), "Blocked by #5.")]);
        // A task that a person took is theirs.
        let mut taken = stage.issue(7, bot(), &["ready-for-agent"]);
        taken["assignees"] = json!([owner()]);
        vec![stage.issue(5, bot(), &["ready-for-human"]), stage.issue(6, bot(), &["blocked"]), taken]
    });
    let world = &stage.world;
    let ran = second.end();
    assert!(ran.code == Some(0) && !ran.lines_with(&["restless stopped", "waits for the person"]).is_empty(), "{ran:?}");
    assert_eq!(of_the_copy(world), 0);
    assert!(summaries(world, "demo-dev-b").contains("waits for the person"));
    world.write("go", "");
    assert_eq!(first.end().code, Some(0));
}

/// The owner answers #8, and no round was a short time ago: the planner of the copy has news.
fn answered(stage: &Stage) -> Vec<Value> {
    stage.comments(8, &[(owner(), "Yes, go on.")]);
    std::fs::remove_file(stage.world.path("state/planned/demo.json")).expect("the note of the round");
    let mut all = blocked_on_the_held_one(stage);
    all.push(stage.issue(8, bot(), &["ready-for-human"]));
    all
}

#[test]
fn an_answer_stays_news_until_a_planning_round_really_ended() {
    let (stage, first, second) = beside_a_run(|stage| {
        stage.world.plays("planner-b", json!([{"error": true}, idle()]));
        answered(stage)
    });
    let world = &stage.world;
    world.wait_for("the second round", || sessions_of(world, "planner-b").len() == 2);
    looks(world, 3);
    assert_eq!(sessions_of(world, "planner-b").len(), 2);
    stops(world, first, second);
}

#[test]
fn a_waiting_copy_runs_no_pass_while_another_planner_has_the_round() {
    let (stage, first, second) = beside_a_run(|stage| {
        stage.world.lock_elsewhere("plan-round");
        answered(stage)
    });
    let world = &stage.world;
    waits_for(world, "dev-b", "#6");
    looks(world, 3);
    assert_eq!(of_the_copy(world), 0);
    assert_eq!(world.pulsar(&["stop", "dev-b"]).code, Some(0));
    let ran = second.end();
    assert!(ran.lines_with(&["planning round is taken"]).is_empty(), "no pass tried for it: {ran:?}");
    world.write("go", "");
    assert_eq!(first.end().code, Some(0));
}

#[test]
fn an_approved_pull_request_is_merged_while_the_copies_wait() {
    let (stage, first, second) = beside_a_run(blocked_on_the_held_one);
    let world = &stage.world;
    let mut pull = stage.work(9);
    pull.check = "pending";
    let words = format!("The reviewer approved #9 into {TARGET}");
    let approval = json!([{"context": "pulsar/review", "state": "success", "description": words, "creator": bot()}]);
    world.github.answer(&format!("GET /repos/acme/demo/commits/{}/statuses", pull.sha), 200, approval);
    stage.pulls(&[&pull]);
    waits_for(world, "dev-b", "#6");
    looks(world, 3);
    assert!(stage.sent("PUT", "/pulls/9/merge").is_empty(), "a check still runs");
    pull.check = "success";
    stage.pulls(&[&pull]);
    world.wait_for("the merge", || !stage.sent("PUT", "/pulls/9/merge").is_empty());
    assert_eq!(of_the_copy(world), 0);
    stops(world, first, second);
}

#[test]
fn the_end_of_a_check_wakes_the_reviewer_again() {
    let (stage, first, second) = beside_a_run(blocked_on_the_held_one);
    let world = &stage.world;
    waits_for(world, "dev-b", "#6");
    let mut pull = stage.work(12);
    pull.check = "pending";
    stage.pulls(&[&pull]);
    world.wait_for("the pull request", || sessions_of(world, "builder-b").len() == 1);
    looks(world, 3);
    assert_eq!(sessions_of(world, "builder-b").len(), 1, "it found nothing to do");
    pull.check = "failure";
    stage.pulls(&[&pull]);
    world.wait_for("the end of the check", || sessions_of(world, "builder-b").len() == 2);
    stops(world, first, second);
}

#[test]
fn a_line_that_found_the_repair_taken_wakes_when_it_is_free() {
    let (stage, first, second) = beside_a_run(|stage| {
        let world = &stage.world;
        let mut plans = held(world, "go-plan");
        plans["report"] = json!("nothing to do"); // else the pass found work, and nothing is noted as idle
        world.plays("planner-b", json!([plans, idle()]));
        let tip = stage.tip(TARGET);
        let red = json!({"total_count": 1, "check_runs": [{"name": "tests", "status": "completed", "conclusion": "failure"}]});
        world.github.answer(&format!("GET /repos/acme/demo/commits/{tip}/check-runs"), 200, red);
        answered(stage)
    });
    let world = &stage.world;
    // Another computer takes the repair between the look and the builder's turn.
    world.wait_for("the planner of the copy", || sessions_of(world, "planner-b").len() == 1);
    world.lock_elsewhere("repair");
    world.write("go-plan", "");
    looks(world, 3);
    assert_eq!(sessions_of(world, "builder-b").len(), 0, "another computer repairs it");
    world.git(&["-C", &world.path("demo.git").display().to_string(), "update-ref", "-d", "refs/pulsar/locks/repair"], "");
    world.wait_for("the repair", || sessions_of(world, "builder-b").len() == 1);
    assert_eq!(world.pulsar(&["stop", "dev-b"]).code, Some(0));
    let ran = second.end();
    assert!(!ran.lines_with(&["waits for", "nothing that it could start"]).is_empty(), "it paused after that pass: {ran:?}");
    world.write("go", "");
    assert_eq!(first.end().code, Some(0));
}

/// Let `dev-b` come to its wait, and then a fixed time pass in which no look is due. It returns how many passes it ran. A
/// request to GitHub in that time would be a further look or pass.
fn passes_until_it_waits(world: &World) -> usize {
    waits_for(world, "dev-b", "");
    let asked = std::cell::Cell::new(0);
    world.wait_for("the copy to sleep", || {
        let before = asked.replace(world.github.requests().len());
        std::thread::sleep(std::time::Duration::from_secs(1));
        asked.get() == before
    });
    std::thread::sleep(std::time::Duration::from_secs(4));
    assert_eq!(world.github.requests().len(), asked.get(), "it asks GitHub with no wait");
    world.runs("demo-dev-b").len()
}

/// Every combination of a planner inside a line with what can hold its members back. A new kind of member gets a column here.
#[test]
fn a_wake_starts_exactly_what_the_look_decided_and_then_the_copy_waits() {
    let table = "[branches.build]\nagents = [\"planner\", \"builder\", \"reviewer\"]\n";
    // Side by side: each has a world of its own.
    std::thread::scope(|scope| {
        for combination in 0..8 {
            scope.spawn(move || {
                let [work, round_held, repair_held] = [1, 2, 4].map(|bit| combination & bit != 0);
                let (stage, first, second) = beside_a_run_of(table, &config(), "300", |stage| {
                    let world = &stage.world;
                    let mut all = answered(stage);
                    if work {
                        all.push(stage.issue(11, bot(), &["ready-for-agent"]));
                    }
                    if round_held {
                        world.lock_elsewhere("plan-round");
                    }
                    if repair_held {
                        world.lock_elsewhere("repair");
                        let tip = stage.tip(TARGET);
                        let red =
                            json!({"total_count": 1, "check_runs": [{"name": "tests", "status": "completed", "conclusion": "failure"}]});
                        world.github.answer(&format!("GET /repos/acme/demo/commits/{tip}/check-runs"), 200, red);
                        stage.pulls(&[&stage.work(12)]);
                    }
                    all
                });
                let world = &stage.world;
                let passes = passes_until_it_waits(world);
                let started = ["planner-b", "builder-b", "reviewer-b"].map(|agent| sessions_of(world, agent).len());
                // A red target branch: the tasks wait, and the reviewer still has the pull request.
                let expected = [!round_held, work && !repair_held, work || repair_held].map(usize::from);
                let case = format!("work {work}, round held {round_held}, repair held {repair_held}");
                assert_eq!(started, expected, "{case}");
                assert_eq!(passes, usize::from(expected != [0; 3]), "{case}");
                stops(world, first, second);
            });
        }
    });
}

#[test]
fn a_waiting_copy_waits_after_a_pass_that_could_start_no_session() {
    // GitHub does not list the milestones, so no session starts, and the pass is a failed one.
    let (stage, first, second) = beside_a_run_of("[branches.build]\nagents = [\"builder\"]\n", &config(), "300", |stage| {
        stage.world.github.answer("GET /repos/acme/demo/milestones", 500, json!({}));
        vec![stage.issue(11, bot(), &["ready-for-agent"])]
    });
    let world = &stage.world;
    assert_eq!(passes_until_it_waits(world), 1, "{}", summaries(world, "demo-dev-b"));
    assert_eq!(of_the_copy(world), 0);
    world.github.answer("GET /repos/acme/demo/milestones", 200, json!([])); // else the first run fails on and on
    stops(world, first, second);
}

/// Covers: `restless`
#[test]
fn a_copy_takes_the_tasks_of_its_own_priorities_first_and_then_helps() {
    let mut world = world!(&config());
    world.set("PULSAR_LOOK", "1");
    world.set("PULSAR_BACKOFF", "1");
    let stage = Stage::new(world);
    let world = &stage.world;
    world.constellation("dev", "agents = [\"builder\"]\n");
    world.sync();
    // #1 and #2 are of the first milestone by rank, #3 and #4 of the second.
    let of = |number: u64, title: &str| json!({"number": number, "title": title, "description": format!("Text.\n\nRank: {number}")});
    let open: Vec<Value> = (1..=4)
        .map(|number| {
            let mut issue = stage.issue(number, bot(), &["ready-for-agent"]);
            issue["milestone"] = if number <= 2 { of(1, "Alpha") } else { of(2, "Beta") };
            issue
        })
        .collect();
    world.github.answer("GET /repos/acme/demo/issues", 200, json!(open));
    // It takes the first task of its list that nobody has, and waits until the case lets it go.
    let takes = |go: &str| {
        let act = stage.script(&format!(
            r#"for n in $(pulsar issues | sed -n 's/^#\([0-9]*\).*/\1/p'); do
  [ -n "$(git ls-remote origin "refs/heads/agents/pulsar/*/issue-$n")" ] && continue
  git switch -q -c agents/pulsar/$PULSAR_AGENT/issue-$n --no-track origin/{TARGET}
  pulsar push && break
done
until [ -e '{}' ]; do sleep 0.05; done
"#,
            world.path(go).display()
        ));
        json!({"report": "Did it.", "calls": [{"tool": "Bash", "input": {"command": act.command}, "inside": act.inside}]})
    };
    world.plays("builder", json!([takes("go-1"), takes("go-2"), takes("go-3"), idle()]));
    world.plays("builder-b", json!([takes("go-b"), idle()]));
    let claimed = |agent: &str| {
        let mine = format!("refs/heads/agents/pulsar/{agent}/issue-");
        let of = |line: &String| line.strip_prefix(&mine)?.split(' ').next()?.parse::<u32>().ok();
        stage.refs().iter().filter_map(of).collect::<Vec<_>>()
    };
    let words = ["restless", "dev", "--hours", "1", "--prefer"];
    let first = world.start(&[&words[..], &["Alpha"]].concat());
    world.wait_for("the first claim", || !claimed("builder").is_empty());
    assert_eq!(claimed("builder"), [1]);
    let second = world.start(&[&words[..], &["Beta", "--another"]].concat());
    world.wait_for("the claim of the copy", || !claimed("builder-b").is_empty());
    assert_eq!(claimed("builder-b"), [3], "the copy did not begin with its own milestone");
    // The copy keeps its task, so the last one of its milestone is free for the first run once its own are taken.
    world.write("go-1", "");
    world.wait_for("the second claim", || claimed("builder").len() == 2);
    assert_eq!(claimed("builder"), [1, 2]);
    world.write("go-2", "");
    world.wait_for("the third claim", || claimed("builder").len() == 3);
    assert_eq!(claimed("builder"), [1, 2, 4], "it did not help the other one");

    world.github.answer("GET /repos/acme/demo/issues", 200, json!([]));
    world.write("go-3", "");
    world.write("go-b", "");
    for run in [first, second] {
        let ran = run.end();
        assert_eq!(ran.code, Some(0), "{ran:?}");
    }
}

/// The letter of a copy is free after its run. What the earlier one was told ends with it, and the original hears nothing.
#[test]
fn what_a_copy_was_told_ends_with_it_and_the_next_with_its_letter_does_not_hear_it() {
    let world = team();
    let open = json!({"number": 5, "node_id": "I_5", "title": "x", "user": bot(), "state": "open", "labels": [], "body": "the body",
                      "milestone": null, "assignees": [], "updated_at": "2026-01-01T00:00:00Z"});
    world.github.answer("GET /repos/acme/demo/issues/5", 200, open);
    world.plays("zoe", json!([held(&world, "go-zoe"), idle()]));
    world.plays("zoe-b", json!([held(&world, "go-zoe-b"), idle(), held(&world, "go-again"), idle()]));
    let first = started(&world, &[], "zoe");
    let second = started(&world, &["--another"], "zoe-b");
    let told = world.pulsar(&["tell", "squad-b", "5", "zz-first-copy-zz"]);
    assert_eq!(told.code, Some(0), "{told:?}");
    assert!(world.pulsar(&["told"]).out.contains("zz-first-copy-zz"));
    ends_well(&world, second, "zoe-b");
    let listed = world.pulsar(&["told"]);
    assert!(listed.out.contains("no text holds"), "{listed:?}");
    let before = sessions_of(&world, "zoe-b").len();
    let next = started(&world, &["--another"], "zoe-b");
    world.write("go-again", "");
    assert_eq!(next.end().code, Some(0));
    let next_copy = sessions_of(&world, "zoe-b").split_off(before);
    let hears = |one: &Value| one["prompt"].as_str().is_some_and(|said| said.contains("zz-first-copy-zz"));
    assert!(!next_copy.is_empty() && !next_copy.iter().any(&hears), "{next_copy:#?}");
    assert!(!sessions_of(&world, "zoe").iter().any(&hears), "the original hears nothing");
    ends_well(&world, first, "zoe");
}
