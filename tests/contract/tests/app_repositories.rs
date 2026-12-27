//! The screens Repositories and Link of the local app, from outside: a link up to the last gate, and each yes that must
//! not count.
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::thread::sleep;
use std::time::{Duration, Instant};

use contract::world::BOB;
use contract::{World, world};
use generate::Seeded;
use generate::hostile;

use crate::kept_setup::{assert_rights, checkout_and_own, login_with_scopes, with_umask};
use regex::Regex;
use serde_json::Value;

/// The app of a computer, with a session.
pub(crate) struct App {
    port: u16,
    session: String,
}

fn request(port: u16, method: &str, address: &str, headers: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the app listens");
    stream.set_read_timeout(Some(Duration::from_secs(120))).expect("a time");
    write!(stream, "{method} {address} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{headers}\r\n").expect("the app takes it");
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

pub(crate) fn opened(world: &mut World) -> App {
    opened_with_umask(world, None)
}

fn opened_with_umask(world: &mut World, umask: Option<u32>) -> App {
    world.program("browse", &format!("printf '%s\\n' \"$1\" >> '{}'", world.path("browsed").display()));
    world.set("DISPLAY", ":0");
    world.set("BROWSER", "browse");
    world.set("PULSAR_APP_IDLE_SECONDS", "60");
    let code = match umask {
        Some(umask) => with_umask(world, umask).arg("open").status().expect("the program starts").code(),
        None => world.pulsar(&["open"]).code,
    };
    assert_eq!(code, Some(0));
    let browsed = fs::read_to_string(world.path("browsed")).expect("the browser was called");
    let text = fs::read_to_string(browsed.lines().last().expect("with a file")).expect("the file for the browser");
    let address = text.split_once("url=http://127.0.0.1:").expect("an address of this computer").1;
    let (port, rest) = address.split_once("/#").expect("a code behind #");
    let code = rest.split_once('"').expect("its end").0;
    let port = port.parse().expect("a port");
    let answer = request(port, "POST", "/session", &format!("X-Code: {code}\r\n"));
    let session = answer
        .split_once("\"session\":\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .unwrap_or_else(|| panic!("no session: {answer:?} {text}"))
        .0;
    App { port, session: session.to_string() }
}

/// As `encodeURIComponent` of the page, or a little more.
fn encoded(word: &str) -> String {
    word.bytes().map(|byte| if byte.is_ascii_alphanumeric() { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

impl App {
    fn ask(&self, method: &str, address: &str, words: &[(&str, &str)]) -> Value {
        let mut headers = format!("X-Session: {}\r\n", self.session);
        for (name, word) in words {
            headers.push_str(&format!("X-{name}: {}\r\n", encoded(word)));
        }
        let answer = request(self.port, method, address, &headers);
        let body = answer.split_once("\r\n\r\n").map_or("", |(_, body)| body);
        serde_json::from_str(body).unwrap_or_else(|_| panic!("{address}: {answer}"))
    }

    pub(crate) fn post(&self, address: &str, words: &[(&str, &str)]) -> Value {
        self.ask("POST", address, words)
    }

    /// The progress of the link, once `ready` says so.
    fn link_until(&self, ready: impl Fn(&Value) -> bool) -> Value {
        let end = Instant::now() + Duration::from_secs(90);
        loop {
            let now = self.ask("GET", "/link", &[]);
            if ready(&now) {
                return now;
            }
            assert!(Instant::now() < end, "the link did not get there: {now}");
            sleep(Duration::from_millis(50));
        }
    }

    /// Link the folder, say yes to each question, and give the kinds of the questions and the last progress.
    fn link(&self, folder: &str) -> (Vec<String>, Value) {
        assert_eq!(self.post("/link/start", &[("folder", folder)]).get("fault"), None);
        let mut asked = Vec::new();
        loop {
            let now = self.link_until(|now| now["running"] == false || !now["question"].is_null());
            let question = &now["question"];
            if question.is_null() {
                return (asked, now);
            }
            let kind = question["kind"].as_str().expect("a kind").to_string();
            let yes = if kind == "control-page" { "no" } else { "yes" };
            let number = question["number"].as_str().expect("a number").to_string();
            asked.push(kind);
            assert_eq!(self.post("/link/answer", &[("question", &number), ("yes", yes)]).get("fault"), None);
        }
    }
}

fn steps<'a>(now: &'a Value, kind: &'a str) -> impl Iterator<Item = &'a Value> {
    now["steps"].as_array().into_iter().flatten().filter(move |step| step["kind"] == kind)
}

/// What a link could change: the branches on GitHub, and the timers.
fn traces(world: &World) -> (String, bool) {
    let bare = world.path("demo.git").display().to_string();
    let units = fs::read_dir(world.path("units")).is_ok_and(|mut all| all.next().is_some());
    (world.git(&["-C", &bare, "for-each-ref"], ""), units)
}

/// Covers: open
#[test]
fn a_link_in_the_app_asks_what_the_terminal_asks_and_reaches_you_can_go() {
    // The questions of the terminal before and after the merge, in a world of its own.
    let there = world!().before_setup();
    let asked_at_terminal = |typed: &str, words: &[&str]| {
        let ran = there.at_terminal(words, typed);
        let prompts = [("Start?", "plan"), ("Set it up now?", "control-page")];
        prompts.into_iter().filter(|(prompt, _)| ran.out.contains(prompt)).map(|(_, kind)| kind).collect::<Vec<_>>()
    };
    let before_merge = asked_at_terminal("y\nn\n", &["setup"]);
    there.merge_setup();
    let after_merge = asked_at_terminal("n\n", &["setup", "apply"]);

    let mut world = world!().before_setup();
    let app = opened(&mut world);
    let folder = world.checkout().display().to_string();
    let (asked, first) = app.link(&folder);
    assert_eq!(asked, before_merge, "{first}");
    let waits = steps(&first, "gate").any(|step| step["name"] == "merge" && step["state"] == "you");
    assert!(waits, "the merge is the owner's: {first}");
    assert!(!traces(&world).1, "a timer before every gate");

    world.merge_setup();
    let (asked, last) = app.link(&folder); // a second start goes on there, and the one yes holds
    assert_eq!(asked, after_merge, "{last}");
    assert_eq!(last["fault"], Value::Null, "{last}");
    assert_eq!(steps(&last, "can-go").count(), 1, "{last}");
    let end = steps(&last, "end").next().expect("the end");
    assert_eq!(end["passed"], end["of"], "{last}");
    assert!(world.path("units/pulsar-demo-dream-team.timer").is_file(), "no timer after the last gate");

    let listed = app.ask("GET", "/repositories/list", &[]);
    assert_eq!(listed["repos"][0]["repo"], "demo", "{listed}");
    assert!(listed["repos"][0]["squads"].as_array().is_some_and(|squads| !squads.is_empty()), "{listed}");
}

#[test]
fn a_yes_to_another_plan_and_a_folder_that_is_no_project_are_refused() {
    let mut world = world!().before_setup();
    let app = opened(&mut world);
    let before = traces(&world);
    let link_to = world.path("elsewhere");
    std::os::unix::fs::symlink(world.path("state"), &link_to).expect("a link");
    for folder in [world.path("nothing"), world.path("state"), world.path("config"), link_to] {
        let answer = app.post("/link/start", &[("folder", &folder.display().to_string())]);
        assert!(answer["fault"].is_string(), "{}: {answer}", folder.display());
    }

    let folder = world.checkout().display().to_string();
    assert_eq!(app.post("/link/start", &[("folder", &folder)]).get("fault"), None);
    let asked = app.link_until(|now| !now["question"].is_null());
    let number = asked["question"]["number"].as_str().expect("the number of the plan");
    let another = if number == "0000000000" { "1111111111" } else { "0000000000" };
    assert!(app.post("/link/answer", &[("question", another), ("yes", "yes")])["fault"].is_string());
    assert_eq!(app.ask("GET", "/link", &[])["question"], asked["question"], "the question still waits");
    app.post("/link/answer", &[("question", number), ("yes", "no")]);
    let ended = app.link_until(|now| now["running"] == false);
    assert!(ended["fault"].as_str().is_some_and(|fault| fault.contains("nothing changed")), "{ended}");
    assert_eq!(traces(&world), before);
}

/// A linked repository, with the app.
fn linked() -> (World, App) {
    let mut world = world!().before_setup();
    let ran = world.at_terminal(&["setup"], "y\nn\n");
    assert_eq!(ran.code, Some(3), "{}", ran.out);
    world.merge_setup();
    let ran = world.pulsar(&["setup", "apply"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let app = opened(&mut world);
    (world, app)
}

/// Another person merges this command as the setup of the repository.
fn merge_setup_command(world: &World, command: &str) {
    world.git(&["fetch", "-q", "origin"], "");
    world.git(&["checkout", "-q", "-B", "main", "origin/main"], "");
    let text = fs::read_to_string(world.path("demo/.skills/pulsar/config.toml")).expect("the settings");
    let line = Regex::new(r"(?m)^setup = .*$").expect("a pattern");
    assert!(line.is_match(&text), "{text}");
    world.merge(BOB, &[(".skills/pulsar/config.toml", &line.replace(&text, format!("setup = \"{command}\"").as_str()))]);
}

#[test]
fn a_yes_to_settings_counts_only_for_what_was_opened_and_shown() {
    let (world, app) = linked();
    let accepted = || fs::read_to_string(world.path("state/setup/demo.accepted.json")).expect("what was accepted");
    merge_setup_command(&world, "echo ONE");
    let look = |app: &App| {
        let look = app.post("/repositories/look", &[("repo", "demo")]);
        let number = look["look"].as_str().expect("a look").to_string();
        (number, look["changes"].as_array().expect("changes").len())
    };
    let yes = |number: &str| app.post("/repositories/accept", &[("look", number), ("branch", "")]);
    let open = |number: &str, change: usize| app.post("/repositories/open", &[("look", number), ("change", &change.to_string())]);

    assert!(yes("made-up")["fault"].is_string(), "a yes to settings that were not shown");
    let (number, changes) = look(&app);
    assert!(changes > 0);
    assert!(yes(&number)["fault"].as_str().is_some_and(|fault| fault.contains("open each change")));
    let shown: Vec<Value> = (0..changes).map(|change| open(&number, change)).collect();
    assert!(shown.iter().any(|one| one["after"].as_str().is_some_and(|after| after.contains("echo ONE"))), "{shown:?}");
    assert!(!accepted().contains("echo ONE"));

    merge_setup_command(&world, "echo TWO");
    let late = yes(&number);
    assert!(late["fault"].as_str().is_some_and(|fault| fault.contains("merged since")), "{late}");
    assert!(!accepted().contains("echo ONE") && !accepted().contains("echo TWO"), "{}", accepted());

    let (number, changes) = look(&app);
    for change in 0..changes {
        open(&number, change);
    }
    assert_eq!(yes(&number).get("fault"), None);
    assert!(accepted().contains("echo TWO"), "{}", accepted());
    assert!(yes(&number)["fault"].is_string(), "one yes for one look");
}

/// A moved default branch ends a sync before the settings are compared. The screen must still offer its yes.
#[test]
fn a_moved_default_branch_gets_its_button_and_its_row() {
    let (world, app) = linked();
    let waits = || app.ask("GET", "/repositories/list", &[])["repos"][0]["waits"] == true;
    assert!(!waits());
    let hub = world.path("demo.git").display().to_string();
    world.git(&["-C", &hub, "branch", "trunk", "main"], "");
    world.git(&["-C", &hub, "symbolic-ref", "HEAD", "refs/heads/trunk"], "");
    assert_ne!(world.pulsar(&["sync"]).code, Some(0));
    assert!(waits(), "no button for a branch that only a yes of the person takes");
    let start = app.ask("GET", "/start", &[]);
    let need = start["needs"].as_array().expect("needs").iter().find(|need| need["next"] == "pulsar accept demo");
    assert!(need.is_some_and(|need| need["text"].as_str().is_some_and(|text| text.contains("trunk"))), "{start}");

    let look = app.post("/repositories/look", &[("repo", "demo")]);
    let number = look["look"].as_str().unwrap_or_else(|| panic!("no look: {look}")).to_string();
    for change in 0..look["changes"].as_array().expect("changes").len() {
        app.post("/repositories/open", &[("look", &number), ("change", &change.to_string())]);
    }
    assert_eq!(app.post("/repositories/accept", &[("look", &number), ("branch", "trunk")]).get("fault"), None);
    assert!(!waits(), "the note stays after the yes");
}

#[test]
fn pause_resume_and_taking_off_do_what_the_screen_showed() {
    let (world, app) = linked();
    let repo = [("repo", "demo")];
    let listed = || app.ask("GET", "/repositories/list", &[])["repos"][0].clone();
    app.post("/repositories/pause", &repo);
    assert_eq!(listed()["paused"], true);
    app.post("/repositories/resume", &[("repo", "demo"), ("reason", "")]);
    assert_eq!(listed()["paused"], false);
    // A pause of pulsar itself ends only after its reason was shown.
    world.write("state/paused/demo", "the agents' app changed `main` itself\n");
    assert!(app.post("/repositories/resume", &[("repo", "demo"), ("reason", "")])["fault"].is_string());
    assert_eq!(listed()["paused"], true);
    let reason = listed()["reason"].as_str().expect("the reason").to_string();
    app.post("/repositories/resume", &[("repo", "demo"), ("reason", &reason)]);
    assert_eq!(listed()["paused"], false);

    let goes = app.post("/repositories/what-goes", &repo);
    let (text, seen) = (goes["text"].as_str().expect("the text"), goes["seen"].as_str().expect("its hash"));
    assert!(text.contains("Goes:") && text.contains("Stays:"), "{text}");
    assert!(app.post("/repositories/remove", &[("repo", "demo"), ("seen", "another")])["fault"].is_string());
    assert!(world.path("units/pulsar-demo-dream-team.timer").is_file());
    assert_eq!(app.post("/repositories/remove", &[("repo", "demo"), ("seen", seen)]).get("fault"), None);
    assert!(!world.path("units/pulsar-demo-dream-team.timer").exists());
    assert_eq!(app.ask("GET", "/repositories/list", &[])["repos"], Value::Array(Vec::new()));
}

/// What the app says to these bytes, "" when it drops them. The writing side closes, so a request that is not whole ends.
fn raw(port: u16, bytes: &[u8]) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the app listens");
    stream.set_read_timeout(Some(Duration::from_secs(20))).expect("a time");
    // The app may drop a request before it has all of it.
    let _ = stream.write_all(bytes);
    let _ = stream.shutdown(Shutdown::Write);
    let mut answer = Vec::new();
    if let Err(error) = stream.read_to_end(&mut answer) {
        assert!(!matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut), "no end of the answer to {bytes:?}");
    }
    String::from_utf8_lossy(&answer).into_owned()
}

/// The requests with words of their own: the method, the address, the header that holds them, "" for the body, good words, and
/// the other headers that the request needs to reach their reader.
const OWN: [(&str, &str, &str, &str, &str); 3] = [
    ("POST", "/act", "X-Act", r#"{"act":"stop","job":"j0123abcd"}"#, ""),
    ("POST", "/repositories/accept", "X-Look", "0123456789abcdef", "X-Branch: \r\n"),
    ("POST", "/request?repo=demo", "", r#"{"v":1,"do":"pause","id":"0b5f3d9a-1111-2222-3333-444455556666"}"#, ""),
];

/// Generated requests, as `crates/generate` breaks a good one. Without the session, each gets the one refusal or nothing.
#[test]
fn a_broken_request_gets_the_one_refusal_and_the_app_goes_on() {
    // With a linked repository: without one, `/request` ends before it reads its body.
    let (_world, app) = linked();
    let port = app.port;
    let whole = |method: &str, address: &str, more: &str| format!("{method} {address} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{more}\r\n");
    let refusal = raw(port, whole("GET", "/state", "X-Session: wrong\r\n").as_bytes());
    assert!(refusal.starts_with("HTTP/1.1 404 ") && refusal.ends_with("\r\n\r\nNot found.\n"), "{refusal}");
    let goods = |session: &str| {
        let with = format!("X-Session: {session}\r\n");
        [
            whole("GET", "/state", &with),
            whole("GET", "/places", &with),
            whole("POST", "/session", "X-Code: 0123456789abcdef\r\n"),
            whole("POST", "/act", &format!("{with}X-Act: %7B%22act%22%3A%22test%22%7D\r\n")),
            whole("POST", "/repositories/accept", &format!("{with}X-Look: 1\r\nX-Branch: \r\n")),
            whole("POST", "/request?repo=demo", &format!("{with}Content-Length: 2\r\n")) + "{}",
        ]
    };
    // A request of `OWN` with a valid session, and these bytes as its words.
    let with_words = |own: usize, given: &[u8]| {
        let (method, address, header, _, more) = OWN[own];
        let session = format!("X-Session: {}\r\n{more}", app.session);
        if header.is_empty() {
            let head = format!("{session}Content-Length: {}\r\n", given.len());
            [whole(method, address, &head).into_bytes(), given.to_vec()].concat()
        } else {
            let value: String = given.iter().map(|byte| format!("%{byte:02X}")).collect();
            whole(method, address, &format!("{session}{header}: {value}\r\n")).into_bytes()
        }
    };
    // Unbroken, each gets past every refusal. Else the broken ones would try nothing.
    for (own, (_, address, _, good, _)) in OWN.iter().enumerate() {
        let answer = raw(port, &with_words(own, good.as_bytes()));
        assert!(answer.starts_with("HTTP/1.1 200 "), "{address} with good words: {answer}");
    }
    let strange = goods("wrong");
    let number = |name: &str| std::env::var(name).ok().map(|value| value.parse::<u64>().expect("a number"));
    let (start, many) = (number("GENERATE_SEED").unwrap_or(1), 600);
    for seed in start..start + many {
        let mut seeded = Seeded::new(seed);
        let good = seeded.below(strange.len());
        let input = hostile::broken(&mut seeded, strange[good].as_bytes());
        let answer = raw(port, &input);
        let page = input.starts_with(b"GET / ") && answer.starts_with("HTTP/1.1 200 ");
        let said = String::from_utf8_lossy(&input[..input.len().min(300)]).into_owned();
        assert!(answer.is_empty() || answer == refusal || page, "seed {seed}: {said:?} got {answer}");
        // With the session, a whole request reaches the reader of its words. So an empty answer is a fault, such as a panic.
        let own = seed as usize % OWN.len();
        let (_, address, _, good, _) = OWN[own];
        let broken = hostile::broken(&mut seeded, good.as_bytes());
        let broken = &broken[..broken.len().min(2_000)];
        let answer = raw(port, &with_words(own, broken));
        let said = String::from_utf8_lossy(broken).into_owned();
        assert!(answer.starts_with("HTTP/1.1 "), "seed {seed}, {address} with {said:?}: no answer");
    }
    assert!(app.ask("GET", "/state", &[])["version"].is_string(), "the app is gone");
}

#[test]
fn an_act_of_these_screens_needs_a_session() {
    let mut world = world!();
    let app = opened(&mut world);
    for address in ["/link/start", "/link/answer", "/repositories/accept", "/repositories/remove", "/repositories/pause"] {
        let answer = request(app.port, "POST", address, "X-Repo: demo\r\nX-Folder: %2Ftmp\r\n");
        assert!(answer.starts_with("HTTP/1.1 404 "), "{address}: {answer}");
    }
}

#[test]
fn a_run_that_goes_on_is_named_and_nothing_is_taken_off() {
    let (world, app) = linked();
    let goes = app.post("/repositories/what-goes", &[("repo", "demo")]);
    let seen = goes["seen"].as_str().expect("the hash of what goes");
    fs::create_dir_all(world.path("state/locks")).expect("the locks");
    let file = fs::File::options().create(true).truncate(false).write(true).open(world.path("state/locks/demo-dream-team.lock"));
    let run = file.expect("the lock of a run");
    run.lock().expect("nobody has it");
    let refused = app.post("/repositories/remove", &[("repo", "demo"), ("seen", seen)]);
    assert!(refused["fault"].as_str().is_some_and(|fault| fault.contains("at work") && fault.contains("dream-team")), "{refused}");
    assert!(world.path("units/pulsar-demo-dream-team.timer").is_file());
}

/// The merge can hold other settings than the plan. Then the link asks for them, and the app takes that yes itself.
#[test]
fn a_link_whose_merge_holds_other_settings_takes_the_yes_in_the_app() {
    let mut world = world!().before_setup();
    let app = opened(&mut world);
    let folder = world.checkout().display().to_string();
    app.link(&folder);
    world.merge_setup();
    merge_setup_command(&world, ": other");

    assert_eq!(app.post("/link/start", &[("folder", &folder)]).get("fault"), None);
    let now = app.link_until(|now| !now["question"].is_null() || now["running"] == false);
    assert_eq!(now["question"]["kind"], "settings", "{now}");
    let look = app.post("/repositories/look", &[("repo", "demo")]);
    let number = look["look"].as_str().unwrap_or_else(|| panic!("no look: {look}")).to_string();
    let changes = look["changes"].as_array().expect("changes").len();
    for change in 0..changes {
        app.post("/repositories/open", &[("look", &number), ("change", &change.to_string())]);
    }
    assert_eq!(app.post("/repositories/accept", &[("look", &number), ("branch", "")]).get("fault"), None);
    let question = now["question"]["number"].as_str().expect("its number");
    app.post("/link/answer", &[("question", question), ("yes", "yes")]);
    let last = loop {
        let now = app.link_until(|now| now["running"] == false || !now["question"].is_null());
        match now["question"]["number"].as_str() {
            Some(number) => app.post("/link/answer", &[("question", number), ("yes", "no")]),
            None => break now,
        };
    };
    let settings = steps(&last, "gate").find(|step| step["name"] == "settings").expect("the gate");
    assert_eq!(settings["state"], "pass", "{last}");
    assert_eq!(steps(&last, "can-go").count(), 1, "the link stops there: {last}");
}

/// A new right for the person's login asks for a code in the browser, so the app shows its command and runs nothing.
#[test]
fn a_command_that_widens_the_login_is_shown_and_never_run_by_the_app() {
    let mut world = world!().before_setup();
    login_with_scopes(&world, "'repo'");
    let app = opened(&mut world);
    let (asked, ended) = app.link(&world.checkout().display().to_string());
    assert!(!asked.contains(&"command".to_string()), "{asked:?}");
    let shown = steps(&ended, "command").any(|step| step["command"].as_str().is_some_and(|line| line.ends_with("-s workflow")));
    assert!(shown, "the command is not shown: {ended}");
    let scopes = fs::read_to_string(world.path("scopes")).expect("the scopes");
    assert_eq!(scopes.trim(), "'repo'", "the command ran");
}

/// Covers: open
#[test]
fn the_files_of_a_link_in_the_app_get_the_rights_that_the_persons_shell_gives() {
    for umask in [0o000, 0o022] {
        let mut world = world!().before_setup();
        let before = checkout_and_own(&world);
        let app = opened_with_umask(&mut world, Some(umask));
        let folder = world.checkout().display().to_string();
        let (_, last) = app.link(&folder);
        assert!(steps(&last, "gate").any(|step| step["name"] == "merge" && step["state"] == "you"), "{last}");
        assert_rights(&world, &before, umask);
    }
}
