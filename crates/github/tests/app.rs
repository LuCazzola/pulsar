//! A token of the app, asked of the outside suite's GitHub. That one checks the signature with the app's public key, and
//! gives a token the permissions that were asked for.
use std::path::Path;

use base::systemd::Systemd;
use base::{Computer, Result};
use contract::GitHub;
use contract::github::{APP, CLIENT_ID, key};
use github::api::Api;
use github::app::{App, Role, Token};
use serde_json::{Value, json};

const URL: &str = "https://github.com/acme/demo.git";
const ASKS: &str = "/app/installations/7/access_tokens";

/// A computer that has the app with this key.
fn computer(at: &Path, client: &str, pem: &str) -> Computer {
    std::fs::write(at.join("demo.app.env"), format!("CLIENT_ID={client}\n")).expect("a file");
    std::fs::write(at.join("demo.app.pem"), pem).expect("a file");
    Computer::at(at, at.join("state"), at.to_path_buf(), Systemd { units: at.join("units"), live: false }, vec![])
}

fn token(github: &str, pem: &str, url: &str, role: Role) -> Result<Token> {
    let folder = tempfile::tempdir().expect("a folder");
    App::of(&computer(folder.path(), CLIENT_ID, pem), "demo")?.token(Api::at(github), url, role)
}

#[test]
fn a_token_is_for_one_repository_and_one_role_and_ends_with_its_use() {
    let github = GitHub::start();
    for (role, issues) in [(Role::Code, "write"), (Role::Review, "write"), (Role::Challenge, "read")] {
        let made = token(&github.url(), &key().0, URL, role).expect("a token");
        let may =
            json!({"contents": "read", "issues": issues, "pull_requests": "read", "statuses": "read", "checks": "read", "actions": "read"});
        assert_eq!(github.open_tokens(), std::slice::from_ref(&may), "{role:?}");
        let asked = github.requests().into_iter().rfind(|call| call.path == ASKS).expect("the request");
        assert_eq!((asked.who, asked.body), ("app", json!({"repositories": ["demo"], "permissions": may})));
        assert!(!made.secret().is_empty() && !format!("{made:?}").contains(made.secret()));
        drop(made);
        assert_eq!(github.open_tokens(), Vec::<Value>::new(), "{role:?}: the token goes on after its use");
    }
}

/// GitHub gives the older form of a key, and `openssl` of today writes the newer one.
#[test]
fn both_forms_of_a_key_sign() {
    let github = GitHub::start();
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("key.pem");
    std::fs::write(&file, &key().0).expect("the key");
    for form in [&["rsa", "-traditional"][..], &["pkcs8", "-topk8", "-nocrypt"]] {
        let done = std::process::Command::new("openssl").args(form).arg("-in").arg(&file).output().expect("openssl starts");
        assert!(done.status.success(), "{form:?}: {}", String::from_utf8_lossy(&done.stderr));
        token(&github.url(), &String::from_utf8_lossy(&done.stdout), URL, Role::Code).expect("a token");
    }
}

#[test]
fn a_github_without_a_right_answer_gives_no_token_and_no_fault_shows_a_secret() {
    let (secret, github) = (&key().0, GitHub::start());
    let line = secret.lines().nth(1).expect("a line of the key");
    let refused = |what: &str, url: &str, pem: &str, of: &str, reason: &str| {
        let fault = token(url, pem, of, Role::Code).expect_err(what).to_string();
        assert!(fault.contains(reason), "{what}: {fault}");
        let proof = github.requests().into_iter().map(|call| call.token).filter(|token| !token.is_empty());
        assert!(!fault.contains(line) && proof.into_iter().all(|proof| !fault.contains(&proof)), "{what}: {fault}");
    };
    refused("nobody listens", "http://127.0.0.1:1", secret, URL, "GitHub could not be reached");
    refused("no key", &github.url(), "no key", URL, "holds no RSA key");
    refused("another host", &github.url(), secret, "https://example.com/acme/demo", "needs a repository on GitHub");
    refused("another repository", &github.url(), secret, "https://github.com/acme/other", "404");
    let answers = [
        (500, json!({"message": "Server Error"}), "GitHub answered 500"),
        (201, json!({}), "a form that pulsar does not know"),
        (201, json!([]), "a form that pulsar does not know"),
        (201, json!({"token": ""}), "holds no token"),
        (201, json!({"token": "ghs_1\n    user: eve"}), "holds no token"),
    ];
    for (status, answer, reason) in answers {
        github.answer(&format!("POST {ASKS}"), status, answer.clone());
        refused(&format!("{status} {answer}"), &github.url(), secret, URL, reason);
    }
}

#[test]
fn the_runner_has_a_token_that_writes_code_and_ends_with_its_use() {
    let (folder, github) = (tempfile::tempdir().expect("a folder"), GitHub::start());
    let app = App::of(&computer(folder.path(), CLIENT_ID, &key().0), "demo").expect("the app");
    let made = app.runner_token(Api::at(&github.url()), URL).expect("a token");
    let may =
        json!({"contents": "write", "issues": "write", "pull_requests": "write", "statuses": "write", "checks": "read", "actions": "read"});
    assert_eq!(github.open_tokens(), [may]);
    assert!(!format!("{made:?}").contains(made.secret()));
    drop(made);
    assert!(github.open_tokens().is_empty());
}

#[test]
fn the_login_of_the_app_is_the_one_that_github_names() {
    let (folder, github) = (tempfile::tempdir().expect("a folder"), GitHub::start());
    let here = computer(folder.path(), CLIENT_ID, &key().0);
    let login = || App::of(&here, "demo").expect("the app").login(&here, "demo", &Api::at(&github.url()));
    let real = format!("{APP}[bot]");
    assert_eq!(login().as_ref(), Ok(&real));
    let kept = |client: &str| {
        base::files::write_whole(&here.state.join("app/demo.json"), &json!({"client": client, "login": "kept[bot]"}).to_string())
            .expect("a file");
    };
    kept(CLIENT_ID);
    assert_eq!(login(), Ok("kept[bot]".into()), "the answer that Python kept");
    kept("another app");
    assert_eq!(login(), Ok(real));
    github.answer("GET /app", 200, json!({"slug": ""}));
    assert!(login().is_err());
}

#[test]
fn the_bot_has_the_address_that_github_shows_and_is_asked_for_once() {
    let (folder, github) = (tempfile::tempdir().expect("a folder"), GitHub::start());
    let here = computer(folder.path(), CLIENT_ID, &key().0);
    let app = App::of(&here, "demo").expect("the app");
    let token = app.token(Api::at(&github.url()), URL, Role::Code).expect("a token");
    let bot = app.bot(&here, "demo", &token).expect("the bot");
    assert_eq!(bot.login, format!("{APP}[bot]"));
    assert!(bot.email.ends_with(&format!("+{APP}[bot]@users.noreply.github.com")), "{bot:?}");
    let calls = github.requests().len();
    assert_eq!((app.bot(&here, "demo", &token), github.requests().len()), (Ok(bot), calls), "it is kept, as Python keeps it");
}

/// The repository of the control page is not for an agent, so a doubt about it is no no.
#[test]
fn a_token_says_which_repository_it_reads() {
    let github = GitHub::start();
    let made = token(&github.url(), &key().0, URL, Role::Code).expect("a token");
    assert_eq!(made.reads("acme/demo"), Ok(true));
    assert_eq!(made.reads("acme/page"), Ok(false));
    github.answer("GET /repos/acme/page", 500, json!({}));
    assert!(made.reads("acme/page").is_err());
}

#[test]
fn a_computer_without_the_app_says_how_to_get_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let whole = computer(folder.path(), "", &key().0);
    assert!(App::of(&whole, "demo").err().is_some_and(|fault| fault.to_string().contains("CLIENT_ID")));
    assert!(App::of(&whole, "other").err().is_some_and(|fault| fault.to_string().contains("pulsar app")));
}
