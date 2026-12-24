//! The rules of WRITING.md for a text that a person reads, as far as they can be counted. Whether a text is clear, no count
//! can say.
use std::sync::LazyLock;

use regex::Regex;

use crate::text::pattern;

const WORDS_MOST: usize = 20;
const SENTENCES_MOST: usize = 3;

/// What a count found in a text. Code, tables, quotes, headings and links are left alone.
#[derive(Debug, Default)]
pub struct Counted {
    /// One line for each sentence that is too long, and for each paragraph.
    pub faults: Vec<String>,
    pub words: usize,
    pub questions: usize,
}

pub fn count(text: &str) -> Counted {
    let mut out = Counted::default();
    for block in blocks(&without_code(text)) {
        let sentences = sentences(&block.text);
        for sentence in &sentences {
            let words = sentence.split_whitespace().filter(|word| word.contains(char::is_alphanumeric)).count();
            out.words += words;
            out.questions += usize::from(sentence.trim_end_matches(['"', '\'', ')', ' ']).ends_with('?'));
            if words > WORDS_MOST {
                let start: String = sentence.chars().take(90).collect();
                let more = if start.len() < sentence.len() { "..." } else { "" };
                out.faults.push(format!("{words} words in one sentence, {WORDS_MOST} at most: \"{start}{more}\""));
            }
        }
        let full = sentences.iter().filter(|sentence| !sentence.ends_with(':')).count();
        if !block.item && full > SENTENCES_MOST {
            let start: String = block.text.chars().take(60).collect();
            out.faults.push(format!("{full} sentences in one paragraph, {SENTENCES_MOST} at most: \"{start}...\""));
        }
    }
    out
}

/// A paragraph, or an item of a list.
struct Block {
    item: bool,
    text: String,
}

/// The text without its blocks of code and its comments. A piece of code and a link count as one word.
fn without_code(text: &str) -> String {
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)<!--.*?-->"));
    static CODE: LazyLock<Regex> = LazyLock::new(|| pattern(r"`[^`\n]+`"));
    static LINK: LazyLock<Regex> = LazyLock::new(|| pattern(r"!?\[([^\]\n]*)\]\([^)\n]*\)"));
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| pattern(r"<?https?://\S+"));
    let (mut kept, mut fence) = (String::new(), None);
    for line in text.lines() {
        let bare = line.trim_matches([' ', '\t']);
        match fence {
            Some(mark) if bare == mark => fence = None,
            Some(_) => {}
            None => {
                fence = ["```", "~~~"].into_iter().find(|mark| bare.starts_with(mark));
                kept.push_str(if fence.is_some() { "" } else { line });
                kept.push('\n');
            }
        }
    }
    let kept = HIDDEN.replace_all(&kept, "");
    let kept = CODE.replace_all(&kept, "code");
    let kept = LINK.replace_all(&kept, "$1");
    ADDRESS.replace_all(&kept, "link").into_owned()
}

fn blocks(text: &str) -> Vec<Block> {
    static ITEM: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:[-*+]|\d+[.)]) +(.*)"));
    // The line that a comment of an agent starts with.
    static HEADER: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\*\*[\w .-]+\*\* · "));
    static RULE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[-*_=]{3,}$"));
    let (mut out, mut open): (Vec<Block>, bool) = (Vec::new(), false);
    for line in text.lines().map(str::trim) {
        if let Some(item) = ITEM.captures(line) {
            out.push(Block { item: true, text: item[1].to_string() });
            open = true;
        } else if line.is_empty() || line.starts_with(['|', '>', '#']) || HEADER.is_match(line) || RULE.is_match(line) {
            open = false;
        } else if let Some(block) = out.last_mut().filter(|_| open) {
            block.text.push(' ');
            block.text.push_str(line);
        } else {
            out.push(Block { item: false, text: line.to_string() });
            open = true;
        }
    }
    for block in &mut out {
        block.text.retain(|sign| sign != '*' && sign != '_'); // the marks of bold and italic
    }
    out
}

/// Cut where a sentence ends and another begins. `e.g. this` goes on: a small letter begins none.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_sentences_and_paragraphs_are_counted() {
        let words = |count: usize| vec!["word"; count].join(" ");
        let faults = |text: &str| count(text).faults;
        assert_eq!(faults(&format!("A {}.", words(19))), [""; 0]);
        assert_eq!(faults(&format!("A {}.", words(20))).len(), 1);
        assert_eq!(faults(&format!("{}\n{}.", words(15), words(15))).len(), 1, "a sentence goes over two lines");
        assert_eq!(faults(&format!("- {}\n- {}", words(15), words(15))), [""; 0]);
        assert_eq!(faults("One. Two. Three. Four."), ["4 sentences in one paragraph, 3 at most: \"One. Two. Three. Four....\""]);
        assert_eq!(faults("Two of them: One, e.g. this. Three. `x` too."), [""; 0]);
        for left in ["```\n{}\n```", "~~~\n```\n{}\n~~~\n", "~~~\n{}", "| {} |", "> {}", "# {}", "a `{}` b", "<!-- {} -->"] {
            assert_eq!(faults(&left.replace("{}", &words(40))), [""; 0], "{left}");
        }
    }

    #[test]
    fn words_and_questions_are_counted() {
        let found = count("**builder** · x · y\nIs it **so**? See https://x.org/a?b=1 now. (Or is it?)");
        assert_eq!((found.words, found.questions), (9, 2));
    }
}
