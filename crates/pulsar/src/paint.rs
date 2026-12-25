//! How the program's lines look at a person's terminal: a colored mark for each result, with the rest indented.
//!
//! The program writes plain text, `pass  <what>: <detail>`, and sessions, tests and logs read it as it is. Only what goes to a
//! terminal passes through here, so no other module knows of color.
use std::io::IsTerminal;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use base::computer::variable;
use base::text::pattern;
use regex::{Captures, Regex};

const GREEN: &str = "1;32";
const RED: &str = "1;31";
const YELLOW: &str = "1;33";
const CYAN: &str = "1;36";
const LINK: &str = "4;36";
const DIM: &str = "2";
const BOLD: &str = "1";
/// A row is no longer than this on a wide terminal, because long rows are hard to read.
const WIDEST: usize = 110;
/// For a terminal that does not say how wide it is.
const USUAL: usize = 80;

static ON: AtomicBool = AtomicBool::new(false);

/// Color what goes to this terminal, when `person` reads it. Whether it does.
pub fn start(person: bool) -> bool {
    let shows = variable("TERM").is_some_and(|term| term != "dumb") && variable("NO_COLOR").is_none();
    let on = person && shows && std::io::stdout().is_terminal();
    ON.store(on, Ordering::Relaxed);
    on
}

/// The words as the terminal shows them, and the same words where nobody is at one.
pub fn text(words: &str) -> String {
    if !ON.load(Ordering::Relaxed) {
        return words.into();
    }
    let told = variable("COLUMNS").and_then(|columns| columns.parse().ok());
    let size = || rustix::termios::tcgetwinsize(std::io::stdout()).ok().map(|size| usize::from(size.ws_col));
    let width = told.or_else(size).filter(|width| *width > 0).unwrap_or(USUAL).min(WIDEST);
    words.split('\n').map(|line| line_of(line, width)).collect::<Vec<_>>().join("\n")
}

fn color(code: &str, words: &str) -> String {
    format!("\x1b[{code}m{words}\x1b[0m")
}

fn mark(word: &str) -> (&'static str, &'static str) {
    match word {
        "pass" | "ready" => ("[PASS]", GREEN),
        "FAIL" | "NOT READY" => ("[FAIL]", RED),
        "you" => ("[YOU ]", CYAN),
        "todo" => ("[TODO]", YELLOW),
        "wait" => ("[WAIT]", DIM),
        _ => ("[NOTE]", YELLOW),
    }
}

fn line_of(line: &str, width: usize) -> String {
    static MARK: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(pass|FAIL|note|you|todo|wait|ready|NOT READY)  +(\S.*)$"));
    static STEP: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(\d+\.|-) (\S.*)$"));
    static ROUTINE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(on |off|pau) (\S+ {2,}.*)$"));
    let below = |spaces: usize| {
        let rest = line.strip_prefix(&" ".repeat(spaces))?;
        (!rest.is_empty() && !rest.starts_with(char::is_whitespace)).then_some(rest)
    };
    if line.contains('\x1b') {
        return line.into(); // it has a look of its own
    }
    if let Some(found) = MARK.captures(line) {
        let (word, code) = mark(&found[1]);
        return format!("  {}  {}", color(code, word), folded(&found[2], 10, width));
    }
    if let Some(found) = STEP.captures(line) {
        return format!("  {} {}", color(CYAN, &found[1]), folded(&found[2], 3 + found[1].len(), width));
    }
    if let Some(rest) = below(6) {
        return format!("{:10}{}", "", words_of(rest)); // it goes on below a mark
    }
    if let Some(rest) = below(3) {
        return format!("{:5}{}", "", words_of(rest)); // it goes on below a number
    }
    if let Some(found) = ROUTINE.captures(line) {
        let code = match &found[1] {
            "on " => GREEN,
            "off" => DIM,
            _ => YELLOW,
        };
        return format!("  {} {}", color(code, &found[1]), &found[2]);
    }
    if let Some(why) = line.strip_prefix("pulsar: ") {
        return format!("{} {}", color(RED, "pulsar:"), words_of(why));
    }
    if line.ends_with(':') && line.len() > 1 && !line.starts_with(char::is_whitespace) && !line.contains('`') {
        return color(BOLD, line);
    }
    words_of(line)
}

/// Commands and addresses stand out. Each character stays, so a copy of them is exact.
fn words_of(line: &str) -> String {
    static SPECIAL: LazyLock<Regex> = LazyLock::new(|| pattern(r#"`[^`]+`|https?://[^\s`"]*[^\s`".,:;)]|\[Y/n\]"#));
    let look = |found: &Captures| {
        let code = match found[0].as_bytes()[0] {
            b'`' => CYAN,
            b'[' => DIM,
            _ => LINK,
        };
        color(code, &found[0])
    };
    SPECIAL.replace_all(line, look).into_owned()
}

/// The words in rows that fit beside the indent. A command between backticks stays whole.
fn folded(line: &str, indent: usize, width: usize) -> String {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| pattern(r"`[^`]+`\S*|\S+"));
    let long = |text: &str| text.chars().count();
    let (mut rows, mut row) = (Vec::new(), String::new());
    for word in WORDS.find_iter(line).map(|word| word.as_str()) {
        if !row.is_empty() && indent + long(&row) + 1 + long(word) > width {
            rows.push(std::mem::take(&mut row));
        }
        if !row.is_empty() {
            row.push(' ');
        }
        row.push_str(word);
    }
    rows.push(row);
    rows.iter().map(|row| words_of(row)).collect::<Vec<_>>().join(&format!("\n{:indent$}", ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bare(words: &str) -> String {
        pattern(r"\x1b\[[\d;]*m").replace_all(words, "").into_owned()
    }

    #[test]
    fn a_result_has_a_mark_with_its_color() {
        for (word, shown, code) in [
            ("pass ", "[PASS]", GREEN),
            ("FAIL ", "[FAIL]", RED),
            ("note ", "[NOTE]", YELLOW),
            ("you  ", "[YOU ]", CYAN),
            ("NOT READY ", "[FAIL]", RED),
        ] {
            let line = line_of(&format!("{word} files: two"), 80);
            assert_eq!(bare(&line), format!("  {shown}  files: two"));
            assert!(line.contains(&format!("\x1b[{code}m{shown}\x1b[0m")), "{line:?}");
        }
        assert_eq!(line_of("on  demo-builder   (manual)", 80), "  \x1b[1;32mon \x1b[0m demo-builder   (manual)");
        assert_eq!(line_of("pulsar: no plan", 80), "\x1b[1;31mpulsar:\x1b[0m no plan");
        assert_eq!(line_of("Your team:", 80), "\x1b[1mYour team:\x1b[0m");
        assert_eq!(line_of("      é goes on", 80), "          é goes on");
        assert_eq!(line_of("   é too", 80), "     é too");
        for line in ["on  the page", "pass 3 had only failures: waiting 5 min", "passes  x", "a note  x", "", ":", "  é", "\x1b[7m█"] {
            assert_eq!(line_of(line, 80), line);
        }
    }

    #[test]
    fn a_long_line_goes_on_below_its_first_word() {
        let line = format!("FAIL  {}`pulsar set reporter.model haiku`", "word ".repeat(30));
        let shown = bare(&line_of(&line, 60));
        let rows: Vec<&str> = shown.split('\n').collect();
        assert!(rows.len() > 2 && rows.iter().all(|row| row.len() <= 60), "{shown}");
        assert!(rows[1..].iter().all(|row| row.starts_with(&" ".repeat(10)) && row.as_bytes()[10] != b' '), "{shown}");
        assert!(rows.last().is_some_and(|row| row.contains("`pulsar set reporter.model haiku`")), "{shown}");
    }

    #[test]
    fn an_address_keeps_every_character() {
        let address = format!("https://github.com/x?a=1&b={}", "c".repeat(200));
        assert!(line_of(&format!("1. Open {address}."), 60).contains(&format!("\x1b[4;36m{address}\x1b[0m.")));
        assert_eq!(line_of("Use it? [Y/n] ", 80), "Use it? \x1b[2m[Y/n]\x1b[0m ");
    }
}
