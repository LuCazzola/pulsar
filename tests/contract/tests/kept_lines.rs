//! What the lines of a constellation refuse and stop. A line has agents of its own and a label for its tasks.
use contract::world::ACME;
use contract::{World, world};
use serde_json::{Value, json};

const SQUAD: &str =
    "first = [\"zoe\"]\n[branches.build]\nagents = [\"max\"]\n[branches.research]\nmark = \"explore\"\nagents = [\"ann\"]\n";

fn team() -> World {
    let world = world!();
    for name in ["zoe", "max", "ann"] {
        world.agent(name, "code");
    }
    world.constellation("squad", SQUAD);
    world.sync();
    world
}

/// A task of the owner that waits for an agent.
fn task(number: u32, mark: &str) -> Value {
    let labels: Vec<Value> = ["ready-for-agent", mark].iter().filter(|name| !name.is_empty()).map(|name| json!({"name": name})).collect();
    json!({"number": number, "title": "A task", "state": "open", "body": "", "labels": labels, "assignees": [], "assignee": null,
           "user": {"login": "acme", "id": 1, "type": "User"}, "node_id": format!("I_{number}"),
           "html_url": format!("https://github.com/acme/demo/issues/{number}")})
}

#[test]
fn a_wrong_table_of_lines_stops_the_sync_with_its_reason() {
    let world = team();
    // A state label that azimuth renames here is no mark either.
    world.merge(ACME, &[(".skills/azimuth/azimuth.toml", "[labels]\nblocked = \"waiting\"\n")]);
    for (table, why) in [
        (SQUAD.replace("mark = \"explore\"\n", ""), "same mark, or none"),
        (SQUAD.replace("\"explore\"", "\"in-review\""), "a label of its own"),
        (SQUAD.replace("\"explore\"", "\"waiting\""), "a label of its own"),
        (SQUAD.replace("[branches.build]", "agents = [\"max\"]\n[branches.build]"), "`agents` and `loop` go away"),
        (SQUAD.replace("[\"ann\"]", "[\"nobody\"]"), "no agent 'nobody'"),
        (SQUAD.replace("[\"ann\"]", "[\"ann:none\"]"), "no method 'none'"),
        ("agents = [\"max\"]\nfirst = [\"zoe\"]\n".to_string(), "`first` needs"),
    ] {
        world.constellation("squad", &table);
        let ran = world.pulsar(&["sync"]);
        assert!(ran.code != Some(0) && format!("{}{}", ran.out, ran.err).contains(why), "no `{why}`: {ran:?}");
    }
}

/// The line that follows the first agents is part of the round. A stop at once lets no line start.
#[test]
fn a_stop_after_the_round_lets_one_line_work_and_no_second() {
    for (stop, wanted) in [(&["stop", "squad", "--round"][..], &["zoe", "max"][..]), (&["stop", "squad"], &["zoe"])] {
        let world = team();
        world.github.answer("GET /repos/acme/demo/issues", 200, json!([task(5, ""), task(6, "explore")]));
        let held = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go").display());
        world.plays("zoe", json!([{"report": "Did it.", "calls": [{"tool": "Bash", "input": {"command": held}}]}]));
        for name in ["max", "ann"] {
            world.plays(name, json!([{"report": "nothing to do"}]));
        }
        let run = world.start(&["restless", "squad", "--hours", "1"]);
        world.wait_for("the first session", || world.sessions().len() == 1);
        let stopped = world.pulsar(stop);
        assert_eq!(stopped.code, Some(0), "{stopped:?}");
        world.write("go", "");
        let ran = run.end();
        assert_eq!((ran.code, world.worked()), (Some(0), wanted.iter().map(ToString::to_string).collect()), "{stop:?}: {ran:?}");
    }
}

#[test]
fn a_session_takes_no_task_of_another_line() {
    let world = team();
    world.github.answer("GET /repos/acme/demo/issues", 200, json!([task(5, ""), task(6, "explore")]));
    world.github.answer("GET /repos/acme/demo/issues/6", 200, task(6, "explore"));
    let take = json!({"tool": "Bash", "input": {"command": "gh issue edit 6 --add-label in-progress"}});
    world.plays("max", json!([{"report": "nothing to do", "calls": [take]}]));
    for name in ["zoe", "ann"] {
        world.plays(name, json!([{"report": "nothing to do"}]));
    }
    let ran = world.pulsar(&["run", "demo-squad"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let sessions = world.sessions();
    let max = sessions.iter().find(|session| session["agent"] == "max").expect("max worked");
    let refusal = max["calls"][0]["refusal"].as_str().unwrap_or("");
    assert!(refusal.contains("another line of agents takes it"), "{max:#}");
}
