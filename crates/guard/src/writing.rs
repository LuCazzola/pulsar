//! The rules for a text that a person reads, as far as they can be counted.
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

/// A paragraph, or an item of a list.
struct Block {
    item: bool,
    text: String,
}

/// What breaks the countable rules of WRITING.md, one line each. Code, tables, quotes, headings and links are left alone.
/// Whether a text is clear, no count can say.
pub fn faults(text: &str) -> Vec<String> {
    let mut faults = Vec::new();
    for block in blocks(&without_code(text)) {
        let sentences = sentences(&block.text);
        for sentence in &sentences {
            let count = sentence.split_whitespace().filter(|word| word.chars().any(|c| c.is_alphanumeric())).count();
            if count > WORDS_MOST {
                let more = if sentence.chars().count() > 90 { "..." } else { "" };
                let start: String = sentence.chars().take(90).collect();
                faults.push(format!("{count} words in one sentence, {WORDS_MOST} at most: \"{start}{more}\""));
            }
        }
        let full = sentences.iter().filter(|sentence| !sentence.ends_with(':')).count();
        if !block.item && full > SENTENCES_MOST {
            let start: String = block.text.chars().take(60).collect();
            faults.push(format!("{full} sentences in one paragraph, {SENTENCES_MOST} at most: \"{start}...\""));
        }
    }
    faults
}

/// The text without its blocks of code and its comments. A piece of code and a link count as one word.
fn without_code(text: &str) -> String {
    let (mut kept, mut inside) = (String::new(), None);
    for line in text.lines() {
        match inside {
            Some(mark) => inside = (line.trim_matches([' ', '\t']) != mark).then_some(mark),
            None => {
                inside = ["```", "~~~"].into_iter().find(|mark| line.trim_start_matches([' ', '\t']).starts_with(mark));
                kept.push_str(if inside.is_some() { "" } else { line });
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
    let (mut out, mut now): (Vec<Block>, Option<Block>) = (Vec::new(), None);
    for line in text.lines() {
        let line = line.trim();
        let item = pattern!(r"^(?:[-*+]|\d+[.)]) +(.*)").captures(line).map(|found| found[1].to_string());
        let rule = line.len() >= 3 && line.chars().all(|c| "-*_=".contains(c));
        if item.is_some() || rule || line.is_empty() || line.starts_with(['|', '>', '#']) || is_header(line) {
            out.extend(now.take());
            now = item.map(|text| Block { item: true, text });
        } else if let Some(now) = &mut now {
            now.text.push(' ');
            now.text.push_str(line);
        } else {
            now = Some(Block { item: false, text: line.into() });
        }
    }
    out.extend(now);
    for block in &mut out {
        block.text.retain(|c| c != '*' && c != '_'); // the marks of bold and italic
    }
    out
}

/// A sentence ends with its mark, a space, and a start that is no small letter: `e.g. this` goes on.
fn sentences(text: &str) -> Vec<&str> {
    let (mut out, mut start, mut before) = (Vec::new(), 0, ' ');
    for (at, c) in text.char_indices() {
        if c.is_whitespace() && matches!(before, '.' | '!' | '?' | ':') {
            let next = text[at..].trim_start();
            let word: String = next.chars().take_while(|c| c.is_alphanumeric()).collect();
            if word == "code" || word == "link" || next.starts_with(|c: char| !c.is_ascii_lowercase()) {
                out.push(text[start..at].trim());
                start = at;
            }
        }
        before = c;
    }
    out.push(text[start..].trim());
    out.retain(|sentence| !sentence.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_and_paragraphs_are_counted() {
        let long = format!("Pulsar found that {}words are here.", "many ".repeat(20));
        assert_eq!(faults("Merged #4. Main is green.\n\n- One fact.\n- Two facts."), [""; 0]);
        assert!(faults(&long)[0].starts_with("26 words in one sentence"), "{:?}", faults(&long));
        assert!(faults("One. Two. Three. Four.")[0].starts_with("4 sentences in one paragraph"));
        let words = |count: usize| vec!["word"; count].join(" ");
        assert_eq!((faults(&format!("A {}.", words(19))).len(), faults(&format!("A {}.", words(20))).len()), (0, 1));
        assert_eq!(faults(&format!("{}\n{}.", words(15), words(15))).len(), 1, "a sentence goes over two lines");
        assert_eq!(faults(&format!("- {}\n- {}", words(15), words(15))), [""; 0]);
        assert_eq!(faults("Two of them: One, e.g. this. Three. `x` too."), [""; 0]);
        assert_eq!(faults("One.\nTwo.\n- One. Two. Three. Four."), [""; 0], "a list item is no paragraph");
        assert_eq!(faults("**builder** · x · y\nOne. Two, e.g. this. `Three`."), [""; 0]);
    }

    #[test]
    fn code_tables_quotes_links_and_headings_are_left_alone() {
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
