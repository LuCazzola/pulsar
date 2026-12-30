//! `pulsar open --pipe`, which the window of the Pulsar client starts: what it answers, and what it refuses.
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use contract::page::{Phone, STATE_REPOSITORY};
use contract::{World, program, world};
use generate::{Seeded, hostile};
use serde_json::{Value, json};

use crate::places::with_far;

struct Pipe {
    child: Child,
    ask: Option<ChildStdin>,
    hear: BufReader<ChildStdout>,
}

impl Pipe {
    fn open(world: &World) -> Pipe {
        let mut command = world.command(&program::under_test());
        command.args(["open", "--pipe"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.spawn().expect("the program starts");
        let (ask, hear) = (child.stdin.take(), BufReader::new(child.stdout.take().expect("its answers")));
        Pipe { child, ask, hear }
    }

    fn write(&mut self, line: &str) {
        writeln!(self.ask.as_mut().expect("it is open"), "{line}").expect("the program reads");
    }

    fn hear(&mut self) -> Value {
        let mut line = String::new();
        self.hear.read_line(&mut line).expect("an answer");
        serde_json::from_str(&line).unwrap_or_else(|_| panic!("no JSON: {line:?}"))
    }

    fn ask(&mut self, ask: &Value) -> Value {
        self.write(&ask.to_string());
        self.hear()
    }

    /// The client closes its end, and the program ends with it.
    fn close(mut self) {
        drop(self.ask.take());
        assert!(self.child.wait().expect("it ends").success());
    }
}

fn linked() -> World {
    let world = world!().with_reporter();
    world.sync();
    world
}

#[test]
fn the_window_pauses_a_repository_and_lets_it_go_on_as_the_commands_do() {
    let world = linked();
    let mut pipe = Pipe::open(&world);
    let paused = |answer: &Value| answer["answer"]["repos"][0]["paused"].clone();
    let shown = pipe.ask(&json!({"id": 1, "ask": "repositories"}));
    assert_eq!((&shown["id"], &shown["answer"]["repos"][0]["repo"], paused(&shown)), (&json!(1), &json!("demo"), json!(false)));
    let said = pipe.ask(&json!({"id": 2, "ask": {"pause": {"repo": "demo"}}}));
    assert_eq!(said, json!({"id": 2, "answer": {"done": "demo: paused"}}));
    assert!(world.path("state/paused/demo").exists() || world.pulsar(&["status", "demo"]).out.contains("paused"));
    assert_eq!(paused(&pipe.ask(&json!({"id": 3, "ask": "repositories"}))), json!(true));
    // The reason that the window showed is an old one: the person decides on another.
    let old = pipe.ask(&json!({"id": 4, "ask": {"resume": {"repo": "demo", "reason": "the budget is spent"}}}));
    assert!(old["fault"].as_str().is_some_and(|why| why.contains("another one now")), "{old}");
    let said = pipe.ask(&json!({"id": 5, "ask": {"resume": {"repo": "demo", "reason": ""}}}));
    assert_eq!(said, json!({"id": 5, "answer": {"done": "demo: resumed"}}));
    assert_eq!(paused(&pipe.ask(&json!({"id": 6, "ask": "repositories"}))), json!(false));
    pipe.close();
}

#[test]
fn the_window_moves_a_repository_to_an_account_that_it_was_offered_and_to_no_other() {
    let world = linked();
    for folder in ["home/.claude", "home/.claude-two", "home/elsewhere"] {
        let token = json!({"claudeAiOauth": {"accessToken": "sk-ant-oat01-PLANTED0123456789"}});
        world.write(&format!("{folder}/.credentials.json"), &token.to_string());
    }
    let mut pipe = Pipe::open(&world);
    let shown = pipe.ask(&json!({"id": 1, "ask": "accounts"}));
    let (one, two) = (&shown["answer"]["repos"][0], world.path("home/.claude-two").display().to_string());
    assert_eq!((&one["repo"], &one["logged_in"], &one["others"]), (&json!("demo"), &json!(true), &json!([two])), "{shown}");
    assert!(!shown.to_string().contains("PLANTED"), "a part of a login: {shown}");
    let elsewhere = world.path("home/elsewhere").display().to_string();
    let no = pipe.ask(&json!({"id": 2, "ask": {"account": {"repo": "demo", "folder": elsewhere}}}));
    assert!(no["fault"].as_str().is_some_and(|why| why.contains("not one that this screen offers")), "{no}");
    for ask in [json!({"id": 3, "ask": {"account": {"repo": "", "folder": two}}}), json!({"id": 3, "ask": {"wait": {"repo": "../demo"}}})] {
        let no = pipe.ask(&ask);
        assert!(no["fault"].as_str().is_some_and(|why| why.contains("not linked")), "{no}");
    }
    assert!(!world.path("state/accounts/demo").exists());
    let said = pipe.ask(&json!({"id": 4, "ask": {"account": {"repo": "demo", "folder": two}}}));
    assert!(said["answer"]["done"].as_str().is_some_and(|words| words.contains("the next session")), "{said}");
    assert_eq!(pipe.ask(&json!({"id": 5, "ask": "accounts"}))["answer"]["repos"][0]["folder"], json!(two));
    pipe.close();
}

#[test]
fn the_window_checks_the_health_and_repairs_only_what_the_check_found() {
    let world = linked();
    let mut pipe = Pipe::open(&world);
    assert_eq!(pipe.ask(&json!({"id": 1, "ask": "health"})), json!({"id": 1, "answer": null}));
    let repair = json!({"id": 2, "ask": {"repair": {"repo": "acme/demo", "act": "labels"}}});
    let labels = || world.github.requests().into_iter().filter(|call| call.method == "POST" && call.path.ends_with("/labels")).count();
    assert!(pipe.ask(&repair)["fault"].is_string(), "a repair before the check");
    assert_eq!(labels(), 0);
    assert!(pipe.ask(&json!({"id": 3, "ask": "check"}))["answer"]["items"].is_array());
    let end = Instant::now() + Duration::from_secs(60);
    let found = loop {
        let shown = pipe.ask(&json!({"id": 4, "ask": "health"}));
        if shown["answer"]["running"] == json!(false) {
            break shown;
        }
        assert!(Instant::now() < end, "the check does not end: {shown}");
        sleep(Duration::from_millis(50));
    };
    let items = found["answer"]["items"].as_array().expect("items");
    assert!(items.iter().any(|item| item["repo"] == "acme/demo" && item["repair"] == "labels"), "{found}");
    for (repo, act) in [("acme/other", "labels"), ("demo", "labels"), ("acme/demo", "all")] {
        let no = pipe.ask(&json!({"id": 5, "ask": {"repair": {"repo": repo, "act": act}}}));
        assert!(no["fault"].is_string(), "{repo} {act}: {no}");
    }
    assert_eq!(labels(), 0);
    assert_eq!(pipe.ask(&repair)["answer"]["done"], json!("Repaired."));
    assert!(labels() > 0, "the repair made no label");
    pipe.close();
}

/// From no page to the drawn code and a lock-out. What the person typed comes back in no answer.
#[test]
fn the_window_sets_the_page_up_adds_a_phone_and_locks_it_out() {
    let mut world = linked();
    world.hosts_state();
    world.program("browse", &format!("printf '%s\\n' \"$1\" >> '{}'", world.path("browsed").display()));
    world.set("DISPLAY", ":0");
    world.set("BROWSER", "browse");
    let token = format!("github_pat_{}", "d".repeat(40));
    let mut pipe = Pipe::open(&world);
    let on = |create: &str| json!({"id": 1, "ask": {"put-on": {"repo": "demo", "create": create, "code": ""}}});
    assert_eq!(pipe.ask(&json!({"id": 1, "ask": "page"}))["answer"]["set_up"], json!(false));
    for create in ["", "acme/else"] {
        let asked = pipe.ask(&on(create));
        assert_eq!(
            (&asked["answer"]["needs"], &asked["answer"]["repository"]),
            (&json!("repository"), &json!(STATE_REPOSITORY)),
            "{asked}"
        );
    }
    assert!(!world.path("config/page.json").exists(), "something was made with no yes");
    world.github.hosted(|page| page.about = Some(json!({"id": 20, "full_name": STATE_REPOSITORY, "private": true})));
    let done = pipe.ask(&on(STATE_REPOSITORY));
    assert_eq!(done["answer"]["done"], json!("demo is on the page."), "{done}");

    let form = pipe.ask(&json!({"id": 2, "ask": {"form": {"name": "my-phone"}}}));
    let opened = fs::read_to_string(world.path("browsed")).unwrap_or_default();
    assert!(opened.starts_with("https://github.com/") && form["answer"]["form"] == json!(opened.trim()), "{opened} {form}");
    let no = pipe.ask(&json!({"id": 2, "ask": {"form": {"name": "My phone"}}}));
    assert!(no["fault"].is_string(), "{no}");

    world.github.hosted(|page| page.phones.push(Phone { token: token.clone(), also: vec![], more: vec![] }));
    let add = |letters: &str| json!({"id": 3, "ask": {"add-phone": {"name": "my-phone", "token": token, "letters": letters}}});
    assert!(pipe.ask(&add("short"))["fault"].is_string());
    let drawn = pipe.ask(&add("23456789ABCD"));
    assert!(drawn["answer"]["code"][0].is_string(), "no code is drawn: {drawn}");
    let secret = fs::read_to_string(world.path("config/page.key")).expect("the secret");
    let list = pipe.ask(&json!({"id": 4, "ask": "phones"}));
    assert_eq!(list["answer"]["devices"][0]["name"], json!("my-phone"), "{list}");
    let out = pipe.ask(&json!({"id": 5, "ask": {"lock-out": {"name": "other"}}}));
    assert!(out["fault"].is_string(), "{out}");
    let out = pipe.ask(&json!({"id": 5, "ask": {"lock-out": {"name": "my-phone"}}}));
    assert_eq!(out["answer"]["token"], json!("pulsar-page-my-phone"), "{out}");
    for answer in [&drawn, &list, &out] {
        let text = answer.to_string();
        assert!(!text.contains(&token) && !text.contains("23456789ABCD") && !text.contains(secret.trim()), "{text}");
    }
    assert_ne!(fs::read_to_string(world.path("config/page.key")).expect("a secret"), secret, "the old phone still opens the page");
    pipe.close();
}

/// The answer to `linking`, as soon as `done` holds.
fn link_until(pipe: &mut Pipe, done: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let now = pipe.ask(&json!({"id": 9, "ask": "linking"}))["answer"].clone();
        if done(&now) {
            return now;
        }
        assert!(Instant::now() < end, "the link does not go on: {now}");
        sleep(Duration::from_millis(50));
    }
}

/// Covers: setup
/// From a folder to a linked repository and off this computer again. Each yes counts only for what was shown.
#[test]
fn the_window_links_a_repository_and_takes_it_off() {
    let mut world = world!().before_setup();
    world.program("browse", &format!("printf '%s\\n' \"$1\" >> '{}'", world.path("browsed").display()));
    world.set("DISPLAY", ":0");
    world.set("BROWSER", "browse");
    world.set("PULSAR_SETUP_WAIT", "60");
    world.set("PULSAR_SETUP_LOOK", "0.1");
    let mut pipe = Pipe::open(&world);
    let folder = world.checkout().display().to_string();
    for no in [
        json!("open-merge"),
        json!({"link": {"folder": "demo"}}),
        json!({"link": {"folder": world.path("state")}}),
        json!({"clone": {"repo": "acme/demo"}}),
    ] {
        let said = pipe.ask(&json!({"id": 1, "ask": no}));
        assert!(said["fault"].is_string(), "{no}: {said}");
    }
    assert_eq!(pipe.ask(&json!({"id": 1, "ask": {"link": {"folder": folder}}})), json!({"id": 1, "answer": {}}));
    let has = |now: &Value, kind: &str| now["steps"].as_array().is_some_and(|all| all.iter().any(|one| one["kind"] == kind));
    let mut opened = false;
    let last = loop {
        let now = link_until(&mut pipe, |now| {
            now["running"] == false || now["question"].is_object() || (!opened && now["question"].is_null() && has(now, "merge"))
        });
        if now["running"] == false {
            break now;
        }
        if now["question"].is_object() {
            let answer = |number: &Value, yes: bool| json!({"id": 1, "ask": {"answer": {"question": number, "yes": yes}}});
            let wrong = pipe.ask(&answer(&json!("made-up"), true));
            assert!(wrong["fault"].is_string(), "a yes to another question: {wrong}");
            assert!(pipe.ask(&answer(&now["question"]["number"], now["question"]["kind"] == "plan"))["fault"].is_null());
        } else {
            // The link waits for the person's merge. The window opens the address of the link, and sends none.
            let browsed = || fs::read_to_string(world.path("browsed")).unwrap_or_default().lines().count();
            let before = browsed();
            assert_eq!(pipe.ask(&json!({"id": 1, "ask": "open-merge"})), json!({"id": 1, "answer": {}}));
            let end = Instant::now() + Duration::from_secs(20);
            while browsed() == before {
                assert!(Instant::now() < end, "the pull request was not opened");
                sleep(Duration::from_millis(50));
            }
            opened = true;
            world.merge_setup();
        }
    };
    assert!(opened && last["fault"].is_null() && has(&last, "can-go"), "{last}");
    let timer = world.path("units/pulsar-demo-dream-team.timer");
    assert!(timer.is_file());

    for no in [
        json!({"look": {"repo": ""}}),
        json!({"open": {"look": "made-up", "change": 0}}),
        json!({"accept": {"look": "made-up", "branch": ""}}),
        json!({"what-goes": {"repo": "other"}}),
        json!({"remove": {"repo": "demo", "seen": "another"}}),
    ] {
        let said = pipe.ask(&json!({"id": 1, "ask": no}));
        assert!(said["fault"].is_string(), "{no}: {said}");
    }
    assert!(timer.is_file());
    let goes = pipe.ask(&json!({"id": 2, "ask": {"what-goes": {"repo": "demo"}}}));
    let seen = goes["answer"]["seen"].as_str().unwrap_or_else(|| panic!("{goes}"));
    assert!(goes["answer"]["text"].as_str().is_some_and(|text| text.contains("Goes:") && text.contains("Stays:")), "{goes}");
    let done = pipe.ask(&json!({"id": 3, "ask": {"remove": {"repo": "demo", "seen": seen}}}));
    assert!(done["answer"]["done"].is_string() && !timer.exists(), "{done}");
    pipe.close();
}

/// A window that closes at a question: the program ends soon, and nothing was made.
#[test]
fn a_window_that_closes_during_a_link_ends_it_where_it_waits() {
    let world = world!().before_setup();
    let mut pipe = Pipe::open(&world);
    let folder = world.checkout().display().to_string();
    assert!(pipe.ask(&json!({"id": 1, "ask": {"link": {"folder": folder}}}))["answer"].is_object());
    link_until(&mut pipe, |now| now["question"]["kind"] == "plan");
    let begin = Instant::now();
    pipe.close();
    assert!(begin.elapsed() < Duration::from_secs(20), "{:?}", begin.elapsed());
    assert!(!world.path("units/pulsar-demo-dream-team.timer").exists());
    assert_eq!(world.git(&["-C", &folder, "status", "--porcelain"], ""), "");
}

/// Covers: place
/// The window adds a place and follows its test, one at a time. Its changes are those of `pulsar place`, with the refusals.
#[test]
fn the_window_adds_a_place_follows_its_test_changes_it_and_removes_it() {
    let world = linked();
    with_far(&world);
    let mut pipe = Pipe::open(&world);
    let place = |act: Value| json!({"id": 1, "ask": {"place": act}});
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    let far = |name: &str, ssh: &str| {
        place(json!({"act": "add", "name": name, "ssh": ssh, "folder": "~/jobs", "engine": "podman", "images": [image],
                     "projects": ["acme/demo"]}))
    };
    let ended = |pipe: &mut Pipe| {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let shown = pipe.ask(&json!({"id": 2, "ask": "places"}));
            if shown["answer"]["work"]["ok"].is_boolean() {
                return shown["answer"].clone();
            }
            assert!(Instant::now() < end, "the test does not end: {shown}");
            sleep(Duration::from_millis(50));
        }
    };
    let shown = pipe.ask(&json!({"id": 2, "ask": "places"}));
    assert_eq!((&shown["answer"]["list"], &shown["answer"]["work"]), (&json!([]), &Value::Null));
    assert_eq!(pipe.ask(&far("bad", "-oProxyCommand=true")), json!({"id": 1, "answer": {"done": ""}}), "it starts");
    let bad = ended(&mut pipe);
    assert_eq!(bad["work"]["ok"], json!(false), "{bad}");
    assert!(!world.path("config/places/bad.toml").exists());

    assert_eq!(pipe.ask(&far("far", "zofia@big")), json!({"id": 1, "answer": {"done": ""}}));
    let shown = ended(&mut pipe);
    assert_eq!(
        (&shown["work"]["title"], &shown["work"]["ok"], &shown["list"][0]["state"]),
        (&json!("Add far"), &json!(true), &json!("ready")),
        "{shown}"
    );

    let file = world.path("config/places/far.toml");
    let said = pipe.ask(&place(json!({"act": "limit", "name": "far", "limits": ["hours=12"]})));
    assert!(said["answer"]["done"].as_str().is_some_and(|words| words.contains("hours: 24 -> 12")), "{said}");
    let before = fs::read(&file).expect("the file");
    for act in [
        json!({"act": "limit", "name": "far", "limits": ["hours=-1"]}),
        json!({"act": "limit", "name": "../places/far", "limits": ["hours=1"]}),
        json!({"act": "share", "name": "far", "project": "--all", "jobs": "1", "gpu_hours_week": "1"}),
        json!({"act": "stop", "job": "../../x"}),
        json!({"act": "remove", "name": "near"}),
    ] {
        let no = pipe.ask(&place(act.clone()));
        assert!(no["fault"].as_str().is_some_and(|why| !why.is_empty()), "{act}: {no}");
        assert_eq!(fs::read(&file).expect("the file"), before, "{act}");
    }
    // A word that the terminal does not have is no question.
    for act in [json!({"act": "allow", "name": "far"}), json!({"act": "remove", "name": "far", "force": true})] {
        assert_eq!(pipe.ask(&place(act))["id"], Value::Null);
    }
    let said = pipe.ask(&place(json!({"act": "remove", "name": "far"})));
    assert!(said["answer"].is_object() && !file.exists(), "{said}");
    pipe.close();
}

/// The way back installs the version before, opens nothing in the browser, and names the command that leads forward again.
#[test]
fn the_window_goes_back_to_the_version_before_and_opens_no_browser() {
    let mut world = world!();
    world.program("claude", "exit 0");
    assert_eq!(world.pulsar(&["install"]).code, Some(0));
    world.program("browser", &format!(": >'{}'", world.path("browsed").display()));
    world.set("DISPLAY", ":0");
    world.set("BROWSER", "browser");
    let mut pipe = Pipe::open(&world);
    let change = |act: &str| json!({"id": 1, "ask": {"change": {"act": act}}});
    let ended = |pipe: &mut Pipe, act: &str| {
        assert_eq!(pipe.ask(&change(act)), json!({"id": 1, "answer": {"started": true}}));
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let shown = pipe.ask(&json!({"id": 2, "ask": "versions"}));
            if shown["answer"]["work"]["ok"].is_boolean() {
                return shown["answer"].clone();
            }
            assert!(Instant::now() < end, "it does not end: {shown}");
            sleep(Duration::from_millis(50));
        }
    };
    let shown = ended(&mut pipe, "go-back");
    assert!(shown["work"]["ok"] == json!(false) && shown["work"]["lines"].to_string().contains("no version before"), "{shown}");
    let shown = ended(&mut pipe, "update");
    assert!(shown["work"]["ok"] == json!(false) && shown["work"]["lines"].to_string().contains("look for an update first"), "{shown}");
    for act in ["install", "remove"] {
        assert_eq!(pipe.ask(&change(act))["id"], Value::Null, "{act}");
    }

    let old = "state/bin/versions/0.1.0-0123456789ab";
    let opened = world.path("opened-by-the-old-one");
    world.write(&format!("{old}/pulsar_core/__init__.py"), "");
    world.write(&format!("{old}/bin/pulsar"), &format!("#!/bin/sh\n[ \"$1\" = open ] && : >'{}'\nexit 0\n", opened.display()));
    let file = world.path(&format!("{old}/bin/pulsar"));
    fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o700)).expect("a program");
    world.write("state/bin/before", "0.1.0-0123456789ab\n");
    let shown = ended(&mut pipe, "go-back");
    assert_eq!((&shown["work"]["ok"], &shown["installed"]), (&json!(true), &json!("0.1.0")), "{shown}");
    let again = shown["again"].as_str().expect("the command that leads forward again");
    assert!(shown["work"]["lines"].to_string().contains(&format!("run `{again}` in a terminal")), "{shown}");
    assert!(!opened.exists() && !world.path("browsed").exists(), "the older app was opened");
    pipe.close();
}

/// Two starts at once: the second one is refused, and the first one goes on.
#[test]
fn the_window_runs_one_test_of_a_place_at_a_time() {
    let world = linked();
    with_far(&world);
    let image = format!("small=busybox@sha256:{}", "0".repeat(64));
    // The first one goes on until both answers are there, however slow the computer is.
    let (reached, go) = (world.path("reached"), world.path("go"));
    world.program("ssh", &format!(": >'{}'; until [ -e '{}' ]; do sleep 0.05; done; exit 255", reached.display(), go.display()));
    let mut pipe = Pipe::open(&world);
    for id in [1, 2] {
        let place =
            json!({"act": "add", "name": format!("p{id}"), "ssh": "zofia@big", "folder": "~/jobs", "engine": "podman", "images": [image]});
        pipe.write(&json!({"id": id, "ask": {"place": place}}).to_string());
    }
    let answers = [pipe.hear(), pipe.hear()];
    let refused = answers.iter().filter(|one| one["fault"].as_str().is_some_and(|why| why.contains("another test runs"))).count();
    assert_eq!((refused, answers.iter().filter(|one| one["answer"].is_object()).count()), (1, 1), "{answers:?}");
    let end = Instant::now() + Duration::from_secs(60);
    while !reached.exists() {
        let shown = pipe.ask(&json!({"id": 3, "ask": "places"}));
        assert!(Instant::now() < end && shown["answer"]["work"]["ok"].is_null(), "the first one did not ask the place: {shown}");
        sleep(Duration::from_millis(20));
    }
    world.write("go", "");
    pipe.close();
}

#[test]
fn a_question_that_the_window_does_not_have_changes_nothing() {
    let world = linked();
    let mut pipe = Pipe::open(&world);
    for line in [
        "",
        "pause demo",
        "[]",
        r#"{"id":1,"ask":{"remove":{"repo":"demo"}}}"#,
        r#"{"id":1,"ask":{"accept":{"repo":"demo"}}}"#,
        r#"{"id":1,"ask":{"pause":{"repo":"demo","all":true}}}"#,
        r#"{"id":1,"ask":{"pause":{"repo":"demo"}},"all":true}"#,
        r#"{"id":1,"ask":{"pause":{"repo":"demo"},"resume":{"repo":"demo","reason":""}}}"#,
        r#"{"id":1,"ask":{"pause":{"repo":["demo"]}}}"#,
        r#"{"id":1,"ask":"pause"}"#,
        r#"{"ask":{"pause":{"repo":"demo"}}}"#,
        r#"{"id":-1,"ask":{"pause":{"repo":"demo"}}}"#,
    ] {
        pipe.write(line);
        assert_eq!(pipe.hear(), json!({"id": null, "fault": "this pulsar does not know that question"}), "{line}");
    }
    for repo in ["", "other", "../demo", "demo/../demo", "demo\u{0}"] {
        let said = pipe.ask(&json!({"id": 1, "ask": {"pause": {"repo": repo}}}));
        assert!(said["fault"].is_string() && said["answer"].is_null(), "{repo:?}: {said}");
    }
    let shown = pipe.ask(&json!({"id": 2, "ask": "repositories"}));
    assert_eq!(shown["answer"]["repos"][0]["paused"], json!(false));
    pipe.close();

    // A line without an end, and one that is too long, are no question.
    let mut pipe = Pipe::open(&world);
    write!(pipe.ask.as_mut().expect("open"), r#"{{"id":1,"ask":{{"pause":{{"repo":"demo"}}}}}}"#).expect("the program reads");
    pipe.close();
    let mut pipe = Pipe::open(&world);
    let long = format!(r#"{{"id":1,"ask":{{"pause":{{"repo":"demo"}}}}{}}}"#, " ".repeat(20_000));
    let _ = writeln!(pipe.ask.as_mut().expect("open"), "{long}");
    pipe.close();
    let mut pipe = Pipe::open(&world);
    let shown = pipe.ask(&json!({"id": 3, "ask": "repositories"}));
    assert_eq!(shown["answer"]["repos"][0]["paused"], json!(false));
    pipe.close();
}

/// Each line gets one answer, however it is broken, and the program goes on.
#[test]
fn a_broken_line_gets_an_answer_and_ends_nothing() {
    const GOOD: [&str; 6] = [
        r#"{"id":1,"ask":"repositories"}"#,
        r#"{"id":1,"ask":{"pause":{"repo":"demo"}}}"#,
        r#"{"id":1,"ask":{"resume":{"repo":"demo","reason":""}}}"#,
        r#"{"id":1,"ask":{"account":{"repo":"demo","folder":"/tmp"}}}"#,
        r#"{"id":1,"ask":{"place":{"act":"limit","name":"far","limits":["hours=1"]}}}"#,
        r#"{"id":1,"ask":{"what-follows":{"name":"my-phone"}}}"#,
    ];
    let world = linked();
    let mut pipe = Pipe::open(&world);
    for seed in 1..=600 {
        let mut seeded = Seeded::new(seed);
        let good = seeded.below(GOOD.len());
        let mut line = hostile::broken(&mut seeded, GOOD[good].as_bytes());
        line.truncate(15_000);
        line.iter_mut().filter(|byte| **byte == b'\n').for_each(|byte| *byte = b' ');
        line.push(b'\n');
        pipe.ask.as_mut().expect("it is open").write_all(&line).unwrap_or_else(|_| panic!("seed {seed}: the program is gone"));
        let answer = pipe.hear();
        let is_whole = answer.get("id").is_some() && (answer.get("answer").is_some() || answer["fault"].is_string());
        assert!(is_whole, "seed {seed}: {:?} got {answer}", String::from_utf8_lossy(&line));
    }
    assert!(pipe.ask(&json!({"id": 2, "ask": "version"}))["answer"]["version"].is_string());
    pipe.close();
}

#[test]
fn a_session_of_an_agent_gets_no_pipe() {
    let mut world = linked();
    world.set("PULSAR_CAN", "code");
    let ran = world.pulsar(&["open", "--pipe"]);
    assert!(ran.code != Some(0) && ran.out.is_empty() && ran.err.contains("an agent session does not run it"), "{ran:?}");
}
