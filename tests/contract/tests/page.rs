//! The computer's side of the control page: the state that goes out, the requests that come in, questions, talks, and
//! what an agent shows. `attacks/requests.rs` has the requests that are refused.
#![recursion_limit = "256"] // the contract of `state.json` is one large `json!`
use contract::page::{Page, STATE_REPOSITORY, acme, hours, misfits};
use contract::{World, world};
use serde_json::{Value, json};

// --- the contract of state.json -----------------------------------------------

/// The keys of `state.json` and their types, as `web/` reads them. `contract::page::misfits` says how to read this.
fn contract() -> Value {
    let said = json!([{"who": "text", "text": "text", "when": "time"}]);
    let chart = json!({"type": "text", "unit": "text", "x": ["text"], "series": [{"name": "text", "values": ["number"], "main?": "yes or no"}]});
    let medium = json!({"any of": [
        "null",
        {"kind": "text", "alt": "text", "file": "text"},
        {"kind": "text", "alt": "text", "before": "text", "after": "text"},
        {"kind": "text", "alt": "text", "chart": chart},
    ]});
    let options = json!([{"text": "text", "effect": "text"}]);
    let number = json!({"any of": ["null", "number"]});
    let time = json!({"any of": ["null", "time"]});
    json!({
        "v": "whole", "written": "time", "repo": "text", "runner": "text", "paused": "yes or no",
        "computers": [{"id": "text", "name": "text", "serves": "yes or no", "seen": "time"}],
        "troubles": [{"text": "text", "since": "time"}],
        "available": {
            "agents": [{"id": "text", "name": "text", "ready": "yes or no", "why_not": "text", "efforts": ["text"], "models": [{"id": "text", "name": "text"}]}],
            "accounts": [{"id": "text", "name": "text"}],
        },
        "asks": [{"id": "text", "kind": "text", "title": "text", "context": ["text"], "options": options, "best": number, "url": "text", "asked": "time",
                  "head": "text", "media": medium}],
        "constellations": [{
            "id": "text", "own": "yes or no", "changed": "yes or no", "does": "text", "on": "yes or no", "by_hand": "yes or no", "schedule": "text", "timezone": "text",
            "next": time, "rounds": "whole", "loop": ["text"], "first?": ["text"], "lines?": [{"id": "text", "mark": "text", "agents": ["text"]}],
            "agents": [{"id": "text", "harness": "text", "model": "text", "effort": "text", "method": "text", "methods": ["text"], "max_minutes": "whole", "max_tasks": "whole"}],
            "running": {"any of": ["null", {"agent": "text", "since": "time", "does": "text", "url": "text", "restless_until": time, "stopping": "yes or no", "stops": "text"}]},
        }],
        "crew": [{"id": "text", "can": "text", "does": "text"}],
        "removed": ["text"],
        "milestones": [{"number": "whole", "short": "text", "title": "text", "plain": "text", "done_when": ["text"], "done": "whole", "total": "whole", "due": "day or empty",
                        "rank": "whole", "url": "text"}],
        "tasks": [{"number": "whole", "title": "text", "state": "text", "url": "text", "by": "text", "mark?": "text"}],
        "merged": [{"number": "whole", "title": "text", "when": "time", "url": "text"}],
        "runs": [{"constellation": "text", "started": "time", "ended": time, "outcome": "text", "line": "text", "cost_usd": number,
                  "sessions": [{"agent": "text", "line": "text", "cost_usd": number}]}],
        "report": [{"constellation": "text", "line": "text",
                    "items": [{"id": "text", "title": "text", "text": "text", "state": "text", "number": "whole", "url": "text", "media": medium, "say": said}]}],
        "talks": [{
            "id": "text", "about": "text", "wish": "text", "status": "text", "count": "whole", "why": "text",
            "ask": {"any of": ["null", {"kind": "text", "title": "text", "why": "text", "options": options, "best": number}]},
            "draft": {"any of": ["null", {"short": "text", "plain": "text", "done_when": ["text"], "due": "day or empty", "tasks": "whole", "title": "text", "outcome": "text",
                                          "parts": [{"name": "text", "lines": ["text"]}]}]},
        }],
        "results": [{"id": "text", "ok": "yes or no", "text": "text", "when": "time", "by": "text", "do": "text", "sum": "text"}],
        "jobs": [{"id": "text", "issue": "whole", "place": "text", "state": "text", "gpus": "whole", "progress": {"any of": ["null", ["whole"]]}, "asked": "text", "started": "text",
                  "ended": "text", "hours": "number", "files": "whole", "name": "text", "note": "text", "stopping": "yes or no", "most": "number", "say": said,
                  "thinking": "yes or no", "why": "text"}],
        "places": [{"name": "text", "kind": "text", "about": "text", "jobs": "whole", "jobs_most": "number", "gpus": [{"name": "text", "gb": "number", "taken": "yes or no"}],
                    "away": "text", "needs_login": "yes or no", "ready": "yes or no"}],
    })
}

/// The state, which must fit the contract. `inside` names lists that must hold something, so that the case looked there.
fn state_with(page: &Page, inside: &[&str]) -> Value {
    let (state, mut seen) = (page.state(), Vec::new());
    let wrong = misfits(&state, &contract(), "state", &mut seen);
    assert!(wrong.is_empty(), "state.json does not fit the contract:\n{}", wrong.join("\n"));
    let empty: Vec<_> = inside.iter().filter(|path| !seen.iter().any(|one| one == *path)).collect();
    assert!(empty.is_empty(), "nothing in {empty:?}: {state:#}");
    state
}

/// One entry of a list in the state.
fn entry<'a>(list: &'a Value, key: &str, value: impl Into<Value>) -> &'a Value {
    let value = value.into();
    list.as_array().and_then(|all| all.iter().find(|one| one[key] == value)).unwrap_or_else(|| panic!("no {key} {value} in {list:#}"))
}

/// A whole picture of one point.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn bash(command: &str) -> Value {
    json!({"tool": "Bash", "input": {"command": command}})
}

/// Whether each call of the last session of `agent` passed.
fn passed(world: &World, agent: &str) -> Vec<bool> {
    let sessions = world.sessions();
    let last = sessions.iter().rfind(|session| session["agent"] == agent).expect("a session");
    last["calls"].as_array().expect("its calls").iter().map(|call| call["allowed"] == true && call["result"]["ok"] == true).collect()
}

/// A job of this project that runs at the place `near`. `tests/contract` starts real ones with #15: here lies its record.
fn job(world: &World, id: &str, project: &str) {
    let place = "kind = \"here\"\nprojects = [\"acme/demo\"]\nabout = \"The computer below the desk\"\n[box]\nkind = \"bwrap\"\n[limits]\nhours = 5\n";
    world.write("config/places/near.toml", place);
    std::fs::set_permissions(world.path("config/places"), std::os::unix::fs::PermissionsExt::from_mode(0o700)).expect("a private folder");
    let record = json!({"id": id, "asked": hours(-2.0), "started": hours(-1.0), "name": "train the model", "run": ["python", "train.py"], "results": "out", "hours": 4,
                        "repo": project, "project": format!("acme/{project}"), "issue": 7, "place": "near", "state": "running", "note": "", "progress": [40, 100],
                        "tail": "step 40 of 100\nThe person wants a stop."});
    world.write(&format!("state/jobs/{id}/job.json"), &record.to_string());
}

#[test]
fn the_state_has_the_keys_of_the_contract() {
    let mut world = world!();
    world.with_work();
    job(&world, "j0123abcd", "demo");
    let page = world.with_page();
    let world = page.world;
    let shows = format!("echo {PNG} | base64 -d > a.png && pulsar show a.png --task 5 --title 'The new list' --text 'The list is short now.'");
    world.plays("builder", json!([{"calls": [bash(&shows)], "report": "Built it."}]));
    let ran = page.pulsar(&["run", "demo-nightly"]);
    assert_eq!((ran.code, passed(world, "builder")), (Some(0), vec![true]), "{ran:?} {:#?}", world.sessions().last());
    page.does("milestone-due", json!({"number": 3, "due": "2099-03-01"}));
    let state = state_with(
        &page,
        &[
            "state.computers", "state.available.agents", "state.available.agents[].models", "state.available.agents[].efforts", "state.asks", "state.asks[].context",
            "state.asks[].options", "state.constellations", "state.constellations[].agents", "state.constellations[].agents[].methods", "state.constellations[].loop",
            "state.constellations[].first", "state.constellations[].lines", "state.constellations[].lines[].agents", "state.crew", "state.milestones",
            "state.milestones[].done_when", "state.tasks", "state.merged", "state.runs", "state.runs[].sessions", "state.report", "state.report[].items", "state.results",
            "state.jobs", "state.places",
        ],
    );
    assert_eq!((&state["v"], &state["repo"], &state["paused"]), (&json!(1), &json!("acme/demo"), &json!(false)));
    assert_eq!(state["computers"][0]["seen"], state["written"]);
    let nightly = entry(&state["constellations"], "id", "nightly");
    assert_eq!((&nightly["schedule"], &nightly["timezone"], &nightly["running"]), (&json!("*-*-* 01:00:00"), &json!("Europe/Rome"), &Value::Null));
    assert_eq!(entry(&state["runs"], "constellation", "nightly")["outcome"], "ok");
    assert_eq!(entry(&state["merged"], "number", 30)["title"], "feat: the list is short");
    assert_eq!(entry(&state["asks"], "id", "issue-5")["title"], "May I add a package?");
    let merge = entry(&state["asks"], "id", "merge-20");
    assert_eq!((&merge["kind"], &merge["head"]), (&json!("merge"), &json!(format!("{:040x}", 20))));
    assert_eq!(page.git(&["rev-list", "--count", "main"], ""), "1", "the state is one commit that is replaced");

    // A key that is missing, one too many and one of another type: each does not fit.
    for change in [
        (|state: &mut Value| drop(state.as_object_mut().expect("an object").remove("troubles"))) as fn(&mut Value),
        |state| state["jobs"][0]["command"] = json!("python train.py"),
        |state| state["tasks"][0]["number"] = json!("5"),
        |state| drop(state["asks"][0].as_object_mut().expect("an object").remove("head")),
        |state| drop(state["runs"][0]["sessions"][0].as_object_mut().expect("an object").remove("agent")),
        |state| state["constellations"][0]["agents"][0]["text"] = json!("You work."),
    ] {
        let mut other = state.clone();
        change(&mut other);
        assert_eq!(misfits(&other, &contract(), "state", &mut Vec::new()).len(), 1);
    }
}

#[test]
fn the_state_goes_to_a_private_repository_of_its_own_only() {
    let mut world = world!();
    let page = world.with_page();
    let about = |about: Value| page.world.github.hosted(|page| page.about = Some(about));
    let private = json!({"id": 20, "full_name": STATE_REPOSITORY, "private": true});
    for other in [
        json!({"id": 20, "full_name": STATE_REPOSITORY, "private": false}),
        json!({"id": 20, "full_name": STATE_REPOSITORY}),
        json!({"id": 20, "full_name": "other/place", "private": true}),
    ] {
        about(other.clone());
        assert_eq!((page.publish().code, page.files()), (Some(1), vec![]), "{other}");
    }
    about(private);
    page.push(&acme(), &[("README.md".into(), "# My notes\n".into()), ("notes.txt".into(), "mine".into())]);
    let before = page.git(&["rev-parse", "main"], "");
    assert_eq!(page.publish().code, Some(1), "somebody's own files were replaced");
    assert_eq!(page.git(&["rev-parse", "main"], ""), before);
    page.git(&["update-ref", "-d", "refs/heads/main"], "");
    let done = page.publish();
    assert_eq!((done.code, page.files()), (Some(0), vec!["README.md".to_string(), format!("{}/state.json", page.place)]), "{done:?}");
}

#[test]
fn two_computers_write_and_answer_only_their_own() {
    let mut world = world!();
    let one = world.with_page();
    let two = one.other_computer();
    one.look();
    two.look();
    let mut both = vec!["README.md".to_string(), format!("{}/state.json", one.place), format!("{}/state.json", two.place)];
    both.sort();
    let mut there = one.files();
    there.sort();
    assert_eq!(there, both);
    let (first, second) = (one.state(), two.state());
    assert_ne!(first["computers"][0]["id"], second["computers"][0]["id"]);

    let pause = one.asks("pause", json!({}));
    two.look();
    assert!(two.publish().code == Some(0) && one.files().contains(&one.place_of(&pause)), "a computer took the request of another one");
    assert!(!two.home("paused/demo").exists() && !one.home("paused/demo").exists());
    assert_eq!(one.state(), first, "a computer wrote the state of another one");
    one.look();
    assert!(matches!(one.result(&pause), Some((true, _))));
    assert!(one.home("paused/demo").exists() && !two.home("paused/demo").exists());
    assert_eq!((one.state()["paused"].clone(), two.state()["paused"].clone()), (json!(true), json!(false)));
}

#[test]
fn github_that_does_not_answer_leaves_the_last_state() {
    let mut world = world!();
    world.with_work();
    let page = world.with_page();
    page.look();
    let (before, commit) = (page.state(), page.git(&["rev-parse", "main"], ""));
    let silent = |names: &[&'static str]| page.world.github.hosted(|page| page.silent = names.to_vec());
    silent(&["acme/demo", STATE_REPOSITORY]);
    assert_eq!(page.publish().code, Some(1));
    assert_eq!(page.git(&["rev-parse", "main"], ""), commit);
    // The state repository is back, and the project is not: what was known stays, and the page says why it is old.
    silent(&["acme/demo"]);
    assert_eq!(page.publish().code, Some(0));
    let old = state_with(&page, &["state.troubles"]);
    assert_eq!((&old["tasks"], &old["milestones"]), (&before["tasks"], &before["milestones"]));
    assert!(page.troubles().iter().any(|text| text.contains("acme/demo") && text.contains("502")), "{:?}", page.troubles());
    silent(&[]);
    assert_eq!(page.publish().code, Some(0));
    assert_eq!(page.troubles(), Vec::<String>::new());
}
