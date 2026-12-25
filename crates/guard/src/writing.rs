//! The rules of WRITING.md for a text that a person reads, as far as they can be counted. Whether a text is clear, no count
//! can say.
use crate::pattern;

/// Of one sentence, and of one paragraph.
pub const WORDS_MOST: usize = 20;
const SENTENCES_MOST: usize = 3;

/// The line that a comment of an agent starts with.
pub fn is_header(text: &str) -> bool {
    pattern!(r"^\*\*[\w .-]+\*\* · ").is_match(text)
}

/// Why a text would call somebody on GitHub, or None. Code in backquotes calls nobody.
pub fn mention(text: &str) -> Option<String> {
    // A space takes the place of the code: GitHub calls the name in `x`@name.
    let bare = pattern!(r"(?s)```.*?```|`[^`]*`").replace_all(text, " ");
    let name = pattern!(r"(?:^|[^\w/.`])(@[A-Za-z0-9][\w-]*)").captures(&bare)?;
    Some(format!("`{}` would notify a person: write the name without the @, or in backquotes", &name[1]))
}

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
    let kept = pattern!(r"(?s)<!--.*?-->").replace_all(&kept, "");
    let kept = pattern!(r"`[^`\n]+`").replace_all(&kept, "code");
    let kept = pattern!(r"!?\[([^\]\n]*)\]\([^)\n]*\)").replace_all(&kept, "$1");
    pattern!(r"<?https?://\S+").replace_all(&kept, "link").into_owned()
}

fn blocks(text: &str) -> Vec<Block> {
    let (mut out, mut open): (Vec<Block>, bool) = (Vec::new(), false);
    for line in text.lines().map(str::trim) {
        if let Some(item) = pattern!(r"^(?:[-*+]|\d+[.)]) +(.*)").captures(line) {
            out.push(Block { item: true, text: item[1].to_string() });
            open = true;
        } else if line.is_empty() || line.starts_with(['|', '>', '#']) || is_header(line) || pattern!(r"^[-*_=]{3,}$").is_match(line) {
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
    let (mut out, mut from) = (Vec::new(), 0);
    for end in pattern!(r"[.!?:]\s+").find_iter(text) {
        let rest = &text[end.end()..];
        if rest.starts_with(|sign: char| !sign.is_ascii_lowercase()) || pattern!(r"^(code|link)\b").is_match(rest) {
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

    #[test]
    fn sentences_and_paragraphs_are_counted() {
        let faults = |text: &str| count(text).faults;
        let long = format!("Pulsar found that {}words are here.", "many ".repeat(20));
        assert_eq!(faults("Merged #4. Main is green.\n\n- One fact.\n- Two facts."), [""; 0]);
        assert!(faults(&long)[0].starts_with("26 words in one sentence"), "{:?}", faults(&long));
        assert_eq!(faults("One.\nTwo.\n- One. Two. Three. Four."), [""; 0], "a list item is no paragraph");
        // Python finds one fault here too: the space that breaks no line ends a sentence.
        assert_eq!(faults("code-x codex. Link: ```\nWhy? `x`.\u{a0}XLink: ***").len(), 1);
        assert_eq!(faults("**builder** · x · y\nOne. Two, e.g. this. `Three`."), [""; 0]);
    }

    #[test]
    fn code_tables_quotes_links_and_headings_are_left_alone() {
        let faults = |text: &str| count(text).faults;
        let words = "word ".repeat(30);
        let text = format!(
            "```\n{words}\n```\n| {words} |\n> {words}\n# {words}\n\nRun `{words}` in [the page](https://x/{}?q=1). \
             See https://x/y?z=1 now.\n\n<!-- {words} -->",
            "a".repeat(90)
        );
        assert_eq!(faults(&text), [""; 0]);
        assert_eq!(faults(&format!("~~~\n{words}")), [""; 0], "a block of code with no end");
        assert_eq!(faults(&format!("~~~\n```\n{words}\n~~~\n")), [""; 0], "another mark ends no block");
    }

    #[test]
    fn a_name_that_calls_a_person_is_found() {
        for text in ["cc @alice", "@alice", "**builder** now\n\nask @alice", "(@bob-2)", "a\n@bob-x", "`x`@bob", "x`y`@bob", "`a` @bob `b`"]
        {
            assert!(mention(text).is_some(), "{text}");
        }
        for text in ["the decorator `@cache`", "a@b.example", "```\n@x\n```", "x/@y", "@ home", "@", "`@bob`", "no name"] {
            assert_eq!(mention(text), None, "{text}");
        }
    }
}
