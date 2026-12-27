//! What is new in the versions between two, from the `CHANGELOG.md` of a plugin, in the form in which a person reads it.
//!
//! No seal covers that file, so it is a stranger's text: it is read only as a plain file of a limited size, each of its
//! lines stands inside the list with no sign that a terminal obeys, and nothing is decided by it.
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use rustix::fs::OFlags;

use crate::text::{cut, first_sentence, pattern, plain_line};
use crate::version::Version;

const FILE: &str = "CHANGELOG.md";
/// A larger file counts as missing.
const MOST_BYTES: u64 = 1 << 20;
/// A person reads some lines after an update, and finds the rest in the file.
const MOST_ENTRIES: usize = 20;
/// An entry with no end of a sentence does not fill the screen.
const MOST_SIGNS: usize = 300;

/// The lines that tell what is new after the version `there`, up to `newer`, from the plugin in `folder`. Each entry of
/// the changelog is one line, the newest version first. With no such text, one line says that it is missing.
pub(crate) fn since(folder: &Path, there: &Version, newer: &Version) -> Vec<String> {
    let file = folder.join(FILE);
    let named = plain_line(&file.display().to_string());
    let entries = read(&file).map_or_else(Vec::new, |text| between(&text, there, newer));
    if entries.is_empty() {
        return vec![format!("the text of what is new since {there} is missing: {named}")];
    }
    let more = entries.len().saturating_sub(MOST_ENTRIES);
    let mut lines = vec![format!("new since {there}:")];
    lines.extend(entries.into_iter().take(MOST_ENTRIES).map(|entry| format!("- {entry}")));
    if more > 0 {
        let word = if more == 1 { "line" } else { "lines" };
        lines.push(format!("and {more} more {word} in {named}"));
    }
    lines
}

/// The text of a plain file that is not too large. None for each other thing, such as a link or a pipe.
fn read(file: &Path) -> Option<String> {
    // A link is not followed, and a pipe does not hold the update until somebody writes into it.
    let flags = (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed();
    let open = OpenOptions::new().read(true).custom_flags(flags).open(file).ok()?;
    if !open.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    open.take(MOST_BYTES + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= MOST_BYTES).then_some(text)
}

/// The first sentence of each entry under a heading `## <version>` after `there` and up to `newer`, newest version first.
fn between(text: &str, there: &Version, newer: &Version) -> Vec<String> {
    static ENTRY: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:-|\d+\.) +(.*\S)"));
    let (mut found, mut of) = (Vec::new(), None);
    // Only `\n` ends a line: a `\r` inside one is a sign of the terminal, and is shown as `?`.
    for line in text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)) {
        if let Some(heading) = line.strip_prefix("## ") {
            of = heading.split_whitespace().next().and_then(Version::of).filter(|version| version > there && version <= newer);
        } else if let (Some(version), Some(entry)) = (&of, ENTRY.captures(line)) {
            found.push((version.clone(), cut(&plain_line(first_sentence(&entry[1])), MOST_SIGNS)));
        }
    }
    found.sort_by(|one, other| other.0.cmp(&one.0)); // the entries of one version keep their order
    found.into_iter().map(|(_, entry)| entry).collect()
}
