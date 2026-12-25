//! What the runner does while a session works: it renews the login, and its desk does what the session asks for.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, SystemTime};

use base::Result;
use desk::Desk;
use github::app::Token;
use github::login::Login;

/// GitHub ends a token after an hour.
pub const RENEWAL: Duration = Duration::from_secs(45 * 60);
/// Until the next try, when GitHub gave none.
const AGAIN: Duration = Duration::from_secs(15);
/// Between two looks at the clock.
const LOOK: Duration = Duration::from_millis(100);

/// Tells both threads that the session is over, when it goes: also in a panic.
struct Over<'a> {
    served: &'a AtomicBool,
    _renewed: Sender<()>,
}

impl Drop for Over<'_> {
    fn drop(&mut self) {
        self.served.store(true, Ordering::Relaxed);
    }
}

/// Do `work`, the session that `desk` serves, with `login` renewed after each `every`. A request that runs when the work ends is
/// done first, so no push stays half done.
pub fn while_it_works<T>(
    login: &mut Login,
    every: Duration,
    token: impl Fn() -> Result<Token> + Send,
    desk: &mut Desk,
    work: impl FnOnce() -> T,
) -> T {
    let (over, (renewed, ended)) = (AtomicBool::new(false), channel::<()>());
    std::thread::scope(|scope| {
        let _over = Over { served: &over, _renewed: renewed };
        // Two threads: a push can take minutes, and the token ends at its own time.
        scope.spawn(|| desk.serve(&over));
        scope.spawn(move || {
            // The clock on the wall: a computer that slept gets a new token as soon as it wakes up.
            let mut due = SystemTime::now() + every;
            while ended.recv_timeout(LOOK) == Err(RecvTimeoutError::Timeout) {
                if SystemTime::now() >= due {
                    // The present token holds for a while, so a fault here ends nothing.
                    let renewed = token().and_then(|token| login.renew(token));
                    due = SystemTime::now() + if renewed.is_ok() { every } else { AGAIN };
                }
            }
        });
        work()
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;
    use std::path::Path;
    use std::time::Instant;

    use base::systemd::Systemd;
    use base::{Computer, Routine, Table, fail};
    use contract::GitHub;
    use contract::github::{CLIENT_ID, key};
    use desk::{Locks, Project};
    use github::api::Api;
    use github::app::{App, Bot, Role};
    use serde_json::{Value, json};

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
        fs::create_dir_all(at.join("work/.pulsar-run/asks")).expect("a folder");
        let computer = Computer::at(&at, at.join("state"), at.clone(), Systemd { units: at.join("units"), live: false }, vec![]);
        let app = App::of(&computer, "demo").expect("the app");
        let token = || app.token(Api::at(&github.url()), URL, Role::Code);
        let mut login = Login::write(token().expect("a token"), "demo[bot]", &at.join("gh")).expect("a login");
        let routine = json!({"id": "demo-max", "repo": "demo", "url": URL, "agent": "max", "can": "code"});
        let project = Project {
            computer: &computer,
            routine: &Routine(routine.as_object().expect("a table").clone()),
            settings: &Table::new(),
            protected: &[],
            bot: Bot { login: "demo[bot]".into(), email: "app@example.com".into() },
            me: 0,
            hands: Box::new(|| fail("no push in this test")),
        };
        let (copy, locks) = (at.join("work"), Locks::of(&computer, "demo", "demo-max").expect("the locks"));
        let mut desk = Desk::open(&project, &copy, locks).expect("a desk");
        while_it_works(&mut login, every, token, &mut desk, || work(&at));
    }

    #[test]
    fn a_long_session_gets_a_new_token_before_the_old_one_ends() {
        let github = GitHub::start();
        during(Duration::ZERO, &github, |_| until("the second token", || github.open_tokens().len() >= 2));
    }

    #[test]
    fn the_desk_answers_while_the_session_works() {
        let github = GitHub::start();
        during(RENEWAL, &github, |at| {
            fs::write(at.join("work/.pulsar-run/asks").join(NAME), r#"{"do": "jobs", "act": "list"}"#).expect("a request");
            until("the answer", || at.join("answers").join(NAME).is_file());
            let said: Value = serde_json::from_slice(&fs::read(at.join("answers").join(NAME)).expect("it")).expect("JSON");
            assert_eq!(said, json!({"ok": true, "text": "no job yet"}));
        });
    }

    /// A session that ends in a panic of its runner would else leave the two threads, and the runner would never end.
    #[test]
    fn a_panic_ends_both_threads() {
        let github = GitHub::start();
        let ended = std::panic::catch_unwind(|| during(RENEWAL, &github, |_| panic!("a fault of the program, in a test")));
        assert!(ended.is_err() && github.open_tokens().is_empty());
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
