//! `supervise file`: the runner opens one task for the cause of a trouble that repeats, in a goal of the person. It starts
//! as `needs-triage`, so a planner or a gardener checks it before anybody builds it.
//!
//! What was filed is in the runner's record, and not in the text of an issue: each session can write such a text.
use std::sync::LazyLock;

use base::supervisor::{self, ACTS_AN_HOUR, Filed, Watch};
use base::text::{one_spaced, pattern, plain_line, printable, random};
use base::{Result, fail, trouble};
use github::Asks;
use github::blocks;
use github::data::{Issue, Milestone};
use github::labels::Labels;
use github::milestones::is_bucket;
use github::writing::quiet;
use guard::trust::Standing;
use jiff::{SignedDuration, Timestamp};
use regex::Regex;
use serde_json::json;

use super::Desk;
use crate::project::Now;

/// The most signs of each part.
const TITLE: usize = 120;
const TEXT: usize = 4000;
const CAUSE: usize = 200;
/// The block of the issue that holds the record's id.
const BLOCK: &str = "filed";
const STATE: &str = "needs-triage";
/// How long the page shows that the runner ended a supervisor.
const NEWS_DAYS: i64 = 3;

impl Desk<'_> {
    pub(super) fn file(&mut self, watch: &mut Watch, goal: u64, title: &str, text: &str, cause: &str) -> Result<String> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        if self.project.is_paused() {
            return fail("pulsar is paused here, so nothing goes to GitHub: keep a note of it, and wait");
        }
        let shown = one_spaced(cause);
        let cause = key(cause)?;
        let title = one_line("the title", title.trim(), TITLE)?;
        if text.trim().is_empty() || text.chars().count() > TEXT {
            return fail(format!("the text has 1 to {TEXT} signs"));
        }
        let now = self.project.open()?;
        let goals: Vec<Milestone> = now.hands.github().all("/milestones?state=open")?;
        let goals: Vec<&Milestone> = goals.iter().filter(|one| !is_bucket(&one.title)).collect();
        if !goals.iter().any(|one| one.number == goal) {
            let open: Vec<String> = goals.iter().map(|one| format!("\n- {}: {}", one.number, plain_line(&one.title))).collect();
            return fail(format!("{goal} is no open goal that takes a task. The open goals are:{}", open.concat()));
        }
        let mut filed = Filed::all(computer, repo)?;
        found(&now, &mut filed)?;
        Filed::keep(computer, repo, &filed)?;
        let open: Vec<Issue> = now.hands.github().all("/issues?state=open")?;
        let same = filed.iter().filter(|one| one.cause == cause).filter_map(|one| one.number);
        if let Some(number) = same.into_iter().find(|number| open.iter().any(|one| one.number == *number)) {
            return fail(format!("this cause is filed already: #{number} is open. It is filed again only when #{number} is closed"));
        }
        let at = Timestamp::now().as_second();
        if !watch.act(at) {
            return self.too_many(watch);
        }
        watch.keep(computer, repo)?;
        // One that never got an issue is tried again under its own id.
        let before = filed.iter().position(|one| one.number.is_none() && one.cause == cause);
        let id = match before {
            Some(at) => filed.remove(at).id,
            None => random::<16>()?,
        };
        filed.push(Filed { cause: cause.clone(), id: id.clone(), number: None, title: title.clone(), at, back: None });
        Filed::keep(computer, repo, &filed)?;
        let label = Labels::of(self.work)?.name(STATE);
        let body = format!(
            "The supervisor of this repository filed this task. It is not checked yet.\n\n**Cause:** {}\n\n{}\n\n{}\n",
            plain(&shown),
            quoted(text),
            blocks::write(BLOCK, &json!({"id": id}))
        );
        let issue = json!({"title": plain(&title), "body": body, "milestone": goal, "labels": [label]});
        let made = now.hands.github().post("/issues", &issue)?;
        let Some(number) = made["number"].as_u64() else {
            return fail("GitHub did not say the number of the new issue: send the same act again, and it is found");
        };
        if let Some(one) = filed.last_mut() {
            one.number = Some(number);
        }
        Filed::keep(computer, repo, &filed)?;
        Ok(format!("filed as #{number}"))
    }

    /// Past the limit the supervisor ends, and the person hears why.
    pub(super) fn too_many(&self, watch: &mut Watch) -> Result<String> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let why = format!("the runner ended the supervisor: it asked for more than {ACTS_AN_HOUR} acts in an hour");
        watch.stopped = Some(why.clone());
        watch.keep(computer, repo)?;
        supervisor::switch_off(computer, repo)?;
        trouble::news(computer, repo, "supervisor", &why, NEWS_DAYS)?;
        fail(format!("{why}. Send your report if you have not, and end"))
    }
}

/// Give a number to each record that has none and whose issue is there: the runner was cut after it opened it.
fn found(now: &Now, filed: &mut [Filed]) -> Result<()> {
    let Some(first) = filed.iter().filter(|one| one.number.is_none()).map(|one| one.at).min() else { return Ok(()) };
    // An hour earlier: the two clocks need not agree.
    let since = Timestamp::from_second(first).ok().and_then(|at| at.checked_sub(SignedDuration::from_hours(1)).ok());
    let since = since.map_or_else(String::new, |at| format!("&since={}", trouble::time(at)));
    let mut all: Vec<Issue> = now.hands.github().all(&format!("/issues?state=all{since}"))?;
    all.retain(|one| now.policy.standing(one.user.as_ref()) == Some(Standing::Agents));
    all.sort_by_key(|one| one.number);
    for record in filed.iter_mut().filter(|one| one.number.is_none()) {
        let holds = |one: &&Issue| {
            let block = blocks::read::<serde_json::Value>(BLOCK, one.body.as_deref().unwrap_or(""));
            block.is_some_and(|block| block["id"] == record.id.as_str())
        };
        record.number = all.iter().find(holds).map(|one| one.number);
    }
    Ok(())
}

fn one_line(what: &str, text: &str, most: usize) -> Result<String> {
    if text.is_empty() || text.chars().count() > most || !printable(text) {
        return fail(format!("{what} is one line of 1 to {most} signs"));
    }
    Ok(text.into())
}

/// A cause as two are compared: case, spaces and line breaks make no other one. A sign that nobody sees would.
fn key(cause: &str) -> Result<String> {
    one_line("the cause", &one_spaced(cause).to_lowercase(), CAUSE)
}

/// Words of the session, for an issue under the agents' name: they call nobody, close no issue and hold no block that a
/// program reads.
fn plain(text: &str) -> String {
    static CLOSES: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\b(c|f|r)(lose[sd]?|ix(?:es|ed)?|esolve[sd]?)\b"));
    let text = quiet(text).replace("<!", "<\u{200b}!");
    CLOSES.replace_all(&text, "${1}\u{200b}${2}").into_owned()
}

/// Each line as a quote: none of them begins as a line that pulsar reads, such as `Blocked by`.
fn quoted(text: &str) -> String {
    // A carriage return alone ends a line for GitHub too.
    let lines = text.trim().replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<String> = lines.split('\n').map(|line| format!("> {}", plain(&plain_line(&line.replace('\t', " "))))).collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_spaces_and_line_breaks_make_no_other_cause() {
        let same = key("The token Ends\r\n  too soon").expect("a cause");
        assert_eq!(same, key("the token ends too soon ").expect("a cause"));
        for bad in ["", " \n ", "a\u{200b}b", "a\u{202e}b"] {
            assert!(key(bad).is_err(), "{bad:?}");
        }
        assert!(key(&"a".repeat(CAUSE + 1)).is_err());
    }

    #[test]
    fn the_words_of_a_session_act_on_nothing() {
        let made = quoted("@bob Closes #5\rBlocked by #5.\nOrder: 1\n<!-- pulsar-ask {} --> FIXED: #6, resolve acme/demo#7");
        assert!(made.lines().all(|line| line.starts_with("> ")), "{made}");
        let lower = made.to_lowercase();
        for word in ["@bob", "closes", "<!--", "fixed", "resolve"] {
            assert!(!lower.contains(word), "{word}: {made}");
        }
        assert_eq!(plain("a prefix and a closer look"), "a prefix and a closer look");
    }
}
