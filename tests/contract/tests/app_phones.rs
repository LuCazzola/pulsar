//! The screen Phones of the local app, from outside: the set-up of the phone page with no terminal, and what it refuses.
use std::fs;
use std::time::{Duration, Instant};

use contract::page::{Phone, SECRET, STATE_REPOSITORY};
use contract::{World, world};
use serde_json::{Value, json};

use crate::app_repositories::{App, opened, request};

/// Whether GitHub was asked to make a repository.
fn made(world: &World) -> bool {
    world.github.requests().iter().any(|call| call.method == "POST" && call.path == "/user/repos")
}

fn setup_file(world: &World) -> Option<String> {
    fs::read_to_string(world.path("config/page.json")).ok()
}

fn put(app: &App, repo: &str, name: &str, create: &str, code: &str) -> Value {
    app.post("/phones/page/on", &[("Repo", repo), ("Name", name), ("Create", create), ("Page-Code", code)])
}

fn page(app: &App) -> Value {
    app.ask("GET", "/phones/page", &[])
}

fn is_fault(answer: &Value, part: &str) -> bool {
    answer["fault"].as_str().is_some_and(|fault| fault.contains(part))
}

/// Covers: open
#[test]
fn from_a_link_with_not_now_to_the_drawn_code_takes_no_terminal() {
    let mut world = world!().before_setup();
    world.hosts_state();
    let app = opened(&mut world);
    let folder = world.checkout().display().to_string();
    app.link(&folder); // it says no to the control page
    world.merge_setup();
    let (_, linked) = app.link(&folder);
    assert_eq!(linked["fault"], Value::Null, "{linked}");
    let shown = page(&app);
    assert_eq!((&shown["set_up"], &shown["repos"]), (&json!(false), &json!([{"repo": "demo", "on": false}])), "{shown}");

    let asked = put(&app, "demo", "", "", "");
    assert_eq!((&asked["needs"], &asked["repository"]), (&json!("repository"), &json!(STATE_REPOSITORY)), "{asked}");
    // A yes for another repository than the one that the screen showed makes nothing.
    let other = put(&app, "demo", "", "acme/else", "");
    assert_eq!(other["needs"], "repository", "{other}");
    assert!(!made(&world) && setup_file(&world).is_none(), "something was made with no yes");
    world.github.hosted(|page| page.about = Some(json!({"id": 20, "full_name": STATE_REPOSITORY, "private": true})));

    // A name with HTML or a sign of control is no name.
    for name in ["<img src=x onerror=alert(1)>", "Ve\r\nga", "Ve\u{1b}ga"] {
        let refused = put(&app, "demo", name, STATE_REPOSITORY, "");
        assert!(is_fault(&refused, "the name of this computer"), "{name:?}: {refused}");
    }
    assert!(setup_file(&world).is_none(), "a refused name set the page up");

    // The second try goes on from there.
    let done = put(&app, "demo", "", STATE_REPOSITORY, "");
    assert_eq!(done["done"], "demo is on the page.", "{done}");
    let shown = page(&app);
    assert_eq!((&shown["set_up"], &shown["repos"][0]["on"]), (&json!(true), &json!(true)), "{shown}");
    assert!(world.path("units/pulsar-page.timer").is_file(), "nothing looks for requests");
    let secret = fs::read_to_string(world.path("config/page.key")).expect("the secret").trim().to_string();

    let token = format!("github_pat_{}", "d".repeat(40));
    let phone = Phone { token: token.clone(), also: vec![], more: vec![] };
    world.github.hosted(|page| page.phones.push(phone));
    let headers = format!("X-Session: {}\r\nX-Name: my-phone\r\nX-Token: {token}\r\nX-Letters: 23456789ABCD\r\n", app.session);
    let drawn = request(app.port, "POST", "/phones/add", &headers);
    assert!(drawn.contains("\"code\":[\""), "no code is drawn: {drawn}");

    let another = put(&app, "demo", "", "acme/else", "");
    assert!(is_fault(&another, "the state repository is acme/pulsar-state, not acme/else"), "{another}");
    let renamed = put(&app, "demo", "Vega", "", "");
    assert_eq!(renamed["done"], "demo is on the page.", "{renamed}");
    assert_eq!(page(&app)["name"], "Vega");
    let off = app.post("/phones/page/off", &[("Repo", "demo")]);
    assert!(off["done"].as_str().is_some_and(|done| done.contains("gets no more state")), "{off}");
    let shown = page(&app);
    assert_eq!((&shown["set_up"], &shown["repos"][0]["on"]), (&json!(true), &json!(false)), "the devices are gone: {shown}");
    // A lost phone is still shut out, with no repository on the page.
    let headers = format!("X-Session: {}\r\nX-Name: my-phone\r\n", app.session);
    let locked = request(app.port, "POST", "/phones/lock-out", &headers);
    assert!(locked.contains("\"token\":\"pulsar-page-my-phone\""), "{locked}");
    let new_secret = fs::read_to_string(world.path("config/page.key")).expect("the secret").trim().to_string();
    assert_ne!(new_secret, secret);
    assert_eq!(app.ask("GET", "/phones", &[])["devices"], json!([]));
    assert!(!locked.contains(&new_secret), "{locked}");

    for answer in [asked, other, done, another, renamed, off, page(&app), json!(drawn)] {
        let answer = answer.to_string();
        assert!(!answer.contains(&secret) && !answer.contains(&token), "an answer holds a secret: {answer}");
    }
}

#[test]
fn the_code_of_another_computer_is_asked_for_and_a_wrong_one_changes_nothing() {
    let mut world = world!();
    world.with_page().look();
    // Now this is a second computer of the person: what the first one wrote stays on GitHub.
    for file in ["config/page.json", "config/page.key"] {
        fs::remove_file(world.path(file)).expect("a file of the first computer");
    }
    world.write("state/page/computer.json", &json!({"id": "c".repeat(32), "name": "Rigel"}).to_string());
    let app = opened(&mut world);
    let head = |world: &World| world.git(&["-C", &world.path("state.git").display().to_string(), "rev-parse", "main"], "");
    let before = head(&world);

    let asked = put(&app, "demo", "", "", "");
    assert_eq!((&asked["needs"], &asked["why"]), (&json!("code"), &json!("")), "{asked}");
    let wrong = "22222-22222-22222-22222-22222-22222";
    let refused = put(&app, "demo", "", "", wrong);
    assert_eq!(refused["needs"], "code", "{refused}");
    assert!(refused["why"].as_str().is_some_and(|why| why.contains("not the code of your page")), "{refused}");
    assert!(!refused.to_string().contains(wrong), "{refused}");
    assert!(setup_file(&world).is_none() && !world.path("config/page.key").exists() && head(&world) == before);

    let done = put(&app, "demo", "", "", SECRET);
    assert_eq!(done["done"], "demo is on the page.", "{done}");
    assert!(!done.to_string().contains(SECRET), "{done}");

    // The repository stays on the page when the secret goes, so the screen has to say it and ask again.
    assert_eq!(page(&app)["secret"], true);
    fs::remove_file(world.path("config/page.key")).expect("the secret");
    let shown = page(&app);
    assert_eq!((&shown["secret"], &shown["repos"][0]["on"]), (&json!(false), &json!(true)), "{shown}");
    let asked = put(&app, "demo", "", "", "");
    assert_eq!(asked["needs"], "code", "{asked}");
    for answer in [
        app.post("/phones/form", &[("Name", "my-phone")]),
        app.post("/phones/add", &[("Name", "my-phone"), ("Token", "x"), ("Letters", "23456789ABCD")]),
    ] {
        assert!(!answer.to_string().contains("terminal"), "{answer}");
    }
}

#[test]
fn nobody_else_sets_the_page_up_or_takes_a_repository_off_it() {
    let mut world = world!();
    world.with_page().look();
    let app = opened(&mut world);
    let before = setup_file(&world);
    let session = format!("X-Session: {}\r\n", app.session);
    let words = "X-Repo: demo\r\n";
    for (method, headers) in [
        ("POST", words.to_string()),
        ("POST", format!("X-Session: {}\r\n{words}", "0".repeat(48))),
        ("POST", format!("{session}Origin: https://evil.example\r\n{words}")),
        ("GET", format!("{session}{words}")),
    ] {
        for address in ["/phones/page/on", "/phones/page/off"] {
            let answer = request(app.port, method, address, &headers);
            assert!(answer.starts_with("HTTP/1.1 404"), "{method} {address}: {answer}");
        }
    }
    for repo in ["other", "../demo", "demo/../demo", "acme/demo", ""] {
        for answer in [put(&app, repo, "", "", ""), app.post("/phones/page/off", &[("Repo", repo)])] {
            assert!(is_fault(&answer, "is not linked on this computer"), "{repo:?}: {answer}");
        }
    }
    assert_eq!(setup_file(&world), before);

    // An agent session gets no app, so no session of it.
    world.set("PULSAR_CAN", "code");
    let ran = world.pulsar(&["open"]);
    assert_ne!(ran.code, Some(0), "{ran:?}");
}

#[test]
fn a_request_of_the_phone_page_sets_no_page_up_and_takes_none_off() {
    let mut world = world!();
    let page = world.with_page();
    page.look();
    let file = || fs::read_to_string(page.world.path("config/page.json")).expect("the setup");
    let before = file();
    let sent: Vec<String> =
        ["page", "page-on", "page-off", "connect"].iter().map(|kind| page.asks(kind, json!({"repo": "demo"}))).collect();
    page.look();
    for id in sent {
        assert!(!page.result(&id).is_some_and(|(done, _)| done), "a request of the phone page was done");
    }
    assert_eq!(file(), before);
}

#[test]
fn the_screen_says_which_linked_repositories_are_on_the_page() {
    let mut world = world!();
    world.with_page();
    let app = opened(&mut world);
    let shown = page(&app);
    assert_eq!(shown["set_up"], true, "{shown}");
    assert!(shown["repos"].as_array().is_some_and(|all| all.contains(&json!({"repo": "demo", "on": true}))), "{shown}");
}

#[test]
fn the_app_answers_its_other_screens_while_the_set_up_waits_for_github() {
    let mut world = world!();
    world.with_page();
    let app = opened(&mut world);
    world.github.hosted(|page| page.silent = vec![STATE_REPOSITORY]);
    let headers = format!("X-Session: {}\r\nX-Repo: demo\r\n", app.session);
    let (port, asked_before) = (app.port, world.github.requests().len());
    std::thread::spawn(move || request(port, "POST", "/phones/page/on", &headers));
    let waits = |world: &World| world.github.requests().iter().skip(asked_before).any(|call| call.path.contains("pulsar-state"));
    let end = Instant::now() + Duration::from_secs(20);
    while !waits(&world) {
        assert!(Instant::now() < end, "the set-up never asked GitHub");
        std::thread::sleep(Duration::from_millis(20));
    }
    let began = Instant::now();
    assert_eq!(page(&app)["set_up"], true);
    assert!(app.ask("GET", "/repositories/list", &[])["repos"].is_array());
    assert!(began.elapsed() < Duration::from_secs(10), "the app waited with the set-up");
}
