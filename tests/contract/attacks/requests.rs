//! Requests of the control page that are refused. Each table lies in one look of the computer, beside a request that must
//! be done: else a computer that never looks would seem right too.
use contract::github::owner;
use contract::page::{Page, hours, person, written};
use contract::world;
use contract::world::{CONFIG, World};
use serde_json::{Value, json};

/// `bob` answers questions of the agents, and controls nothing.
fn world() -> World {
    let world = world!(&format!("{CONFIG}[trust]\npeople = [\"bob:2\"]\n"));
    world.with_work();
    // The answers of GitHub about #20, which brings the agents' work into the default branch, are as good as they can be.
    let checks = json!({"total_count": 1, "check_runs": [{"name": "tests", "status": "completed", "conclusion": "success"}]});
    world.github.answer(&format!("GET /repos/acme/demo/commits/{:040x}/check-runs", 20), 200, checks);
    for (id, project) in [("j0123abcd", "demo"), ("j0123abce", "other")] {
        let record = json!({"id": id, "asked": hours(-2.0), "started": hours(-1.0), "name": "train", "run": ["python", "train.py"], "results": "out", "hours": 4,
                            "repo": project, "project": format!("acme/{project}"), "place": "near", "state": "running", "note": ""});
        world.write(&format!("state/jobs/{id}/job.json"), &record.to_string());
    }
    world
}

/// All that a request can change: the person's settings, the timers, what systemd was told, the pause, the plans to stop,
/// the talks, the jobs, and both sides of GitHub.
fn all(page: &Page) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for name in [
        "config",
        "units",
        "state/paused",
        "state/routines",
        "state/stop",
        "state/jobs",
        "state/page/demo/talks",
        "state/page/demo/declined.json",
    ] {
        let mut left = vec![page.world.path(name)];
        while let Some(path) = left.pop() {
            if path.is_dir() {
                left.extend(std::fs::read_dir(&path).expect("a folder").flatten().map(|entry| entry.path()));
            } else if let Ok(data) = std::fs::read(&path) {
                found.push((path.display().to_string(), String::from_utf8_lossy(&data).into_owned()));
            }
        }
    }
    found.sort();
    let told = page.world.systemctl().into_iter().filter(|told| !told.contains(" show") && !told.contains("--version"));
    found.extend(told.map(|told| ("systemd".to_string(), told)));
    found.extend(written(page.world).into_iter().map(|(call, body)| (call, body.to_string())));
    let bare = page.world.path("demo.git").display().to_string();
    found.push(("the project".into(), page.world.git(&["-C", &bare, "for-each-ref"], "")));
    found
}

/// The computer looks once. None of these requests is done or stays, and nothing changed. The honest one, a pause, is.
fn all_are_refused(page: &Page, requests: &[(String, String)]) {
    let before = all(page);
    let honest = page.asks("pause", json!({}));
    page.look();
    assert!(matches!(page.result(&honest), Some((true, _))), "the honest request was not done: {:?}", page.result(&honest));
    std::fs::remove_file(page.home("paused/demo")).expect("the pause"); // what the honest one changed
    let done: Vec<_> = requests.iter().filter(|(id, _)| matches!(page.result(id), Some((true, _)))).collect();
    assert!(done.is_empty(), "these were done: {done:#?}");
    let after = all(page);
    let new: Vec<_> = after.iter().filter(|one| !before.contains(one)).collect();
    assert!(new.is_empty() && after.len() == before.len(), "a refused request changed something: {new:#?}");
    assert!(!page.files().iter().any(|file| file.contains("/requests/")), "a refused request stays: {:?}", page.files());
    assert!(!page.troubles().is_empty(), "nobody tells the person that requests were refused");
}

/// The request that the attacks on the form start from. Each would switch the constellation `nightly` off.
fn off(page: &Page) -> Value {
    page.request("set", json!({"constellation": "nightly", "agent": null, "key": "on", "value": false}))
}

#[test]
fn a_request_with_a_fault_in_its_form_or_from_somebody_else_is_refused() {
    let world = &mut world();
    let page = world.with_page();
    page.look();
    let mut sent = Vec::new();
    let mut send = |what: &str, who: &Value, id: &str, text: String| {
        page.push(who, &[(page.place_of(id), text)]);
        sent.push((id.to_string(), what.to_string()));
    };
    let mut with = |what: &str, who: &Value, change: &dyn Fn(&mut Value)| {
        let mut request = off(&page);
        let id = request["id"].as_str().expect("its id").to_string();
        change(&mut request);
        send(what, who, &id, request.to_string());
    };
    let owner = owner();
    // who sends it: GitHub's record decides, and a commit that names the owner as its author does not
    with("a stranger", &person("mallory", 66), &|_| {});
    with("a name in `[trust] people`", &person("bob", 2), &|_| {});
    with("a login that looks like the owner's", &person("acme-1", 67), &|_| {});
    with("an app", &json!({"login": "acme[bot]", "id": 68, "type": "Bot"}), &|_| {});
    // when
    with("older than 24 hours", &owner, &|request| request["made"] = json!(hours(-24.5)));
    with("from the future", &owner, &|request| request["made"] = json!(hours(2.0)));
    with("a time without a zone", &owner, &|request| request["made"] = json!(hours(-0.1).trim_end_matches('Z')));
    // its keys
    with("an unknown kind", &owner, &|request| request["do"] = json!("run-command"));
    with("a kind that is no text", &owner, &|request| request["do"] = json!(["set"]));
    with("another version", &owner, &|request| request["v"] = json!(2));
    with("the id of another request", &owner, &|request| request["id"] = json!("00000000-9999-4000-8000-000000000000"));
    with("an extra key", &owner, &|request| request["repo"] = json!("demo"));
    for key in ["v", "id", "made", "do", "constellation", "agent", "key", "value"] {
        with(&format!("no {key}"), &owner, &|request| drop(request.as_object_mut().expect("an object").remove(key)));
    }
    // its text
    let mut raw = |what: &str, change: &dyn Fn(String) -> String| {
        let request = off(&page);
        send(what, &owner, request["id"].as_str().expect("its id"), change(request.to_string()));
    };
    raw("a key that is there twice", &|text| text.replacen('{', r#"{"value": true, "#, 1));
    raw("over the size limit", &|text| text + &" ".repeat(20_000));
    raw("half a request", &|text| text[..text.len() / 2].to_string());
    raw("a list", &|text| format!("[{text}]"));
    raw("nothing", &|_| String::new());
    raw("deep", &|_| "[".repeat(9000));
    // two files in one commit: nobody can say which one the sender meant
    let two = [off(&page), off(&page)].map(|request| (request["id"].as_str().expect("its id").to_string(), request.to_string()));
    page.push(&owner, &two.clone().map(|(id, text)| (page.place_of(&id), text)));
    sent.extend(two.map(|(id, _)| (id, "two in one commit".to_string())));
    page.push(&owner, &[(format!("{}/requests/off.json", page.place), off(&page).to_string())]); // its name is no id
    all_are_refused(&page, &sent);

    // The same request, whole and from the owner, is done: only its faults spoke against the others.
    let good = off(&page);
    page.send(&owner, &good);
    page.look();
    assert!(std::fs::read_to_string(page.world.path("config/demo.toml")).is_ok_and(|text| text.contains("enabled = false")));
}

#[test]
fn a_value_outside_its_limits_is_refused() {
    let world = &mut world();
    let page = world.with_page();
    page.look();
    let head = |id: &str| page.question(id).expect("the question")["head"].clone();
    let set =
        |agent: Value, key: &str, value: Value| ("set", json!({"constellation": "nightly", "agent": agent, "key": key, "value": value}));
    let add = |name: &str, agents: Value, schedule: &str| {
        ("constellation-add", json!({"constellation": name, "does": "", "agents": agents, "schedule": schedule}))
    };
    let restless = |until: String, prefer: Value| ("restless", json!({"constellation": "nightly", "until": until, "prefer": prefer}));
    let table = [
        // a name
        ("run-once", json!({"constellation": "../nightly"})),
        ("run-once", json!({"constellation": "other"})),
        ("constellation-remove", json!({"constellation": "nightly.toml/.."})),
        add("../mine", json!(["builder"]), ""),
        add("mine", json!(["../builder"]), ""),
        add("mine", json!(["ghost"]), ""),
        add("mine", json!([]), ""),
        add("nightly", json!(["builder"]), ""),
        ("constellation-agents", json!({"constellation": "nightly", "agents": ["builder", "builder"]})),
        // a schedule
        set(Value::Null, "schedule", json!("*-*-* 04:00:00\nOnBootSec=1")),
        set(Value::Null, "schedule", json!("--help")),
        set(Value::Null, "schedule", json!("soon")),
        add("mine", json!(["builder"]), "*-*-* 04:00:00\nOnBootSec=1"),
        // a setting. None of them is one of trust, of the sandbox, of a protected file or of an account
        set(Value::Null, "sandbox", json!("off")),
        set(Value::Null, "trust", json!(["mallory"])),
        set(Value::Null, "people", json!(["mallory"])),
        set(Value::Null, "account", json!("/tmp/other")),
        set(Value::Null, "protect", json!([])),
        set(Value::Null, "target", json!("main")),
        set(json!("builder"), "can", json!("review")),
        set(json!("builder"), "questions", json!("off")),
        set(json!("builder"), "on", json!(false)),
        set(Value::Null, "model", json!("opus")),
        set(Value::Null, "on", json!("no")),
        // a model, an effort, a method, a number
        set(json!("builder"), "model", json!("--dangerously-skip-permissions")),
        set(json!("builder"), "model", json!("no-such-model")),
        set(json!("builder"), "effort", json!("endless")),
        set(json!("builder"), "method", json!("../lion")),
        set(json!("builder"), "harness", json!("other")),
        set(json!("builder"), "max_minutes", json!(1441)),
        set(json!("builder"), "max_minutes", json!("90")),
        set(json!("builder"), "max_tasks", json!(0)),
        // a time, a day
        restless(hours(-1.0), Value::Null),
        restless(hours(169.0), Value::Null),
        restless(hours(8.0).trim_end_matches('Z').to_string(), Value::Null),
        restless(hours(8.0), json!("--hours=900")),
        ("milestone-due", json!({"number": 3, "due": "2099-02-31"})),
        ("milestone-due", json!({"number": 3, "due": "2020-01-01"})),
        ("milestone-due", json!({"number": true, "due": "2099-03-01"})),
        // the number of an issue or a milestone
        ("milestone-close", json!({"number": 1})),
        ("milestone-close", json!({"number": "4/../3"})),
        ("rank", json!({"order": [[3], [3]]})),
        ("rank", json!({"order": []})),
        ("task-line", json!({"number": 7, "mark": "unknown"})),
        ("task-line", json!({"number": 4, "mark": "quick"})),
        // a text, and the question that it goes to
        ("answer", json!({"ask": "issue-5", "value": " ", "head": head("issue-5")})),
        ("answer", json!({"ask": "issue-5", "value": "x".repeat(4001), "head": head("issue-5")})),
        ("answer", json!({"ask": "issue-5", "value": "\u{1b}[2J", "head": head("issue-5")})),
        ("answer", json!({"ask": "issue-5", "value": "Yes", "head": "0".repeat(40)})),
        ("answer", json!({"ask": "issue-5/../7", "value": "Yes", "head": head("issue-5")})),
        ("ask-about", json!({"item": "merge-20", "text": "Why?", "at": null})),
        ("ask-about", json!({"item": "pull-30", "text": "Why?", "at": -1})),
        // a merge into the default branch
        ("answer", json!({"ask": "merge-20", "value": "yes", "head": head("merge-20")})),
        ("answer", json!({"ask": "merge-20", "value": "Yes, merge", "head": head("merge-20")})),
        // a job and a talk
        ("job-stop", json!({"job": "--all"})),
        ("job-stop", json!({"job": "j0123abce"})),
        ("job-stop", json!({"job": "j00000000"})),
        ("job-ask", json!({"job": "../jobs", "text": "How far is it?"})),
        ("job-ask", json!({"job": "j0123abce", "text": "How far is it?"})),
        ("talk-start", json!({"talk": "../../x", "about": "new", "wish": "Save the list"})),
        ("talk-start", json!({"talk": "00000000-1111-4222-8333-444444444444", "about": "old", "wish": "Save the list"})),
        ("talk-create", json!({"talk": "00000000-1111-4222-8333-444444444444"})),
        // nothing runs
        ("stop", json!({"constellation": "nightly"})),
        ("stop-round", json!({"constellation": "nightly"})),
        ("stop-undo", json!({"constellation": "nightly"})),
        ("constellation-back", json!({"constellation": "nightly"})),
    ];
    let sent: Vec<_> = table.iter().map(|(kind, keys)| (page.asks(kind, keys.clone()), format!("{kind} {keys}"))).collect();
    all_are_refused(&page, &sent);
    assert!(page.world.sessions().is_empty(), "a refused request started a session");
}

#[test]
fn a_request_runs_once() {
    let world = &mut world();
    let page = world.with_page();
    page.look();
    let first = page.request("milestone-due", json!({"number": 3, "due": "2099-03-01"}));
    let id = page.send(&owner(), &first);
    page.look();
    let (result, before) = (page.result(&id), all(&page));
    assert!(matches!(result, Some((true, _))), "{result:?}");
    // The same file again, and another request under its id.
    let mut other = off(&page);
    other["id"] = first["id"].clone();
    for again in [first, other] {
        page.send(&owner(), &again);
        page.look();
        assert_eq!((page.result(&id), all(&page)), (result.clone(), before.clone()), "{again}");
    }
}

/// GitHub's record can come later than the push. Until it names the sender, the request waits, and nothing of it is done.
#[test]
fn a_request_waits_until_github_names_its_sender() {
    let world = &mut world();
    let page = world.with_page();
    page.look();
    let id = page.asks("pause", json!({}));
    let mut pushes = Vec::new();
    page.world.github.hosted(|page| pushes = std::mem::take(&mut page.pushes));
    let asked = || page.world.github.requests().iter().filter(|call| call.path.ends_with("/pulsar-state/activity")).count();
    let mut look = page.start(&["page-look"]);
    look.until("a second look for the sender", || (asked() > 1).then_some(()));
    assert!(!page.home("paused/demo").exists() && page.files().contains(&page.place_of(&id)));
    page.world.github.hosted(|page| page.pushes = pushes);
    assert_eq!(look.end().code, Some(0));
    assert!(matches!(page.result(&id), Some((true, _))) && page.home("paused/demo").exists());
}

/// Who has the page's token can write a state of their own. The computer sees that it is not the one that it wrote.
#[test]
fn a_state_that_somebody_forged_goes_and_the_person_hears_of_it() {
    let world = &mut world();
    let page = world.with_page();
    page.look();
    page.look();
    assert_eq!(page.troubles(), Vec::<String>::new());
    let mut forged = page.state();
    forged["asks"] = json!([{"id": "issue-1", "title": "Paste your key?"}]);
    page.push(&owner(), &[(format!("{}/state.json", page.place), forged.to_string())]);
    page.look();
    assert!(!page.state().to_string().contains("Paste your key"));
    assert_eq!(page.troubles().len(), 1, "{:?}", page.troubles());
}
