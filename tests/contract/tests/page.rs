//! The computer's side of the control page: the state that goes out, the requests that come in, questions, talks, and
//! what an agent shows. `attacks/requests.rs` has the requests that are refused.
#![recursion_limit = "256"] // the contract of `state.json` is one large `json!`
use contract::page::{Page, STATE_REPOSITORY, acme, bot, comments, hours, is_owners, misfits, noted, written};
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

// --- requests that are done ---------------------------------------------------

/// What a request must have changed, outside the state itself.
enum Effect {
    /// A file on this computer has this text.
    File(&'static str, &'static str),
    /// A file on this computer is gone.
    NoFile(&'static str),
    /// The person's own login wrote this on GitHub: the call, and a part of its body.
    GitHub(&'static str, &'static str),
    /// systemd was told this.
    Systemd(&'static [&'static str]),
}
use Effect::{File, GitHub, NoFile, Systemd};

fn happened(page: &Page, effect: &Effect) -> bool {
    match effect {
        File(name, text) => std::fs::read_to_string(page.world.path(name)).is_ok_and(|found| found.contains(text)),
        NoFile(name) => !page.world.path(name).exists(),
        GitHub(call, body) => page.world.github.requests().iter().any(|asked| {
            format!("{} {}", asked.method, asked.path.trim_start_matches("/repos/acme/demo")) == *call
                && asked.status < 400
                && is_owners(asked)
                && asked.body.to_string().contains(body)
        }),
        Systemd(words) => page.world.systemctl().iter().any(|told| words.iter().all(|word| told.contains(word))),
    }
}

/// Each kind of request but for those of a run and of a talk, which have cases of their own below. All lie in one look.
#[test]
fn each_request_of_the_owner_is_done() {
    let mut world = world!();
    world.with_work();
    job(&world, "j0123abcd", "demo");
    let page = world.with_page();
    assert_eq!(page.pulsar(&["constellation", "remove", "gone"]).code, Some(0));
    assert_eq!(page.pulsar(&["pause", "demo"]).code, Some(0));
    page.look();
    let head = |id: &str| page.question(id).expect("the question")["head"].clone();
    let table = [
        ("resume", json!({}), Systemd(&["systemd-run", "pulsar run demo-nightly"])), // it is paused again at the end: only this run tells
        ("answer", json!({"ask": "issue-5", "value": "Yes, add it.", "head": head("issue-5")}), GitHub("POST /issues/5/comments", "Answer: Yes, add it.")),
        ("answer", json!({"ask": "merge-20", "value": "no", "head": head("merge-20")}), File("state/page/demo/declined.json", "\"20\"")),
        ("ask-about", json!({"item": "pull-30", "text": "Is it fast?", "at": 3.2}), GitHub("POST /issues/30/comments", "Is it fast?")),
        ("set", json!({"constellation": "nightly", "agent": null, "key": "schedule", "value": "*-*-* 04:30:00"}), File("units/pulsar-demo-nightly.timer", "04:30:00")),
        ("set", json!({"constellation": "nightly", "agent": "builder", "key": "max_minutes", "value": 45}), File("config/demo.toml", "max_minutes = 45")),
        ("run-once", json!({"constellation": "nightly"}), Systemd(&["systemd-run", "pulsar run demo-nightly"])),
        ("restless", json!({"constellation": "nightly", "until": hours(8.0), "prefer": 3}), Systemd(&["systemd-run", "pulsar restless nightly", "--prefer=Export the list"])),
        ("constellation-add", json!({"constellation": "mine", "does": "", "agents": ["builder"], "schedule": "*-*-* 05:00:00"}), File("units/pulsar-demo-mine.timer", "05:00:00")),
        ("constellation-agents", json!({"constellation": "nightly", "agents": ["builder", "planner"]}), File("config/demo.toml", r#"order = ["builder", "planner"]"#)),
        ("constellation-remove", json!({"constellation": "spare"}), NoFile("units/pulsar-demo-spare.timer")),
        ("constellation-back", json!({"constellation": "gone"}), File("units/pulsar-demo-gone.timer", "03:00:00")),
        ("task-line", json!({"number": 7, "mark": "quick"}), GitHub("POST /issues/7/labels", "quick")),
        ("rank", json!({"order": [[4], [3]]}), GitHub("PATCH /milestones/4", "Rank: 1")),
        ("milestone-due", json!({"number": 3, "due": "2099-03-01"}), GitHub("PATCH /milestones/3", "2099-03-01")),
        ("milestone-close", json!({"number": 4}), GitHub("PATCH /milestones/4", "closed")),
        ("job-stop", json!({"job": "j0123abcd"}), File("state/jobs/j0123abcd/stop", "")),
        ("pause", json!({}), File("state/paused/demo", "")),
    ];
    let before: Vec<bool> = table.iter().map(|(_, _, effect)| happened(&page, effect)).collect();
    let ids: Vec<String> = table.iter().map(|(kind, keys, _)| page.asks(kind, keys.clone())).collect();
    page.look();
    let mut wrong = Vec::new();
    for ((id, before), (kind, keys, effect)) in ids.iter().zip(before).zip(&table) {
        let (result, after) = (page.result(id), happened(&page, effect));
        if before && !matches!(effect, File("state/paused/demo", _)) || !after || !matches!(result, Some((true, _))) {
            wrong.push(format!("{kind} {keys}: {result:?}, before: {before}, after: {after}"));
        }
    }
    assert!(wrong.is_empty(), "{}\n{:#?}\n{:#?}", wrong.join("\n"), written(page.world), page.world.systemctl());
    let state = state_with(&page, &["state.results"]);
    assert!(state["results"].as_array().expect("a list").iter().all(|row| row["by"] == "acme"));
    assert_eq!((&state["paused"], &entry(&state["jobs"], "id", "j0123abcd")["stopping"]), (&json!(true), &json!(true)));
    assert!(!page.files().iter().any(|file| file.contains("/requests/")), "a request that was handled goes away");
    assert_eq!(page.git(&["rev-list", "--count", "main"], ""), "1");
}

#[test]
fn a_run_is_stopped_from_the_page_and_the_stop_is_taken_back() {
    let mut world = world!();
    let page = world.with_page();
    let world = page.world;
    let go = world.path("go");
    world.plays("planner", json!([{"calls": [bash(&format!("until [ -f {} ]; do sleep 0.05; done", go.display()))]}]));
    page.look();
    let mut run = page.start(&["run", "demo-nightly"]);
    run.until("a session of the planner", || (!world.sessions().is_empty()).then_some(()));
    let wish = || noted(&page.home("stop/demo-nightly.json"));
    page.does("stop-round", json!({"constellation": "nightly"}));
    assert_eq!(wish()["after"], "round");
    page.does("stop-undo", json!({"constellation": "nightly"}));
    assert_eq!(wish(), Value::Null);
    page.does("stop", json!({"constellation": "nightly"}));
    assert_eq!(wish()["after"], "session");
    let state = state_with(&page, &["state.constellations"]);
    let running = &entry(&state["constellations"], "id", "nightly")["running"];
    assert_eq!((&running["agent"], &running["stopping"], &running["stops"]), (&json!("planner"), &json!(true), &json!("session")));
    assert_eq!(entry(&state["runs"], "constellation", "nightly")["outcome"], "running");
    page.refuses("run-once", json!({"constellation": "nightly"}));
    world.write("go", "");
    assert_eq!(run.end().code, Some(0));
    assert_eq!(world.sessions().len(), 1, "the builder worked after the stop");
    page.refuses("stop", json!({"constellation": "nightly"}));
}

// --- questions ----------------------------------------------------------------

/// The body of the last comment on an issue, and what kind of login wrote it.
fn commented(world: &World, number: u64) -> Option<(&'static str, String)> {
    let path = format!("/repos/acme/demo/issues/{number}/comments");
    let last = world.github.requests().into_iter().rfind(|call| call.method == "POST" && call.path == path && call.status < 400)?;
    Some((last.who, last.body["body"].as_str()?.to_string()))
}

/// Words from the page that would call a person, a bot and a command, if they went to GitHub as they are.
const LOUD: &str = "Ask @bob, not me.\n/merge now\n- /deploy";

fn calls_nobody(body: &str) {
    let calls = regex::Regex::new(r"(?m)@\w|^[ \t>#*+-]*/\w").expect("a pattern");
    let words = body.split("<sub>").next().expect("the words of the person");
    assert!(calls.is_match(LOUD) && !calls.is_match(words), "{words:?}");
    assert!(["bob", "merge now", "deploy"].iter().all(|word| words.contains(word)), "{words:?}");
}

#[test]
fn a_question_goes_to_the_page_and_its_answer_comes_back() {
    let mut world = world!();
    world.with_work();
    let page = world.with_page();
    let world = page.world;
    let talk = |all: &[(Value, &str)]| world.github.answer("GET /repos/acme/demo/issues/5/comments", 200, comments(all));
    talk(&[]);
    world.write(
        "context.md",
        "The export must read a new file type. The parser that is here cannot do it, and three tries with it failed.\n\nA package does it in one call. It has the \
         same licence as this project. Until you answer, the task waits and the agents take other work.\n",
    );
    let context = format!("--context {}", world.path("context.md").display());
    let effects = "--yes-no 'The task goes on with the package.' 'I write a small parser.'";
    let ask = |words: &str| bash(&format!("pulsar ask 5 {words}"));
    world.plays(
        "planner",
        json!([{"calls": [
            ask(&format!("--text 'May I add a package?' {effects}")),
            ask(&format!("--text 'May I add a package?' --yes-no {context}")),
            ask(&format!("--text 'May I add a package?' --choice 'Yes' --choice 'No' {context}")),
            ask(&format!("--text 'Does this look right?' {effects} {context}")),
            ask(&format!("--text 'May I add a package?' {effects} --best 1 {context}")),
        ]}]),
    );
    let ran = page.pulsar(&["run", "demo-planner"]);
    assert_eq!(passed(world, "planner"), [false, false, false, false, true], "{ran:?} {:#?}", world.sessions());
    let asked: Vec<_> = written(world).into_iter().filter(|(call, _)| call == "POST /issues/5/comments").collect();
    assert_eq!(asked.len(), 1, "a question that was refused is on GitHub: {asked:#?}");
    let (who, question) = commented(world, 5).expect("the question");
    assert_eq!(who, "session");
    let labels = written(world).into_iter().rfind(|(call, _)| call == "PUT /issues/5/labels").expect("the issue moved").1;
    assert!(labels["labels"].as_array().is_some_and(|all| all.contains(&json!("ready-for-human"))), "{labels}");

    talk(&[(bot(), &question)]);
    assert_eq!(page.publish().code, Some(0));
    let state = state_with(&page, &["state.asks", "state.asks[].options"]);
    let shown = entry(&state["asks"], "id", "issue-5");
    assert_eq!((&shown["kind"], &shown["title"], &shown["best"]), (&json!("yes-no"), &json!("May I add a package?"), &json!(0)));
    assert_eq!(shown["options"][0], json!({"text": "Yes", "effect": "The task goes on with the package."}));
    assert_eq!(shown["context"].as_array().map(Vec::len), Some(2));

    // The question changes after the person saw it: their answer does not go to other words.
    let changed = question.replace("add a package?", "delete the parser?");
    assert_ne!(changed, question);
    talk(&[(bot(), &changed)]);
    let answer = json!({"ask": "issue-5", "value": LOUD, "head": shown["head"]});
    page.refuses("answer", answer.clone());
    assert_eq!(commented(world, 5).map(|(who, _)| who), Some("session"), "an answer to other words is on GitHub");
    talk(&[(bot(), &question)]);
    page.does("answer", answer.clone());
    let (who, body) = commented(world, 5).expect("the answer");
    assert_eq!(who, "owner");
    assert!(body.starts_with("Answer: "), "{body}");
    calls_nobody(&body);
    assert!(world.systemctl().iter().any(|told| told.contains("systemd-run") && told.contains("run demo-planner")), "no planner takes the answer");

    // With its answer the question is gone, and a second answer has nothing to go to.
    talk(&[(bot(), &question), (acme(), &body)]);
    assert_eq!(page.publish().code, Some(0));
    assert!(page.question("issue-5").is_none());
    page.refuses("answer", answer);
}

#[test]
fn the_report_has_each_task_and_a_question_about_one_gets_its_reply() {
    let mut world = world!();
    world.with_work();
    let page = world.with_page();
    let world = page.world;
    assert_eq!(page.pulsar(&["run", "demo-nightly"]).code, Some(0));
    page.does("ask-about", json!({"item": "pull-30", "text": LOUD, "at": 3.2}));
    let state = state_with(&page, &["state.report", "state.report[].items"]);
    let items = &entry(&state["report"], "constellation", "nightly")["items"];
    let ids: Vec<_> = items.as_array().expect("a list").iter().map(|item| item["id"].as_str().unwrap_or("")).collect();
    assert_eq!(ids.len(), 2, "one entry for each task, and #4 is the same one as #30: {ids:?}");
    entry(items, "id", "issue-5");
    let task = entry(items, "id", "pull-30");
    assert_eq!((&task["text"], &task["state"], &task["number"]), (&json!("The list opens in one second."), &json!("merged"), &json!(30)));
    let (who, question) = commented(world, 30).expect("the question");
    assert_eq!(who, "owner");
    calls_nobody(question.split("<!--").next().expect("the words"));

    let talk = |all: &[(Value, &str)]| world.github.answer("GET /repos/acme/demo/issues/30/comments", 200, comments(all));
    talk(&[(acme(), &question)]);
    let reply = |number: u32, words: &str| bash(&format!("pulsar reply {number} --text '{words}'"));
    world.plays("planner", json!([{"calls": [reply(5, "Nobody asked here."), reply(30, "It is fast now.")]}]));
    let ran = page.pulsar(&["run", "demo-planner"]);
    assert_eq!(passed(world, "planner"), [false, true], "{ran:?} {:#?}", world.sessions().last());
    let (who, answer) = commented(world, 30).expect("the reply");
    assert_eq!(who, "session");
    talk(&[(acme(), &question), (bot(), &answer)]);
    assert_eq!(page.publish().code, Some(0));
    let state = state_with(&page, &["state.report[].items[].say"]);
    let said = &entry(&entry(&state["report"], "constellation", "nightly")["items"], "id", "pull-30")["say"];
    let said: Vec<_> = said.as_array().expect("a list").iter().map(|one| (one["who"].as_str(), one["text"].as_str())).collect();
    assert_eq!(said, [(Some("person"), Some(format!("At 3.2 s: {LOUD}").as_str())), (Some("agent"), Some("It is fast now."))]);
}
