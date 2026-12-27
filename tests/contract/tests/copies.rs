//! Copies of a constellation side by side: `restless --another`.
use contract::github::bot;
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
/// shows what each of them said. `go` are the files that let their held sessions end.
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
            for file in go {
                world.write(file, "");
            }
            let said: Vec<_> = runs.into_iter().map(Running::end).collect();
            // A copy that was only slow has come by now, so name those that never did.
            let never = Some(lacks()).filter(|never| !never.is_empty()).unwrap_or(missing);
            panic!("still not: {}. The runs said {said:#?}", never.join(", "));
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
    let stage = Stage::new(world!(&config()));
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
        let mut run = world.start(&words(if at == 0 { &[] } else { &["--another"] }));
        run.until(&format!("the session of {agent}"), || (!sessions_of(world, agent).is_empty()).then_some(()));
        runs.push(run);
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
    let mut steps = vec![stage.file(".pulsar-run/say.md", "I ran the checks: all pass.")];
    for pull in &pulls {
        steps.push(stage.reads(&pull.sha));
        steps.push(does(format!("pulsar verdict {} --approve --text .pulsar-run/say.md", pull.number)));
    }
    stage.session("reviewer", steps);
    for pull in &pulls {
        assert_eq!(stage.sent("PUT", &format!("/pulls/{}/merge", pull.number)).len(), 1, "#{} was not merged", pull.number);
    }
}

#[test]
fn a_copy_starts_no_session_for_the_task_that_another_holds() {
    let stage = Stage::new(world!(&config()));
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
    let second = world.pulsar(&["restless", "dev", "--another", "--hours", "1"]);
    assert!(second.code == Some(0) && !second.lines_with(&["build", "nothing waits"]).is_empty(), "{second:?}");
    assert_eq!(world.sessions().len(), 1, "{second:?}");
    world.write("go", "");
    assert_eq!(first.end().code, Some(0));
}
