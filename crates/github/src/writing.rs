//! What a text of a session may be, on top of the rules that `guard` counts.
use std::sync::LazyLock;

use base::text::pattern;
use base::{Result, fail};
use guard::writing::mention;
use regex::Regex;

/// A sign with no width. Behind an `@` or before a `/` a person sees no difference, and GitHub and its bots find no name and no
/// command.
pub(crate) const UNSEEN: char = '\u{200b}';

/// Words of others, for a comment of pulsar: no `@name` in them calls anybody, and no line starts a `/command`, also not after
/// the signs of a list, a heading or a quote.
pub fn quiet(text: &str) -> String {
    static MADE: LazyLock<Regex> = LazyLock::new(|| pattern("&(#|commat|sol)")); // Markdown makes an `@` or a `/` of these
    static COMMAND: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^((?:[^\w\n/]|\d+[.)][ \t]|\[[xX]\])*)/"));
    let text = MADE.replace_all(text, format!("&{UNSEEN}$1")).replace('@', &format!("@{UNSEEN}"));
    COMMAND.replace_all(&text, format!("${{1}}{UNSEEN}/")).into_owned()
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
    mention(text).map_or(Ok(()), fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_words_call_nobody() {
        for (text, quiet_one) in [
            ("a @bob, b@c", "a @_bob, b@_c"),
            ("/close\n- /close\n1. [x] /close\n> # /close", "_/close\n- _/close\n1. [x] _/close\n> # _/close"),
            ("a/b &#64;bob &amp;", "a/b &_#64;bob &amp;"),
        ] {
            assert_eq!(quiet(text).replace(UNSEEN, "_"), quiet_one);
        }
    }
}
