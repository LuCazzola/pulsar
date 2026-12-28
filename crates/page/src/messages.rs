//! Pulsar's own message to the person's phone: a comment of the agents' app that names the owner, so GitHub's app shows it.
//! It goes on one closed issue, which no agent takes. What already went is a reference on GitHub, `refs/pulsar/told/<key>`:
//! GitHub lets one computer make it, so nothing goes twice, also after a restart.
//!
//! A line can be cut after GitHub did what was asked. So each computer writes down what it takes before it takes it, and a
//! message names what it says. The next look sends what is still owed, marked and not said.
use std::collections::BTreeSet;

use base::messages::Messages;
use base::repository::Clone as Cached;
use base::supervisor::{self, Watch};
use base::text::{cut, plain_line};
use base::{Computer, Result, fail, files, pause, routines, runs, tables};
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
    /// The lines below it, which belong to the same thing.
    more: Vec<String>,
    /// The person has something to do.
    needs: bool,
    /// The report of a time of the supervisor, which does not wait for other news.
    report: bool,
}

impl Event {
    fn waits(key: String, line: String) -> Event {
        Event { key, line, more: Vec::new(), needs: true, report: false }
    }
}

/// What the sending needs of GitHub.
trait Place {
    /// The keys that have a mark: a computer took them.
    fn told(&self) -> Result<BTreeSet<String>>;
    /// The messages that went, each with its time.
    fn messages(&self) -> Result<Vec<(Timestamp, String)>>;
    /// What this computer took and does not know to be said.
    fn owed(&self) -> Result<BTreeSet<String>>;
    fn owe(&self, keys: &BTreeSet<String>) -> Result<()>;
    /// False when the key is taken, so another computer says it.
    fn claim(&self, key: &str) -> Result<bool>;
    fn post(&self, text: &str) -> Result<()>;
}

/// How a message names one thing that it says. It does not show, and no title can hold it.
fn mark(key: &str) -> String {
    format!("<!-- pulsar-told {key} -->")
}

/// Send what is new as one message, when the time for one is there. It begins with `to`: who it calls, and of what.
fn deliver(place: &impl Place, settings: Messages, events: Vec<Event>, to: &str, now: &Zoned) -> Result<()> {
    if events.is_empty() || settings.quiet.is_some_and(|quiet| quiet.holds(now.time())) {
        return Ok(());
    }
    let told = place.told()?;
    let mut owed = place.owed()?;
    let due: Vec<Event> = events.into_iter().filter(|event| !told.contains(&event.key) || owed.contains(&event.key)).collect();
    if due.is_empty() {
        return Ok(());
    }
    let sent = place.messages()?;
    let said = |key: &str| sent.iter().any(|(_, text)| text.contains(&mark(key)));
    // What was answered by now, and what a cut answer hid, is owed no more.
    owed.retain(|key| !said(key) && due.iter().any(|event| event.key == *key));
    place.owe(&owed)?;
    let due: Vec<Event> = due.into_iter().filter(|event| !said(&event.key)).collect();
    let last = sent.iter().map(|(when, _)| *when).max();
    let gathers = !due.iter().any(|event| event.report);
    if due.is_empty() || (gathers && last.is_some_and(|last| now.timestamp().duration_since(last) < GATHER)) {
        return Ok(());
    }
    let mut mine = Vec::new();
    for event in due {
        if !told.contains(&event.key) {
            let first = owed.insert(event.key.clone());
            place.owe(&owed)?;
            if !place.claim(&event.key)? {
                if first {
                    owed.remove(&event.key);
                    place.owe(&owed)?;
                }
                continue;
            }
        }
        mine.push(event);
    }
    if mine.is_empty() {
        return Ok(());
    }
    let lines: Vec<String> = mine
        .iter()
        .map(|event| {
            let more: String = event.more.iter().map(|line| format!("\n  - {line}")).collect();
            format!("- {} {}{more}", event.line, mark(&event.key))
        })
        .collect();
    let head = match (mine.iter().any(|event| event.needs), mine.iter().any(|event| event.report)) {
        (true, true) => "needs you, and its supervisor has a report",
        (false, true) => "has a report of its supervisor",
        _ => "needs you",
    };
    place.post(&format!("{to} {head}.\n\n{}", lines.join("\n")))?;
    for event in &mine {
        owed.remove(&event.key);
    }
    place.owe(&owed)
}

/// Words of a title or a reason as the message holds them: one line that calls nobody and links nowhere else.
fn words(text: &str) -> String {
    let plain = plain_line(text).replace('@', "(at)").replace('[', "(").replace(']', ")").replace(['<', '>'], "");
    cut(&plain, 200)
}

/// Words that a session had a say in, in a code span: there GitHub calls nobody, links nothing and renders no HTML.
fn shown(text: &str) -> String {
    let plain = plain_line(text).replace('@', "(at)").replace(['<', '>'], "").replace('`', "'");
    format!("`{}`", cut(&plain, 300))
}

/// Why a time that is over has no report, as far as the runner knows.
fn why_silent(computer: &Computer, repo: &str, watch: &Watch, next: Option<i64>) -> String {
    if let Some(why) = &watch.stopped {
        return why.clone();
    }
    if watch.ended.is_none() {
        return "its program was stopped from outside, or the computer restarted".into();
    }
    if next.is_none() && supervisor::is_off(computer, repo) {
        return "you switched it off before it reported".into();
    }
    let last = watch.sessions(computer, repo, next).pop().and_then(|(_, folder)| runs::record(&folder).ok().flatten());
    match last.filter(|record| record.text("outcome") != "success") {
        Some(record) => {
            let first = record.text("summary").lines().next().unwrap_or_default();
            format!("its last session ended as {}: {first}", record.text("outcome"))
        }
        None => "its session ended without one".into(),
    }
}

/// The one message of a time that is over. `next` is when the time after it began.
fn reported(computer: &Computer, repo: &str, here: &str, watch: &Watch, next: Option<i64>) -> Event {
    let began = Timestamp::from_second(watch.started).map(base::limit::words).unwrap_or_default();
    let mut more: Vec<String> = match &watch.report {
        Some(report) => watch.stopped.iter().map(String::as_str).map(shown).chain(report.parts().iter().map(|part| shown(part))).collect(),
        None => vec![format!("No report: {}", shown(&why_silent(computer, repo, watch, next)))],
    };
    more.push(watch.spent(computer, repo, next, None).sentence());
    let line = format!("The time of the supervisor that began {began} is over.");
    Event { key: format!("report-{here}-{}", watch.started), line, more, needs: watch.stopped.is_some(), report: true }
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
    let here = Identity::here(computer)?;
    if !why.is_empty() {
        let since = pause::since(computer, repo).map_or(0, |since| since.as_second());
        let line = format!("Pulsar paused itself on {}: {}. Only `pulsar resume` in a terminal ends it.", words(&here.name), words(&why));
        events.push(Event::waits(format!("pause-{}-{since}", here.id), line));
    }
    // Each time of the supervisor that is over, once. A note that is damaged stops no other message.
    let mut damaged = None;
    let mut note = |read: Result<Option<Watch>>| {
        read.unwrap_or_else(|fault| {
            damaged = Some(fault);
            None
        })
    };
    let (running, (last, before)) =
        supervisor::seen(computer, repo, || (note(Watch::of(computer, repo)), note(Watch::before(computer, repo))));
    let next = last.as_ref().map(|watch| watch.started);
    if let Some(watch) = before {
        events.push(reported(computer, repo, &here.id, &watch, next));
    }
    if let Some(watch) = last.filter(|_| !running) {
        events.push(reported(computer, repo, &here.id, &watch, None));
    }
    let label = Labels::of(&clone.folder)?.name("ready-for-human");
    let open: Vec<Issue> = gh.all(&format!("/issues?state=open&labels={}", github::gh::quoted(&label)))?;
    for issue in open.iter().filter(|issue| issue.pull_request.is_none() && policy.trusts(issue.user.as_ref())) {
        let comments: Vec<Comment> = gh.all(&format!("/issues/{}/comments", issue.number))?;
        if let Some(asked) = ask::waiting(&comments, &policy).filter(|asked| !asked.called) {
            let line = format!("#{}: [{}]({})", issue.number, words(&asked.title), asked.url);
            events.push(Event::waits(format!("ask-{}", asked.comment), line));
        }
    }
    let owner = &policy.trust.owner().login;
    let to = format!("@{owner}: {}", words(&routines::full_name(&url)));
    let github = GitHub { computer, repo, url: &url, gh, app: format!("{app}[bot]"), runner: Default::default() };
    deliver(&github, settings, events, &to, &now)?;
    damaged.map_or(Ok(()), Err)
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

    fn owed_file(&self) -> std::path::PathBuf {
        self.computer.state.join("owed-messages").join(self.repo)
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
        // GitHub gives this list whole and takes no notice of pages, so one read is all of it.
        let all: Vec<Value> = self.gh.get(&format!("/git/matching-refs/{REFS}/"))?;
        let before = format!("refs/{REFS}/");
        Ok(all.iter().filter_map(|one| one["ref"].as_str()?.strip_prefix(&before).map(str::to_string)).collect())
    }

    fn messages(&self) -> Result<Vec<(Timestamp, String)>> {
        let mut messages = Vec::new();
        for number in self.places()? {
            let comments: Vec<Comment> = self.gh.all(&format!("/issues/{number}/comments"))?;
            messages.extend(comments.into_iter().filter(|one| self.by_app(one.user.as_ref())).filter_map(|one| {
                let when = one.created_at.as_deref()?.parse().ok()?;
                Some((when, one.body.unwrap_or_default()))
            }));
        }
        Ok(messages)
    }

    fn owed(&self) -> Result<BTreeSet<String>> {
        Ok(files::text(&self.owed_file())?.unwrap_or_default().lines().map(str::to_string).collect())
    }

    fn owe(&self, keys: &BTreeSet<String>) -> Result<()> {
        let lines: String = keys.iter().map(|key| format!("{key}\n")).collect();
        files::write_whole(&self.owed_file(), &lines)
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
        owed: RefCell<BTreeSet<String>>,
        now: Cell<Timestamp>,
        down: Cell<bool>,
        /// GitHub does it, and the answer is lost.
        cut_claim: Cell<bool>,
        cut_post: Cell<bool>,
        /// What a computer saw before another one took a key.
        stale: Cell<bool>,
    }

    impl Place for Here {
        fn told(&self) -> Result<BTreeSet<String>> {
            Ok(if self.stale.get() { BTreeSet::new() } else { self.marks.borrow().clone() })
        }
        fn messages(&self) -> Result<Vec<(Timestamp, String)>> {
            Ok(if self.stale.get() { Vec::new() } else { self.sent.borrow().clone() })
        }
        fn owed(&self) -> Result<BTreeSet<String>> {
            Ok(self.owed.borrow().clone())
        }
        fn owe(&self, keys: &BTreeSet<String>) -> Result<()> {
            self.owed.borrow_mut().clone_from(keys);
            Ok(())
        }
        fn claim(&self, key: &str) -> Result<bool> {
            let made = self.marks.borrow_mut().insert(key.into());
            if self.cut_claim.take() {
                return fail("the line was cut");
            }
            Ok(made)
        }
        fn post(&self, text: &str) -> Result<()> {
            if self.down.get() {
                return fail("GitHub is down");
            }
            self.sent.borrow_mut().push((self.now.get(), text.into()));
            if self.cut_post.take() {
                return fail("the line was cut");
            }
            Ok(())
        }
    }

    fn at(clock: &str) -> Zoned {
        format!("2026-12-28T{clock}:00+00:00[UTC]").parse().expect("a time")
    }

    fn look(github: &Here, clock: &str, keys: &[&str], quiet: &str) -> Result<()> {
        let now = at(clock);
        github.now.set(now.timestamp());
        let events = keys
            .iter()
            .map(|key| Event {
                report: key.starts_with('r'),
                needs: !key.starts_with('r'),
                ..Event::waits((*key).into(), format!("line {key}"))
            })
            .collect();
        deliver(github, Messages { on: true, quiet: Quiet::read(quiet) }, events, "head", &now)
    }

    fn sent(github: &Here) -> Vec<String> {
        let shown = |text: &str| {
            let lines = text.lines().skip(2).map(|line| line.split(" <!--").next().unwrap_or(line));
            lines.collect::<Vec<_>>().join(" ")
        };
        github.sent.borrow().iter().map(|(_, text)| shown(text)).collect()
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
    fn a_message_whose_answer_was_cut_never_goes_a_second_time() {
        let github = Here::default();
        github.cut_post.set(true);
        assert!(look(&github, "12:00", &["a"], "").is_err());
        for clock in ["12:01", "12:11", "12:30"] {
            look(&github, clock, &["a"], "").expect("it is there");
        }
        assert_eq!(sent(&github), ["- line a"]);
    }

    #[test]
    fn a_mark_whose_answer_was_cut_still_gets_its_message() {
        let github = Here::default();
        github.cut_claim.set(true);
        assert!(look(&github, "12:00", &["a"], "").is_err());
        look(&github, "12:01", &["a"], "").expect("sent");
        look(&github, "12:30", &["a"], "").expect("nothing new");
        assert_eq!(sent(&github), ["- line a"]);
    }

    #[test]
    fn a_report_does_not_wait_and_the_head_says_what_is_in_it() {
        let github = Here::default();
        look(&github, "12:00", &["a"], "").expect("sent");
        look(&github, "12:01", &["a", "r1"], "").expect("sent at once");
        look(&github, "13:00", &["a", "r1", "r2", "b"], "").expect("sent");
        let heads: Vec<String> = github.sent.borrow().iter().map(|(_, text)| text.lines().next().unwrap_or_default().into()).collect();
        let whole = "head needs you, and its supervisor has a report.";
        assert_eq!(heads, ["head needs you.", "head has a report of its supervisor.", whole]);
        look(&github, "23:00", &["r3"], "22:00-07:00").expect("quiet");
        assert_eq!(github.sent.borrow().len(), 3, "quiet hours hold a report too");
    }

    #[test]
    fn words_of_a_session_call_nobody_and_stay_in_their_code_span() {
        let said = shown("@bob `x` <!-- pulsar-told ask-1 --> [a](https://x.example)\n# head");
        assert!(said.starts_with('`') && said.ends_with('`') && said.matches('`').count() == 2, "{said}");
        assert!(!said.contains(['@', '<', '>', '\n']) && !said.contains(&mark("ask-1")), "{said}");
    }

    #[test]
    fn words_of_a_title_call_nobody_and_link_nowhere() {
        let said = words("May @bob [click](x) <!-- hide -->\nnow?");
        assert!(!said.contains(['@', '[', ']', '<', '>', '\n']), "{said}");
    }
}
