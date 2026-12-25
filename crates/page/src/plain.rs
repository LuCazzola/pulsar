//! A milestone and a pull request in few words, for a person who did not follow the work.
use std::sync::LazyLock;

use base::text::{cut, first_sentence, pattern, plain_text};
use regex::Regex;

const SHORT_WORDS: usize = 6;
const SHORT_CHARS: usize = 45;
const PLAIN_CHARS: usize = 240;
const PROOFS_MOST: usize = 12;
/// The most of one line.
pub const LINE: usize = 200;

/// A short name, one plain sentence, and what proves that it is done.
#[derive(Debug, PartialEq, Eq)]
pub struct Words {
    pub short: String,
    pub plain: String,
    pub proofs: Vec<String>,
}

/// Those of any milestone: from its title and its first sentence when it has not the two lines for them.
pub fn words_of(title: &str, description: &str) -> Words {
    static SHORT: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^\*\*Short name:\*\*[ \t]*(\S.*?)[ \t]*$"));
    static PLAIN: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^\*\*In plain words:\*\*[ \t]*(\S.*?)[ \t]*$"));
    static HEAD: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^#+ "));
    static DONE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?mi)^#+ *done when\s*\n"));
    static PROOF: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^[-*] +(.*)"));
    let text = description.replace("\r\n", "\n");
    let named = |line: &Regex| line.captures(&text).map(|found| plain_text(&found[1]));
    let body = PLAIN.replace_all(&SHORT.replace_all(&text, ""), "").trim().to_string();
    let before_head = |text: &str| HEAD.find(text).map_or(text.len(), |head| head.start());
    let proofs = DONE.find(&body).map(|done| &body[done.end()..]).map(|rest| &rest[..before_head(rest)]).unwrap_or("");
    let proof = |found: regex::Captures| Some(cut(&plain_text(&found[1]), LINE)).filter(|proof| !proof.is_empty());
    let short = named(&SHORT).unwrap_or_else(|| short_of(title));
    let plain = named(&PLAIN).unwrap_or_else(|| {
        let opening = body[..before_head(&body)].split("\n\n").find(|part| !part.trim().is_empty()).unwrap_or("");
        let first = first_sentence(&plain_text(opening)).to_string();
        if first.is_empty() { plain_text(title) } else { first }
    });
    Words {
        short: cut(&short, SHORT_CHARS + 3),
        plain: cut(&plain, PLAIN_CHARS),
        proofs: PROOF.captures_iter(proofs).filter_map(proof).take(PROOFS_MOST).collect(),
    }
}

/// The start of a title, up to the first sign that opens an explanation.
fn short_of(title: &str) -> String {
    static STOP: LazyLock<Regex> = LazyLock::new(|| pattern(r"\s*(:|;|\(| - | – | — )\s*"));
    let start = STOP.split(title.trim()).next().filter(|start| !start.is_empty()).unwrap_or(title);
    let whole = plain_text(start);
    let words: Vec<&str> = whole.split_whitespace().collect();
    if words.len() > SHORT_WORDS { format!("{}...", words[..SHORT_WORDS].join(" ")) } else { whole }
}

/// What a pull request says of itself in its line for the person, or "".
pub fn person_line(body: &str) -> String {
    static LINES: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?mi)^[ \t]*(?:[-*+][ \t]+)?[*_]{0,2}For the person:[*_]{0,2}[ \t]*(.*?)[ \t]*$"));
    let text = body.replace("\r\n", "\n");
    let found = LINES.captures_iter(&text).map(|line| line[1].to_string()).find(|line| !line.is_empty());
    cut(&plain_text(&found.unwrap_or_default()), LINE)
}

/// The title of an issue or a pull request, without the mark of a kind of commit, such as `fix(x): `.
pub fn title_of(title: &str) -> String {
    static KIND: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"^(feat|fix|docs|refactor|perf|tests?|build|ci|chore|style|revert)(\([^)]*\))?!?: *"));
    let whole = plain_text(title);
    let bare = KIND.replace(&whole, "");
    cut(&capital(if bare.is_empty() { &whole } else { &bare }), 160)
}

/// The text with a large first letter.
pub fn capital(text: &str) -> String {
    let mut signs = text.chars();
    signs.next().map_or_else(String::new, |first| first.to_uppercase().chain(signs).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_milestone_has_words_also_without_the_two_lines() {
        let own = "**Short name:** Export\r\n\r\n**In plain words:** A user can *save* it.\r\n\r\nMore.\r\n\r\n## Done when\r\n\
                   - `app export` works\r\n- \r\n\r\n## In scope\r\n- CSV\r\n";
        let words = Words { short: "Export".into(), plain: "A user can save it.".into(), proofs: vec!["app export works".into()] };
        assert_eq!(words_of("Anything", own), words);
        let old = words_of("The list of all that a user has (new)", "First **one**. Second.\n\n# Head\n- x");
        assert_eq!((old.short.as_str(), old.plain.as_str(), old.proofs.len()), ("The list of all that a...", "First one.", 0));
        assert_eq!(words_of("Speed: more of it", "").plain, "Speed: more of it");
        assert_eq!(words_of("Speed: more of it", "").short, "Speed");
    }

    #[test]
    fn a_pull_request_says_what_it_means_for_the_person() {
        assert_eq!(person_line("Fixes #4: x\r\n\r\n- **For the person:** It is *fast*.\r\n"), "It is fast.");
        assert_eq!(person_line("For the person:\n\nx"), "");
        assert_eq!((title_of("fix(x)!: the list"), title_of("feat: "), title_of("é b")), ("The list".into(), "Feat:".into(), "É b".into()));
    }
}
