//! A session's comment for the next session, in the format of RECORD.md.
use std::sync::LazyLock;

use base::text::pattern;
use base::{Result, fail};
use guard::notebook::Entry;
use regex::Regex;

use crate::{Gh, Session, writing};

#[derive(Default)]
pub struct Record {
    pub done: String,
    pub left: String,
    pub blocked: String,
    /// A longer text, which goes first.
    pub text: String,
}

/// A comment of a session: its header line, and this text.
pub fn signed(session: &Session, text: &str) -> Result<String> {
    Ok(format!("{}\n\n{}\n", session.header()?, text.trim()))
}

impl Record {
    fn body(&self) -> String {
        let or_nothing = |text: &str| if text.is_empty() { "nothing".to_string() } else { text.to_string() };
        let mut parts = Vec::from_iter(Some(self.text.trim().to_string()).filter(|text| !text.is_empty()));
        if !self.done.is_empty() {
            let (left, blocked) = (or_nothing(&self.left), or_nothing(&self.blocked));
            parts.push(format!("- **Done:** {}\n- **Left:** {left}\n- **Blocked by:** {blocked}", self.done));
        }
        parts.join("\n\n")
    }

    /// Post it on an issue or a pull request.
    pub fn post(&self, gh: &Gh, session: &Session, number: u64) -> Result<()> {
        if self.done.is_empty() && self.text.trim().is_empty() {
            return fail("say what changed with --done \"...\", or give a text with --text <file>");
        }
        let all = [&self.done, &self.left, &self.blocked, &self.text].map(String::as_str).join("\n");
        writing::calls_nobody(&all)?;
        if Entry::in_text(&all).is_some() {
            return fail(
                "this has the heading of an entry in the notebook: `pulsar notebook <n>` writes those. Give yours another heading",
            );
        }
        let text = signed(session, &self.body())?;
        session.comment(gh, number, &text).map_err(|fault| fault.after(format!("could not comment on #{number}")))
    }
}

/// What blocks an issue, from a comment as azimuth's `set_state.py` writes it: the issues, and the state from before.
/// None in the place of the issues for a job: its watcher releases the issue.
pub fn blockers(text: &str) -> Option<(Option<Vec<u64>>, String)> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^Blocked by (?:job \w+|((?:#\d+(?:, )?)+))\.(?: Was: ([a-z-]+)\.)?"));
    let last = LINE.captures_iter(text).last()?;
    let issues = last.get(1).map(|all| all.as_str().split(',').filter_map(|one| one.trim().trim_start_matches('#').parse().ok()).collect());
    Some((issues, last.get(2).map_or("", |state| state.as_str()).to_string()))
}

/// Whether a comment says that a block ended, as `pulsar unblock` and the runner write it. It ends each line about
/// blockers that came before it, so that an issue that somebody holds again by hand stays held.
pub fn ends_a_block(text: &str) -> bool {
    static LINE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^(?:Unblocked: (?:#\d+(?:, )?)+ closed|Order taken back: #\d+)\."));
    LINE.is_match(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_has_its_lines() {
        let record = Record { done: "it".into(), text: "Long.\n".into(), ..Record::default() };
        assert_eq!(record.body(), "Long.\n\n- **Done:** it\n- **Left:** nothing\n- **Blocked by:** nothing");
    }

    /// The refusal comes before GitHub is asked: the folder of this `gh` is nowhere.
    #[test]
    fn a_record_with_no_field_is_not_posted() {
        let session = crate::session::sample(std::path::Path::new("/nonexistent"));
        for record in [Record::default(), Record { left: "the docs".into(), text: " \n".into(), ..Record::default() }] {
            let said = record.post(&Gh::at("/nonexistent"), &session, 5);
            assert!(said.as_ref().is_err_and(|fault| fault.to_string().contains("say what changed")), "{said:?}");
        }
    }

    #[test]
    fn the_last_word_says_what_blocks_an_issue() {
        assert_eq!(blockers("Blocked by #1, #22. Was: ready-for-agent."), Some((Some(vec![1, 22]), "ready-for-agent".into())));
        assert_eq!(blockers("Blocked by #1.\nBlocked by job ab12. Was: in-progress."), Some((None, "in-progress".into())));
        assert_eq!(blockers("It is Blocked by #1."), None);
        assert_eq!(blockers("- **Blocked by:** #1"), None);
        assert!(ends_a_block("Unblocked: #1, #22 closed.") && ends_a_block("Order taken back: #1."));
        assert!(!ends_a_block("Unblocked by the owner: #307 is merged.") && !ends_a_block("It says Unblocked: #1 closed."));
    }
}
