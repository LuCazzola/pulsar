//! The notebook of an open question: the comments of its issue. The experiment stands there before its numbers do.
use std::sync::LazyLock;

use base::text::pattern;
use base::{Result, fail};
use regex::Regex;
use serde::Deserialize;
use serde_json::json;

use crate::data::Comment;
use crate::records::signed;
use crate::trust::Standing;
use crate::writers::comments_of;
use crate::{Gh, Policy, Session, writing};

/// The headings of a plan.
pub const PARTS: [&str; 6] = ["Question", "Known", "Experiment", "Compared with", "Yes when", "No when"];
/// Failed tries before a person is asked. `max_tries` of an agent sets another number.
const MOST_TRIES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Experiment,
    Try {
        failed: bool,
    },
    Challenge,
    Answer,
    /// A word of somebody who may answer here: the tries before it do not count any more.
    Person,
}

impl Entry {
    /// The entry that a text is, by its heading.
    pub fn in_text(text: &str) -> Option<Entry> {
        static HEADING: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^### (Experiment|Try|Points against the result|Answer)\b(.*)$"));
        let found = HEADING.captures(text)?;
        Some(match &found[1] {
            "Experiment" => Entry::Experiment,
            "Try" => Entry::Try { failed: found[2].contains("failed") },
            "Answer" => Entry::Answer,
            _ => Entry::Challenge,
        })
    }
}

/// The entries, oldest first. Only an agent's own comment is one.
fn entries(comments: &[Comment], policy: &Policy) -> Vec<Entry> {
    let entry = |comment: &Comment| match policy.standing(comment.user.as_ref()) {
        Some(Standing::Agents) => Entry::in_text(comment.text()),
        Some(_) if !policy.is_record(comment) => Some(Entry::Person),
        _ => None,
    };
    comments.iter().filter_map(entry).collect()
}

/// How many tries failed since a person last said something.
fn failed(book: &[Entry]) -> usize {
    book.iter().rev().take_while(|entry| **entry != Entry::Person).filter(|entry| **entry == Entry::Try { failed: true }).count()
}

fn how() -> String {
    format!(
        "write the experiment into the notebook first: `pulsar notebook <n> --plan <file>`. The file has the headings {}. \
         A rule that changes after the numbers are known is a new experiment",
        PARTS.join(", ")
    )
}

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
    let book = entries(&comments_of(gh, number)?, policy);
    let most = session.read::<Limit>()?.max_tries.filter(|most| *most > 0).unwrap_or(MOST_TRIES);
    let failed = failed(&book);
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
            if failed >= most {
                return fail(format!(
                    "tries on this question that failed: {failed}. Write what you learned, and ask the person what to do next: `pulsar ask {number}`"
                ));
            }
            let before = book.iter().filter(|entry| **entry == Entry::Experiment).count();
            post(&format!("Experiment {}", before + 1), text)?;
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
            Ok(match most.saturating_sub(failed + 1) {
                _ if !this => "the try is in the notebook".into(),
                0 => format!(
                    "the try is in the notebook. It was failed try number {}: ask the person what to do next, with `pulsar ask {number}`",
                    failed + 1
                ),
                left => format!("the try is in the notebook. {left} more can fail before you ask the person"),
            })
        }
        Page::Answer(answer, text) => {
            if *answer == "yes" && !book.contains(&Entry::Challenge) {
                return fail(format!("nobody tried to break this result yet. Move #{number} to `in-review`: another agent does that"));
            }
            post(&format!("Answer: {answer}"), text)?;
            gh.patch(&format!("/issues/{number}"), &json!({"state": "closed", "state_reason": "completed"}))?;
            Ok(format!("#{number} is answered and closed"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data;
    use crate::trust::sample;

    #[test]
    fn a_word_of_a_person_begins_the_count_of_failed_tries_again() {
        let comments = |all: &[(&str, &str)]| -> Vec<Comment> {
            let user = |who: &str| match who {
                "agent" => json!({"login": "pulsar-x[bot]", "id": 7, "type": "Bot"}),
                "owner" => json!({"login": "own", "id": 1, "type": "User"}),
                _ => json!({"login": "eve", "id": 3, "type": "User"}),
            };
            let one = |(who, text): &(&str, &str)| data::read(json!({"node_id": "C", "user": user(who), "body": text}), "a test");
            all.iter().map(|comment| one(comment).expect("a comment")).collect()
        };
        let lost = ("agent", "**s** · x\n\n### Try: failed\n\nx");
        let book = |all: &[(&str, &str)]| entries(&comments(all), &sample());
        assert_eq!(failed(&book(&[lost, lost, ("agent", "### Try\n\nx")])), 2);
        assert_eq!(failed(&book(&[lost, ("owner", "Go on."), lost])), 1);
        assert_eq!(failed(&book(&[lost, ("eve", "Go on."), lost])), 2);
        assert_eq!(book(&[("eve", "### Points against the result\n\n- 1"), ("owner", "**critic** · x\n\n### Answer: yes")]), []);
    }
}
