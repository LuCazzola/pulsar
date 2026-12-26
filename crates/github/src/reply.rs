//! An agent's reply to a question that a person asked on the control page. The page shows it under the question.
use base::text::plain_text;
use base::{Fault, Result, fail};
use guard::writing::count;
use serde_json::json;

use crate::records::signed;
use crate::writers::comments_of;
use crate::{Gh, Policy, Session, blocks, writing};

const WORDS: usize = 60;
const CHARS: usize = 600;

/// The reply as it is sent, or all that is wrong with it.
fn checked(text: &str) -> Result<String> {
    let text = plain_text(text);
    let mut faults = Vec::new();
    if text.is_empty() || text.chars().count() > CHARS || text.split_whitespace().count() > WORDS {
        faults.push(format!("it is one paragraph of {WORDS} words at most"));
    }
    faults.extend(count(&text).faults);
    if !faults.is_empty() {
        return fail(format!("the reply was not sent: {}", faults.join("; ")));
    }
    writing::calls_nobody(&text)?;
    Ok(text)
}

/// `policy` is asked for after the check of the words, which costs no call.
pub fn reply(gh: &Gh, session: &Session, policy: impl FnOnce() -> Result<Policy>, number: u64, text: &str) -> Result<()> {
    let text = checked(text)?;
    let failed = |fault: Fault| fault.after(format!("could not reply on #{number}"));
    let waits = policy().and_then(|policy| Ok(blocks::a_question_waits(&comments_of(gh, number)?, &policy)));
    if !waits.map_err(failed)? {
        return fail(format!("no question of the person waits on #{number}: `pulsar record` writes a comment"));
    }
    let body = signed(session, &format!("{text}\n\n{}", blocks::write(blocks::REPLY, &json!({"text": text}))))?;
    session.comment(gh, number, &body).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_one_short_paragraph_that_calls_nobody() {
        assert_eq!(checked(" It is **fast**\nnow. "), Ok("It is fast now.".into()));
        for (text, why) in [
            ("", "one paragraph"),
            (&*"One word more. ".repeat(21), "one paragraph"),
            (&*"word ".repeat(21), "21 words in one sentence"),
            ("Ask @bob.", "would notify"),
        ] {
            assert!(checked(text).is_err_and(|fault| fault.to_string().contains(why)), "{text}");
        }
    }
}
