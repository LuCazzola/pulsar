//! Pulsar's own message to the person's phone: a comment of the agents' app that names the owner, so GitHub's app shows it.
//! It goes on one closed issue, which no agent takes. What already went is a reference on GitHub, `refs/pulsar/told/<key>`:
//! GitHub lets one computer make it, so nothing goes twice, also after a restart.
use std::collections::BTreeSet;

use base::messages::Messages;
use base::repository::Clone as Cached;
use base::text::{cut, plain_line};
use base::{Computer, Result, fail, pause, routines, tables};
use desk::identity::Identity;
use github::api::Api;
use github::app::App;
use github::data::{Comment, Issue};
use github::labels::Labels;
use github::{Gh, Policy, Runner, ask};
use jiff::{SignedDuration, Timestamp, Zoned};
use serde_json::{Value, json};

/// After a message, what comes waits for this long and goes as one.
const GATHER: SignedDuration = SignedDuration::from_mins(10);
const REFS: &str = "pulsar/told";
/// The label of the one issue that the messages stand on.
const LABEL: &str = "pulsar-messages";
const TITLE: &str = "Pulsar's messages to you";
const ABOUT: &str = "Pulsar comments here when a question waits for you, or when it paused itself. It is no task. Keep it closed.";

/// One thing that the person has to hear of.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Event {
    /// The same for the same thing on every look and every computer.
    key: String,
    line: String,
}

/// What the sending needs of GitHub.
trait Place {
    /// The keys of all that went.
    fn told(&self) -> Result<BTreeSet<String>>;
    /// When the last message went, None before the first one.
    fn last(&self) -> Result<Option<Timestamp>>;
    /// False when the key is taken, so another computer says it.
    fn claim(&self, key: &str) -> Result<bool>;
    fn release(&self, key: &str) -> Result<()>;
    fn post(&self, text: &str) -> Result<()>;
}

/// Send what is new as one message, when the time for one is there.
fn deliver(place: &impl Place, settings: Messages, events: Vec<Event>, head: &str, now: &Zoned) -> Result<()> {
    if events.is_empty() || settings.quiet.is_some_and(|quiet| quiet.holds(now.time())) {
        return Ok(());
    }
    let told = place.told()?;
    let new: Vec<Event> = events.into_iter().filter(|event| !told.contains(&event.key)).collect();
    if new.is_empty() || place.last()?.is_some_and(|last| now.timestamp().duration_since(last) < GATHER) {
        return Ok(());
    }
    let mut mine = Vec::new();
    let claimed = new.into_iter().try_for_each(|event| {
        if place.claim(&event.key)? {
            mine.push(event);
        }
        Ok(())
    });
    let sent = claimed.and_then(|()| {
        if mine.is_empty() {
            return Ok(());
        }
        let lines: Vec<String> = mine.iter().map(|event| format!("- {}", event.line)).collect();
        place.post(&format!("{head}\n\n{}", lines.join("\n")))
    });
    // What did not go is free again for the next look.
    sent.map_err(|fault| match mine.iter().try_for_each(|event| place.release(&event.key)) {
        Ok(()) => fault,
        Err(also) => fault.after(format!("a message may never come, because its mark stays ({also})")),
    })
}

/// Words of a title or a reason as the message holds them: one line that calls nobody and links nowhere else.
fn words(text: &str) -> String {
    let plain = plain_line(text).replace('@', "(at)").replace('[', "(").replace(']', ")").replace(['<', '>'], "");
    cut(&plain, 200)
}

/// Look once at one repository, and send what is due. Nothing to do when its switch is off.
pub fn tend(computer: &Computer, repo: &str) -> Result<()> {
    let settings = Messages::of(computer, repo)?;
    if !settings.on {
        return Ok(());
    }
    let now = Zoned::now();
    if settings.quiet.is_some_and(|quiet| quiet.holds(now.time())) {
        return Ok(());
    }
    let url = routines::address_of(computer, repo)?;
    let clone = Cached::open(computer, repo, &url)?;
    let gh = Gh::at(&clone.folder);
    let policy = Policy::accepted(computer, &gh, &clone)?;
    let config = base::consent::accepted_config(computer, &clone).unwrap_or_default();
    let app = tables::text(tables::table(&config, "identity"), "github_app");
    if app.is_empty() {
        return fail("messages need the agents' app, and this repository names none");
    }
    let mut events = Vec::new();
    let why = pause::why(computer, repo)?;
    if !why.is_empty() {
        let here = Identity::here(computer)?;
        let since = pause::since(computer, repo).map_or(0, |since| since.as_second());
        let line = format!("Pulsar paused itself on {}: {}. Only `pulsar resume` in a terminal ends it.", words(&here.name), words(&why));
        events.push(Event { key: format!("pause-{}-{since}", here.id), line });
    }
    let label = Labels::of(&clone.folder)?.name("ready-for-human");
    let open: Vec<Issue> = gh.all(&format!("/issues?state=open&labels={}", github::gh::quoted(&label)))?;
    for issue in open.iter().filter(|issue| issue.pull_request.is_none() && policy.trusts(issue.user.as_ref())) {
        let comments: Vec<Comment> = gh.all(&format!("/issues/{}/comments", issue.number))?;
        if let Some(asked) = ask::waiting(&comments, &policy).filter(|asked| !asked.called) {
            let line = format!("#{}: [{}]({})", issue.number, words(&asked.title), asked.url);
            events.push(Event { key: format!("ask-{}", asked.comment), line });
        }
    }
    let owner = &policy.trust.owner().login;
    let head = format!("@{owner}: {} needs you.", words(&routines::full_name(&url)));
    let github = GitHub { computer, repo, url: &url, gh, app: format!("{app}[bot]"), runner: Default::default() };
    deliver(&github, settings, events, &head, &now)
}

struct GitHub<'a> {
    computer: &'a Computer,
    repo: &'a str,
    url: &'a str,
    /// The person's login, which reads.
    gh: Gh,
    app: String,
    /// The app's token, made when something is to be written.
    runner: std::cell::OnceCell<Runner>,
}

impl GitHub<'_> {
    fn runner(&self) -> Result<&Runner> {
        if let Some(runner) = self.runner.get() {
            return Ok(runner);
        }
        let runner = Runner::new(&App::of(self.computer, self.repo)?, Api::here(), self.url)?;
        Ok(self.runner.get_or_init(|| runner))
    }

    fn by_app(&self, user: Option<&guard::trust::Account>) -> bool {
        user.is_some_and(|user| user.login == self.app)
    }

    /// The numbers of the issues of the messages, the oldest first.
    fn places(&self) -> Result<Vec<u64>> {
        let all: Vec<Issue> = self.gh.all(&format!("/issues?state=all&labels={LABEL}"))?;
        let mut numbers: Vec<u64> = all.iter().filter(|one| self.by_app(one.user.as_ref())).map(|one| one.number).collect();
        numbers.sort_unstable();
        Ok(numbers)
    }
}

impl Place for GitHub<'_> {
    fn told(&self) -> Result<BTreeSet<String>> {
        let all: Vec<Value> = self.gh.all(&format!("/git/matching-refs/{REFS}/"))?;
        let before = format!("refs/{REFS}/");
        Ok(all.iter().filter_map(|one| one["ref"].as_str()?.strip_prefix(&before).map(str::to_string)).collect())
    }

    fn last(&self) -> Result<Option<Timestamp>> {
        let mut last = None;
        for number in self.places()? {
            let comments: Vec<Comment> = self.gh.all(&format!("/issues/{number}/comments"))?;
            let own = comments.iter().filter(|one| self.by_app(one.user.as_ref()));
            last = last.max(own.filter_map(|one| one.created_at.as_deref()?.parse().ok()).max());
        }
        Ok(last)
    }

    fn claim(&self, key: &str) -> Result<bool> {
        let commits: Vec<Value> = self.gh.get("/commits?per_page=1")?;
        let Some(sha) = commits.first().and_then(|commit| commit["sha"].as_str()) else {
            return fail("GitHub named no commit for the mark of a message");
        };
        match self.runner()?.post("/git/refs", &json!({"ref": format!("refs/{REFS}/{key}"), "sha": sha})) {
            Ok(_) => Ok(true),
            Err(fault) if fault.to_string().contains("already exists") => Ok(false),
            Err(fault) => Err(fault),
        }
    }

    fn release(&self, key: &str) -> Result<()> {
        self.gh.delete(&format!("/git/refs/{REFS}/{key}")).map(drop)
    }

    fn post(&self, text: &str) -> Result<()> {
        let number = match self.places()?.first() {
            Some(number) => *number,
            None => {
                let new = self.runner()?.post("/issues", &json!({"title": TITLE, "body": ABOUT, "labels": [LABEL]}))?;
                let Some(number) = new["number"].as_u64() else { return fail("GitHub did not say the number of the new issue") };
                self.runner()?.patch(&format!("/issues/{number}"), &json!({"state": "closed"}))?;
                number
            }
        };
        self.runner()?.post(&format!("/issues/{number}/comments"), &json!({"body": text})).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use base::messages::Quiet;

    use super::*;

    /// One GitHub for all computers.
    #[derive(Default)]
    struct Here {
        marks: RefCell<BTreeSet<String>>,
        sent: RefCell<Vec<(Timestamp, String)>>,
        now: Cell<Timestamp>,
        down: Cell<bool>,
        /// What a computer saw before another one took a key.
        stale: Cell<bool>,
    }

    impl Place for Here {
        fn told(&self) -> Result<BTreeSet<String>> {
            Ok(if self.stale.get() { BTreeSet::new() } else { self.marks.borrow().clone() })
        }
        fn last(&self) -> Result<Option<Timestamp>> {
            Ok(self.sent.borrow().last().map(|(when, _)| *when).filter(|_| !self.stale.get()))
        }
        fn claim(&self, key: &str) -> Result<bool> {
            Ok(self.marks.borrow_mut().insert(key.into()))
        }
        fn release(&self, key: &str) -> Result<()> {
            self.marks.borrow_mut().remove(key);
            Ok(())
        }
        fn post(&self, text: &str) -> Result<()> {
            if self.down.get() {
                return fail("GitHub is down");
            }
            self.sent.borrow_mut().push((self.now.get(), text.into()));
            Ok(())
        }
    }

    fn at(clock: &str) -> Zoned {
        format!("2026-12-28T{clock}:00+00:00[UTC]").parse().expect("a time")
    }

    fn look(github: &Here, clock: &str, keys: &[&str], quiet: &str) -> Result<()> {
        let now = at(clock);
        github.now.set(now.timestamp());
        let events = keys.iter().map(|key| Event { key: (*key).into(), line: format!("line {key}") }).collect();
        deliver(github, Messages { on: true, quiet: Quiet::read(quiet) }, events, "head", &now)
    }

    fn sent(github: &Here) -> Vec<String> {
        github.sent.borrow().iter().map(|(_, text)| text.replace("head\n\n", "").replace('\n', " ")).collect()
    }

    #[test]
    fn the_first_goes_at_once_and_what_follows_in_ten_minutes_as_one() {
        let github = Here::default();
        look(&github, "12:00", &["a"], "").expect("sent");
        look(&github, "12:01", &["a", "b"], "").expect("waits");
        look(&github, "12:09", &["a", "b", "c"], "").expect("waits");
        assert_eq!(sent(&github), ["- line a"]);
        look(&github, "12:10", &["a", "b", "c"], "").expect("sent");
        look(&github, "12:30", &["a", "b", "c"], "").expect("nothing new");
        assert_eq!(sent(&github), ["- line a", "- line b - line c"]);
    }

    #[test]
    fn nothing_goes_in_quiet_hours_and_what_was_answered_by_their_end_is_not_said() {
        let github = Here::default();
        look(&github, "23:00", &["a", "b"], "22:00-07:00").expect("quiet");
        look(&github, "06:59", &["b", "c"], "22:00-07:00").expect("quiet");
        assert!(sent(&github).is_empty());
        look(&github, "07:00", &["b", "c"], "22:00-07:00").expect("sent");
        assert_eq!(sent(&github), ["- line b - line c"]);
    }

    #[test]
    fn a_second_computer_and_a_look_after_a_restart_say_nothing_again() {
        let github = Here::default();
        look(&github, "12:00", &["a"], "").expect("sent");
        github.stale.set(true);
        look(&github, "12:00", &["a"], "").expect("the other one has it");
        assert_eq!(sent(&github), ["- line a"]);
    }

    #[test]
    fn a_message_that_did_not_go_goes_at_the_next_look() {
        let github = Here::default();
        github.down.set(true);
        assert!(look(&github, "12:00", &["a"], "").is_err());
        github.down.set(false);
        look(&github, "12:01", &["a"], "").expect("sent");
        assert_eq!(sent(&github), ["- line a"]);
    }

    #[test]
    fn words_of_a_title_call_nobody_and_link_nowhere() {
        let said = words("May @bob [click](x) <!-- hide -->\nnow?");
        assert!(!said.contains(['@', '[', ']', '<', '>', '\n']), "{said}");
    }
}
