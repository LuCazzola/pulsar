//! The page that takes GitHub's answer, asked as a browser asks, and as others on this computer could. GitHub is that of the
//! outside suite. No real app is made.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use base::Computer;
use base::systemd::Systemd;
use contract::GitHub;
use contract::github::{APP, CLIENT_ID, key};
use github::api::Api;
use github::app::{App, files_of, is_here};
use github::app_checks::{self, Check, End};
use github::newapp::{Addresses, Wanted, installed, keep, make, wait_installed};
use serde_json::{Value, json};

const URL: &str = "https://github.com/acme/demo.git";
const CONVERT: &str = "POST /app-manifests/the-code/conversions";
const LONG: Duration = Duration::from_secs(20);

fn computer(at: &Path) -> Computer {
    Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, vec![])
}

fn made(owner: &str) -> Value {
    json!({"owner": {"login": owner}, "slug": APP, "client_id": CLIENT_ID, "client_secret": "not-kept", "pem": key().0})
}

/// Send `text` to the page as it is. "" when the page closes without a word.
fn send(host: &str, text: &str) -> String {
    let mut stream = TcpStream::connect(host).expect("the page listens");
    let _ = stream.write_all(text.as_bytes());
    let mut said = String::new();
    let _ = stream.read_to_string(&mut said);
    said
}

fn browse(host: &str, path: &str) -> String {
    send(host, &format!("GET /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n"))
}

/// What the page knows, for who opened it at its secret address.
struct Page {
    host: String,
    form: String,
    state: String,
    elsewhere: String,
}

/// One try to make the app, with a person that does `act` once the page is there. Returns how it ended, and what it told.
fn attempt(at: &Path, github: &GitHub, time: Duration, act: impl FnOnce(&Page, Sender<String>) + Send) -> (Option<String>, Vec<String>) {
    let here = computer(at);
    let wanted = Wanted { computer: &here, repo: "demo", url: URL, owner: "acme", name: "demo", organization: false };
    let ((paste, pasted), (opened, addresses), mut told) = (channel(), channel::<(String, String)>(), Vec::new());
    let (host, app) = std::thread::scope(|scope| {
        let person = scope.spawn(move || {
            let (here, elsewhere) = addresses.recv().expect("the addresses");
            let (host, door) = here.strip_prefix("http://").and_then(|rest| rest.split_once('/')).expect("an address");
            let form = browse(host, door);
            let state = form.split_once("state=").expect("the state").1.split('"').next().expect("its end").to_string();
            act(&Page { host: host.into(), form, state, elsewhere }, paste);
            host.to_string()
        });
        let show = |at: &Addresses| {
            opened.send((at.here.clone(), at.elsewhere.clone())).expect("a person");
            Ok(())
        };
        let app = make(&wanted, &Api::at(&github.url()), time, &pasted, show, |fault| told.push(fault.to_string()));
        (person.join().expect("the person"), app.expect("a page"))
    });
    assert!(host.starts_with("127.0.0.1:"), "open to other computers: {host}");
    assert!(TcpStream::connect(&host).is_err(), "the page is still open");
    assert_eq!(app.is_some(), is_here(&here, "demo"));
    (app, told)
}

fn exchanges(github: &GitHub) -> usize {
    github.requests().iter().filter(|call| call.path.starts_with("/app-manifests/")).count()
}

#[test]
fn the_app_comes_with_two_answers_at_one_moment_and_its_code_is_used_once() {
    let (folder, github) = (tempfile::tempdir().expect("a folder"), GitHub::start());
    github.answer(CONVERT, 201, made("Acme"));
    let (app, told) = attempt(folder.path(), &github, LONG, |page, _| {
        assert!(
            page.form.contains("action=\"https://github.com/settings/apps/new?state=") && page.form.contains("no-store"),
            "{}",
            page.form
        );
        let path = format!("made?code=the-code&state={}", page.state);
        // Both have the page's ear before one has an answer.
        let mut both = [(); 2].map(|()| TcpStream::connect(&page.host).expect("the page listens"));
        for stream in &mut both {
            write!(stream, "GET /{path} HTTP/1.1\r\nHost: {}\r\n\r\n", page.host).expect("a request");
        }
        let said = both.map(|mut stream| {
            let mut said = String::new();
            stream.read_to_string(&mut said).expect("an answer");
            said
        });
        assert!(
            said.iter().any(|said| said.starts_with("HTTP/1.1 302 ") && said.contains(&format!("/apps/{APP}/installations/new"))),
            "{said:?}"
        );
        assert!(!said.concat().contains("the-code") && !said.concat().contains("PRIVATE KEY"), "{said:?}");
    });
    assert_eq!((app.as_deref(), told, exchanges(&github)), (Some(APP), vec![], 1));
    let here = computer(folder.path());
    for file in files_of(&here, "demo") {
        assert_eq!(file.metadata().expect("a file").permissions().mode() & 0o777, 0o600, "{}", file.display());
        assert!(!std::fs::read_to_string(&file).expect("a file").contains("not-kept"), "the client secret was kept");
    }
    assert!(App::of(&here, "demo").is_ok());
}

#[test]
fn the_page_answers_nobody_else() {
    let (folder, github) = (tempfile::tempdir().expect("a folder"), GitHub::start());
    github.answer(CONVERT, 201, made("acme"));
    let (app, told) = attempt(folder.path(), &github, Duration::from_secs(3), |page, _| {
        let good = format!("made?code=the-code&state={}", page.state);
        let port = page.host.split(':').nth(1).expect("a port");
        let mut refused = vec![
            browse(&page.host, ""),
            browse(&page.host, "form"),
            browse(&page.host, "made"),
            browse(&page.host, &format!("made?code=the-code&state=x{}", page.state)),
            browse(&page.host, "made?code=the-code&state="),
            browse(&page.host, &format!("made?code=&state={}", page.state)),
            browse(&page.host, &format!("made?code={}&state={}", "a".repeat(201), page.state)),
            send(&page.host, &format!("GET /{good} HTTP/1.1\r\n\r\n")),
            send(&page.host, &format!("GET /{good} HTTP/1.1\r\nHost: {0}\r\nHost: {0}\r\n\r\n", page.host)),
            send(&page.host, &format!("POST /{good} HTTP/1.1\r\nHost: {}\r\n\r\n", page.host)),
        ];
        for code in ["../the-code", "the-code%2f", "the.code", "the/code"] {
            refused.push(browse(&page.host, &format!("made?code={code}&state={}", page.state)));
        }
        for host in ["evil.example", &format!("localhost:{port}"), "127.0.0.1"] {
            refused.push(send(&page.host, &format!("GET /{good} HTTP/1.1\r\nHost: {host}\r\n\r\n")));
        }
        for said in &refused {
            assert!(said.starts_with("HTTP/1.1 400 ") && !said.contains(&page.state), "{said}");
        }
    });
    // Nothing went to GitHub, and the time was over.
    assert_eq!((app, exchanges(&github)), (None, 0));
    assert_eq!(told, ["That is not the address that GitHub gave for this app"]);
}

#[test]
fn a_request_that_never_ends_holds_nobody() {
    let (folder, github) = (tempfile::tempdir().expect("a folder"), GitHub::start());
    github.answer(CONVERT, 201, made("acme"));
    let begun = Instant::now();
    let (app, _) = attempt(folder.path(), &github, LONG, |page, _| {
        let slow = TcpStream::connect(&page.host).expect("the page listens");
        (&slow).write_all(b"GET /made").expect("a part of a request");
        assert!(browse(&page.host, &format!("made?code=the-code&state={}", page.state)).starts_with("HTTP/1.1 302 "));
        // It sends a sign now and then, and is cut off all the same.
        let cut = (0..40).any(|_| {
            std::thread::sleep(Duration::from_millis(250));
            (&slow).write_all(b"x").is_err()
        });
        assert!(cut, "a slow request holds the page open");
    });
    assert!(app.is_some() && begun.elapsed() < LONG);
    let huge = attempt(&folder.path().join("other"), &github, Duration::from_secs(1), |page, _| {
        assert_eq!(send(&page.host, &format!("GET /{} HTTP/1.1\r\n", "a".repeat(100_000))), "");
    });
    assert_eq!(huge.0, None);
}

#[test]
fn an_answer_that_is_no_app_of_the_owner_keeps_nothing_and_shows_no_secret() {
    let github = GitHub::start();
    let changed = |name: &str, value: Value| {
        let mut made = made("acme");
        made[name] = value;
        made
    };
    let answers = [
        (201, made("mallory"), "That app belongs to mallory, not to acme"),
        (201, changed("pem", json!("-----BEGIN PRIVATE KEY-----")), "not a private key"),
        (201, changed("client_id", json!("x\nCLIENT_ID=y")), "a Client ID is letters and digits"),
        (201, changed("slug", json!("../x")), "did not say the name"),
        (201, json!({}), "a form that pulsar does not know"),
        (404, json!({"message": "Not Found: the-code"}), "it answered 404"),
        (502, json!({}), "it answered 502"),
    ];
    for (status, answer, reason) in answers {
        github.answer(CONVERT, status, answer);
        let folder = tempfile::tempdir().expect("a folder");
        let (app, told) = attempt(folder.path(), &github, Duration::from_secs(1), |page, _| {
            let said = browse(&page.host, &format!("made?code=the-code&state={}", page.state));
            assert!(said.starts_with("HTTP/1.1 400 ") && said.contains("Look at the terminal"), "{said}");
        });
        assert!(app.is_none() && told.len() == 1 && told[0].contains(reason), "{reason}: {told:?}");
        assert!(!told[0].contains("the-code") && !told[0].contains(key().0.lines().nth(1).expect("a line")), "{told:?}");
        assert!(!folder.path().join("config").exists(), "{reason}: something was written");
    }
}

#[test]
fn a_person_with_a_browser_elsewhere_pastes_the_address() {
    let (folder, github) = (tempfile::tempdir().expect("a folder"), GitHub::start());
    github.answer(CONVERT, 201, made("acme"));
    let (app, told) = attempt(folder.path(), &github, LONG, |page, paste| {
        assert!(page.elsewhere.starts_with("data:text/html;base64,PCFET0NUWVBFIGh0bWw+"), "{}", page.elsewhere);
        for line in ["", "what?", &format!("  http://{}/made?code=the-code&state={}\r", page.host, page.state)] {
            paste.send(line.into()).expect("the program reads");
        }
    });
    assert_eq!((app.as_deref(), told.len()), (Some(APP), 1), "{told:?}");
}

#[test]
fn a_form_that_nobody_saw_ends_it_at_once() {
    // The first call starts openssl. A test beside this one can start it while the page below is open, and until the program is
    // replaced that child has the socket too: the page would seem to stay open.
    key();
    let (folder, github) = (tempfile::tempdir().expect("a folder"), GitHub::start());
    let (here, (_, pasted)) = (computer(folder.path()), channel());
    let wanted = Wanted { computer: &here, repo: "demo", url: URL, owner: "acme", name: "demo", organization: true };
    let mut address = String::new();
    let show = |at: &Addresses| {
        address = at.here.clone();
        base::fail("no browser")
    };
    assert_eq!(make(&wanted, &Api::at(&github.url()), LONG, &pasted, show, |_| ()), base::fail("no browser"));
    let host = address.trim_start_matches("http://").split('/').next().expect("a host");
    assert!(TcpStream::connect(host).is_err(), "the page is still open");
}

#[test]
fn a_key_is_private_in_the_place_of_an_open_one() {
    let folder = tempfile::tempdir().expect("a folder");
    let here = computer(folder.path());
    std::fs::create_dir_all(&here.config).expect("a folder");
    let elsewhere = folder.path().join("elsewhere");
    std::fs::write(&elsewhere, "theirs").expect("a file");
    let [about, pem] = files_of(&here, "demo");
    std::fs::write(&pem, "old").expect("a file");
    std::fs::set_permissions(&pem, std::fs::Permissions::from_mode(0o644)).expect("an open file");
    std::os::unix::fs::symlink(&elsewhere, &about).expect("a link");
    keep(&here, "demo", URL, CLIENT_ID, &key().0).expect("the key");
    for file in [&about, &pem] {
        let is = file.symlink_metadata().expect("a file");
        assert!(is.is_file() && is.permissions().mode() & 0o777 == 0o600, "{}", file.display());
    }
    assert_eq!(std::fs::read_to_string(&elsewhere).as_deref().ok(), Some("theirs"));
}

/// A computer with the app.
fn with_app(at: &Path) -> (Computer, App) {
    let here = computer(at);
    keep(&here, "demo", URL, CLIENT_ID, &key().0).expect("the key");
    let app = App::of(&here, "demo").expect("the app");
    (here, app)
}

#[test]
fn an_app_that_is_not_installed_is_told_from_no_answer() {
    let (folder, github) = (tempfile::tempdir().expect("a folder"), GitHub::start());
    let ((_, app), api) = (with_app(folder.path()), Api::at(&github.url()));
    let there = "GET /repos/acme/demo/installation";
    assert_eq!(installed(&app, &api, "acme", "demo"), Ok(true));
    github.answer(there, 502, json!({}));
    assert!(installed(&app, &api, "acme", "demo").is_err());
    github.answer(there, 404, json!({}));
    assert_eq!(wait_installed(&app, &api, "acme", "demo", Duration::from_millis(200)), Ok(false));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            github.answer(there, 200, json!({"id": 7}));
        });
        assert_eq!(wait_installed(&app, &api, "acme", "demo", LONG), Ok(true));
    });
}

#[test]
fn the_checks_name_what_is_wrong_and_pass_nothing_that_is_not_known() {
    let (folder, github) = (tempfile::tempdir().expect("a folder"), GitHub::start());
    let (here, _) = with_app(folder.path());
    let all = app_checks::of(&here, "demo", URL, &|| Api::at(&github.url()));
    assert!(all.iter().all(Check::passed) && all.len() == 16, "{all:?}");
    assert!(github.open_tokens().is_empty(), "a token of the checks goes on");
    // Each answer, the check that it changes, and how that ends.
    let (app, there) = ("GET /app", "GET /repos/acme/demo/installation");
    let refs = "POST /repos/acme/demo/git/refs";
    let tokens = "POST /app/installations/7/access_tokens";
    let about = |may: Value| json!({"id": 6001, "slug": APP, "permissions": may});
    let (settings, on) = ("the app cannot change workflow files or settings", "installed on acme/demo");
    let few = json!({"id": 7, "repository_selection": "selected", "permissions": {"contents": "read", "issues": "write", "pull_requests": "write", "statuses": "write", "checks": "read", "actions": "read"}});
    let cases: Vec<(&str, &str, u16, Value, &str, bool, &str)> = vec![
        ("workflows", app, 200, about(json!({"workflows": "write"})), settings, true, "it has workflows"),
        ("settings", app, 200, about(json!({"administration": "read"})), settings, true, "it has administration"),
        ("no permissions", app, 200, about(Value::Null), settings, false, "did not say"),
        ("another key", app, 401, json!({}), "the app answers", true, "pulsar app --key"),
        ("no answer", app, 503, json!({}), "the app answers", false, "503"),
        ("not installed", there, 404, json!({}), on, true, "Install App"),
        ("no word on it", there, 500, json!({}), on, false, "500"),
        ("everywhere", there, 200, json!({"id": 7, "repository_selection": "all"}), on, true, "Only select repositories"),
        ("somewhere", there, 200, json!({"id": 7}), on, false, "did not say"),
        ("the runner writes no code", refs, 403, json!({}), "the runner's own token may write code", true, "Contents: Read and write"),
        ("not known", refs, 500, json!({}), "the runner's own token may write code", false, "500"),
        ("no token", tokens, 502, json!({}), "a token for code sessions", false, "502"),
    ];
    let look = |github: &GitHub, what: &str, item: &str, wrong: bool, word: &str| {
        let found = app_checks::of(&here, "demo", URL, &|| Api::at(&github.url()));
        let check = found.iter().find(|check| check.what.starts_with(item)).unwrap_or_else(|| panic!("{what}: {found:?}"));
        let right = match &check.end {
            End::Passed(_) => false,
            End::Wrong(why) => wrong && why.contains(word),
            End::NotKnown(why) => !wrong && why.contains(word),
        };
        assert!(right, "{what}: {check:?}");
        let secret = key().0.lines().nth(1).expect("a line of the key");
        assert!(!format!("{found:?}").contains(secret) && !format!("{found:?}").contains("ghs_"), "{found:?}");
    };
    for (what, call, code, answer, item, wrong, word) in cases {
        let fresh = GitHub::start();
        fresh.answer(call, code, answer);
        look(&fresh, what, item, wrong, word);
    }
    // GitHub gives more than was asked for.
    for (right, act) in [("contents", "write code"), ("statuses", "post a commit status")] {
        let fresh = GitHub::start();
        let wide = fresh.token(json!({right: "write"}));
        fresh.answer(tokens, 201, json!({"token": wide}));
        look(&fresh, "a session may write", &format!("a token for code sessions cannot {act}"), true, "fault of pulsar");
    }
    github.answer(there, 200, few);
    look(&github, "a permission is missing", "the app has the permissions", true, "it needs contents: Read and write. ");
}

#[test]
fn the_app_asks_for_its_own_permissions_alone_is_private_and_has_no_webhook() {
    let (folder, github) = (tempfile::tempdir().expect("a folder"), GitHub::start());
    let (app, _) = attempt(folder.path(), &github, Duration::from_secs(1), |page, _| {
        let value = page.form.split_once("name=\"manifest\" value=\"").expect("the manifest").1.split('"').next().expect("its end");
        let text = value.replace("&quot;", "\"").replace("&#x27;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
        let sent: Value = serde_json::from_str(&text).expect("a manifest");
        // No `workflows` and no `administration`: with one of them an agent could change what guards it.
        let may = json!({"contents": "write", "issues": "write", "pull_requests": "write", "statuses": "write", "checks": "read", "actions": "read"});
        assert_eq!(sent["default_permissions"], may);
        assert_eq!(
            (&sent["public"], &sent["hook_attributes"]["active"], &sent["default_events"]),
            (&json!(false), &json!(false), &json!([]))
        );
        assert_eq!(sent["redirect_url"], format!("http://{}/made", page.host));
    });
    // Nobody pressed the button: no app, and nothing on the disk.
    assert!(app.is_none() && !folder.path().join("config").exists());
}
