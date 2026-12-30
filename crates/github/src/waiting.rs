//! What an issue that waits for a person asks them, also when no agent gave the question its form.
use std::sync::LazyLock;

use base::text::{pattern, plain_text};
use guard::writing::is_header;
use regex::Regex;

use crate::Policy;
use crate::ask::{CONTEXT_WORDS, PARAGRAPHS_MOST, Question};
use crate::blocks::{ADVICE, REPLY, has_text, is_persons_question, read};
use crate::data::{Comment, Issue};

/// A question that nobody answered yet.
#[derive(Debug, PartialEq)]
pub struct Waiting {
    pub question: Question,
    /// When it was asked, as GitHub writes a time.
    pub asked: String,
    pub url: String,
    /// Which of the comments asks it, counted from 0. None where none does.
    pub comment: Option<usize>,
}

/// The question of an issue in the state for people. None when a trusted person answered it already. The comments stand oldest
/// first. Only the agents' own ask: a block that a stranger wrote is no question.
pub fn question(issue: &Issue, comments: &[Comment], policy: &Policy) -> Option<Waiting> {
    let (mut open, mut has_form, mut answered) = (None, false, false);
    for (at, comment) in comments.iter().enumerate() {
        let waiting = |question| Some(Waiting { question, asked: comment.when().into(), url: comment.html_url.clone(), comment: Some(at) });
        if policy.is_record(comment) {
            // It replies to a question of the person, or advises on the agents' one: it asks nothing.
            if has_text(REPLY, comment) || read::<serde_json::Value>(ADVICE, comment.text()).is_some() {
                continue;
            }
            if let Some(question) = Question::of(comment) {
                (open, has_form, answered) = (waiting(question), true, false);
            } else if !answered && !has_form {
                // A later record neither takes a question away that has its form, nor asks an answered one again.
                open = waiting(in_words(issue, comment.text()));
            }
        } else if policy.may_answer(comment.user.as_ref()) && !is_persons_question(comment, policy) {
            (open, has_form, answered) = (None, false, true);
        }
    }
    if answered {
        return None;
    }
    let mut found = open.unwrap_or_else(|| {
        let asked = issue.updated_at.as_ref().or(issue.created_at.as_ref()).cloned().unwrap_or_default();
        Waiting { question: in_words(issue, ""), asked, url: String::new(), comment: None }
    });
    if found.url.is_empty() {
        found.url.clone_from(&issue.html_url);
    }
    Some(found)
}

/// The question of a comment without a form, or of a label that a person set: the last sentence that asks something, else the
/// title of the issue. Its context is that comment, else the text of the issue.
fn in_words(issue: &Issue, said: &str) -> Question {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)```.*?```|<!--.*?-->"));
    static ASKED: LazyLock<Regex> = LazyLock::new(|| pattern(r"[^.!?\n]*\?"));
    let bare = HIDDEN.replace_all(said, " ");
    let words = bare.lines().filter(|line| !is_header(line.trim())).collect::<Vec<_>>().join("\n");
    let asked = ASKED.find_iter(&words).map(|one| one.as_str().trim_matches([' ', '*', '_', '#', '>', '-']));
    let title = asked.filter(|one| one.chars().count() > 5).last().unwrap_or(&issue.title);
    let mut context = prose(said);
    if context.is_empty() {
        context = prose(issue.body.as_deref().unwrap_or(""));
    }
    if context.is_empty() {
        context.push(format!("It is about #{}: {}", issue.number, issue.title));
    }
    Question::free(title, context)
}

/// The paragraphs of a text that a person can read without Markdown, as far as a context may go.
fn prose(text: &str) -> Vec<String> {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)```.*?(```|\z)|<!--.*?-->"));
    static EMPTY: LazyLock<Regex> = LazyLock::new(|| pattern(r"\n\s*\n"));
    static ITEM: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\s*([-*+]|\d+[.)]) +(\[[ xX]\] )?"));
    let (text, mut found, mut left) = (HIDDEN.replace_all(text, "").replace("\r\n", "\n"), Vec::new(), *CONTEXT_WORDS.end());
    for part in EMPTY.split(&text) {
        let good = |line: &&str| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with(['#', '|', '>']) && !is_header(line)
        };
        let lines: Vec<_> = part.lines().filter(good).map(|line| ITEM.replace(line, "")).collect();
        let whole = plain_text(&lines.join(" "));
        let words: Vec<&str> = whole.split_whitespace().collect();
        if words.is_empty() || left == 0 || found.len() == PARAGRAPHS_MOST {
            continue;
        }
        let taken = words.len().min(left);
        found.push(format!("{}{}", words[..taken].join(" "), if taken < words.len() { "..." } else { "" }));
        left -= taken;
    }
    found
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{blocks, data, trust};

    fn ask(all: &[(&str, &str)]) -> Option<Waiting> {
        let issue: Issue = data::read(
            json!({"number": 5, "node_id": "I", "title": "A new type", "body": "- [ ] The *body*.\n\n# Head", "user": null, "state": "open", "labels": [],
                   "updated_at": "u", "html_url": "here"}),
            "a test",
        )
        .expect("an issue");
        let user = |login: &str| match login {
            "app" => json!({"login": "pulsar-x[bot]", "id": 7, "type": "Bot"}),
            "own" => json!({"login": "own", "id": 1, "type": "User"}),
            other => json!({"login": other, "id": 99, "type": "User"}),
        };
        let comment = |(at, (who, text)): (usize, &(&str, &str))| json!({"node_id": "C", "user": user(who), "body": text, "created_at": at.to_string()});
        let comments: Vec<Comment> = data::read(all.iter().enumerate().map(comment).collect(), "a test").expect("comments");
        question(&issue, &comments, &trust::sample())
    }

    fn shown(waiting: &Option<Waiting>) -> Value {
        serde_json::to_value(&waiting.as_ref().expect("a question").question).expect("JSON")
    }

    #[test]
    fn an_issue_without_a_form_asks_in_the_words_that_are_there() {
        let nothing = ask(&[]);
        assert_eq!((&shown(&nothing)["title"], &shown(&nothing)["context"]), (&json!("A new type"), &json!(["The body."])));
        assert_eq!(nothing.map(|one| (one.asked, one.url)), Some(("u".into(), "here".into())));
        let record = "**max** · night 1 · now\n\nI tried. **Shall I stop here?** `x`\n\n```\nWhy?\n```\n";
        let said = shown(&ask(&[("app", record)]));
        assert_eq!(
            (&said["title"], &said["kind"], &said["context"]),
            (&json!("Shall I stop here?"), &json!("text"), &json!(["I tried. Shall I stop here? x"]))
        );
        assert_eq!(shown(&ask(&[("eve", "Shall I take it all?")]))["title"], "A new type", "a stranger asks nothing");
        let long = "word ".repeat(200);
        assert_eq!(shown(&ask(&[("app", &long)]))["context"][0].as_str().map(|text| text.split(' ').count()), Some(120));
    }

    #[test]
    fn a_question_with_its_form_stays_until_a_person_answers() {
        let context = "word ".repeat(40);
        let form = blocks::write(
            blocks::ASK,
            &json!({"kind": "text", "title": "Which one?", "context": [context.trim()], "options": [], "best": null, "media": ""}),
        );
        let reply = blocks::write(REPLY, &json!({"text": "Is it so?"}));
        let about = blocks::write(blocks::ABOUT, &json!({"text": "Why?"}));
        let open = ask(&[("app", &form), ("app", "Do I go on?"), ("app", &reply), ("own", &about)]);
        assert_eq!(shown(&open)["title"], "Which one?");
        // As Python makes it, of the same words.
        let words = json!(["Which one?", [context.trim()], []]);
        let sum = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, words.to_string().replace(",", ", ").as_bytes());
        let sum = base::text::hex(sum.as_ref());
        assert_eq!(open.map(|one| one.question.sum()), Some(sum));
        assert_eq!(ask(&[("app", &form), ("own", "The first."), ("app", "Is it done?")]), None);
        assert_eq!(shown(&ask(&[("own", "The first."), ("app", &form)]))["title"], "Which one?");
    }
}
