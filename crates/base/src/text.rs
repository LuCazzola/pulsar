//! Small work on texts, and JSON in the form in which pulsar shows it.
use std::io;
use std::sync::LazyLock;

use regex::Regex;
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;
use serde_json::ser::Formatter;

use crate::{Fault, Result};

/// A pattern of this program. Each one is used in a test or by each command, so a wrong one does not reach a person.
pub fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a pattern of the program")
}

/// `Dev Squad!` is `dev-squad`.
pub fn slug(text: &str) -> String {
    let lower = text.to_lowercase();
    lower.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit())).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-")
}

/// A line that others wrote, for a terminal: a sign that it shows as nothing, or that it obeys, can hide or change what is
/// shown. Some signs that a terminal shows as nothing are no control characters, and a model still reads them.
pub fn plain_line(text: &str) -> String {
    static UNSEEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"[[\p{C}\p{Z}\p{Default_Ignorable_Code_Point}]&&[^ \t]]"));
    UNSEEN.replace_all(text, "?").into_owned()
}

/// Whether a terminal shows each sign as it is, on one line.
pub fn printable(text: &str) -> bool {
    !text.contains('\t') && plain_line(text) == text
}

/// The last line that a program said: git and gh give the reason there.
pub fn last_line(said: &str) -> String {
    said.trim().lines().next_back().unwrap_or("no answer").chars().take(200).collect()
}

/// "One. Two." gives "One.".
pub fn first_sentence(text: &str) -> &str {
    let mut before = ' ';
    for (at, c) in text.char_indices() {
        if c.is_whitespace() && matches!(before, '.' | '!' | '?') {
            return &text[..at];
        }
        before = c;
    }
    text
}

/// The words with one space between them.
pub fn one_spaced(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A command or a setting as it is, on one line, in `most` characters. What a person says yes to is shown with this, and
/// never with [`line_of`]: that one takes a part such as `[a](b)` for a link, and shows less than runs.
pub fn as_written(text: &str, most: usize) -> String {
    cut(&plain_line(text), most)
}

/// The first line with words of a fault or a note, as [`as_written`] shows it. Such a text can name a command or a setting.
pub fn first_written(text: &str, most: usize) -> String {
    as_written(text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or(""), most)
}

/// The first line with words, without the signs of Markdown, in `most` characters.
pub fn line_of(text: &str, most: usize) -> String {
    static HEAD: LazyLock<Regex> = LazyLock::new(|| pattern(r"^([-*#]+|\d+[.)]) +"));
    let first = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    cut(&plain_text(&HEAD.replace(first, "")), most)
}

/// One line without the signs of Markdown.
pub fn plain_text(text: &str) -> String {
    static LINK: LazyLock<Regex> = LazyLock::new(|| pattern(r"!?\[([^\]\n]*)\]\([^)\n]*\)"));
    one_spaced(&without_marks(&LINK.replace_all(text, "$1")))
}

/// A text in `most` characters, up to a whole word.
pub fn cut(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.into();
    }
    let start: String = text.chars().take(most).collect();
    let whole = start.rsplit_once(' ').map_or(start.as_str(), |(words, _)| words);
    format!("{}...", whole.trim_end_matches([' ', ',', ';', ':', '-']))
}

/// Without the `*`, `_` and backticks that open or close a word. Those inside a word stay.
fn without_marks(text: &str) -> String {
    let signs: Vec<char> = text.chars().collect();
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric() || *c == '_');
    let (mut out, mut at) = (String::new(), 0);
    while let Some(&sign) = signs.get(at) {
        let run = signs[at..].iter().take(3).take_while(|c| "*_`".contains(**c)).count();
        let before = at.checked_sub(1).and_then(|i| signs.get(i));
        let opens = |n: &usize| !word(before) && signs.get(at + n).is_some_and(|c| !c.is_whitespace());
        let closes = |n: &usize| before.is_some_and(|c| !c.is_whitespace()) && !word(signs.get(at + n));
        match (1..=run).rev().find(opens).or_else(|| (1..=run).rev().find(closes)) {
            Some(marks) => at += marks,
            None => {
                out.push(sign);
                at += 1;
            }
        }
    }
    out
}

/// A word for the shell, which takes it as it is.
pub fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if !word.is_empty() && word.chars().all(plain) { word.into() } else { format!("'{}'", word.replace('\'', "'\"'\"'")) }
}

/// JSON on one line, with a space after each `,` and `:`.
pub fn json(value: &impl Serialize) -> String {
    let mut out = Vec::new();
    let mut to = serde_json::Serializer::with_formatter(&mut out, Spaced);
    value.serialize(&mut to).expect("a value of the program is JSON");
    String::from_utf8(out).expect("JSON is text")
}

/// The same with each sign outside ASCII escaped, as Python writes it: a digest of the text is then the same in both programs.
pub fn ascii_json(value: &impl Serialize) -> String {
    let mut out = String::new();
    for sign in json(value).chars() {
        match sign {
            ' '..='~' => out.push(sign),
            _ => sign.encode_utf16(&mut [0; 2]).iter().for_each(|unit| out.push_str(&format!("\\u{unit:04x}"))),
        }
    }
    out
}

/// The SHA-256 of these bytes, in hexadecimal digits.
/// Two hexadecimal digits for each byte.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The SHA-256 of these bytes, as hexadecimal digits.
pub fn sha256(bytes: &[u8]) -> String {
    hex(digest(&SHA256, bytes).as_ref())
}

/// That many random bytes, as hexadecimal digits.
pub fn random<const BYTES: usize>() -> Result<String> {
    let mut bytes = [0; BYTES];
    SystemRandom::new().fill(&mut bytes).map_err(|_| Fault::new("this computer gives no random numbers"))?;
    Ok(hex(&bytes))
}

/// The mark of a value that JSON can hold. The order of the names in an object does not count. Python gives the same one.
pub fn mark_of(value: &impl Serialize) -> String {
    let sorted = serde_json::to_value(value).expect("a value of the program is JSON"); // its objects are sorted by name
    sha256(ascii_json(&sorted).as_bytes())
}

struct Spaced;

impl Formatter for Spaced {
    fn begin_array_value<W: ?Sized + io::Write>(&mut self, to: &mut W, first: bool) -> io::Result<()> {
        if first { Ok(()) } else { to.write_all(b", ") }
    }

    fn begin_object_key<W: ?Sized + io::Write>(&mut self, to: &mut W, first: bool) -> io::Result<()> {
        if first { Ok(()) } else { to.write_all(b", ") }
    }

    fn begin_object_value<W: ?Sized + io::Write>(&mut self, to: &mut W) -> io::Result<()> {
        to.write_all(b": ")
    }

    /// As Python writes it, `1e-07` and not `1e-7`: the id of what an agent shows is a hash of this text.
    fn write_f64<W: ?Sized + io::Write>(&mut self, to: &mut W, value: f64) -> io::Result<()> {
        let text = format!("{value:?}");
        match text.split_once('e') {
            None => to.write_all(text.as_bytes()),
            Some((digits, power)) => write!(to, "{digits}e{}", signed(power)),
        }
    }
}

/// The power of ten in a number as C and Python write it: with its sign, and two digits at least.
pub fn signed(power: &str) -> String {
    let (sign, digits) = power.strip_prefix('-').map_or(('+', power), |digits| ('-', digits));
    format!("{sign}{digits:0>2}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programs::{command, end_of};

    #[test]
    fn texts_are_cut_and_cleaned_as_before() {
        assert_eq!(slug("  Dev_Squad 2! "), "dev-squad-2");
        assert_eq!(plain_line("a\u{1b}[2K\u{202e}b\tc d\u{a0}"), "a?[2K?b\tc d?");
        assert_eq!(plain_line("a\u{fe0f}b\u{e0101}c\u{3164}d"), "a?b?c?d");
        assert_eq!(as_written("make t [a](;b)\nx", 80), "make t [a](;b)?x");
        assert_eq!(first_sentence("You work. Then rest."), "You work.");
        assert_eq!(line_of("\n- **Bold** `code` a_b [name](https://x.y) more", 200), "Bold code a_b name more");
        assert_eq!(line_of("one two, three", 10), "one two...");
        assert_eq!(json(&serde_json::json!({"a": [1, "é"], "b": null})), r#"{"a": [1, "é"], "b": null}"#);
        assert_eq!(
            json(&[3.0, 0.0001, 1e-5, 1.5e-7, 1e15, 1e16, -2.5e100]),
            "[3.0, 0.0001, 1e-05, 1.5e-07, 1000000000000000.0, 1e+16, -2.5e+100]"
        );
        assert_eq!(ascii_json(&serde_json::json!(["é\u{1f600}"])), r#"["\u00e9\ud83d\ude00"]"#);
        assert!(printable("a b é") && !printable("a\tb") && !printable("a\u{a0}b") && !printable("\u{1b}[2J"));
    }

    #[test]
    fn a_word_for_the_shell_is_one_word() {
        for word in ["", "a b", "it's", "$(x)", "/a/b-c.d", "a\nb", "é"] {
            let said = end_of(command("sh", &["-c", &format!("printf '%s|' {}", quoted(word))], None), None);
            assert_eq!(String::from_utf8_lossy(&said.out), format!("{word}|"));
        }
    }
}
