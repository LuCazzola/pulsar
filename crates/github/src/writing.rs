//! What can be counted in a text for a person, and what no text of a session may do.
use std::sync::LazyLock;

use base::text::pattern;
use base::{Result, fail};
use regex::Regex;

/// Of one sentence, and of one paragraph.
pub const WORDS_MOST: usize = 20;
const SENTENCES_MOST: usize = 3;

/// The first line of an agent's comment.
pub fn is_header(line: &str) -> bool {
    static HEADER: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\*\*[\w .-]+\*\* · "));
    HEADER.is_match(line)
}

/// A text of one line, with `most` characters at most and no sign that a terminal obeys.
pub fn is_one_line(text: &str, most: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= most && !text.chars().any(|sign| sign.is_ascii_control())
}

/// How many sentences a text has, by their ends.
pub fn count_ends(text: &str) -> usize {
    static END: LazyLock<Regex> = LazyLock::new(|| pattern(r"[.!?](\s|$)"));
    END.find_iter(text.trim()).count().max(1)
}

/// A fault when a text would notify somebody on GitHub.
pub fn calls_nobody(text: &str) -> Result<()> {
    static CODE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)```.*?```|`[^`]*`"));
    static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?:^|[^\w/.`])(@[A-Za-z0-9][\w-]*)"));
    let Some(named) = NAME.captures(&CODE.replace_all(text, " ")).map(|found| found[1].to_string()) else { return Ok(()) };
    fail(format!("`{named}` would notify a person: write the name without the @, or in backquotes"))
}

/// The text without its blocks of code.
fn without_blocks(text: &str) -> String {
    let (mut out, mut fence) = (String::new(), None);
    for line in text.lines() {
        let bare = line.trim_matches([' ', '\t']);
        match fence {
            Some(mark) if bare == mark => fence = None,
            Some(_) => {}
            None => {
                fence = ["```", "~~~"].into_iter().find(|mark| bare.starts_with(mark));
                out.push_str(if fence.is_some() { "" } else { line });
                out.push('\n');
            }
        }
    }
    out
}

/// Cut where a sentence ends and another begins. "e.g. this" goes on: a small letter begins none.
fn sentences(text: &str) -> Vec<&str> {
    static END: LazyLock<Regex> = LazyLock::new(|| pattern(r"[.!?:]\s+"));
    static CODE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(code|link)\b"));
    let (mut out, mut from) = (Vec::new(), 0);
    for end in END.find_iter(text) {
        let rest = &text[end.end()..];
        if rest.starts_with(|sign: char| !sign.is_ascii_lowercase()) || CODE.is_match(rest) {
            out.push(&text[from..=end.start()]);
            from = end.end();
        }
    }
    out.push(&text[from..]);
    out.retain(|sentence| !sentence.trim().is_empty());
    out
}

/// What breaks the rules of WRITING.md that can be counted, one line each. Code, tables, quotes, headings and links are left
/// alone. Whether a text is clear, no count can say.
pub fn faults(text: &str) -> Vec<String> {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)<!--.*?-->"));
    static CODE: LazyLock<Regex> = LazyLock::new(|| pattern(r"`[^`\n]+`"));
    static LINK: LazyLock<Regex> = LazyLock::new(|| pattern(r"!?\[([^\]\n]*)\]\([^)\n]*\)"));
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| pattern(r"<?https?://\S+"));
    static ITEM: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:[-*+]|\d+[.)]) +(.*)"));
    static RULE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[-*_=]{3,}$"));
    let text = without_blocks(text);
    let text = HIDDEN.replace_all(&text, "");
    let text = CODE.replace_all(&text, "code");
    let text = LINK.replace_all(&text, "$1");
    let text = ADDRESS.replace_all(&text, "link");

    // Whether each block is an item of a list, and its words.
    let (mut blocks, mut open): (Vec<(bool, String)>, bool) = (Vec::new(), false);
    for line in text.lines().map(str::trim) {
        if let Some(item) = ITEM.captures(line) {
            blocks.push((true, item[1].to_string()));
            open = true;
        } else if line.is_empty() || line.starts_with(['|', '>', '#']) || is_header(line) || RULE.is_match(line) {
            open = false;
        } else if let Some((_, words)) = blocks.last_mut().filter(|_| open) {
            words.push(' ');
            words.push_str(line);
        } else {
            blocks.push((false, line.to_string()));
            open = true;
        }
    }

    let mut out = Vec::new();
    for (item, words) in blocks {
        let whole = words.replace(['*', '_'], "");
        let all = sentences(&whole);
        for sentence in &all {
            let count = sentence.split_whitespace().filter(|word| word.contains(char::is_alphanumeric)).count();
            if count > WORDS_MOST {
                let short: String = sentence.chars().take(90).collect();
                let more = if short.len() < sentence.len() { "..." } else { "" };
                out.push(format!("{count} words in one sentence, {WORDS_MOST} at most: \"{short}{more}\""));
            }
        }
        let full = all.iter().filter(|sentence| !sentence.ends_with(':')).count();
        if !item && full > SENTENCES_MOST {
            let short: String = whole.chars().take(60).collect();
            out.push(format!("{full} sentences in one paragraph, {SENTENCES_MOST} at most: \"{short}...\""));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_calls_somebody_unless_it_is_code() {
        for loud in ["thanks @bob", "@bob", "(@bob)", "a\n@bob-x", "`x`@bob", "`a` @bob `b`"] {
            assert!(calls_nobody(loud).is_err(), "{loud}");
        }
        for still in ["me@x.org", "`@bob`", "```\n@bob\n```", "@", "npm/@types", "no name"] {
            assert_eq!(calls_nobody(still), Ok(()), "{still}");
        }
    }

    #[test]
    fn long_sentences_and_paragraphs_are_counted() {
        let words = |count: usize| vec!["word"; count].join(" ");
        assert_eq!(faults(&format!("A {}.", words(19))), Vec::<String>::new());
        assert_eq!(faults(&format!("A {}.", words(20))).len(), 1);
        assert_eq!(faults(&format!("{}\n{}.", words(15), words(15))).len(), 1, "a sentence goes over two lines");
        assert_eq!(faults(&format!("- {}\n- {}", words(15), words(15))), Vec::<String>::new());
        for left in [format!("```\n{}\n```", words(40)), format!("~~~\n```\n{}\n~~~\n", words(40)), format!("| {} |", words(40))] {
            assert_eq!(faults(&left), Vec::<String>::new(), "{left}");
        }
        assert_eq!(faults("One. Two. Three. Four."), ["4 sentences in one paragraph, 3 at most: \"One. Two. Three. Four....\""]);
        assert_eq!(faults("Two of them: One, e.g. this. Three. `x` too."), Vec::<String>::new());
    }
}
