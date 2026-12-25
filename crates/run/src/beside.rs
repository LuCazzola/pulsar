//! What the runner does while a session works: it renews the login, and it answers what the session asks of it.
use std::path::Path;
use std::sync::LazyLock;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, SystemTime};

use base::text::pattern;
use base::{Result, files};
use github::app::Token;
use github::login::Login;
use github::session::{ANSWERS, ASKS};
use regex::Regex;
use serde_json::json;
use session::WorkingCopy;
use session::copy::SCRATCH;

/// GitHub ends a token after an hour.
pub const RENEWAL: Duration = Duration::from_secs(45 * 60);
/// Until the next try, when GitHub gave none.
const AGAIN: Duration = Duration::from_secs(15);
/// Between two looks for a request.
const LOOK: Duration = Duration::from_millis(100);
const NOT_YET: &str =
    "the runner of this pulsar does not push, open, review or merge anything yet, and it knows no locks. Nothing was done";

/// Do `work`, the session in `copy`, with `login` renewed after each `every`.
pub fn while_it_works<T>(
    login: &mut Login,
    every: Duration,
    token: impl Fn() -> Result<Token> + Send,
    copy: &WorkingCopy,
    work: impl FnOnce() -> T,
) -> T {
    let (over, ended) = channel::<()>();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            // The clock on the wall: a computer that slept gets a new token as soon as it wakes up.
            let mut due = SystemTime::now() + every;
            while ended.recv_timeout(LOOK) == Err(RecvTimeoutError::Timeout) {
                refuse_all(copy);
                if SystemTime::now() >= due {
                    // The present token holds for a while, so a fault here ends nothing.
                    let renewed = token().and_then(|token| login.renew(token));
                    due = SystemTime::now() + if renewed.is_ok() { every } else { AGAIN };
                }
            }
        });
        let _over = over; // it goes when the work ends, also in a panic
        work()
    })
}

/// Answer each request of the session with a no and its reason: who asks waits for an answer.
fn refuse_all(copy: &WorkingCopy) {
    static REQUEST: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}\.json$"));
    let answers = copy.folder().with_file_name(ANSWERS);
    for name in copy.names_in(&format!("{SCRATCH}/{ASKS}")).iter().filter(|name| REQUEST.is_match(name)) {
        let answer = answers.join(Path::new(name));
        if !answer.exists() {
            let _ = files::write_whole(&answer, &json!({"ok": false, "text": NOT_YET}).to_string()); // the next look tries again
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::time::Instant;

    use base::Computer;
    use base::systemd::Systemd;
    use contract::GitHub;
    use contract::github::{CLIENT_ID, key};
    use github::api::Api;
    use github::app::{App, Role};
    use serde_json::Value;

    use super::*;

    const URL: &str = "https://github.com/acme/demo";
    const NAME: &str = "0a1b2c3d-0000-4000-8000-0123456789ab.json";

    fn until(what: &str, holds: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !holds() {
            assert!(Instant::now() < end, "{what} did not come");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Run `work` in a session whose login is renewed after each `every`. `work` gets the folder around the working copy.
    fn during(every: Duration, github: &GitHub, work: impl FnOnce(&Path)) {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path().canonicalize().expect("it is there");
        fs::write(at.join("demo.app.env"), format!("CLIENT_ID={CLIENT_ID}\n")).expect("a file");
        fs::write(at.join("demo.app.pem"), &key().0).expect("a file");
        fs::create_dir_all(at.join("work").join(SCRATCH)).expect("a folder");
        fs::create_dir(at.join(ANSWERS)).expect("a folder");
        let computer = Computer::at(&at, at.join("state"), at.clone(), Systemd { units: at.join("units"), live: false }, vec![]);
        let app = App::of(&computer, "demo").expect("the app");
        let token = || app.token(Api::at(&github.url()), URL, Role::Code);
        let mut login = Login::write(token().expect("a token"), "demo[bot]", &at.join("gh")).expect("a login");
        let copy = WorkingCopy::at(&at.join("work")).expect("a working copy");
        while_it_works(&mut login, every, token, &copy, || work(&at));
    }

    #[test]
    fn a_long_session_gets_a_new_token_before_the_old_one_ends() {
        let github = GitHub::start();
        during(Duration::ZERO, &github, |_| until("the second token", || github.open_tokens().len() >= 2));
    }

    #[test]
    fn each_request_is_refused_with_its_reason() {
        let github = GitHub::start();
        during(RENEWAL, &github, |at| {
            let asks = at.join("work").join(SCRATCH).join(ASKS);
            fs::create_dir(&asks).expect("a folder");
            for name in ["half.part", "no-request.json", NAME] {
                fs::write(asks.join(name), "{\"do\": \"push\"}").expect("a request");
            }
            until("the answer", || at.join(ANSWERS).join(NAME).is_file());
            let said: Value = serde_json::from_slice(&fs::read(at.join(ANSWERS).join(NAME)).expect("it")).expect("JSON");
            assert!(said["ok"] == false && said["text"].as_str().is_some_and(|why| why.contains("Nothing was done")), "{said}");
            assert_eq!(fs::read_dir(at.join(ANSWERS)).expect("the folder").count(), 1, "what is no request got an answer");
        });
    }

    /// A session can put a link anywhere in its copy, and the runner reads outside the sandbox.
    #[test]
    fn a_request_through_a_link_is_none() {
        let github = GitHub::start();
        during(RENEWAL, &github, |at| {
            fs::create_dir(at.join("theirs")).expect("a folder");
            fs::write(at.join("theirs").join(NAME), "{}").expect("a file of somebody");
            symlink(at.join("theirs"), at.join("work").join(SCRATCH).join(ASKS)).expect("a link");
            std::thread::sleep(LOOK * 4);
            assert_eq!(fs::read_dir(at.join(ANSWERS)).expect("the folder").count(), 0, "the runner followed a link");
        });
    }

    /// GitHub gives no token for a while, and the session goes on with the one that it has.
    #[test]
    fn a_renewal_that_fails_ends_nothing() {
        let github = GitHub::start();
        during(Duration::ZERO, &github, |at| {
            let asks = "/app/installations/7/access_tokens";
            github.answer(&format!("POST {asks}"), 500, json!({}));
            let before = github.requests().len();
            until("a refused renewal", || github.requests()[before..].iter().any(|call| call.path == asks && call.status == 500));
            assert!(at.join("gh").is_dir() && !github.open_tokens().is_empty(), "the login is gone");
        });
        assert!(github.open_tokens().is_empty(), "a token goes on after its session");
    }

    #[test]
    fn nothing_goes_on_after_the_session() {
        let (github, last) = (GitHub::start(), Cell::new(0));
        during(Duration::ZERO, &github, |_| {
            until("a renewal", || github.requests().len() > 4);
            last.set(github.requests().len());
        });
        let after = github.requests().len();
        std::thread::sleep(LOOK * 3);
        assert!(after >= last.get() && github.requests().len() == after, "the login is renewed after its session");
    }
}
