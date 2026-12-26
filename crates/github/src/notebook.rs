//! What a session writes into the notebook of an open question. `guard` reads the notebook, and says when no work goes on.
use std::sync::LazyLock;

use base::text::pattern;
use base::{Result, fail};
use guard::notebook::{Entry, PARTS, how, tries, why_no_work};
use guard::trust::Account;
use regex::Regex;
use serde::Deserialize;
use serde_json::json;

use crate::data::Comment;
use crate::records::signed;
use crate::writers::comments_of;
use crate::{Gh, Policy, Session, loops, writing};

/// What a session writes. Each has its text.
pub enum Page {
    Plan(String),
    Try {
        failed: bool,
        text: String,
    },
    /// `yes`, `no` or `not known`. It closes the question.
    Answer(&'static str, String),
}

/// Write an entry. The answer is a line for the session.
pub fn write(gh: &Gh, session: &Session, policy: &Policy, number: u64, page: &Page) -> Result<String> {
    #[derive(Deserialize)]
    struct Limit {
        max_tries: Option<usize>,
    }
    let nobody = Account::default();
    let comments = comments_of(gh, number)?;
    let entry = |comment: &Comment| Entry::of(comment.user.as_ref().unwrap_or(&nobody), comment.text(), &policy.trust);
    let book: Vec<Entry> = comments.iter().filter_map(entry).collect();
    let most = session.read::<Limit>()?.max_tries;
    let (failed, left) = tries(&book, most);
    let post = |title: &str, text: &str| -> Result<()> {
        let text = format!("### {title}\n\n{}", text.trim());
        writing::calls_nobody(&text)?;
        session.comment(gh, number, &signed(session, &text)?)
    };
    match page {
        Page::Plan(text) => {
            let missing: Vec<&str> = PARTS.into_iter().filter(|part| !pattern(&format!(r"(?im)^\W*{part}\b")).is_match(text)).collect();
            if !missing.is_empty() {
                return fail(format!("the plan lacks {}: {}", missing.join(", "), how()));
            }
            if let Some(why) = why_no_work(&book, most).filter(|_| left == 0) {
                return fail(why);
            }
            let loop_plan = loops::planned(&session.work(), text, loops::command_minutes())?;
            let before = book.iter().filter(|entry| **entry == Entry::Experiment).count();
            post(&format!("Experiment {}", before + 1), loop_plan.as_deref().unwrap_or(text))?;
            Ok("the experiment is in the notebook: now the first helper can start".into())
        }
        Page::Try { failed: this, text } => {
            static COMMIT: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b[0-9a-f]{7,40}\b"));
            if !book.contains(&Entry::Experiment) {
                return fail(how());
            }
            if !COMMIT.is_match(text) {
                return fail(
                    "a try names its commit, so that somebody can repeat it. It says what you did, the numbers, the commit, and what it means",
                );
            }
            post(if *this { "Try: failed" } else { "Try" }, text)?;
            Ok(match left.saturating_sub(1) {
                _ if !this => "the try is in the notebook".into(),
                0 => format!(
                    "the try is in the notebook. It was failed try number {}: ask the person what to do next, with `pulsar ask {number}`",
                    failed + 1
                ),
                left => format!("the try is in the notebook. {left} more can fail before you ask the person"),
            })
        }
        Page::Answer(answer, text) => {
            if *answer == "yes" && !book.contains(&Entry::Points) {
                return fail(format!("nobody tried to break this result yet. Move #{number} to `in-review`: another agent does that"));
            }
            post(&format!("Answer: {answer}"), text)?;
            gh.patch(&format!("/issues/{number}"), &json!({"state": "closed", "state_reason": "completed"}))?;
            Ok(format!("#{number} is answered and closed"))
        }
    }
}
