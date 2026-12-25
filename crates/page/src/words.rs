//! The words beside a picture, for a person who did not follow the work.
use std::sync::LazyLock;

use base::text::pattern;
use base::{Result, fail};
use guard::writing::WORDS_MOST;
use regex::Regex;

const LINE_CHARS: usize = 200;

/// Whether a text is one line of `least` to `most` characters.
pub fn one_line(text: &str, least: usize, most: usize) -> bool {
    text.trim().chars().count() >= least && text.chars().count() <= most && !text.contains(|c: char| c.is_ascii_control())
}

/// Whether a text is one plain sentence that somebody understands who saw nothing of the work.
pub fn check_sentence(text: &str) -> Result<()> {
    static MORE: LazyLock<Regex> = LazyLock::new(|| pattern(r"[.!?]\s+\S"));
    // What only somebody who followed the work can read.
    static INSIDE: LazyLock<Regex> = LazyLock::new(|| pattern(r"`|https?://|#\d|\w\(\)|[^\W_]_[^\W_]|\w/[\w./-]*\.\w"));
    let words = text.split_whitespace().count();
    if words == 0 {
        return fail("the text is missing");
    }
    if !one_line(text, 1, LINE_CHARS) {
        return fail(format!("the text is one line of {LINE_CHARS} characters at most"));
    }
    if words > WORDS_MOST {
        return fail(format!("the text has {words} words, {WORDS_MOST} at most"));
    }
    if MORE.is_match(text.trim()) {
        return fail("the text is one sentence, not more");
    }
    if INSIDE.is_match(text) {
        return fail("the text holds no code, path, link or number of an issue: say what changes for the person");
    }
    Ok(())
}
