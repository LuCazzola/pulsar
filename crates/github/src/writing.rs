//! What a text of a session may be, on top of the rules that `guard` counts.
use std::sync::LazyLock;

use base::text::pattern;
use base::{Result, fail};
use guard::writing::mention;
use regex::Regex;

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
    mention(text).map_or(Ok(()), fail)
}
