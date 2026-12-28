//! What a question is about, which software says and no agent: `work`, `protected`, `fact` or `danger`. It is worked out
//! again wherever it is used, from the question's words and GitHub's facts, and no comment and no session names it.
use std::sync::LazyLock;

use base::text::pattern;
use guard::role::touches;
use regex::Regex;
use serde::Serialize;

use super::{Kind, Question, round};
use crate::data::Comment;
use crate::{Asks, Policy};

/// Only `Work` may ever get an answer that is not the person's. The other three stay with the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Matter {
    /// Pulsar wrote each word of it, and its facts hold now.
    Work,
    /// Its text names a file that only the person changes.
    Protected,
    /// It asks in free words for what the person knows.
    Fact,
    /// Each other one.
    Danger,
}

/// The first that fits. `comment` is the one that asks `question`, None where no comment does. `protected` has the paths that
/// only the person changes. Where GitHub does not answer, it is `Danger`.
pub fn matter(
    github: &impl Asks,
    policy: &Policy,
    number: u64,
    comment: Option<&Comment>,
    question: &Question,
    protected: &[String],
) -> Matter {
    let form = comment
        .filter(|comment| Question::of(comment).as_ref() == Some(question))
        .map(|comment| round::has_form(github, policy, number, comment));
    match form {
        Some(Ok(true)) => Matter::Work,
        Some(Err(_)) => Matter::Danger,
        _ if names_protected(question, protected) => Matter::Protected,
        _ if question.kind == Kind::Text && question.options.is_empty() => Matter::Fact,
        _ => Matter::Danger,
    }
}

fn names_protected(question: &Question, protected: &[String]) -> bool {
    let options = question.options.iter().flat_map(|option| [&option.text, &option.effect]);
    let mut texts = [&question.title].into_iter().chain(&question.context).chain(options);
    texts.any(|text| paths_in(text).iter().any(|path| protected.iter().any(|rule| reads_as(path, rule))))
}

/// The words of a text that can be a path, in small letters and with no `.` or `..` in them.
fn paths_in(text: &str) -> Vec<String> {
    static UNSEEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\p{Cf}\p{Default_Ignorable_Code_Point}]"));
    static BETWEEN: LazyLock<Regex> = LazyLock::new(|| pattern(r#"[\s\p{Cc},;:!?()\[\]{}<>"'`*|=“”‘’«»…]+"#));
    let seen = UNSEEN.replace_all(text, "").to_lowercase().replace(['\\', '／', '∕', '⁄'], "/").replace(['．', '․'], ".");
    let tidy = |word: &str| {
        let mut parts = Vec::new();
        for part in word.trim_end_matches(['.', '-']).split('/') {
            match part {
                "" | "." => {}
                ".." => drop(parts.pop()),
                part => parts.push(part),
            }
        }
        // A `/` at the end says that it is a folder.
        let folder = if word.ends_with('/') { "/" } else { "" };
        (!parts.is_empty()).then(|| format!("{}{folder}", parts.join("/")))
    };
    BETWEEN.split(&seen).filter_map(tidy).collect()
}

/// Whether a person would read this word as the protected `rule`, a file of it, or a folder above it. A word with no `.` and no
/// `/` is a word of the language, such as "release" or "docs", and names nothing.
fn reads_as(path: &str, rule: &str) -> bool {
    if !path.contains(['.', '/']) {
        // A name such as `claude_code` is no word of the language: it is the file without its end.
        return path.contains('_') && stem(rule).rsplit('/').next() == Some(path);
    }
    let path = path.trim_end_matches('/');
    let rule = rule.to_lowercase();
    let bare = rule.trim_end_matches('/');
    let whole = |path: &str| format!("/{path}/");
    // In it or above it from the top, a part of its name, or the end of a longer way to it, such as a web address.
    touches(path, &rule)
        || whole(bare).contains(&whole(path))
        || bare.contains(['.', '/']) && whole(path).contains(&whole(bare))
        || path.contains('/') && whole(&stem(bare)).ends_with(&whole(&stem(path)))
}

/// A path without the ending of its file name.
fn stem(path: &str) -> String {
    let path = path.to_lowercase();
    let name = path.rfind('/').map_or(0, |at| at + 1);
    let end = path[name..].rfind('.').filter(|dot| *dot > 0).map_or(path.len(), |dot| name + dot);
    path[..end].into()
}

#[cfg(test)]
#[path = "matter_tests.rs"]
mod tests;
