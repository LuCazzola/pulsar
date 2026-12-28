//! The part of a comment that a program reads: an HTML comment with JSON in it. The block says what a comment is, and
//! GitHub's author data says whether it counts.
use std::sync::LazyLock;

use base::text::{json, pattern};
use regex::Regex;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::Policy;
use crate::data::Comment;

/// A question that a person asked on the control page about something in the report, an agent's reply to one, and a
/// question of an agent.
pub const ABOUT: &str = "about";
pub const REPLY: &str = "reply";
pub const ASK: &str = "ask";
/// The supervisor's advice under a question. It asks nothing and answers nothing.
pub const ADVICE: &str = "advice";

/// No text in it can end the HTML comment, or name somebody.
pub fn write(name: &str, data: &impl Serialize) -> String {
    let text = json(data).replace('<', "\\u003c").replace('>', "\\u003e").replace("--", "\\u002d\\u002d").replace('@', "\\u0040");
    format!("<!-- pulsar-{name} {text} -->")
}

/// What the first block with this name in a comment holds, None when it has another form.
pub fn read<T: DeserializeOwned>(name: &str, text: &str) -> Option<T> {
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| pattern(r"<!-- pulsar-([a-z]+) (\{[^\n]*\}) -->"));
    let found = BLOCK.captures_iter(text).find(|found| &found[1] == name)?;
    serde_json::from_str(&found[2]).ok()
}

/// Whether a comment has a block of this name with a text in it.
pub fn has_text(name: &str, comment: &Comment) -> bool {
    read::<Value>(name, comment.text()).is_some_and(|data| data["text"].is_string())
}

/// A question from the control page. It is never the answer to a question of the agents.
pub fn is_persons_question(comment: &Comment, policy: &Policy) -> bool {
    policy.may_answer(comment.user.as_ref()) && has_text(ABOUT, comment)
}

/// One question of a person about the report, or one reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub of_a_person: bool,
    pub text: String,
    pub when: String,
}

/// The questions and the replies of one item, in the order of the comments. The words of anybody else are not in it.
pub fn said(comments: &[Comment], policy: &Policy) -> Vec<Said> {
    let word = |comment: &Comment| {
        let of_a_person = is_persons_question(comment, policy);
        if !of_a_person && !policy.is_record(comment) {
            return None;
        }
        let block = read::<Value>(if of_a_person { ABOUT } else { REPLY }, comment.text())?;
        Some(Said { of_a_person, text: block["text"].as_str()?.into(), when: comment.when().into() })
    };
    comments.iter().filter_map(word).collect()
}

/// Whether a person's question about the report has no reply yet. The comments stand oldest first.
pub fn a_question_waits(comments: &[Comment], policy: &Policy) -> bool {
    said(comments, policy).last().is_some_and(|last| last.of_a_person)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::data;

    #[test]
    fn the_words_of_a_stranger_are_no_part_of_what_was_said() {
        let comment = |login: &str, id: u64, name: &str| -> Comment {
            let body = write(name, &json!({"text": login}));
            data::read(json!({"node_id": "C", "user": {"login": login, "id": id, "type": "User"}, "body": body}), "a test")
                .expect("a comment")
        };
        let policy = crate::trust::sample();
        let all = [comment("own", 1, ABOUT), comment("eve", 3, ABOUT), comment("eve", 3, REPLY)];
        let said: Vec<String> = said(&all, &policy).into_iter().map(|one| one.text).collect();
        assert_eq!(said, ["own"]);
    }

    #[test]
    fn a_text_in_a_block_ends_no_comment_and_calls_nobody() {
        let data = json!({"text": "a --> <b> @bob --"});
        let block = write(ASK, &data);
        assert_eq!(block.matches("-->").count(), 1);
        assert!(!block.contains('@') && !block.contains("<b>"), "{block}");
        assert_eq!(read::<Value>(ASK, &format!("Words.\n{block}\n")), Some(data));
        assert_eq!(read::<Value>(REPLY, &block), None);
    }
}
