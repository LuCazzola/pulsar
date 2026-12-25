//! The login of a session: the files from which its `gh` reads the token, and the git settings of its copy.
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use base::Computer;
use base::programs::{git, must};
use base::systemd::Systemd;
use contract::GitHub;
use contract::github::{CLIENT_ID, key};
use github::api::Api;
use github::app::{App, Role, Token};
use github::login::{Login, act_as_the_app, is_the_persons};

const URL: &str = "git@github.com:acme/demo.git";

fn token(github: &GitHub) -> Token {
    let folder = tempfile::tempdir().expect("a folder");
    let at = folder.path();
    std::fs::write(at.join("demo.app.env"), format!("CLIENT_ID={CLIENT_ID}\n")).expect("a file");
    std::fs::write(at.join("demo.app.pem"), &key().0).expect("a file");
    let units = Systemd { units: at.join("units"), live: false };
    let computer = Computer::at(at, at.join("state"), at.to_path_buf(), units, vec![]);
    App::of(&computer, "demo").expect("the app").token(Api::at(&github.url()), URL, Role::Code).expect("a token")
}

#[test]
fn a_login_is_for_this_person_alone_and_ends_with_its_use() {
    let (github, folder) = (GitHub::start(), tempfile::tempdir().expect("a folder"));
    let (token, at) = (token(&github), folder.path().join("gh"));
    let secret = token.secret().to_string();
    let login = Login::write(token, "demo-app[bot]", &at).expect("a login");
    let mode = |path: &Path| path.metadata().expect("it is there").permissions().mode() & 0o777;
    assert_eq!((mode(&at), mode(&at.join("hosts.yml")), mode(&at.join("config.yml"))), (0o700, 0o600, 0o600));
    let hosts = std::fs::read_to_string(at.join("hosts.yml")).expect("the file");
    assert!(hosts.contains(&format!("\n    oauth_token: {secret}\n")) && hosts.contains("\n    user: demo-app[bot]\n"), "{hosts}");
    assert_eq!(github.open_tokens().len(), 1);
    drop(login);
    assert!(!at.exists() && github.open_tokens().is_empty(), "the login goes on after its use");
}

/// A session is longer than the hour of a token.
#[test]
fn a_renewed_login_has_the_new_token_and_all_of_them_end_with_it() {
    let (github, folder) = (GitHub::start(), tempfile::tempdir().expect("a folder"));
    let at = folder.path().join("gh");
    let mut login = Login::write(token(&github), "demo-app[bot]", &at).expect("a login");
    for open in [2, 3] {
        let next = token(&github);
        let secret = next.secret().to_string();
        login.renew(next).expect("a renewal");
        assert_eq!(github.open_tokens().len(), open, "a call that has the token before it still works");
        let files: Vec<_> = at.read_dir().expect("the folder").map(|entry| entry.expect("a file").path()).collect();
        assert_eq!(files.len(), 2, "{files:?}");
        assert!(files.iter().all(|file| file.metadata().expect("it").permissions().mode() & 0o777 == 0o600));
        let holds = |file: &std::path::PathBuf| std::fs::read_to_string(file).expect("a text").matches(&secret).count();
        assert_eq!(files.iter().map(holds).sum::<usize>(), 2);
    }
    drop(login);
    assert!(!at.exists());
    // GitHub ended the oldest by its hour, which the stand-in does not know.
    assert_eq!(github.open_tokens().len(), 1);
}

/// A full disk, for one: the runner tries again soon, each time with another token.
#[test]
fn a_renewal_that_cannot_be_written_leaves_no_token() {
    let (github, folder) = (GitHub::start(), tempfile::tempdir().expect("a folder"));
    let at = folder.path().join("gh");
    let mut login = Login::write(token(&github), "demo-app[bot]", &at).expect("a login");
    std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o500)).expect("closed");
    for _ in 0..5 {
        assert!(login.renew(token(&github)).is_err());
        assert_eq!(github.open_tokens().len(), 1, "the one in the files stays, and no other");
    }
    std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o700)).expect("open");
    drop(login);
    assert!(github.open_tokens().is_empty(), "tokens go on after their session");
}

#[test]
fn a_login_that_cannot_be_written_ends_its_token() {
    let (github, folder) = (GitHub::start(), tempfile::tempdir().expect("a folder"));
    let at = folder.path().join("gh");
    assert!(Login::write(token(&github), "eve\n    oauth_token: 1", &at).is_err());
    assert!(!at.exists() && github.open_tokens().is_empty());
    // A folder that is there is not ours, so nothing is written in it, and it stays.
    std::fs::create_dir(&at).expect("a folder");
    assert!(Login::write(token(&github), "demo-app[bot]", &at).is_err());
    assert!(at.is_dir() && github.open_tokens().is_empty());
}

#[test]
fn git_asks_the_login_of_the_session_and_no_other() {
    let folder = tempfile::tempdir().expect("a folder");
    let at = folder.path();
    let ask = |args: &[&str]| must(git(at, args), "git").expect("git answers");
    ask(&["init", "--quiet"]);
    ask(&["remote", "add", "origin", "/a/checkout"]);
    ask(&["config", "credential.helper", "store"]);
    act_as_the_app(at, URL).expect("the settings");
    assert_eq!(ask(&["config", "--local", "remote.origin.url"]), "https://github.com/acme/demo.git");
    let helpers = ask(&["config", "--local", "--get-all", "-z", "credential.helper"]);
    assert_eq!(helpers, "\0!gh auth git-credential\0", "the empty one first: it drops those of the person");

    ask(&["config", "url.ssh://git@github.com/.insteadOf", "https://github.com/"]);
    let fault = act_as_the_app(at, URL).expect_err("a push over SSH").to_string();
    assert!(fault.contains("insteadOf"), "{fault}");
    assert!(act_as_the_app(at, "https://example.com/acme/demo").is_err());
}

#[test]
fn no_variable_leads_to_a_login_of_the_person() {
    assert!(["GH_TOKEN", "SSH_AUTH_SOCK", "DBUS_SESSION_BUS_ADDRESS"].into_iter().all(is_the_persons));
    assert!(!["PATH", "PULSAR_SESSION"].into_iter().any(is_the_persons));
}
