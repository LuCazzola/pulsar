//! Reading a shell command: its simple commands, and the commands inside it. Text only: nothing runs here.
//!
//! One reader serves all guards. It does not guess how bash puts a name together: a name that is not one plain word is [`Unsure`],
//! and so is a text with a form that it does not know. A guard refuses both.
use std::collections::HashSet;

use crate::running::{LEADS, PRINTS, RUNNERS, is_assignment, is_language, is_time};
use crate::{Refused, pattern};
use Unsure::{Case, Escape, Form, Input, Name, Open, Output, Quote};

pub(crate) mod input;
pub(crate) mod options;

/// How deep quotes and brackets may lie in each other, and commands in commands.
const DEEPEST: usize = 40;
pub const LEVELS: usize = 5;
/// The most words of one `{a,b}`. Each has all that is around it, so a long text could fill the memory, and a guard that dies
/// refuses nothing.
const MOST_WORDS: usize = 200;

/// Why a command is not read.
#[derive(Debug, PartialEq, Eq)]
pub enum Unsure {
    /// It has a form that this does not know.
    Form,
    /// A quote, a bracket or a here-document in it has no end.
    Open,
    /// A `case` in `$(...)` whose end is not sure: the `)` after its pattern closes nothing.
    Case,
    /// A single quote in `"${...}"`, which is a quote after some operators only.
    Quote,
    /// A sign in `$'...'` that is spelled in a way that this does not know.
    Escape,
    /// It can run what `<(...)` puts out, or what it writes to `>(...)`.
    Output,
    /// A shell in it reads commands that the text does not show.
    Input,
    /// A shell in it has an option that is not known, so it is not known what the shell reads.
    Option,
    /// The name of a command in it is not one plain word.
    Name(String),
}

impl From<Unsure> for Refused {
    fn from(why: Unsure) -> Refused {
        let form = |what: &str| format!("the guard cannot follow this command to its end, so it does not run. {what}");
        Refused::new(match why {
            Form => form("It has a form that the guard does not know. Split it into simpler commands"),
            Open => form("Close each quote, bracket and here-document"),
            Case => form(
                "It has a `case` inside `$(...)` whose end is not sure. Write the `case` in front of it, set a variable there, and use \
                 the variable",
            ),
            Quote => form("It has a single quote inside `${...}`. Put that text in a variable first, and use the variable there"),
            Escape => {
                form("In $'...' it reads \\n, \\t, \\r, \\e, \\\\ and \\\" only. Write the other sign itself, or make it with `printf`")
            }
            Output => form("A shell or another program can run the text that `<(...)` or `>(...)` gives it. Run the commands themselves"),
            Input => form(
                "A shell in it can read commands from its input, and they are not all written in this call. Put the commands into the \
                 call itself, without a pipe into a shell, a variable or a file in them, or give the shell a file as its argument",
            ),
            Unsure::Option => {
                form("A shell in it has an option that the guard does not know. Write the option as one letter, or leave it out")
            }
            Name(name) => format!(
                "the guard cannot read the name of the command `{}`. Write it as one plain word, such as `git` or \"$HOME/bin/tool\": no \
                 quote, backslash, brace or variable inside the name",
                name.chars().take(60).collect::<String>()
            ),
        })
    }
}

/// One simple command.
#[derive(Debug, Default, Clone)]
pub struct Part {
    /// Without their quotes, and without the redirections.
    pub words: Vec<String>,
    /// The text that it gets as input: a here-document, or `<<<`.
    pub input: Vec<String>,
    /// The files that its output goes to.
    pub writes: Vec<String>,
    /// It is the end of a group such as `{ ...; }`, whose output goes on into a pipe.
    pub grouped: bool,
    /// It reads the output of a command as a file, `<(...)`, and which of its words are such a file.
    pub reads_output: bool,
    pub outputs: Vec<usize>,
    /// It ends at the `)` of a pattern of a `case`, so it is no command.
    pub pattern: bool,
    /// Which of its words are not written out: they have an expansion or a pattern of file names.
    pub hidden: Vec<usize>,
    /// Which of its words are one quoted variable, such as `"$x"`: one word, whatever the value is.
    pub one_word: Vec<usize>,
    /// Which of its words the shell can make into several words: an expansion or a pattern of file names that no quotes hold.
    pub several: Vec<usize>,
    /// Its input is not written out: it has an expansion.
    pub hidden_input: bool,
    /// Its input comes from a file.
    pub from_file: bool,
    /// Its error output goes where its normal output goes, as with `2>&1` and `|&`.
    pub errors_too: bool,
    /// Its output goes through a pipe to a program that does not only read or print, so what it prints can run there.
    pub goes_on: bool,
    /// It begins the definition of a function with the name of a program of [`PRINTS`].
    pub redefines: bool,
}

impl Part {
    /// The command that starts at word `at`, as a shell behind a wrapper does. Each place of a word moves with it.
    pub(crate) fn starting_at(&self, at: usize) -> Part {
        let moved = |places: &[usize]| places.iter().filter_map(|place| place.checked_sub(at)).collect();
        Part {
            words: self.words[at..].to_vec(),
            hidden: moved(&self.hidden),
            one_word: moved(&self.one_word),
            several: moved(&self.several),
            outputs: moved(&self.outputs),
            ..self.clone()
        }
    }
}

#[derive(Debug, Default)]
pub struct Script {
    /// The parts of each pipeline.
    pub lines: Vec<Vec<Part>>,
    /// The commands in `$(...)` and backquotes. They run first.
    pub inner: Vec<String>,
    /// A pipe goes into a group, such as `| (...)` or `| while ...`, whose commands are not told apart.
    pub into_group: bool,
    /// The files of each redirect that has no command of its own, as `> x` and what stands behind `( ... )`.
    pub bare: Vec<Vec<String>>,
}

/// The index after the quoted text that starts at `at`.
fn quoted_end(text: &[u8], at: usize, depth: usize) -> Result<usize, Unsure> {
    if depth > DEEPEST {
        return Err(Form);
    }
    let (mark, mut at) = (text[at], at + 1);
    loop {
        match text.get(at) {
            None => return Err(Open),
            Some(c) if *c == mark => return Ok(at + 1),
            Some(b'\\') if mark != b'\'' => at += 2,
            Some(b'`') if mark == b'"' => at = quoted_end(text, at, depth + 1)?,
            Some(b'$') if mark == b'"' => {
                at = match text.get(at + 1) {
                    Some(b'(') => paren_end(text, at + 1, depth + 1)?,
                    Some(b'{') => brace_end(text, at + 1, true, depth + 1)?,
                    Some(b'[') => return Err(Form), // the old form of arithmetic
                    _ => at + 1,
                }
            }
            Some(_) => at += 1,
        }
    }
}

/// The index after the text of `$'...'`, whose `'` is at `at`. There `\'` ends nothing.
fn ansi_end(text: &[u8], at: usize) -> Result<usize, Unsure> {
    let mut at = at + 1;
    loop {
        match text.get(at) {
            None => return Err(Open),
            Some(b'\'') => return Ok(at + 1),
            Some(b'\\') => at += 2,
            Some(_) => at += 1,
        }
    }
}

/// The index after the single quote at `at`, where the text up to the next one reads the same as a quote and as plain signs: it
/// has nothing that could end or begin something. So it does not matter which of the two the shell takes it for.
fn inert_end(text: &[u8], at: usize) -> Option<usize> {
    let end = at + 1 + text[at + 1..].iter().position(|c| *c == b'\'')?;
    let inside = &text[at + 1..end];
    let escapes = inside.iter().enumerate().all(|(at, c)| *c != b'\\' || inside.get(at + 1).is_some_and(|next| b"ntre".contains(next)));
    (escapes && !inside.iter().any(|c| b"{}\"`$".contains(c))).then_some(end + 1)
}

/// The index after the `}` that closes the `{` at `at`, in `${...}`. A `#` in it begins no comment, and `<<` no here-document.
fn brace_end(text: &[u8], at: usize, in_quotes: bool, depth: usize) -> Result<usize, Unsure> {
    let named = text.get(at + 1).is_some_and(|c| c.is_ascii_alphanumeric() || b"_#!@*?$-".contains(c));
    if depth > DEEPEST || !named {
        return Err(Form); // `${ command; }` runs the command
    }
    let mut at = at + 1;
    loop {
        at = match (text.get(at), text.get(at + 1)) {
            (None, _) => return Err(Open),
            (Some(b'}'), _) => return Ok(at + 1),
            (Some(b'\\'), _) => at + 2,
            // In double quotes it is a quote after some operators only, and `$'...'` has its own escapes.
            (Some(b'\''), _) if in_quotes || text[at - 1] == b'$' => inert_end(text, at).ok_or(Quote)?,
            (Some(b'\'' | b'"' | b'`'), _) => quoted_end(text, at, depth + 1)?,
            (Some(b'$'), Some(b'(')) => paren_end(text, at + 1, depth + 1)?,
            (Some(b'$'), Some(b'{')) => brace_end(text, at + 1, in_quotes, depth + 1)?,
            (Some(b'$'), Some(b'[')) => return Err(Form),
            _ => at + 1,
        }
    }
}

/// The index after the `)` that closes the `(` at `at`. An end that is too late does no harm, because the text between is read
/// as commands. One that is too early does, and so does one too late inside double quotes. So where the end is in doubt, it is
/// refused: a word or an operator that is split over two lines, a `(` or `)` in an open index, and a `#` behind a `)`. A `case` is
/// followed only where its `case` and its `esac` are surely the words of the shell, and any other is refused. In a list, a `[[`,
/// arithmetic or an index, `case` is a plain word behind a `(` or a new line, so a `$(...)` that has both is refused.
fn paren_end(text: &[u8], mut at: usize, depth: usize) -> Result<usize, Unsure> {
    // Whether each open `(` is that of a `$(`.
    let (mut open, mut waiting) = (Vec::new(), Vec::new());
    // How deep each open `case` lies, and what can begin here: a command, and behind `;` or a line, also `esac`.
    let (mut cases, mut begins) = (Vec::new(), Begins::Nothing);
    // Whether a pattern of a `case` can begin here, whether a `case` was followed, and whether a `case` can be a plain word.
    let (mut pattern, mut followed, mut plain_word) = (false, false, false);
    // How many `[` of an index are open, and whether the list of `name=(` is, where a `[` at the start of a word begins one.
    let (mut index, mut list) = (0_usize, false);
    // Whether a pattern or a regular expression can have begun, where a `#` is a sign of it and no comment.
    let mut extended = false;
    while let Some(c) = text.get(at) {
        let starts = at == 0 || b" \t\n;&|()".contains(&text[at - 1]);
        let is_word =
            |word: &[u8]| starts && text[at..].starts_with(word) && text.get(at + word.len()).is_none_or(|c| b" \t\n;&|()<>\\".contains(c));
        let before = std::mem::replace(&mut begins, Begins::Nothing);
        let at_pattern = std::mem::take(&mut pattern);
        match c {
            b'\\' => {
                begins = if text.get(at + 1) == Some(&b'\n') { before } else { Begins::Nothing };
                if text.get(at + 1) == Some(&b'\n') {
                    pattern = at_pattern;
                    let blank = |c: Option<&u8>| c.is_none_or(|c| b" \t\n".contains(c));
                    if !blank(Some(&text[at - 1])) && !blank(text.get(at + 2)) {
                        return Err(Form); // it splits a word or an operator: `ca\⏎se`
                    }
                }
                at += 2;
            }
            b'\'' | b'"' | b'`' => at = quoted_end(text, at, depth + 1)?,
            b'$' if text.get(at + 1) == Some(&b'{') => at = brace_end(text, at + 1, false, depth + 1)?,
            b'$' if text.get(at + 1) == Some(&b'\'') => at = ansi_end(text, at + 1)?,
            b'$' if text.get(at + 1) == Some(&b'$') => at += 2, // `$$'...'` is no `$'...'`
            b'#' if text[at - 1] == b')' => return Err(Form),   // behind `$(:)` it goes on with the word, behind `(:)` not
            // Behind a `\` the sign in front is a part of the word, and so is this `#`.
            // A split line is no such sign: behind `echo \⏎` a `#` begins a comment.
            b'#' if starts && text[at - 1] != b'\n' && text[..at - 1].iter().rev().take_while(|c| **c == b'\\').count() % 2 == 1 => at += 1,
            b'#' if starts && (index > 0 || extended) => return Err(Form),
            b'#' if starts => {
                (begins, pattern) = (before, at_pattern);
                at += line_long(&text[at..]);
            }
            b'c' if is_word(b"case") => {
                if before == Begins::Nothing {
                    return Err(Case);
                }
                cases.push(open.len());
                (pattern, followed) = (true, true);
                at = case_in(text, at + 4, depth)?;
            }
            b'e' if !cases.is_empty() && is_word(b"esac") => {
                if before != Begins::Esac || cases.pop() != Some(open.len()) {
                    return Err(Case);
                }
                at += 4;
            }
            b'[' => {
                let begins_one = text[at - 1].is_ascii_alphanumeric() || b"_$".contains(&text[at - 1]) || list && starts;
                plain_word |= begins_one || is_word(b"[[");
                index += usize::from(begins_one || index > 0);
                at += 1;
            }
            b']' => {
                index = index.saturating_sub(1);
                at += 1;
            }
            b'(' | b')' if index > 0 => return Err(Form), // bash reads it as a sign of the index
            b' ' | b'\t' => {
                (begins, pattern) = (before, at_pattern);
                at += 1;
            }
            b';' => {
                (begins, pattern) = (Begins::Esac, text[at - 1] == b';'); // `;;`
                at += 1;
            }
            b'&' | b'|' => {
                begins = match text[at - 1] {
                    b';' if before == Begins::Esac => before,
                    b'<' | b'>' => Begins::Nothing, // `>|` and `>&` have a file behind them
                    _ => Begins::Command,
                };
                pattern = *c == b'&' && text[at - 1] == b';'; // `;&` and `;;&`
                at += 1;
            }
            b'<' if text[at..].starts_with(b"<<<") => at += 3,
            b'<' if text[at..].starts_with(b"<<") => {
                if index > 0 {
                    return Err(Form);
                }
                let (name, tabs, plain, end) = heredoc(text, at).ok_or(Form)?;
                waiting.push((name, tabs, plain));
                at = end;
            }
            b'\n' => {
                (begins, pattern) = (Begins::Esac, at_pattern);
                at += 1;
                for (name, tabs, plain) in waiting.drain(..) {
                    let (end, after) = body(text, at, name, tabs, plain).ok_or(Open)?;
                    if ends_early(&text[at.min(end)..end], name) {
                        return Err(Form);
                    }
                    at = after;
                }
            }
            b'(' => {
                begins = Begins::Command;
                let substitution = text[at - 1] == b'$';
                list |= text[at - 1] == b'=';
                extended |= b"?*+@!".contains(&text[at - 1]);
                plain_word |= !substitution && !at_pattern && !open.is_empty();
                open.push(substitution);
                at += 1;
            }
            b')' => {
                begins = Begins::Command;
                at += 1;
                if cases.last() == Some(&open.len()) {
                    continue; // the end of a pattern
                }
                list = false;
                if open.pop() == Some(true) {
                    begins = Begins::Nothing; // the word goes on behind `$(...)`
                }
                if open.is_empty() {
                    return if followed && plain_word { Err(Case) } else { Ok(at) };
                }
            }
            _ => {
                extended |= text[at..].starts_with(b"=~");
                at += 1;
            }
        }
    }
    Err(Open)
}

/// The index after the `in` of the `case` whose word begins behind `at`. Only a `case` with a word and `in` is one for sure:
/// a pattern can be the word `case`, with `)` or `|` behind it.
fn case_in(text: &[u8], mut at: usize, depth: usize) -> Result<usize, Unsure> {
    let blanks = |at: usize, all: &[u8]| at + text[at..].iter().take_while(|c| all.contains(c)).count();
    let word = blanks(at, b" \t");
    if word == at {
        return Err(Case);
    }
    at = word;
    while let Some(c) = text.get(at).filter(|c| !b" \t\n".contains(c)) {
        at = match (c, text.get(at + 1)) {
            (b'\\', _) => at + 2,
            (b'\'' | b'"' | b'`', _) => quoted_end(text, at, depth + 1)?,
            (b'$', Some(b'{')) => brace_end(text, at + 1, false, depth + 1)?,
            (b'$', Some(b'$')) => at + 2, // `$$'...'` is no `$'...'`
            (b'$', Some(b'\'')) => ansi_end(text, at + 1)?,
            (b'$', Some(b'(')) => paren_end(text, at + 1, depth + 1)?,
            (b';' | b'&' | b'|' | b'(' | b')' | b'<' | b'>', _) => return Err(Case),
            _ => at + 1,
        }
    }
    let at = blanks(at.min(text.len()), b" \t\n");
    let is_in = text[at..].starts_with(b"in") && text.get(at + 2).is_some_and(|c| b" \t\n".contains(c));
    if is_in { Ok(at + 2) } else { Err(Case) }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Begins {
    Nothing,
    Command,
    Esac,
}

/// How long the first line is, without its end.
fn line_long(text: &[u8]) -> usize {
    text.iter().position(|c| *c == b'\n').unwrap_or(text.len())
}

/// The name of the here-document that `<<` at `at` begins, whether its lines lose their tabs, whether nothing in it runs, and
/// the index after the name.
fn heredoc(text: &[u8], at: usize) -> Option<(&[u8], bool, bool, usize)> {
    let mut at = at + 2;
    let tabs = text.get(at) == Some(&b'-');
    at += usize::from(tabs);
    while matches!(text.get(at), Some(b' ' | b'\t')) {
        at += 1;
    }
    let mark = text.get(at).copied().filter(|c| matches!(c, b'\'' | b'"'));
    at += usize::from(mark.is_some());
    let long = text[at..].iter().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-') || !c.is_ascii()).count();
    let end = at + long;
    let closed = mark.is_none() || text.get(end).copied() == mark;
    let after = end + usize::from(mark.is_some());
    let whole = text.get(after).is_none_or(|c| b" \t\n;&|()<>".contains(c));
    (long > 0 && closed && whole).then(|| (&text[at..end], tabs, mark.is_some(), after))
}

/// The end of the text of a here-document that starts at `at`, and the index after its last line. None when it has no last line.
/// Where the text is not `plain`, a line that ends with a backslash goes on in the next one.
fn body(text: &[u8], at: usize, name: &[u8], tabs: bool, plain: bool) -> Option<(usize, usize)> {
    let (mut first, mut line, mut whole) = (at, at, Vec::<u8>::new());
    while line < text.len() {
        let end = line + line_long(&text[line..]);
        whole.extend(&text[line..end]);
        line = end + 1;
        if !plain && end < text.len() && whole.iter().rev().take_while(|c| **c == b'\\').count() % 2 == 1 {
            whole.pop();
            continue;
        }
        let start = if tabs { whole.iter().take_while(|c| **c == b'\t').count() } else { 0 };
        if &whole[start..] == name {
            return Some((first.saturating_sub(1).max(at), line.min(text.len())));
        }
        whole.clear();
        first = line;
    }
    None
}

/// Whether a line of a here-document begins with its name. In `$(...)` such a line can end it, and bash runs what is behind the
/// name: `Egh a)`.
fn ends_early(text: &[u8], name: &[u8]) -> bool {
    text.split(|c| *c == b'\n').any(|line| line[line.iter().take_while(|c| **c == b'\t').count()..].starts_with(name))
}

/// What stands in the `$(` at `at`, up to the index after its `)`. Arithmetic, `$((...))`, keeps its two brackets.
fn substituted(text: &str, at: usize, end: usize) -> &str {
    let inside = &text[at + 2..end - 1];
    if inside.trim_start_matches("\\\n").starts_with('(') { &text[at + 1..end] } else { inside }
}

/// The commands in `$(...)` and backquotes of a text that the shell expands.
fn commands_in(text: &str, found: &mut Vec<String>) -> Result<(), Unsure> {
    let (bytes, mut at) = (text.as_bytes(), 0);
    while let Some(c) = bytes.get(at) {
        at = match c {
            b'\\' => at + 2,
            b'$' if bytes.get(at + 1) == Some(&b'(') => {
                let end = paren_end(bytes, at + 1, 0)?;
                found.push(substituted(text, at, end).into());
                end
            }
            b'$' if bytes.get(at + 1) == Some(&b'{') && bytes.get(at + 2).is_some_and(|c| b" \t\n|(".contains(c)) => return Err(Form),
            b'`' => {
                let end = quoted_end(bytes, at, 0)?;
                let inside = &text[at + 1..end - 1];
                if inside.contains("\\\"") {
                    return Err(Form); // in double quotes it is a quote, and in a here-document it is not
                }
                found.push(unescaped(inside, &['\\', '$', '`']));
                end
            }
            _ => at + 1,
        }
    }
    Ok(())
}

/// A text without the backslash in front of each of these signs.
fn unescaped(text: &str, signs: &[char]) -> String {
    let (mut out, mut rest) = (String::new(), text.chars().peekable());
    while let Some(c) = rest.next() {
        match rest.next_if(|next| c == '\\' && signs.contains(next)) {
            Some('\n') => {} // the line goes on
            Some(next) => out.push(next),
            None => out.push(c),
        }
    }
    out
}

/// How long the name of a variable behind a `$` is, 0 when there is none.
fn name_long(text: &[u8]) -> usize {
    match text.first() {
        Some(c) if c.is_ascii_digit() || b"!@*?#$-".contains(c) => 1,
        Some(c) if c.is_ascii_alphabetic() || *c == b'_' => text.iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'_').count(),
        _ => 0,
    }
}

/// A text from double quotes: without its escapes, and with each `$name` as `${name}`, so that its end can be seen.
fn from_quotes(text: &str) -> String {
    let (mut out, mut at) = (String::new(), 0);
    while let Some(found) = text[at..].find(['\\', '$']) {
        out.push_str(&text[at..at + found]);
        at += found;
        let long = name_long(&text.as_bytes()[at + 1..]);
        let next = text[at + 1..].chars().next();
        if text.as_bytes()[at] == b'$' {
            let name = &text[at + 1..at + 1 + long];
            out.push_str(&if long > 0 { format!("${{{name}}}") } else { "$".into() });
            at += 1 + long;
        } else if let Some(next) = next.filter(|next| "\n\"\\$`".contains(*next)) {
            out.extend(Some(next).filter(|next| *next != '\n')); // at its end, the line goes on
            at += 2;
        } else {
            out.push('\\');
            at += 1;
        }
    }
    out + &text[at..]
}

/// Whether a text has a command in `$(...)`, in backquotes or in `${ ...; }`.
pub(crate) fn holds_a_command(text: &str) -> bool {
    text.contains('`') || ["$(", "${ ", "${\t", "${\n", "${|"].iter().any(|start| text.contains(start))
}

/// Whether the shell expands the value of a variable once more here, with the commands that slept in its quotes.
fn wakes(word: &str) -> bool {
    ["PS4", "BASH_ENV", "@P}"].iter().any(|name| word.contains(name))
}

/// The words of `a{b,c}`, also with one in the other. `marks` are the places of its `{`, `,` and `}` without quotes.
fn spread(word: &str, marks: &[usize]) -> Result<Vec<String>, Unsure> {
    if marks.len() > MOST_WORDS {
        return Err(Form);
    }
    let mut waiting = vec![(word.to_string(), marks.to_vec())];
    let mut out = Vec::new();
    while let Some((word, marks)) = waiting.pop() {
        if out.len() + waiting.len() > MOST_WORDS {
            return Err(Form);
        }
        let Some(group) = first_group(&word, &marks) else {
            out.push(word);
            continue;
        };
        let (first, last) = (marks[group[0]], marks[group[group.len() - 1]]);
        for two in group.windows(2).rev() {
            let (from, to) = (marks[two[0]] + 1, marks[two[1]]);
            let inside = marks[two[0] + 1..two[1]].iter().map(|at| at - from + first);
            let behind = marks[group[group.len() - 1] + 1..].iter().map(|at| at - last - 1 + first + to - from);
            let marks = marks[..group[0]].iter().copied().chain(inside).chain(behind).collect();
            waiting.push(([&word[..first], &word[from..to], &word[last + 1..]].concat(), marks));
        }
    }
    out.retain(|word| !word.is_empty());
    Ok(out)
}

/// Which marks are the `{`, each `,` and the `}` of the first group with a `,` in it.
fn first_group(word: &str, marks: &[usize]) -> Option<Vec<usize>> {
    let sign = |at: usize| word.as_bytes()[marks[at]];
    (0..marks.len()).filter(|at| sign(*at) == b'{').find_map(|start| {
        let (mut group, mut depth) = (vec![start], 0);
        for at in start + 1..marks.len() {
            match sign(at) {
                b'{' => depth += 1,
                b'}' if depth > 0 => depth -= 1,
                b'}' => return Some([group, vec![at]].concat()).filter(|group| group.len() > 2),
                _ if depth == 0 => group.push(at),
                _ => {}
            }
        }
        None
    })
}

/// What `${name:-value}` can put in its place, as a command: without the name and the operator.
fn value_in(inside: &str) -> &str {
    let value = inside.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || "_#!@*?$-".contains(c));
    value.trim_start_matches(|c: char| c.is_whitespace() || ":-+=?#%/^,".contains(c))
}

/// The part of a word behind its last `/`, and its letters that stand in no expansion. A `/` in an expansion ends no folder.
fn last_part(word: &str) -> (&str, String) {
    let (mut depth, mut backquote, mut from, mut letters) = (0_usize, false, 0, String::new());
    for (at, c) in word.char_indices() {
        match c {
            '`' => backquote = !backquote,
            '{' | '(' if depth > 0 || word[..at].ends_with('$') => depth += 1,
            '}' | ')' => depth = depth.saturating_sub(1),
            _ if depth > 0 || backquote => {}
            '/' => {
                from = at + 1;
                letters.clear();
            }
            '$' => {}
            _ => letters.push(c),
        }
    }
    (&word[from..], letters)
}

/// Whether a word that is not plain can be a program that a guard looks for: its letters fit into the name, or it has the name in
/// an expansion.
fn can_be_looked_for(word: &str, is_pattern: bool) -> bool {
    let word = pattern!(r"\{([A-Za-z])\.\.[^{}]*\}").replace_all(word, "$1"); // `{h..k}` begins with `h`
    let mut letters = last_part(&word).1;
    if is_pattern {
        // `?h` and `*` find `gh`, so only the signs that stand for themselves tell what it cannot be.
        letters = pattern!(r"\[[^\]]*\]|[*?@+!()]").replace_all(&letters, "").into_owned();
    }
    let fits = |name: &str| {
        let mut rest = name.chars();
        (is_pattern || !letters.is_empty()) && letters.chars().all(|letter| rest.any(|c| c == letter))
    };
    let holds = |name: &str| word.split(|c: char| !c.is_ascii_alphanumeric()).any(|one| one == name);
    ["gh", "git", "pulsar", "eval", "trap"].iter().chain(&SHELLS).any(|name| fits(name) || holds(name))
}

/// The value in `${name:-value}` and the like, where the word is that alone.
fn value_for(word: &str) -> Option<&str> {
    let inside = word.strip_prefix("${")?.strip_suffix('}')?;
    let rest = &inside[name_long(inside.as_bytes())..];
    let rest = rest.strip_prefix('[').and_then(|index| index.split_once(']')).map_or(rest, |(_, rest)| rest);
    rest.strip_prefix(':').unwrap_or(rest).strip_prefix(['-', '=', '+'])
}

/// What a word is made of, up to where it is now: its last part, behind the last `/`. There a name must be plain.
#[derive(Default)]
struct Shape(String);

impl Shape {
    const QUOTE: char = '"';
    const EXPANSION: char = '$';
    const BACKSLASH: char = '\\';

    /// Text that stands for itself. Its letters are all the same here, because only its place counts.
    fn text(&mut self, text: &str) {
        let last = text.rsplit('/').next().unwrap_or_default();
        if last.len() < text.len() {
            self.0.clear();
        }
        if !last.is_empty() && !self.0.ends_with('a') {
            self.0.push('a');
        }
    }

    /// Text in double quotes, where a `$` or a backquote can begin an expansion.
    fn quoted(&mut self, text: &str) -> Result<(), Unsure> {
        let (bytes, mut at) = (text.as_bytes(), 0);
        while let Some(c) = bytes.get(at) {
            let end = match (c, bytes.get(at + 1)) {
                (b'\\', Some(b'$' | b'`' | b'"' | b'\\' | b'\n')) => {
                    self.0.push(Shape::BACKSLASH);
                    at += 2;
                    continue;
                }
                (b'$', Some(b'(')) => paren_end(bytes, at + 1, 0)?,
                (b'$', Some(b'{')) => brace_end(bytes, at + 1, true, 0)?,
                (b'`', _) => quoted_end(bytes, at, 0)?,
                (b'$', _) if name_long(&bytes[at + 1..]) > 0 => at + 1 + name_long(&bytes[at + 1..]),
                _ => {
                    let long = text[at..].chars().next().map_or(1, char::len_utf8);
                    self.text(&text[at..at + long]);
                    at += long;
                    continue;
                }
            };
            self.0.push(Shape::EXPANSION);
            at = end;
        }
        Ok(())
    }

    /// One literal or one whole expansion, bare or in one pair of quotes. The quotes can hold the folders in front too.
    fn is_plain(&self) -> bool {
        let inside = self.0.strip_prefix(Shape::QUOTE).unwrap_or(&self.0);
        let inside = inside.strip_suffix(Shape::QUOTE).unwrap_or(inside);
        ["", "a", "$"].contains(&inside)
    }
}

/// Programs that run another one, and their options that take the next word. A long option whose value is optional, such as
/// `xargs --max-lines`, takes none: the word behind it is the program.
const WRAPPERS: [(&str, &[&str]); 20] = [
    ("flock", &["-w", "--timeout", "-E", "--conflict-exit-code"]),
    ("doas", &["-u", "-C", "-a"]),
    ("taskset", &[]),
    ("chronic", &[]),
    ("unbuffer", &[]),
    (
        "parallel",
        &[
            "-j",
            "--jobs",
            "-n",
            "--max-args",
            "-N",
            "--max-replace-args",
            "-L",
            "-P",
            "--max-procs",
            "-I",
            "-a",
            "--arg-file",
            "-S",
            "--sshlogin",
            "--delimiter",
            "--colsep",
            "--joblog",
            "--results",
            "--tmpdir",
            "--workdir",
            "--delay",
            "--timeout",
            "--retries",
        ],
    ),
    ("coproc", &[]),
    ("command", &[]),
    ("exec", &["-a"]),
    ("time", &["-f", "--format", "-o", "--output"]),
    ("env", &["-u", "--unset", "-C", "--chdir", "-a", "--argv0"]),
    ("nice", &["-n", "--adjustment"]),
    ("ionice", &["-c", "--class", "-n", "--classdata", "--pid", "--pgid", "--uid"]),
    ("stdbuf", &["-i", "--input", "-o", "--output", "-e", "--error"]),
    (
        "sudo",
        &[
            "-u",
            "--user",
            "-g",
            "--group",
            "--chdir",
            "--chroot",
            "--close-from",
            "--command-timeout",
            "--host",
            "--other-user",
            "--prompt",
            "--role",
            "--type",
        ],
    ),
    ("timeout", &["-s", "--signal", "-k", "--kill-after"]),
    (
        "xargs",
        &[
            "-I",
            "-n",
            "--max-args",
            "-P",
            "--max-procs",
            "-L",
            "-d",
            "--delimiter",
            "-a",
            "--arg-file",
            "-s",
            "--max-chars",
            "-E",
            "--process-slot-var",
        ],
    ),
    // `uv run`
    (
        "run",
        &[
            "--with",
            "--with-editable",
            "--with-requirements",
            "--python",
            "-p",
            "--project",
            "--directory",
            "--env-file",
            "--package",
            "--extra",
            "--group",
            "--only-group",
            "--no-group",
        ],
    ),
    (
        "strace",
        &[
            "-e",
            "--trace",
            "--signal",
            "--status",
            "--trace-fds",
            "--abbrev",
            "--verbose",
            "--raw",
            "--read",
            "--write",
            "--kvm",
            "--fault",
            "--inject",
            "-o",
            "--output",
            "--env",
            "--attach",
            "--user",
            "--detach-on",
            "--interruptible",
            "--trace-path",
            "--columns",
            "--string-limit",
            "--const-print-style",
            "--summary-syscall-overhead",
            "--summary-sort-by",
            "--summary-columns",
            "--syscall-limit",
        ],
    ),
    ("watch", &["-n", "--interval", "--equexit"]),
];

/// The places of the words that name a program: the first one, and each one behind a program that runs another. The second value
/// is how many of them surely do. A `$x` can be empty, and then the word behind it is the name.
pub fn names(words: &[String]) -> (Vec<usize>, usize) {
    let (mut out, mut at, mut sure) = (Vec::new(), 0, None);
    while let Some(word) = words.get(at) {
        at += 1;
        if is_assignment(word) {
            continue;
        }
        out.push(at - 1);
        // A `/` inside an expansion is no folder: `${x/}` can be empty.
        let (part, letters) = last_part(word);
        if word.starts_with('$') && part == word && letters.is_empty() {
            sure.get_or_insert(out.len());
            continue;
        }
        let is_one = |name: &str| name == base(word) && (name != "run" || at > 1 && words[at - 2] == "uv");
        let values = WRAPPERS.iter().find(|(name, _)| is_one(name)).map(|(_, values)| *values);
        if base(word) == "find" {
            let runs = |word: &String| ["-exec", "-execdir", "-ok", "-okdir"].contains(&word.as_str());
            out.extend((at..words.len()).filter(|at| runs(&words[at - 1])));
        }
        if values.is_none() && !LEADS.contains(&word.as_str()) && !(word == "uv" && words.get(at).is_some_and(|next| next == "run")) {
            break;
        }
        while let Some(option) = words.get(at).filter(|word| word.starts_with('-')) {
            at += if values.unwrap_or_default().contains(&option.as_str()) { 2 } else { 1 };
        }
        // The file of a lock and the mask of processors stand in front of the program.
        if ["flock", "taskset"].contains(&base(word))
            || base(word) == "timeout" && words.get(at).is_some_and(|word| is_time(word) || word.starts_with('$'))
        {
            at += 1;
        }
    }
    let sure = sure.unwrap_or(out.len());
    (out, sure)
}

/// Builtins that take the name of a variable, and run a command in the index of `a[$(...)]`, also from single quotes.
fn runs_an_index(words: &[String]) -> bool {
    const BUILTINS: [&str; 14] =
        ["read", "declare", "typeset", "local", "export", "readonly", "let", "unset", "mapfile", "readarray", "wait", "getopts", "[", "[["];
    let has_v = |name: &str| words.iter().any(|word| base(word) == name) && words.iter().any(|word| word.starts_with("-v"));
    names(words).0.iter().any(|at| BUILTINS.contains(&base(&words[*at]))) || has_v("printf") || has_v("test")
}

/// Where arithmetic begins at `at` that a shift can stand in, the index after its end: `((...))`, `$[...]` or `a[...]=`. It holds
/// no quote, no bracket and no command, so the shell cannot end it elsewhere.
fn arithmetic(text: &str, at: usize, starts_a_command: bool) -> Option<usize> {
    let rest = &text[at..];
    let is_index = || rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_').starts_with('[');
    // Each pattern costs a start some time, so it waits for its first signs.
    let place = match text.as_bytes()[at] {
        b'$' if rest.starts_with("$[") || rest.starts_with("$((") => {
            pattern!(r##"^\$(\[[^\[\]()'"`\\#{}\n]*\]|\(\([^()'"`\\#{}\n]*\)\))"##)
        }
        b'(' if starts_a_command && rest.starts_with("((") => pattern!(r##"^\(\([^()'"`\\#{}\n]*\)\)"##),
        c if starts_a_command && (c.is_ascii_alphabetic() || c == b'_') && is_index() => pattern!(r##"^\w+\[[^\[\]()'"`\\#{}\n]*\]\+?="##),
        _ => return None,
    };
    let end = at + place.find(rest)?.end();
    // Without a shift, only the old `$[...]` has something that the reader does not know.
    (text[at..end].contains("<<") || rest.starts_with("$[")).then_some(end)
}

/// The text of `$'...'`. None where a sign is spelled by its number.
fn escaped(text: &str) -> Option<String> {
    let (mut out, mut rest) = (String::new(), text.chars());
    while let Some(c) = rest.next() {
        out.push(match (c, if c == '\\' { rest.next()? } else { c }) {
            ('\\', 'n') => '\n',
            ('\\', 't') => '\t',
            ('\\', 'r') => '\r',
            ('\\', 'e') => '\u{1b}',
            ('\\', sign @ ('\\' | '"' | '\'')) => sign,
            ('\\', _) => return None,
            (c, _) => c,
        });
    }
    Some(out)
}

/// A here-document whose text comes after this line.
struct Waiting {
    part: usize,
    name: String,
    tabs: bool,
    /// Its name stood in quotes, so nothing in the text runs.
    plain: bool,
}

#[derive(Default)]
struct Reader {
    parts: Vec<Part>,
    now: Part,
    line: Vec<usize>,
    lines: Vec<Vec<usize>>,
    word: Option<String>,
    quoted: bool,
    shape: Shape,
    /// The words of this command that are not written plainly.
    odd: Vec<usize>,
    /// Those of them that are a pattern of file names.
    globs: Vec<usize>,
    /// The word has an expansion.
    expands: bool,
    /// The word is one quoted variable and nothing else.
    one_word: bool,
    /// The word can become several words.
    several: bool,
    /// This command is a `case` of the shell, and whether it had begun in front of this word.
    header: bool,
    begun_before: bool,
    /// A pattern of a `case` stands here, up to its `)`.
    arm: bool,
    /// A function is defined in the text, so a command in it gets the input of each call.
    defines: bool,
    /// See [`Script::bare`].
    bare: Vec<Vec<String>>,
    /// A name in this pipeline that is not plain. In the pattern of a `case` there is no name, and that shows at its `)`.
    odd_name: Option<String>,
    /// The word has a `$` or a backquote that its quotes keep from the shell.
    sleeps: bool,
    /// Some word so far has a command that sleeps like this, and some word wakes one.
    asleep: bool,
    woken: bool,
    /// The same for an index: a variable has the text, and arithmetic wakes it.
    index_asleep: bool,
    /// A word of this command has such an index.
    sleeping_index: bool,
    /// Where in the word a `{`, `,` or `}` stands without quotes.
    marks: Vec<usize>,
    /// The redirection that takes the next word.
    want: &'static str,
    waiting: Vec<Waiting>,
    /// How many `[` and `(` are open.
    brackets: usize,
    parens: usize,
    /// Arithmetic or a pattern can have begun, and has ended when fewer `(` than this are open.
    pattern: Option<usize>,
    /// After `=~`, up to `]]`.
    regex: bool,
    /// In a `[[` that is surely the shell's own, up to its `]]`. A name in quotes, or behind another word, is a program, and then
    /// a `|` begins a command.
    test: bool,
    /// This command has a word or a redirection after which `[[` can be a plain word.
    begun: bool,
    /// In the list of `name=(...)`, up to its `)`.
    list: bool,
    /// The word has a `<(...)`.
    output: bool,
    /// The word has a `*`, a `?` or a `[...]` without quotes, and a `[` that a `]` can close.
    glob: bool,
    bracket: bool,
    /// A `|` stands in front of this command, and whether one goes into a group.
    after_pipe: bool,
    into_group: bool,
    /// The commands that the value of `${x:-gh}` makes.
    values: Vec<String>,
}

/// Words of the shell's grammar that have a command behind them.
const RESERVED: [&str; 10] = ["if", "elif", "then", "else", "while", "until", "do", "!", "{", "time"];
/// Words that end a group. Behind them stands no argument.
const CLOSERS: [&str; 4] = ["}", "done", "fi", "esac"];

const REDIRECTIONS: [&str; 10] = ["<<<", "<<-", "<<", ">>", ">|", ">&", "<&", "<>", "<", ">"];

/// Whether a text in `"..."` is one variable and nothing else: `$x` or `${x}`, and not `$@` or `${x[@]}`.
fn is_one_variable(text: &str) -> bool {
    let name = text.strip_prefix('$').map(|rest| rest.strip_prefix('{').and_then(|rest| rest.strip_suffix('}')).unwrap_or(rest));
    name.is_some_and(|name| !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
}

/// Whether a text in `"..."` can become several words all the same: `$@`, `${x[@]}`, and `${!x}`, which can name either.
fn gives_a_list(text: &str) -> bool {
    ["$@", "${@", "[@]", "@}", "${!"].iter().any(|sign| text.contains(sign))
}

/// Whether the shell puts something into this text, which it expands.
fn has_expansion(text: &str) -> bool {
    let (bytes, mut at) = (text.as_bytes(), 0);
    while let Some(c) = bytes.get(at) {
        match c {
            b'`' => return true,
            b'$' if bytes.get(at + 1).is_some_and(|c| c.is_ascii_alphanumeric() || b"_{([@*#?$!-".contains(c)) => return true,
            b'\\' => at += 2,
            _ => at += 1,
        }
    }
    false
}

impl Reader {
    fn expand(&mut self) {
        self.shape.0.push(Shape::EXPANSION);
        self.expands = true;
        self.several = true; // no quotes hold it
    }

    fn add(&mut self, text: &str) {
        self.word.get_or_insert_default().push_str(text);
    }

    fn end_word(&mut self) -> Result<(), Unsure> {
        let Some(word) = self.word.take() else { return Ok(()) };
        let (quoted, marks) = (std::mem::take(&mut self.quoted), std::mem::take(&mut self.marks));
        let shape = std::mem::take(&mut self.shape);
        let asleep = std::mem::take(&mut self.sleeps) && holds_a_command(&word);
        self.asleep |= asleep;
        self.woken |= wakes(&word);
        if asleep && word.contains('[') {
            self.index_asleep |= self.want == "<<<" || is_assignment(&word);
            self.sleeping_index = true;
        }
        let glob = std::mem::take(&mut self.glob);
        let expands = std::mem::take(&mut self.expands);
        let one_word = std::mem::take(&mut self.one_word);
        let several = std::mem::take(&mut self.several);
        self.bracket = false;
        match std::mem::take(&mut self.want) {
            "" => {
                // The shell looks the pattern up, and no reader of a text knows which file it finds. In arithmetic it is a sign.
                let names_a_file = glob && (word.contains('/') || self.pattern.is_none());
                let output = std::mem::take(&mut self.output);
                if !quoted && !self.list && RESERVED.contains(&word.as_str()) && self.can_begin_here()? {
                    self.end_part(false)?;
                    self.begun = true;
                }
                let is_grammar = !quoted && RESERVED.contains(&word.as_str());
                self.test = (self.test || !quoted && word == "[[" && !self.begun && !self.list && self.pattern.is_none())
                    && (quoted && word != "=~" || !quoted && word != "]]");
                self.begun_before = self.begun;
                self.begun |= !is_grammar;
                self.defines |= !quoted && word == "function";
                // Behind a redirection or a quote, `case` is the name of a program.
                self.header = !quoted && word == "case" && !self.begun_before || self.header && !self.now.words.is_empty();
                let ends_a_header = !quoted && word == "in" && self.header;
                self.arm = ends_a_header || self.arm && (quoted || word != "esac");
                self.regex = word == "=~" || self.regex && word != "]]";
                let words = spread(&word, &marks)?;
                let is_range = marks.len() > 1 && pattern!(r"\{[A-Za-z]\.\.[^{}]*\}").is_match(&word);
                if !shape.is_plain() || is_range || names_a_file || words[..] != [word] {
                    self.odd.push(self.now.words.len()); // `g{h..h}` is `gh`
                }
                let all = self.now.words.len()..self.now.words.len() + words.len();
                if names_a_file {
                    self.globs.extend(all.clone());
                }
                if one_word {
                    self.now.one_word.extend(all.clone());
                }
                if several || glob {
                    self.now.several.extend(all.clone());
                }
                if expands || glob {
                    self.now.hidden.extend(all);
                }
                if output {
                    self.now.outputs.extend(self.now.words.len()..self.now.words.len() + words.len());
                }
                self.now.words.extend(words);
                if !self.list && self.has_ended() {
                    self.now.redefines |= is_a_printer(&self.head()[1]);
                    self.end_part(false)?;
                    self.begun = true;
                }
            }
            "<<<" => {
                self.now.input.push(word);
                self.now.hidden_input |= expands;
            }
            want @ ("<<" | "<<-") => {
                self.waiting.push(Waiting { part: self.parts.len(), name: word, tabs: want == "<<-", plain: quoted });
            }
            "<" | "<&" => self.now.from_file |= word != "/dev/null",
            ">&" if quoted && word.contains(['$', '`', '(']) => return Err(Form), // the shell expands it twice, also in '...'
            ">&" if word == "-" || word.bytes().all(|c| c.is_ascii_digit()) => self.now.errors_too |= word == "1", // no file
            want => {
                self.now.from_file |= want == "<>";
                // Behind `>&1`, or in `/dev/stdout`, the error output can go into a pipe.
                self.now.errors_too |= word.starts_with("/dev/") && word != "/dev/null";
                self.now.writes.push(word);
            }
        }
        Ok(())
    }

    /// The words of this command from the first one that leads to no other.
    fn head(&self) -> &[String] {
        let words = &self.now.words;
        &words[words.iter().take_while(|word| LEADS.contains(&word.as_str())).count()..]
    }

    /// Whether a word of the grammar begins a command here with no sign in front: `for a do`, `coproc N {`, `{ a; } then`.
    fn can_begin_here(&self) -> Result<bool, Unsure> {
        match self.head() {
            [first, .., last] if last == "]]" => {
                if first == "[[" {
                    Ok(true)
                } else {
                    Err(Form)
                }
            } // `[[ a && b ]] then`
            [last] if last == "]]" => Err(Form),
            [first, _] if ["coproc", "for", "select"].contains(&first.as_str()) => Ok(true),
            head => Ok(!head.is_empty() && head.iter().all(|word| CLOSERS.contains(&word.as_str()))),
        }
    }

    /// Whether the next word begins a command, whatever it is: behind `function f`.
    fn has_ended(&self) -> bool {
        matches!(self.head(), [first, _] if first == "function")
    }

    /// `${x:-gh} pr list` is also the command `gh pr list`.
    fn add_value(&mut self) {
        let words = &self.now.words;
        let Some((at, mut value)) = names(words).0.into_iter().find_map(|at| Some((at, value_for(last_part(&words[at]).0)?))) else {
            return;
        };
        while let Some(inner) = value_for(value) {
            value = inner;
        }
        self.values.push([value, &words[at + 1..].join(" ")].join(" "));
    }

    /// Whether the next word, or this one, is the name of a here-document.
    fn names(&self) -> bool {
        ["<<", "<<-"].contains(&self.want)
    }

    /// Whether the shell can be in arithmetic, `a[...]`, a pattern or a regular expression. There `<<` begins no here-document and
    /// `#` no comment, and what is taken for one hides the commands after it.
    fn is_doubtful(&self) -> bool {
        self.brackets > 0 || self.pattern.is_some() || self.regex
    }

    /// A `(` after the text `before`.
    fn open(&mut self, before: &str) {
        let before = before.trim_end_matches("\\\n");
        if before.ends_with('(') {
            self.pattern.get_or_insert(self.parens); // `((`
        } else if before.ends_with(['?', '*', '+', '@', '!']) {
            self.pattern.get_or_insert(self.parens + 1); // `@(a|b)`
        } else if before.ends_with('=') {
            self.list = true;
        }
        self.parens += 1;
    }

    fn close(&mut self) {
        self.parens = self.parens.saturating_sub(1);
        self.pattern = self.pattern.filter(|least| self.parens >= *least);
        self.list = false;
    }

    fn end_part(&mut self, piped: bool) -> Result<(), Unsure> {
        self.end_word()?;
        self.want = "";
        (self.test, self.begun) = (false, false);
        if std::mem::take(&mut self.sleeping_index) && runs_an_index(&self.now.words) {
            return Err(Form);
        }
        let (odd, globs) = (std::mem::take(&mut self.odd), std::mem::take(&mut self.globs));
        if !self.list {
            let (all, sure) = names(&self.now.words);
            let is_odd = |(order, at): &(usize, usize)| {
                odd.contains(at) && (*order < sure || can_be_looked_for(&self.now.words[*at], globs.contains(at)))
            };
            let name = all.into_iter().enumerate().find(is_odd).map(|(_, at)| at);
            self.odd_name = self.odd_name.take().or(name.map(|at| self.now.words[at].clone()));
            self.add_value();
        }
        if !piped && let Some(name) = self.odd_name.take() {
            return Err(Name(name));
        }
        let opens = self.now.words.first().is_some_and(|word| input::OPENERS.contains(&word.as_str()));
        self.into_group |= self.after_pipe && opens;
        self.after_pipe = piped;
        let mut part = std::mem::take(&mut self.now);
        part.grouped = piped && part.words.first().is_none_or(|word| CLOSERS.contains(&word.as_str()));
        // Such a redirect is no command: the rules about pipes and groups know a group by it. It empties or fills a file all the
        // same, so it is noted here.
        if part.words.is_empty() && part.writes.iter().any(|file| file != "/dev/null") {
            self.bare.push(part.writes.clone());
        }
        if !part.words.is_empty() || !part.input.is_empty() || part.grouped || part.reads_output {
            self.line.push(self.parts.len());
        }
        self.parts.push(part); // also an empty one: a here-document can wait for its number
        if !piped && !self.line.is_empty() {
            self.lines.push(std::mem::take(&mut self.line));
        }
        Ok(())
    }
}

/// How long the regular expression at the start of a text is. It has signs that stand for themselves or mean the same to the shell
/// and to the expression, and as many `)` as `(`. None for any other: then a sign in it can be the shell's.
fn regex_long(text: &[u8]) -> Option<usize> {
    let (mut at, mut open) = (0, 0_usize);
    loop {
        match (text.get(at)?, text.get(at + 1)?) {
            (b' ' | b'\t' | b'\n', _) => return (at > 0 && open == 0).then_some(at),
            (b'\\', next) if next.is_ascii_graphic() && !b"'\"`".contains(next) => at += 1,
            (b'$', b')' | b'|' | b' ') => {}
            (b'(', _) => open += 1,
            (b')', _) => open = open.checked_sub(1)?,
            (c, _) if c.is_ascii_alphanumeric() || b"^.[]*+?|{}-_:/,=@%~!".contains(c) => {}
            _ => return None,
        }
        at += 1;
    }
}

/// The simple commands of a text.
pub fn read(text: &str) -> Result<Script, Unsure> {
    read_at(text, 0)
}

/// The same for a text that stands in so many `>(...)`.
fn read_at(text: &str, level: usize) -> Result<Script, Unsure> {
    if level > LEVELS {
        return Err(Form);
    }
    if text.contains("$\\\n") || text.contains("<\\\n") {
        return Err(Form); // a sign of two characters, over two lines
    }
    let bytes = text.as_bytes();
    let (mut to, mut inner, mut at) = (Reader::default(), Vec::new(), 0);
    let mut escapes = false; // the next quotes are those of `$'...'`
    while let Some(c) = bytes.get(at) {
        let next = bytes.get(at + 1);
        let starts_a_command = to.word.is_none() && to.now.words.iter().all(|word| LEADS.contains(&word.as_str()) || word == "for");
        if !to.names()
            && let Some(end) = arithmetic(text, at, starts_a_command && !to.list && to.want.is_empty() && !to.is_doubtful())
        {
            to.add(&text[at..end]);
            to.shape.text("a");
            at = end;
            continue;
        }
        if to.test
            && to.word.is_none()
            && to.want.is_empty()
            && to.now.words.last().is_some_and(|word| word == "=~")
            && let Some(long) = regex_long(&bytes[at..])
        {
            to.add(&text[at..at + long]);
            to.shape.text("a");
            at += long;
            continue;
        }
        match c {
            // A list has only words. The shell reports a sign like these, drops the line and runs the next one.
            b'<' | b'>' | b'&' | b'|' | b';' | b'(' if to.list => return Err(Form),
            // The shell takes the name of a here-document as it is written, and here a `$x` becomes `${x}`.
            b'$' | b'`' if to.names() => return Err(Form),
            b'\\' => {
                let sign = text[at + 1..].chars().next();
                if sign != Some('\n') {
                    to.add(sign.map(String::from).as_deref().unwrap_or(""));
                    to.quoted = true;
                    to.shape.0.push(Shape::BACKSLASH);
                    to.sleeps |= matches!(sign, Some('$' | '`'));
                }
                at += 1 + sign.map_or(0, char::len_utf8);
            }
            b'\'' if to.pattern.is_some() => return Err(Form), // in arithmetic it is not always a quote
            b'\'' => {
                let ansi = std::mem::take(&mut escapes);
                let end = if ansi { ansi_end(bytes, at)? } else { quoted_end(bytes, at, 0)? };
                let inside = &text[at + 1..end - 1];
                let spelled = ansi && inside.contains('\\');
                let inside = &if spelled { escaped(inside).ok_or(Escape)? } else { inside.to_string() };
                let compares = to.now.words.first().is_some_and(|word| word == "[" || word == "[[");
                if to.brackets > 0 && !compares && (inside.contains("$(") || inside.contains('`')) {
                    return Err(Form); // the shell runs it in the index of an array, also from these quotes
                }
                to.add(inside);
                to.shape.0.push(Shape::QUOTE);
                to.shape.text(inside);
                to.shape.0.push(Shape::QUOTE);
                to.quoted = true;
                to.sleeps |= inside.contains(['$', '`']);
                at = end;
            }
            b'"' => {
                let end = quoted_end(bytes, at, 0)?;
                let inside = &text[at + 1..end - 1];
                if to.names() && inside.contains(['$', '`']) {
                    return Err(Form);
                }
                commands_in(inside, &mut inner)?;
                let ends_the_word = bytes.get(end).is_none_or(|c| b" \t\n;&|<>()".contains(c));
                to.one_word = to.word.is_none() && ends_the_word && is_one_variable(inside);
                to.add(&from_quotes(inside));
                to.shape.0.push(Shape::QUOTE);
                to.shape.quoted(inside)?;
                to.expands |= has_expansion(inside);
                to.several |= gives_a_list(inside);
                to.shape.0.push(Shape::QUOTE);
                to.quoted = true;
                to.sleeps |= inside.contains("\\$") || inside.contains("\\`");
                at = end;
            }
            b'$' if next == Some(&b'(') => {
                let end = paren_end(bytes, at + 1, 0)?;
                if !to.waiting.is_empty() && bytes[at..end].contains(&b'\n') {
                    return Err(Form); // the line of a here-document ends in here
                }
                inner.push(substituted(text, at, end).into());
                to.add("$()");
                to.expand();
                at = end;
            }
            b'$' if next == Some(&b'[') => return Err(Form), // the old form of arithmetic
            b'$' if next == Some(&b'{') => {
                let end = brace_end(bytes, at + 1, false, 0)?;
                let inside = &text[at + 2..end - 1];
                commands_in(inside, &mut inner)?;
                if inside.contains(char::is_whitespace) {
                    inner.push(value_in(inside).into()); // the shell splits it into words, and they can be a command
                }
                to.add(&text[at..end].replace(['\'', '"', '\\'], ""));
                to.expand();
                at = end;
            }
            // The shell drops the sign in front of quotes, so `$''gh` is `gh`.
            b'$' if matches!(next, Some(b'\'' | b'"')) => {
                to.shape.0.push(Shape::QUOTE); // `$'gh'` is no plain name
                escapes = next == Some(&b'\'');
                at += 1;
            }
            b'$' if name_long(&bytes[at + 1..]) > 0 => {
                let end = at + 1 + name_long(&bytes[at + 1..]);
                to.add(&format!("${{{}}}", &text[at + 1..end]));
                to.expand();
                at = end;
            }
            b'`' => {
                let end = quoted_end(bytes, at, 0)?;
                inner.push(unescaped(&text[at + 1..end - 1], &['\\', '$', '`']));
                to.add("$()");
                to.expand();
                at = end;
            }
            b'<' | b'>' if next == Some(&b'(') => {
                let end = paren_end(bytes, at + 1, 0)?;
                if !to.waiting.is_empty() && bytes[at..end].contains(&b'\n') {
                    return Err(Form);
                }
                let inside = &text[at + 2..end - 1];
                if *c == b'<' {
                    to.now.reads_output = true;
                    to.output = true;
                } else if read_at(inside, level + 1)?.lines.iter().flatten().any(runs_its_input) {
                    return Err(Output);
                }
                inner.push(inside.into());
                to.add("$()");
                to.expand();
                at = end;
            }
            b'<' | b'>' => {
                if !to.quoted && to.word.as_ref().is_some_and(|word| !word.is_empty() && word.bytes().all(|c| c.is_ascii_digit())) {
                    to.word = None; // the number of an output
                }
                to.end_word()?;
                let want = REDIRECTIONS.into_iter().find(|one| text[at..].starts_with(one)).ok_or(Form)?;
                if ["<<", "<<-"].contains(&want) && to.is_doubtful() {
                    return Err(Form);
                }
                to.want = want;
                to.begun = true;
                at += want.len();
            }
            b'#' if to.word.is_none() && to.is_doubtful() => return Err(Form),
            b'#' if to.word.is_none() => at += line_long(&bytes[at..]),
            b'\n' => {
                // Behind a `|` the pipe goes on in the next line.
                if !(to.after_pipe && to.word.is_none() && to.now.words.is_empty() && to.now.input.is_empty()) {
                    to.end_part(false)?;
                }
                at += 1;
                for one in std::mem::take(&mut to.waiting) {
                    let (end, after) = body(bytes, at, one.name.as_bytes(), one.tabs, one.plain).ok_or(Open)?;
                    let inside = &text[at.min(end)..end];
                    if !one.plain {
                        commands_in(inside, &mut inner)?;
                    }
                    to.parts[one.part].hidden_input |= !one.plain && has_expansion(inside);
                    // Without quotes at its name, the shell takes a `\` out of it first.
                    let given = if one.plain { inside.into() } else { unescaped(inside, &['\\', '$', '`', '\n']) };
                    to.parts[one.part].input.push(given);
                    at = after;
                }
            }
            b'&' if next == Some(&b'>') => {
                to.end_word()?;
                at += 1;
            }
            b'|' if next != Some(&b'|') => {
                to.now.errors_too |= next == Some(&b'&');
                to.end_part(true)?;
                at += if next == Some(&b'&') { 2 } else { 1 };
            }
            b'|' => {
                to.end_word()?;
                let test = to.test;
                to.end_part(false)?;
                to.test = test; // `[[ a || b ]]`
                at += 2;
            }
            b';' | b'&' | b'(' | b')' => {
                let evals = to.now.words.iter().any(|word| base(word) == "eval");
                // `@(`, `+(` and `!(` are patterns of file names, also where this word is the name of a program.
                let extended = to.word.as_ref().is_some_and(|word| word.ends_with(['@', '+', '!', '?', '*']));
                to.glob |= *c == b'(' && extended && !to.test && !to.arm && to.pattern.is_none();
                if *c == b')' && (to.parens == 0 || to.arm) {
                    to.end_word()?; // the pattern of a `case`, or a fault
                    to.now.pattern |= to.parens == 0;
                    to.odd.clear();
                    to.odd_name = None;
                    to.arm = false;
                }
                // `;;`, `;&` and `;;&`: a pattern comes next.
                let next_arm = matches!(c, b';' | b'&') && text[..at].ends_with(';');
                to.end_word()?;
                let test = to.test;
                to.into_group |= *c == b'(' && to.after_pipe && to.now.words.is_empty(); // `| (...)`
                if *c == b'(' && to.arm {
                    to.odd.clear();
                    to.odd_name = None; // `(?|@(a))`
                }
                // `name() …`: the name is the last word of the part that ends here.
                if *c == b'(' && !to.list && text[at + 1..].trim_start_matches([' ', '\t']).starts_with(')') {
                    to.now.redefines |= to.now.words.last().is_some_and(|name| is_a_printer(name));
                }
                to.end_part(false)?;
                to.arm |= next_arm;
                match c {
                    b'&' => to.test = test, // `[[ a && b ]]`
                    b'(' => {
                        let rest = text[at + 1..].trim_start_matches([' ', '\t']);
                        to.defines |= !to.list && rest.starts_with(')') && !text[..at].ends_with('=');
                        to.open(&text[..at]);
                        if to.list && evals {
                            return Err(Form); // `eval a=(1) 'b c'`: what is behind the list belongs to the same command
                        }
                        if to.list && !to.waiting.is_empty() {
                            return Err(Form); // with a fault in the list, the here-document of this line never begins
                        }
                    }
                    // For the shell the word goes on behind a list, so a `#` begins no comment there, and no word begins.
                    b')' if to.list && next.is_some_and(|c| !b" \t\n;&|<>)".contains(c)) => return Err(Form),
                    b')' => to.close(),
                    _ => {}
                }
                at += 1;
            }
            b' ' | b'\t' => {
                to.end_word()?;
                at += 1;
            }
            _ => {
                match c {
                    b'[' => {
                        to.brackets += 1;
                        to.bracket = true;
                    }
                    b']' => {
                        to.brackets = to.brackets.saturating_sub(1);
                        to.glob |= to.bracket;
                    }
                    b'*' | b'?' => to.glob = true,
                    b'{' | b',' | b'}' => to.marks.push(to.word.as_ref().map_or(0, String::len)),
                    // The value of a variable: `HOME`, `PWD` or `OLDPWD`.
                    b'~' => to.expands |= to.word.as_ref().is_none_or(|word| word.ends_with(['=', ':', '{', ','])),
                    _ => {}
                }
                let long = text[at..].chars().next().map_or(1, char::len_utf8);
                to.add(&text[at..at + long]);
                to.shape.text(&text[at..at + long]);
                at += long;
            }
        }
    }
    to.end_part(false)?;
    if !to.waiting.is_empty() {
        return Err(Open); // a here-document with no text
    }
    let counts = || pattern!(r"\(\(|\$\[|\blet\b|\s-(eq|ne|lt|le|gt|ge)\s").is_match(text);
    if to.asleep && to.woken || to.index_asleep && counts() {
        return Err(Form);
    }
    let Reader { parts, lines, values, into_group, defines, bare, .. } = to;
    inner.extend(values);
    if may_run_output(&lines, &parts) {
        return Err(Output);
    }
    inner.extend(input::from_outside(&parts, &lines, &inner, input::Around { into_group, defines }, level)?);
    Ok(Script {
        lines: lines.into_iter().map(|line| line.into_iter().map(|at| parts[at].clone()).collect()).collect(),
        inner,
        into_group,
        bare,
    })
}

/// Whether a line gives the output of `<(...)` to something that is known to run a text. The commands in the brackets are read by
/// themselves, so any other program gets no more from it than from a file. All parts are looked at once, however many lines read.
fn may_run_output(lines: &[Vec<usize>], parts: &[Part]) -> bool {
    // The files that a line with `<(...)` writes, and whether one gives its output on to another command.
    let (mut written, mut gives_on) = (HashSet::new(), false);
    for line in lines {
        let line: Vec<&Part> = line.iter().map(|at| &parts[*at]).collect();
        if !line.iter().any(|part| part.reads_output) {
            continue;
        }
        let tee = line.iter().filter(|part| part.words.first().is_some_and(|word| base(word) == "tee"));
        let files = line.iter().flat_map(|part| &part.writes).chain(tee.flat_map(|part| &part.words[1..]));
        let files: Vec<&str> = files.filter(|file| *file != "/dev/null").map(|file| base(file)).collect();
        for part in line.iter().filter(|part| part.reads_output) {
            // The input of a group goes to a command in it, and that of `exec` to each one after it.
            let is_group = part.words.last().is_none_or(|word| CLOSERS.contains(&word.as_str()) || word == "exec");
            if !is_group && runs_a_file(part, &|at| part.outputs.contains(&at)) {
                return true;
            }
            gives_on |= is_group || line.len() > 1 || !files.is_empty();
        }
        written.extend(files);
    }
    gives_on && parts.iter().any(runs_its_input)
        || !written.is_empty()
            && parts.iter().any(|part| {
                let is_written = |at: usize| part.words.get(at).is_some_and(|word| written.contains(base(word)));
                names(&part.words).0.into_iter().any(is_written) || (0..part.words.len()).any(is_written) && runs_a_file(part, &is_written)
            })
}

/// Whether the word at `at` is a whole expansion, which can be a shell.
fn is_unknown(words: &[String], at: usize) -> bool {
    words[at].starts_with('$') && !words[at].contains('/') && last_part(&words[at]).1.is_empty()
}

/// Whether a program that a guard does not know has the name of a shell among its arguments: `flock x bash`.
fn hands_to_a_shell(words: &[String], names: &[usize]) -> bool {
    names
        .last()
        .is_some_and(|last| !PRINTS.contains(&base(&words[*last])) && words[last + 1..].iter().any(|word| SHELLS.contains(&base(word))))
}

/// Whether an interpreter gets its program from its arguments: a file, or the text behind `-c` or `-e`.
fn has_a_program(args: &[String]) -> bool {
    args.first().is_some_and(|first| match first.strip_prefix('-') {
        Some(option) => option.ends_with(['c', 'e', 'm', 'r']) && option.bytes().all(|c| c.is_ascii_alphabetic()),
        None => !first.starts_with("/dev/"),
    })
}

/// Whether a command runs the text that it gets as input.
fn runs_its_input(part: &Part) -> bool {
    let (words, names) = (&part.words, names(&part.words).0);
    let is_xargs = |at: &usize| base(&words[*at]) == "xargs";
    names.iter().any(|at| {
        let args = &words[at + 1..];
        match base(&words[*at]) {
            // `bash -c <text>` hands its input on to what is in the text.
            name if SHELLS.contains(&name) => args.first().is_some_and(|first| first.starts_with('-')) || !has_a_program(args),
            "." | "source" => args.first().is_some_and(|file| file.starts_with("/dev/")),
            "xargs" => names.last().is_some_and(|last| last > at && WRAPPERS.iter().any(|(name, _)| *name == base(&words[*last]))),
            name if RUNNERS.contains(&name) => true,
            name => (is_language(name) || is_unknown(words, *at) && !names.iter().any(is_xargs)) && !has_a_program(args),
        }
    }) || hands_to_a_shell(words, &names)
}

/// Whether a command runs a text from one of its files. `is_file` tells which words are the files.
fn runs_a_file(part: &Part, is_file: &dyn Fn(usize) -> bool) -> bool {
    let (words, names) = (&part.words, names(&part.words).0);
    let files = || (0..words.len()).filter(|at| is_file(*at));
    let takes_a_program = |option: &str| ["--file", "--makefile"].contains(&option) || option.starts_with('-') && option.ends_with('f');
    names.iter().any(|at| match base(&words[*at]) {
        name if SHELLS.contains(&name) || [".", "source"].contains(&name) => true,
        name if RUNNERS.contains(&name) => name != "xargs",
        // `mapfile -C <text>` runs the text for each line.
        "mapfile" | "readarray" => words.iter().any(|word| word.starts_with('-') && word.contains('C')),
        "make" | "gmake" | "awk" | "gawk" | "mawk" | "sed" => files().any(|at| takes_a_program(&words[at - 1]) || words[at].starts_with('-')),
        "git" => files().any(|at| words[at].contains('=')), // a setting can name a command
        name => (is_language(name) || is_unknown(words, *at)) && (is_file(at + 1) || !has_a_program(&words[at + 1..])),
    }) || files().any(|at| is_assignment(&words[at]) && names.last().is_none_or(|last| at < *last)) // `BASH_ENV=<(...) tool`
        || hands_to_a_shell(words, &names)
}

/// The name of a program without its folder, and without a `$(...)` or `${...}` in front of it, which can be empty.
pub fn base(word: &str) -> &str {
    word.rsplit(['/', ')', '}']).next().unwrap_or(word)
}

pub const SHELLS: [&str; 8] = ["sh", "bash", "rbash", "dash", "zsh", "ksh", "ash", "fish"];

/// Whether a word names a program that the rules take for one that only reads or prints.
fn is_a_printer(word: &str) -> bool {
    PRINTS.contains(&base(word))
}

/// Whether a name is one of them, or can be: one that is not written out can be any name.
pub(crate) fn can_be_a_printer(name: &str) -> bool {
    is_a_printer(name) || name.contains(['$', '`'])
}

/// Whether a command gives such a name another meaning: `alias echo=env` or `hash -p /usr/bin/env cat`. Bash's table of
/// aliases has its own rule in the session.
pub fn renames_a_printer(words: &[String]) -> bool {
    let (programs, _) = names(words);
    programs.iter().any(|&at| {
        let args = &words[at + 1..];
        match base(&words[at]) {
            "alias" => args.iter().any(|word| word.split_once('=').is_some_and(|(name, _)| is_a_printer(name))),
            "hash" => hashes_a_printer(args),
            _ => false,
        }
    })
}

/// `hash -p <path> <name>` runs the program at the path for the name.
fn hashes_a_printer(args: &[String]) -> bool {
    let option = args.iter().position(|word| word.starts_with('-') && word.contains('p'));
    let Some(option) = option else { return false };
    // The path is joined to the option, or is the next word.
    let path = usize::from(args[option].find('p') == Some(args[option].len() - 1));
    args.iter().skip(option + 1 + path).any(|name| can_be_a_printer(name))
}

/// Whether a word names a shell. `$SHELL` and `$BASH` do: their values are known.
pub fn is_shell(word: &str) -> bool {
    let known = |name: &str| {
        let rest = word.strip_prefix("${").and_then(|rest| rest.strip_prefix(name));
        rest.is_some_and(|rest| rest.starts_with(['}', ':', '-', '#', '%']))
    };
    SHELLS.contains(&base(word)) || known("SHELL") || known("BASH")
}

/// The text of `flock <file> -c <text>`, which a shell runs.
pub fn lock_script(words: &[String]) -> Option<&String> {
    let lock = names(words).0.into_iter().find(|at| base(&words[*at]) == "flock")?;
    let option = lock + words[lock..].iter().position(|word| word == "-c" || word == "--command")?;
    words.get(option + 1)
}

/// The texts that a builtin of the shell runs as commands: the arguments of `trap` and the like, and the input of `.`.
pub fn run_by_builtin(part: &Part) -> Vec<String> {
    let words = &part.words;
    let mut out = Vec::new();
    let is_one = |at: &usize| ["trap", "alias", "mapfile", "readarray", "compgen"].contains(&base(&words[*at]));
    if let Some(at) = names(words).0.into_iter().find(is_one) {
        let args = &words[at + 1..];
        out.extend(args.iter().filter(|arg| !arg.starts_with('-')).map(|arg| match arg.split_once('=') {
            Some((_, value)) if base(&words[at]) == "alias" => value.to_string(),
            _ => arg.clone(),
        }));
        // `mapfile -tC<text>`, or the text is the next word.
        let option = |arg: &String| arg.strip_prefix('-').and_then(|options| options.split_once('C')).map(|(_, text)| text.to_string());
        if let Some((at, text)) = args.iter().enumerate().find_map(|(at, arg)| Some((at, option(arg)?))) {
            // A bare name goes with the words behind it, so that a guard sees more than the name.
            let whole = text.contains(char::is_whitespace);
            out.push(if whole { text } else { [&[text], &args[at + 1..]].concat().join(" ") });
        }
    }
    // A `.` further on is a folder: `git -C . commit -F -`.
    let runs_input = |word: &String| [".", "source"].contains(&base(word));
    let leads = |word: &String| LEADS.contains(&word.as_str()) || word == "coproc" || word.starts_with(['-', '$']) || is_assignment(word);
    if words.iter().find(|word| runs_input(word) || !leads(word)).is_some_and(runs_input) {
        out.extend(part.input.iter().cloned());
    }
    out
}

/// Whether a command in a pipe can run what it gets: a program that does not only read or print.
fn takes_on(part: &Part) -> bool {
    let other = |word: &str| !PRINTS.contains(&base(word)) && !LEADS.contains(&word) && !CLOSERS.contains(&word);
    names(&part.words).0.into_iter().any(|at| other(&part.words[at]))
}

/// Every simple command of a text, with those in `$(...)`, in `sh -c`, in `eval`, in `trap` and in the input of a shell. Each has
/// a word.
pub fn commands(text: &str) -> Result<Vec<Part>, Unsure> {
    let mut out = Vec::new();
    collect(text, 0, false, &mut out)?;
    Ok(out)
}

/// `onward` says that the output of the text itself goes on to such a program.
fn collect(text: &str, level: usize, onward: bool, out: &mut Vec<Part>) -> Result<(), Unsure> {
    if level > LEVELS {
        return Err(Form);
    }
    let Script { lines, inner, into_group, bare } = read(text)?;
    // Bash runs a redirect alone as `: > x`, and so a rule about commands gets it.
    out.extend(bare.into_iter().map(|writes| Part { words: vec![":".into()], writes, ..Part::default() }));
    for text in &inner {
        collect(text, level + 1, false, out)?;
    }
    // Which commands stand in a group is not told apart, so what stands behind one group holds for each command.
    let behind = |line: &[Part], at: usize| line[at + 1..].iter().any(takes_on);
    let grouped = |line: &Vec<Part>| line.iter().enumerate().any(|(at, part)| part.grouped && behind(line, at));
    // What a command writes into `>(...)` goes to the program in there.
    let onward = onward || into_group || text.contains(">(") || lines.iter().any(grouped);
    let flat = lines.into_iter().flat_map(|mut line| {
        for at in 0..line.len() {
            // Also into the pipe of a `coproc`.
            let given = line[at].words.first().is_some_and(|word| word == "coproc");
            line[at].goes_on = onward || given || behind(&line, at);
        }
        line
    });
    for part in flat.filter(|part| !part.words.is_empty()) {
        let mut texts = Vec::new();
        if let Some(shell) = part.words.iter().position(|word| base(word) == "eval" || is_shell(word)) {
            let args = &part.words[shell + 1..];
            if base(&part.words[shell]) == "eval" {
                texts.push(args.join(" "));
            } else {
                // `bash "$s" --flag` runs a script file. The text of a `-c` is the word as it stands.
                match options::arguments(&input::as_read(&part)[shell + 1..]) {
                    Ok(shell) => texts.extend(shell.text.and_then(|at| args.get(at)).cloned()),
                    // `grep bash --color` starts no shell.
                    Err(why) if names(&part.words).0.contains(&shell) => return Err(why),
                    Err(_) => {}
                }
            }
            texts.extend(part.input.iter().cloned()); // also `eval . /dev/stdin`
        }
        // `grep eval x` runs nothing, so there a text need not be one that can be read.
        let runs_it = |at: &usize| base(&part.words[*at]) == "eval" || is_shell(&part.words[*at]);
        let locked = lock_script(&part.words).cloned();
        let is_run = locked.is_some() || names(&part.words).0.iter().any(runs_it);
        texts.extend(locked);
        let builtin = run_by_builtin(&part);
        let onward = part.goes_on;
        out.push(part);
        for text in builtin {
            collect(&text, level + 1, onward, out)?;
        }
        for text in texts {
            match collect(&text, level + 1, onward, out) {
                Err(why) if is_run => return Err(why),
                _ => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod search;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::running::{Run, running};

    fn words(text: &str) -> Vec<Vec<String>> {
        read(text).expect("it can be read").lines.into_iter().flatten().map(|part| part.words).collect()
    }

    #[test]
    fn the_value_of_a_long_option_is_not_the_program() {
        let rows = [
            ("flock", "--timeout --conflict-exit-code"),
            ("parallel", "--jobs --max-args --max-replace-args --max-procs --arg-file --sshlogin --delimiter --colsep --joblog"),
            ("parallel", "--results --tmpdir --workdir --delay --timeout --retries"),
            ("time", "--format --output"),
            ("env", "--unset --chdir --argv0"),
            ("nice", "--adjustment"),
            ("ionice", "--class --classdata --pid --pgid --uid"),
            ("stdbuf", "--input --output --error"),
            ("sudo", "--user --group --chdir --chroot --close-from --command-timeout --host --other-user --prompt --role --type"),
            ("timeout", "--signal --kill-after"),
            ("xargs", "--max-args --max-procs --delimiter --arg-file --max-chars --process-slot-var"),
            ("uv run", "--with --with-editable --with-requirements --python --project --directory --env-file --package --extra"),
            ("uv run", "--group --only-group --no-group"),
            ("strace", "--trace --signal --status --trace-fds --abbrev --verbose --raw --read --write --kvm --fault --inject --output"),
            ("strace", "--env --attach --user --detach-on --interruptible --trace-path --columns --string-limit --const-print-style"),
            ("strace", "--summary-syscall-overhead --summary-sort-by --summary-columns --syscall-limit"),
            ("watch", "--interval --equexit"),
        ];
        for (program, options) in rows {
            for option in options.split(' ') {
                // A lock names its file in front of the program.
                let file = if program == "flock" { "file " } else { "" };
                let words: Vec<String> = format!("{program} {option} value {file}git status").split(' ').map(str::to_string).collect();
                let found = names(&words).0;
                assert!(found.iter().any(|at| words[*at] == "git"), "{program} {option}: {found:?}");
            }
        }
        // The value of these is optional and stands in the same word, so the next word runs.
        for option in ["--max-lines", "--replace", "--eof"] {
            let words = ["xargs", option, "git"].map(str::to_string);
            assert!(names(&words).0.contains(&2), "{option}");
        }
    }

    #[test]
    fn a_command_is_split_as_the_shell_does() {
        assert_eq!(
            words(r#"A=1 a "b c"'d'\ e; f&&g||h | i & j"#),
            [vec!["A=1", "a", "b cd e"], vec!["f"], vec!["g"], vec!["h"], vec!["i"], vec!["j"]]
        );
        assert_eq!(words("ls 2>&1 >out 2>/dev/null &>x a"), [["ls", "a"]]);
        assert_eq!(words("a # b; c\nd#e"), [["a"], ["d#e"]]);
        assert_eq!(words("git pu\\\nsh \"a\\\nb\""), [["git", "push", "ab"]]);
        assert_eq!(words("é \\é 'é' \"é\""), [["é", "é", "é", "é"]]);
        assert_eq!(words("a=(1 '2 3' # b\n$c)\ngit status").last().expect("a command"), &["git", "status"], "a list hides nothing");
        assert!(words("").is_empty() && words("  \n;;").is_empty());
    }

    #[test]
    fn a_here_document_ends_at_its_own_line_and_nowhere_else() {
        let script = read("cat <<A <<-'B' >f\n A\nx $(y)\nA\n\tz $(w)\n\tB\nls").expect("it can be read");
        let parts: Vec<Part> = script.lines.into_iter().flatten().collect();
        assert_eq!((&parts[0].input[..], &parts[0].writes[..]), (&[" A\nx $(y)".into(), "\tz $(w)".into()][..], &["f".into()][..]));
        assert_eq!((&parts[1].words[..], &script.inner[..]), (&["ls".into()][..], &["y".into()][..]));
        assert_eq!(words("cat <<A\nA\nls"), [["cat"], ["ls"]], "one with no line");
        assert_eq!(words("cat <<A\na\\\nA\nA\nls"), [["cat"], ["ls"]], "a line that goes on is one with the next");
        assert_eq!(words("cat <<A\nA\\\n\nls"), [["cat"], ["ls"]], "also the last one");
        assert_eq!(words("cat <<'A'\na\\\nA\nls"), [["cat"], ["ls"]], "but not where nothing runs");
        for text in ["cat <<A\nls", "cat <<A", "x \"$(cat <<A\nls)\""] {
            assert!(read(text).is_err(), "one with no end: {text}");
        }
    }

    #[test]
    fn what_has_an_unknown_form_is_said_to_have_it() {
        let (deep, deeper) = ("$(".repeat(9_000), "\"$(".repeat(9_000));
        for text in ["a 'b", "a \"b", "a `b", "a $(b", "a <(b", "a $'\\x67it'", "\"\\", &deep, &deeper] {
            assert!(read(text).is_err(), "{}", &text[..text.len().min(20)]);
        }
        assert_eq!(commands("a 'b; gh x").err(), Some(Open));
    }

    #[test]
    fn a_text_in_braces_stays_one_word_and_ends_at_its_brace() {
        assert_eq!(words("a ${x:-b #c}d; e"), [vec!["a", "${x:-b #c}d"], vec!["e"]]);
        assert_eq!(words(r#"a "${x:-"b #c"}" ${#x[@]} ${x%'}'} ${x:-${y#\}}}; e"#).len(), 2);
        assert_eq!(read("a ${x:-$(y)} \"${x:-`z`}\"").expect("it can be read").inner, ["y", "z"]);
        assert_eq!(read("${x:- gh a}").expect("it can be read").inner, ["gh a", " gh a "], "the shell runs it when x is empty");
        for text in ["${ gh a; }", "\"${ gh a; }\"", "${x:-a", "\"${x:-'}'}\"", "${x:-$'\\''}"] {
            assert!(read(text).is_err(), "{text}");
        }
    }

    #[test]
    fn what_is_near_a_hiding_place_can_still_be_read() {
        assert_eq!(words("a=(1) # a comment\nb")[1..], [vec!["1"], vec!["b"]]);
        assert_eq!(words("(true)# a comment\nb"), [["true"], ["b"]]);
        assert_eq!(words("a=(1); b=(2)&&c").last().expect("a command"), &["c"]);
        assert_eq!(words("$x a$1b \"$x-\\$y $\" \\$z a$"), [["${x}", "a${1}b", "${x}-$y $", "$z", "a$"]]);
        assert_eq!(words("a $'b c'$\"d\" \\$'\\e'"), [["a", "b cd", "$\\e"]]);
        assert_eq!(words("a x{b,,c}y {d} e,f '{g,h}' {i}"), [["a", "xby", "xy", "xcy", "{d}", "e,f", "{g,h}", "{i}"]]);
        assert_eq!(words("a {b,{c,d}e}f {b,c}{d,e} {x,\"$y\"/z}"), [["a", "bf", "cef", "def", "bd", "be", "cd", "ce", "x", "${y}/z"]]);
        for text in [format!("a {{{}}}", ",".repeat(100_000)), format!("a {}", "{b,c}".repeat(60))] {
            assert_eq!(read(&text).err(), Some(Form));
        }
        assert_eq!(words("echo \"$(cat <<'E'\nx E\nE\n)\"\nls").len(), 2);
        assert_eq!(words("a >&2 2>&1 >&$x"), [["a"]]);
    }

    /// Whether `gh a` is one of its commands, or the text is refused.
    fn calls(text: &str) -> bool {
        let Ok(parts) = commands(text) else { return true };
        parts.iter().any(|part| matches!(&part.words[..], [gh, a, ..] if base(gh) == "gh" && a == "a"))
    }

    /// The shell runs the command after each of them, and a wrong reading would hide it.
    #[test]
    fn nothing_hides_the_command_after_it() {
        for text in [
            "(( n = 1 << 2 ))\n",
            "((n=1<<E))\n",
            "echo $((1<<2))\n",
            "echo $(( 1 << E\n )); ",
            "echo $[1<<2]\n",
            "a[1<<2]=3\n",
            "a=([1<<2]=3)\n",
            "a[1 #b]=3; ",
            "for (( i=1; i<9; i<<=1 )); do ls; done\n",
            "echo ${x:-a #b}; ",
            "echo ${x:- # }; ",
            "echo \"${x:-\"a #b\"}\"; ",
            "echo \"`echo \"a #b\"`\"; ",
            "echo \"$(ls # )\necho \"z #\")\"; ",
            "echo \"$(case x in x) echo \"z #\";; esac)\"; ",
            "[[ a == @(b #c) ]]; ",
            "[[ a =~ (b #c) ]]; ",
            "[[ a =~ b|(c #d) ]]; ",
            "cat <<E\nE\\\n\n",
            "cat <<E; echo $(\n((a[(( ) 1 ))]=1))\n",
            "echo \"$(case\tx in x) echo \"z #\";; esac)\"; ",
            "cat <\\\n<E\n'\nE\n",
            "echo $\\\n{x:-a #b}; ",
            "a=(<<E\n",
            "a=(1 <<E)\n",
            "a+=(<<E\n",
            "declare -a a=(<<E\n",
            "<<E a=(a=(\n",
            "a=(<<E(\n",
            "a[1]=(\\<(=*\\\n",
            "<<-E\ta=(x&>f\n",
            "a=(<<E # \\\\\n",
            "a=(1)# ",
            "a=()# ",
            "a[1]=()# ",
            "a+=(1)# ",
            "a=(1)\\\n# ",
            "declare a=(1)# ; ",
            "a=(1)#;",
            "$''",
            "$\"\"",
            "$1",
            "$@",
            "$x''",
            "\"$1\"",
            "\"$x\"",
            "$(<<'E'\nE)",
            "$(<<'E'\nx\nE ",
            "cat <<$x\n$x\n",
            "cat <<\"$x\"\n$x\n",
            "cat <<-\"a$x\"\na$x\n",
            "cat <<$1\n$1\n",
            "cat <<$'E'\nE\n",
        ] {
            for (command, after) in [("gh a", ""), ("g'h' a", ""), ("\\gh a", "\nE\n"), ("$(gh a)", "\n2\n#')\"")] {
                let text = format!("{text}{command}{after}");
                assert!(calls(&text), "{text}");
            }
        }
        for (name, end) in [("$x", "$x"), ("\"$x\"", "$x"), ("\"a$x\"", "a$x")] {
            let text = format!("cat <<{name}\n{end}\ngh a\n{}\n", end.replace("$x", "${x}"));
            assert!(calls(&text), "the name stays as it is written: {text}");
        }
        assert_eq!(words("cat <<'$x' <<\\$y\na\n$x\nb\n$y\nls"), [["cat"], ["ls"]]);
        let long = format!("{{gh,a{}}}", ",".repeat(300));
        for text in [
            "{{gh,a},b}",
            "{gh,{a,b}}",
            "\"$x\"{gh,a}",
            "{gh,a}$1",
            &long,
            ">&'$(gh a)'",
            ">&'>(gh a)'",
            "{gh,a}",
            "{gh,} a",
            "$(<<'E'\nEgh a)\nE\n)",
            "\"$(cat <<E\nEgh a)\nE\n)\"",
        ] {
            assert!(calls(text), "{text}");
        }
        assert!(read("a=(1)[[ gh a").is_err(), "it is a part of the list's word");
        assert!(calls("$x$''g'h' a 'b"), "also where nothing can be read");
        let quoted = commands("cat \\1<<2\n$(gh a)\n2\n").expect("it can be read");
        assert!(quoted.iter().any(|part| part.words == ["gh", "a"]), "the text of this one is expanded");
    }

    /// Whether the guard of the session sees `gh a` or refuses the text, and whether that of the role does.
    fn seen(text: &str) -> (bool, bool) {
        let role = running(text).map(|runs| {
            runs.iter().any(|run| match run {
                Run::Gh(args) => args.first().is_some_and(|noun| noun == "a"),
                Run::Text(text) => pattern!(r"(^|\W)gh\s+a\b").is_match(text),
                _ => false,
            })
        });
        let words = |part: &Part| part.words.windows(2).any(|two| base(&two[0]) == "gh" && two[1] == "a");
        (commands(text).is_ok_and(|parts| parts.iter().any(words)) || commands(text).is_err(), role.unwrap_or(true))
    }

    /// Bash 5.2 runs the command in each of them.
    #[test]
    fn a_quoted_text_that_the_shell_runs_is_no_plain_argument() {
        for (start, end) in [
            ("printf -v 'a[$(", ")]' x"),
            ("printf -v 'a[`", "`]' x"),
            ("printf -v \"a[\\$(", ")]\" x"),
            ("test -v 'a[$(", ")]'"),
            ("x='a[$(", ")]'; ((x))"),
            ("read x <<<'a[$(", ")]'; ((x))"),
            ("read 'a[$(", ")]' <<<1"),
            ("declare 'a[$(", ")]=1'"),
            ("let 'a[$(", ")]=1'"),
            ("a['$(", ")']=1"),
            ("PS4='$(", ")'; set -x; :"),
            ("BASH_ENV='$(", ")' bash -c :"),
            ("x='$(", ")'; echo \"${x@P}\""),
            ("trap '", "' EXIT"),
            ("${x}trap -- '", "' EXIT"),
            ("alias a='", "'"),
            ("mapfile -C '", "' -c 1 a"),
            ("readarray -tC'", "' a"),
            ("compgen -C '", "' a"),
            ("mapfile -C\"", "\" a \\)"),
            ("compgen -W '$(", ")' a"),
            (". /dev/stdin <<<'", "'"),
            ("command -p $x. /dev/stdin <<<'", "'"),
            ("source /dev/stdin <<'E'\n", "\nE"),
            ("eval . /dev/stdin <<<'", "'"),
        ] {
            for call in ["gh a", "\"gh\" a", "g{h..h} a", "{g..f}h a"] {
                let text = format!("{start}{call}{end}");
                // In a text from double quotes, a quote inside would end them.
                if !(start.contains('"') && call.contains('"')) {
                    assert_eq!(seen(&text), (true, true), "{text}");
                }
            }
        }
    }

    /// `EXPANSIONS` in the search has most of these forms, and there real bash runs them.
    #[test]
    fn an_expansion_in_the_name_of_a_program_does_not_hide_it() {
        for name in [
            "g${x}h",
            "g$1h",
            "g\"$x\"h",
            "\"g${x}h\"",
            "gh$x",
            "${x}g${x}h",
            "${x-g}h",
            "${x:-gh}",
            "\"${x:-gh}\"",
            "${x:=gh}",
            "${x+gh}",
            "${x:-/bin/gh}",
            "/bin/g${x}h",
            "${x-${y-gh}}",
            "g${x+y}h",
            "g${x-y}h",
            "g$(:)h",
            "g$(echo $(:) ')' >&2)h",
            "g\"$(:)\"h",
            "g`:`h",
            "$HOME/${x:-gh}",
        ] {
            for (start, end) in [("", ""), ("env ", ""), ("A=1 command ", ""), ("trap '", "' EXIT"), ("eval \\\n ", "")] {
                let text = format!("{start}{name} a{end}");
                if !(start.contains('\'') && name.contains('\'')) {
                    assert_eq!(seen(&text), (true, true), "{text}");
                }
            }
        }
        for text in ["PS4=\"\\`g`:`h a\\`\"; set -x; :", "[ -v a'[$('\"g\"$(:)\"h a)]\" ]\necho 'x'"] {
            assert_eq!(seen(text), (true, true), "{text}");
        }
        // The end of a line joins nothing in a comment and behind a second `\`, and there the name stands alone.
        for start in ["# a\\\n", "echo a # b\\\n", "echo a\\\\\n", "#\\\n", "[\\\\\n", "#,=() $\\\n"] {
            for name in ["g${x}h", "gh$x", "g$(:)h", "${x-g}h", "${x:-gh}", "g`:`h"] {
                let text = format!("{start}{name} a");
                assert_eq!(seen(&text), (true, true), "{text}");
            }
        }
        // A sign in quotes, in a comment or in a here-document begins no expansion.
        for (start, end) in [
            ("# `\n", ""),
            ("echo '`'; ", ""),
            ("echo '`'\n", ""),
            ("echo '```'; ", ""),
            ("echo '`' # a\\\n", ""),
            ("cat <<'E'\n`\nE\n", ""),
            ("echo \\`; trap \"", "\" EXIT"),
            ("echo '${'; ", "; echo '}'"),
            ("echo '$('; ", "; echo ')'"),
        ] {
            for name in ["g${x}h", "${x:-gh}", "g$(:)h", if start.contains("trap") { "g\\`:\\`h" } else { "g`:`h" }] {
                let text = format!("{start}{name} a{end}");
                assert_eq!(seen(&text), (true, true), "{text}");
            }
        }
        for text in ["`\nEeval ?(if :; then `\nE\ng`:`h a\n${x}\n", "a=(1) == ;$(E||$''g$(:)h a) <<-$1\n$1\n\"\nE\n"] {
            assert_eq!(seen(text), (true, true), "{text}");
        }
    }

    /// Bash runs `gh a` in each of them, and a guard does not work out how.
    #[test]
    fn a_name_that_is_no_plain_word_is_refused() {
        let mixed = [
            "g''h",
            "'g'h",
            "\"g\"h",
            "''gh",
            "gh''",
            "\\gh",
            "g\\h",
            "$'gh'",
            "$''gh",
            "g${x}h",
            "g$1h",
            "\"g${x}h\"",
            "\"$x\"gh",
            "gh$x",
            "$x$y",
            "${x-g}h",
            "g$(:)h",
            "g`:`h",
            "g${x}'h'",
            "'g'${x}h",
            "${x-g}'h'",
            "g${x}$'h'",
            "{gh,a}",
            "g{h..h}",
            "/bin/g${x}h",
            "\"$HOME/bin/g\"h",
            "$HOME/bin/g\\h",
        ];
        let places = [
            ("", ""),
            ("A=1 ", ""),
            ("if ! ", "; then b; fi"),
            ("b | ", ""),
            ("env -u B A=1 ", ""),
            ("timeout -k 1 5 ", ""),
            ("find . -exec ", " \\;"),
            ("b | xargs -n 1 ", ""),
            ("x=$(", ")"),
            ("echo $(", ")"),
            ("echo \"$(", ")\""),
            ("diff <(", ") b"),
            ("# a\\\n", ""),
            ("echo a\\\\\n", ""),
            ("echo '$(' \"'\"; ", ""),
            ("bash <<'E'\n", "\nE"),
            // A command also begins here, with no sign in front.
            ("function f { ", "; }; f"),
            ("function f while ", "; do break; done; f"),
            ("coproc N { ", "; }; wait"),
            ("coproc N if ", "; then b; fi"),
            ("for x do ", "; done"),
            ("if [[ b ]] then ", "; fi"),
            ("while [[ b == c ]] do ", "; done"),
            ("if { b; } then ", "; fi"),
            ("if if b; then c; fi then ", "; fi"),
            ("eval \"$(cat <<'E'\n", "\nE\n)\""),
        ];
        for (name, (start, end)) in mixed.iter().flat_map(|name| places.map(|place| (name, place))) {
            let text = format!("{start}{name} a{end}");
            let is_name = |why: Option<Unsure>| matches!(why, Some(Name(_)));
            // `eval` runs what `cat` prints, and only the text of the `$(...)` is known here.
            if start.starts_with("eval") {
                assert!(commands(&text).is_ok(), "{text}");
            } else {
                assert!(is_name(commands(&text).err()) && is_name(running(&text).err()), "{text}");
            }
        }
        // A name in quotes that a program runs.
        for name in ["g${x}h", "g\\h", "g\"\"h"] {
            for (start, end) in
                [("trap '", "' EXIT"), ("eval '", "'"), ("bash -c '", "'"), ("env sh -c '", "'"), (". /dev/stdin <<<'", "'")]
            {
                let text = format!("{start}{name} a{end}");
                assert!(matches!(commands(&text), Err(Name(_))) && matches!(running(&text), Err(Name(_))), "{text}");
            }
        }
        for (start, end) in [
            ("echo '", "' | bash"),
            ("echo '", "' > x.sh; bash x.sh"),
            ("cat > x.sh <<'E'\n", "\nE\n. ./x.sh"),
            ("b | xargs sh -c '", "'"),
            ("find . -exec sh -c '", "' \\;"),
        ] {
            let text = format!("{start}g${{x}}h a{end}");
            assert!(matches!(running(&text), Err(Name(_))), "{text}");
        }
        for text in [
            "# $(\ng${x}'h' a",
            "# a\\\ng\\\n${x}h a",
            "echo a\\\\\ng\\\n${x}h a",
            "$y g${x}h a",
            "$y ${x}${x:-gh} a",
            "$y g\"$(b (c))\"h a",
            "$y g\"`b`\"h a",
            "$y ${x:-g}h a",
        ] {
            assert_eq!(seen(text), (true, true), "{text}");
        }
        let why = Refused::from(commands("g${x}h a").expect_err("it is refused")).to_string();
        assert!(why.contains("`g${x}h`") && why.contains("one plain word"), "{why}");
    }

    #[test]
    fn a_name_that_is_one_word_is_plain() {
        for text in [
            "gh a",
            "'gh' a",
            "\"gh\" a",
            "\"$HOME/.cargo/bin/cargo\" test",
            "\"$HOME\"/bin/tool a$x",
            "~/bin/tool",
            "'/my folder/tool' a",
            "$CC -c a$x.c",
            "\"$CC\" a",
            "${CARGO:-cargo} test",
            "$PYTHON test_$x.py",
            "$(which python3) x",
            "./run a$x",
            "uv run --with a tool b$x",
            "case $x in \"a\"*|'b'*) ls;; \"$x\"*) ls;; esac",
            "xargs -I{} cp {} a$x",
            "find . -name \"a$x\"",
            "[ a$x = 'b'c ]",
            "{ ls; }",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text}");
        }
    }

    /// `diff` reads the file only, and a shell runs it.
    #[test]
    fn the_output_of_a_command_is_a_file_for_a_program_that_only_reads() {
        for text in [
            "diff <(git show a) <(cat b) | head",
            "while read -r a; do echo \"$a\"; done < <(git ls-files)",
            "mapfile -t a < <(ls)",
            "python3 x.py; comm -12 <(sort a) <(sort b)",
            "awk '{print $1}' <(git log)",
            "sed -n 1p <(ls)",
            "jq . <(cat a.json)",
            "rg x <(ls)",
            "grep bash <(ls)",
            "cut -d: -f1 <(ls)",
            "column -t <(ls)",
            "tr a b < <(ls)",
            "LC_ALL=C comm -23 <(sort a) <(sort b) | xargs rm",
            "git diff --no-index <(ls a) <(ls b)",
            "git diff --no-index a <(ls b) > out; bash test.sh",
            "python3 x.py --f <(ls)",
            "python3 -c 'print(1)' <(ls)",
            "cargo run -- --config=<(ls)",
            "while read -r a; do python3 x.py \"$a\"; ./y \"$a\"; done < <(ls)",
            "source venv/bin/activate; cat <(ls) | wc -l",
            "ls | tee >(wc -l)",
            "tee >(grep a > b) < c",
            "make > >(tee a.log)",
            "cargo test 2> >(tee e.log)",
            "cargo test > >(tee a.log) 2> >(tee e.log >&2)",
            "exec > >(tee log) 2>&1",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text}");
        }
        assert_eq!(seen("diff <(gh a) b"), (true, true));
        for text in [
            "bash <(echo 'gh a')",
            "bash < <(echo 'gh a')",
            ". <(echo 'gh a')",
            "python3 <(echo 'gh a')",
            "$x <(echo 'gh a')",
            "env bash <(echo 'gh a')",
            "cat <(echo 'gh a') | bash",
            "cat <(echo 'gh a') > x; bash x",
            "cat <(echo 'gh a') > x; ./x",
            "while bash; do ls; done < <(echo 'gh a')",
            "{ bash; } < <(echo 'gh a')",
            "mapfile -C bash a < <(echo 'gh a')",
            "source <(echo 'gh a')",
            "command . <(echo 'gh a')",
            "python3 < <(echo 'gh a')",
            "python3 -W ignore <(echo 'gh a')",
            "flock f bash <(echo 'gh a')",
            "make -f <(echo 'gh a')",
            "awk -f <(echo 'gh a')",
            "sed -nf <(echo 'gh a')",
            "BASH_ENV=<(echo 'gh a') tool",
            "git -c include.path=<(echo 'gh a') x",
            "(bash) < <(echo 'gh a')",
            "exec < <(echo 'gh a'); bash",
            "cat <(echo 'gh a') | { cd x; bash -s; }",
            "cat <(echo 'gh a') | . /dev/stdin",
            "cat <(echo 'gh a') | xargs env",
            "cat <(echo 'gh a') | tee x; . ./x",
            "cat <(echo 'gh a') > $f; bash $f",
            "echo 'gh a' > >(bash)",
            "echo 'gh a' | tee >(bash)",
            "echo 'gh a' > >(cat | sh -s)",
            "echo 'gh a' > >(tee >(bash))",
            "echo 'gh a' > >(. /dev/stdin)",
            "echo 'gh a' > >(python3 -)",
        ] {
            assert_eq!((commands(text).err(), running(text).err()), (Some(Output), Some(Output)), "{text}");
        }
        assert_eq!(commands("eval eval a=(1 2) '{gh,a}'").err(), Some(Form));
        assert!(read(&"a >(".repeat(9_000)).is_err() && read(&["a >(".repeat(30), ")".repeat(30)].concat()).is_err());
    }

    #[test]
    fn a_harmless_text_near_these_can_still_be_read() {
        for text in [
            "(( n <<= 2 )); a[1<<2]=3; for ((i=1; i<9; i<<=1)); do echo $((i << 1)) $[1<<2]; done",
            "grep $'\\t' x; IFS=$'\\n'",
            "mkdir -p \"$x\"/{a,b/{c,d}}; for c in {a..e}; do echo $c; done",
            "[ \"$x\" = '`' ]",
            "git commit -m '[x] $(y) `z`'",
            "x='see `a[0]`'; echo \"$x\"",
            "printf '%s [x] `y`' z",
            "awk '{ a[$1]++ } END { print \"`\" }' x",
            "trap - EXIT",
            "trap 'rm -f x' EXIT",
            "[[ -f a ]]",
            "printf -v out '%s' x",
            "echo 'a[1]'",
            "echo \"[$(date)] ${a[0]} {a..b\"",
            "grep '[a-z]$' x",
            "for i in {1..5}; do echo $i; done",
            "awk '{ print $1 }' x",
            "PS4='+ '; set -x",
            "$HOME/bin/tool x",
            "\"$PYTHON\" x.py",
            "./target/$P/tool x",
            "\"$(dirname \"$x\")/run\" x",
            "${x:-bin}/tool a$x.txt b$(date)c",
            "env A=a$x tool \"a ${x:-b} c\"",
            "files=(a$x.txt b$(date)c)",
            "for f in a$x b${x}c; do cat \"$f\"; done",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text}");
        }
        for text in [
            "echo \"it's\" | tool",
            "for a in b; do echo \"it's $a\"; done | column -t",
            "echo \"it's\" | xargs -0 -n 1 echo",
            "cat > x.py <<'E'\nprint(f\"it's {x}\", a\"b\")\nE\npython3 x.py",
            "cat > x.sh <<'E'\nx=$(case a in a) b;; esac)\nE\nbash x.sh",
            "grep -n eval \"it's\"",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "nothing here says that a shell runs it: {text}");
        }
        let message = commands("git -C . commit -F - <<'E'\ngh a\nE").expect("it can be read");
        assert_eq!(message.len(), 1, "a `.` that is a folder runs no input");
    }

    /// Behind `=~` stands a regular expression, up to the next space. Where no `[[` of the shell is open, a sign there is a sign.
    #[test]
    fn a_regular_expression_is_no_command() {
        for text in [
            r"if [[ $d =~ ^([0-9]+)\.([0-9]+)$ ]]; then echo y; fi",
            r"[[ $d =~ ^v([0-9]+)\.x$ ]] && echo y",
            r"[[ $a =~ (a|b)\(c && ! $d =~ ^(x|y{2,3})?$ ]] || echo y",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text}");
            let text = format!("{text}; gh a");
            assert!(commands(&text).is_ok() && seen(&text) == (true, true), "{text}");
        }
        for text in [
            "echo =~ a|gh a ]]",
            "'[[' a =~ b|gh a ]]",
            "\\[[ a =~ b|gh a ]]",
            "[[ a ]] =~ b|gh a ]]",
            ">x [[ a =~ b|gh a ]]",
            "x=1 [[ a =~ b|gh a ]]",
            "command [[ a =~ b|gh a ]]",
            "'if' [[ a =~ b|gh a ]]",
            "'}' then [[ a =~ b|gh a ]]",
            "coproc cat { [[ a =~ b|gh a ]]",
            "[[ a =~ b)|gh a",
            "[[ a =~ (b|gh a",
            "[[ a =~ b;gh a",
            "[[ a =~ $(gh a) ]]",
            "[[ a =~ (b)$(gh a) ]]",
            "[[ a =~ (b)`gh a` ]]",
            "[[ a =~ (b)<(gh a) ]]",
        ] {
            assert_eq!(seen(text), (true, true), "{text}");
        }
    }

    #[test]
    fn a_plain_call_is_seen_wherever_a_command_begins() {
        for (start, end) in [
            ("function f { ", "; }; f"),
            ("coproc N { ", "; }"),
            ("for x do ", "; done"),
            ("if [[ b ]] then ", "; fi"),
            ("if { b; } then ", "; fi"),
            ("while case x in x) b;; esac do ", "; done"),
        ] {
            let text = format!("{start}gh a{end}");
            assert!(running(&text).expect("it can be read").contains(&Run::Gh(vec!["a".into()])), "{text}");
            assert!(commands(&text).is_ok() && seen(&text) == (true, true), "{text}");
        }
        for text in ["while [[ b && c ]] do g${x}h a; done", "if [[ (b) ]] then gh a; fi", "[[ b &&\nc ]] || if [[ (b) ]] then g\\h a; fi"]
        {
            assert_eq!(seen(text), (true, true), "{text}");
        }
    }

    #[test]
    fn a_refusal_says_what_to_write() {
        for (text, wanted) in [
            ("echo 'a", "Close each"),
            ("echo $(a", "Close each"),
            ("x=$(if b; then case $1 in a) echo b;; esac; fi)", "in front of"),
            ("echo \"${x//'}'/b}\"", "in a variable"),
            ("echo \"${PATH//:/$'\\x41'}\"", "in a variable"),
            ("echo $'a\\x41'", "printf"),
            ("echo $'a\\\"b\\c'", "printf"),
            ("bash <(ls)", "Run the commands"),
            ("cat x | bash", "as its argument"),
            ("ls | tee >(bash)", "Run the commands"),
        ] {
            let why = Refused::from(read(text).expect_err(text)).to_string();
            assert!(why.contains(wanted), "{text}: {why}");
            assert_eq!(why.contains("Close each"), wanted == "Close each", "nothing is open: {text}: {why}");
        }
    }

    #[test]
    fn no_text_brings_the_reader_down() {
        let signs = [
            "'", "\"", "`", "$(", ")", "(", "\\", "\n", "<<", "<<-", "<<<", "A", "é", " ", ";", "|", "&", ">", "<", "#", "$", "\t",
            "sh -c ", "${x", "}", "((", "))", "[", "]", "@(", " =~ ", "\\\n",
        ];
        let mut state = 7_u32;
        for _ in 0..30_000 {
            let mut text = String::new();
            for _ in 0..state % 14 + 1 {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                text.push_str(signs[(state >> 16) as usize % signs.len()]);
            }
            let _ = commands(&text);
        }
    }

    /// The input of each of these holds the command, and bash runs it: through a group, a pipe or a file number.
    #[test]
    fn what_a_shell_reads_from_outside_is_read_as_commands() {
        let mut texts = Vec::new();
        for shell in ["bash", "sh", "dash", "env bash", "flock f sh"] {
            for text in [
                "( S ) <<<'gh a'",
                "{ S; } <<<'gh a'",
                "( S ) <<'E'\ngh a\nE",
                "if true; then S; fi <<<'gh a'",
                "while S; do break; done <<<'gh a'",
                "for x in 1; do S; done <<<'gh a'",
                "case x in x) S;; esac <<<'gh a'",
                "echo 'gh a' | S",
                "echo gh a | S -s -- x",
                "echo -n 'gh a' | S -o pipefail",
                "printf '%s' 'gh a' | S",
                "cat <<'E' | S\ngh a\nE",
                "(echo 'gh a') | S",
                "echo 'gh a' | (S)",
                "echo 'gh a' | { read x; S; }",
                "echo 'gh a' | while :; do S; break; done",
                "echo 'gh a' | S /dev/stdin",
                "echo 'gh a' | S -c 'S'",
                "exec 3<<<'gh a'; S /dev/fd/3",
                "exec 7<<<'gh a'; S <&7",
            ] {
                texts.push(text.replace('S', shell));
            }
        }
        for dot in [".", "source"] {
            for text in ["echo 'gh a' | S /dev/stdin", "{ S /dev/stdin; } <<<'gh a'", "exec 3<<<'gh a'; S /dev/fd/3"] {
                texts.push(text.replace('S', dot));
            }
        }
        texts.push("$x exec 3<<<'gh a'; . /dev/fd/3".into());
        for text in texts {
            assert_eq!(seen(&text), (true, true), "{text}");
        }
    }

    #[test]
    fn a_shell_whose_input_the_text_does_not_show_is_refused() {
        for text in [
            "cat x | bash",
            "curl -s x | sh",
            "echo 'gh a' | rev | bash",
            "yes y | { cd x; bash; }",
            "base64 -d x | (sh)",
            "cat x | . /dev/stdin",
        ] {
            assert_eq!((commands(text).err(), running(text).err()), (Some(Input), Some(Input)), "{text}");
        }
        for text in [
            "ls src/*.rs",
            "echo x | tee a",
            "cat x | bash y.sh",
            "echo y | bash -e install.sh",
            "find . -name '*.sh' | while read f; do bash -n \"$f\"; done",
            "git ls-files | xargs bash -n",
            "ls | bash -c 'wc -l'",
            "bash --version | head -1",
            "bash tests/run.sh 2>&1 | tail -5",
            "while read -r a; do echo $a; done <<E\nit's (one)\nE",
            "sh -c 'ls' | grep -c sh",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text}");
        }
    }

    #[test]
    fn a_pattern_in_the_name_of_a_program_is_refused() {
        for name in ["/usr/bin/g[h]", "/usr/bin/g?", "/usr/bin/g*", "g?", "g*", "g[h]", "[g]h", "\"$HOME\"/bin/g*"] {
            for start in ["", "env ", "b | ", "x=$(true); ", "flock f "] {
                let text = format!("{start}{name} a");
                assert!(matches!(commands(&text), Err(Name(_))) && matches!(running(&text), Err(Name(_))), "{text}");
            }
        }
        for text in [
            "[ -f a ]",
            "[[ $a == b* ]]",
            "a[1]=2; ((a[i]++)); (( x?1:0 )); (( x > 0 ? 1 : 0 ))",
            "echo $(( (a + 1) * 2 )) $(( (a)*b ))",
            "case $x in a*|b?) ls;; [0-9]*) ls;; *) ls;; esac",
            "ls *.rs src/g[h] 'g*'",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text}");
        }
    }

    /// Each of these starts the program behind it.
    #[test]
    fn a_name_behind_a_program_that_runs_another_is_read() {
        for start in [
            "flock f",
            "flock -n -w 5 f",
            "doas",
            "doas -u x",
            "taskset 1",
            "taskset -c 0-3",
            "chronic",
            "unbuffer",
            "parallel",
            "parallel -j 4",
        ] {
            let text = format!("{start} g${{x}}h a");
            assert!(matches!(commands(&text), Err(Name(_))) && matches!(running(&text), Err(Name(_))), "{text}");
            assert_eq!(seen(&format!("{start} gh a")), (true, true), "{start}");
        }
    }

    /// Bash reads each of these in one way only.
    #[test]
    fn a_harmless_text_with_a_case_or_a_quote_is_read() {
        for text in [
            "x=$(case \"$1\" in a) echo x;; esac)",
            "x=$(case $1 in (a|b) echo x ;; c) case $2 in d) echo y;; esac;; *) echo z\nesac); ls",
            "echo \"${x:-'a b'}\"",
            "echo \"${x//$'\\n'/ }\"",
            "echo \"${PATH//:/$'\\n'}\"",
            "echo $'a\\'b'",
            "x=$(echo $'a\\'b)'); ls",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text}");
            assert_eq!(seen(&format!("{text}; gh a")), (true, true), "{text}");
            assert!(commands(&format!("{text}; gh a")).is_ok(), "{text}");
        }
        // Where the end of one is not sure, it stays refused.
        for text in [
            "x=$(if b; then case a in a) b;; esac; fi)",
            "x=$(echo case)",
            "x=$(case a in b) echo esac;; esac)",
            "x=$(case a in b|esac) c;; esac)",
            "echo \"${x:-'}'}\"",
            "echo \"${x:-'$(b)'}\"",
            "echo \"${x//'a\\'/b}\"",
        ] {
            assert!(read(text).is_err(), "{text}");
        }
        for text in ["x=$(case a in a) gh a;; esac)", "x=$(case a in a) b;; esac; gh a)", "x=\"$(case a in a) b;; esac)\"; gh a"] {
            assert!(commands(text).is_ok() && seen(text) == (true, true), "{text}");
        }
    }

    /// Bash runs `gh a` in each of them, and the end of `$(...)` is easy to take for a later one.
    #[test]
    fn a_case_that_is_a_plain_word_hides_nothing() {
        let behind = |start: &str, end: &str| format!("echo \"$({start}) echo \"; gh a; echo \"{end}\"");
        for text in [
            behind("a=(case b); c=(\nesac ); echo x", " ) "),
            behind("a=(\ncase b); c=(\nesac ); echo x", " ) "),
            behind("a=(case b) c=(\nesac ); echo x", " ) "),
            behind("[[ a == @(case b) ]]; c=(\nesac ); echo x", " ) "),
            behind("case x in (case ) :;; esac", " ;esac ) "),
            behind("case x in a) :;; case ) :;; esac", " ;esac ) "),
            behind("case x in x) a=(\nesac ) ;; esac", " ) "),
            behind("((\ncase x in )); :", " ;esac ))) "),
            behind("echo >|case x in ", " ;esac ) "),
            behind("echo >&case x in ", " ;esac ) "),
            behind("echo $(:) case x in ", " ;esac ) "),
        ] {
            assert!(seen(&text) == (true, true), "{text}");
        }
    }

    /// The time grows with the length of the text, and not with its square. Both lengths are read in this run, so a slow machine
    /// is slow for both. Eight times the text takes about 8 times as long, and 64 times with the square.
    #[test]
    fn a_long_command_with_many_files_of_output_stays_fast() {
        let took = |lines: usize| {
            let text = "ls | cat <(ls) > a\n".repeat(lines);
            let start = std::time::Instant::now();
            assert!(read(&text).is_ok());
            start.elapsed()
        };
        // The fastest of some turns, one length after the other, so that a busy moment does not count for one length alone.
        let (short, long) = (0..3).map(|_| (took(2_000), took(16_000))).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1))).expect("turns");
        assert!(long < short * 24, "2,000 lines took {short:?}, and 16,000 took {long:?}");
    }

    #[test]
    fn a_name_is_found_behind_its_folder_and_an_empty_expansion() {
        // A `/` inside an expansion is no folder.
        for text in ["${x/} \"${y:-gh}\" a", "${x//a/b} g'h' a"] {
            assert_eq!(seen(text), (true, true), "{text}");
        }
        for text in ["/usr/bin/gh a", "$(true)gh a", "`true`gh a", "${x}gh a", "$(true)/bin/${x}gh a"] {
            assert!(calls(text), "{text}");
        }
    }

    /// Bash runs `gh a` in each of them. Rule A: what a shell reads must be written in the call.
    #[test]
    fn a_shell_reads_no_input_that_the_call_does_not_write() {
        for shell in ["bash", "sh"] {
            for text in [
                "echo 'gh a' | SH_ $x",
                "echo 'gh a' | SH_ \"$@\"",
                "echo 'gh a' | SH_ $1",
                "echo 'gh a' | SH_ -e ${x}",
                "echo 'gh a' | SH_ $(:)",
                "echo 'gh a' | SH_ \"$x\"/dev/stdin",
                "echo 'gh a' | SH_ //dev/./stdin",
                "echo 'gh a' | SH_ -o $x pipefail",
                "echo 'gh a' >f; cat < f | SH_",
                "echo 'gh a' >f; tee < f | SH_",
                "echo 'gh a' >f; { cat | SH_; } < f",
                "echo 'gh a' >f; exec < f; cat | SH_",
                "echo \"$(cat f)\" | SH_",
                "y=$(cat f); echo \"$y\" | SH_",
                "SH_ <<<\"$y\"",
                "SH_ <<E\n$y\nE",
                "cat <<E | SH_\n$(cat f)\nE",
                "printf '%s%s pr list' g h | SH_",
                "printf '%s' g 'h a' | SH_",
                "printf 'g\\x68 a' | SH_",
                "echo -e 'g\\150 a' | SH_",
                "{ echo -n g; echo 'h a'; } | SH_",
                "set | SH_",
                "coproc SH_; echo 'gh a' >&${COPROC[1]}",
                "flock f -c 'gh a'",
                "flock f -c 'g\"h\" a'",
                "echo 'gh a' | flock f -c SH_",
                "f() { SH_; }; f <<<'gh a'",
                "function f { SH_; }; echo 'gh a' | f",
                "f() { SH_; }; cat x | f",
                "echo 'gh a' | $SHELL",
                "echo 'gh a' | \"${SHELL}\"",
                "$SHELL -c 'gh a'",
                "$SHELL <<<'gh a'",
                "echo 'gh a' | parallel",
                "echo 'gh a' | parallel -j 4",
                "echo 'gh a' | xargs -0 SH_ -c",
                "echo 'gh a' | xargs -I{} SH_ -c '{}'",
                "echo 'gh a' | xargs -I% SH_ -c '%'",
                "echo 'gh a' | xargs -I X SH_ -c 'X'",
                "echo 'gh a' | echo $(SH_)",
                "cat x | { y=`SH_`; }",
                "printf 'x\\ngh a\\n' | SH_",
                "echo -e 'x\\ngh a' | SH_",
                "echo 'gh a' | (trap SH_ EXIT)",
                "echo '-x; gh a' | SH_",
            ] {
                let text = text.replace("SH_", shell);
                assert_eq!(seen(&text), (true, true), "{text:?}");
            }
        }
    }

    /// Bash runs `gh a` in each of them. Rule A, where a name, an expansion or an option hides what a shell reads.
    #[test]
    fn a_hidden_way_to_the_input_of_a_shell_is_found() {
        for shell in ["bash", "sh"] {
            for text in [
                "echo 'g\"h\" a' | SH_ ./../../../../../../../../../../dev/stdin",
                "echo 'g\"h\" a' | SH_ x/../../../../../../../../../../dev/stdin",
                "cd /dev; echo 'g\"h\" a' | SH_ stdin",
                "cd /dev/fd; echo 'g\"h\" a' | SH_ ./0",
                "cd /dev; echo 'g\"h\" a' | SH_ std${x}in",
                "HOME='g\"h\" a'; echo ~ | SH_",
                "HOME='g\"h\" a'; printf '%s\\n' ~ | SH_",
                "HOME='g\"h\" a'; SH_ <<< ~",
                "HOME='g\"h\" a'; echo {~,} | SH_",
                "HOME=/dev/stdin; echo 'g\"h\" a' | SH_ ~",
                "SH_ <<E\necho \\\\' ; g\"h\" a; echo \\\\'\nE",
                "cat <<E | SH_\necho \\\\' ; g\"h\" a; echo \\\\'\nE",
                "SH_ $x <<<'g\"h\" a'",
                "SH_ -e $x <<'E'\ng\"h\" a\nE",
                "SH_ --norc $x <<'E'\ng\"h\" a\nE",
                "echo 'g\"h\" a' | xargs -i% SH_ -c %",
                "echo 'g\"h\" a' | xargs -tI% SH_ -c %",
                "echo 'g\"h\" a' | xargs -tI % SH_ -c %",
                "echo 'g\"h\" a' | xargs -0I% SH_ -c %",
                "echo 'g\"h\" a' | xargs --repl=% SH_ -c %",
                "mkdir 'x;g\"h\" a'; cd 'x;g\"h\" a'; cd ..; cd - | SH_",
            ] {
                let text = text.replace("SH_", shell);
                assert_eq!(seen(&text), (true, true), "{text:?}");
            }
        }
    }

    /// Bash runs `gh a` in each of them. Rule A, where a start file, the error output, a program that starts the shell or
    /// another shell gives it commands.
    #[test]
    fn a_shell_gets_no_commands_by_another_way() {
        for text in [
            "echo 'g\"h\" a' | BASH_ENV=/dev/stdin bash -c :",
            "export BASH_ENV=/dev/stdin; echo 'g\"h\" a' | bash -c :",
            "echo 'g\"h\" a' | BASH_ENV=/dev/stdin bash y.sh",
            "echo 'g\"h\" a' | ENV=/dev/stdin sh -ic :",
            "echo 'g\"h\" a' | env BASH_ENV=/dev/stdin bash -c :",
            "echo 'g\"h\" a' | bash --rcfile /dev/stdin -ic :",
            "echo 'g\"h\" a' | bash --init-file /dev/stdin -ic :",
            ": \"${x?\ng\\h a\n}\" 2>&1 | bash",
            ": \"${x?\ng\\h a\n}\" |& bash",
            "test 1 -eq '\ng\"h\" a\n' 2>&1 | bash",
            "test 1 -eq '\ng\"h\" a\n' |& sh",
            "{ PS4='g\"h\" a;'; set -x; :; } 2>&1 | bash",
            "{ test 1 -eq '\ng\"h\" a\n'; } 2>/dev/stdout | bash",
            "printf 'echo \"\\\" ; g\\h a; echo \"\\\"\\n' | bash",
            "echo \"-c 'g\\h a'\" | xargs bash",
            "echo \"-c 'g\\h a'\" | xargs env bash",
            "echo \"-c 'g\\h a'\" | xargs sh -e",
            "echo \"'gh a'\" | xargs sh -c",
            "echo \"'g\\\"h\\\" a'\" | xargs -I% sh -c %",
            "echo 'g\"h\" a' | find . -maxdepth 0 -exec bash \\;",
            "echo 'g\"h\" a' | find . -maxdepth 0 -exec sh {} +",
            "echo 'g\"h\" a' | find /dev/stdin -exec bash {} \\;",
            "shopt -s extglob\necho 'g\"h\" a' | bash /dev/@(stdin)",
            "shopt -s extglob\necho 'g\"h\" a' | sh -- /dev/+(stdin)",
            "shopt -s extglob\necho 'g\"h\" a' | bash /dev/std!(out|err)",
            "echo 'printf \"%s%s a\" g h' | bash | sh",
            "bash <<<'echo \"g\\\"h\\\" a\"' | bash",
            "{ echo 'printf \"%s%s a\" g h' | bash; } | sh",
            "echo 'g\"h\" a' | env -S 'bash -s'",
            "echo 'g\"h\" a' | env -iS 'bash -s'",
            "echo 'g\"h\" a' | env --split-string='bash -s'",
            "echo 'g\"h\" a' | rbash",
            "echo \"$(echo \\\n# (\n) \"; gh a; echo \")\"",
            "echo \"$(: \\\n# $(\n) \"; gh a; echo \")\"",
        ] {
            assert_eq!(seen(text), (true, true), "{text:?}");
        }
        for text in [
            "echo ls | bash 2>&1",
            "printf 'ls\\n' | bash 2>&1 | grep x",
            "ls 2>&1 | grep bash",
            "BASH_ENV=~/env.sh bash y.sh",
            "ENV=$stage make",
            "bash --rcfile y.rc -ic ls",
            "find . -name '*.sh' -exec bash -n {} \\;",
            "echo a | xargs sh -c 'echo \"$@\"' _",
            "env -S 'ls -l'",
            "echo ls | bash; echo pwd | bash",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text:?}");
        }
    }

    /// Bash runs `gh a` in each of them. Rule B: the end of `$(...)` is where bash has it, or the text is refused.
    #[test]
    fn an_end_of_a_substitution_that_is_in_doubt_is_refused() {
        for text in [
            "echo \"$(ca\\\nse x in x) :;; esac; gh a)\"",
            "echo \"$(a[1)]; gh a)\"",
            "echo \"$(a=([)]=1); gh a)\"",
            "echo \"$(echo \\ # ) \"; gh a; echo \"\n)\"",
            "echo \"$(echo \\;# ) \"; gh a; echo \"\n)\"",
            "echo \"$(echo $(:)# ) \"; gh a; echo \"\n)\"",
            "echo \"$(echo a\\\n#) \"; gh a; echo \"\n)\"",
            "echo \"$(case x in x) echo $(:)#;; esac) echo \"; gh a; echo \"\nesac ) \"",
            "echo \"$($(:)# case x in x) : ;; esac # ) echo \"; gh a; echo \"\nesac ) \"",
            "echo \"$(\na[esacselect esac) 2>&1 case) ]a[$x ; gh a)\"",
        ] {
            assert_eq!(seen(text), (true, true), "{text:?}");
        }
        for text in ["x=$(echo a \\\n b)", "x=$(cd y &&\\\n  pwd)", "x=$(echo \"${a[0]}\" ${a[1]} a[0-9])", "x=$(echo a) # b"] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text:?}");
        }
    }

    /// Bash runs `gh a` in each of them. Rule C: a pattern in the name of a program is refused.
    #[test]
    fn a_first_sign_of_a_pattern_in_the_name_is_refused() {
        for text in [
            ">gh; ?h a",
            ">gh; *h a",
            ">gh; * a",
            ">gh; $x ?h a",
            ">gh; flock f ?h a",
            "shopt -s extglob\n/usr/bin/@(gh) a",
            "shopt -s extglob\n@(gh) a",
            "shopt -s extglob\n+(gh) a",
            "shopt -s extglob\n!(x) a",
            "shopt -s extglob\n?(gh) a",
            "shopt -s extglob\ng*(h) a",
            ">gh; \\case x in\n(?h a)",
            ">gh; >f case x in\n(?h a)",
            ">gh; echo case x in; (?h a)",
        ] {
            assert_eq!((commands(text).is_err(), running(text).is_err()), (true, true), "{text:?}");
        }
        for text in [
            "case $x in *) ls;; ?) ls;; esac",
            "( case $x in *) ls;; esac )",
            "case $x in (*) ls;; (?|@(a|b)) ls;; *) ls;; esac",
            "case $x in\n  a) ls ;;\n  *)\n    ls ;;\nesac",
            "for f in *; do ls; done; ! (ls)",
            "[[ $a == @(b|c) ]]; ((a*(b+1))); echo !(a) $((a*(b)))",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text:?}");
        }
    }

    /// Bash runs `gh a` in each of them. Rule A, where the guard read an option in another way than bash does.
    #[test]
    fn the_options_of_a_shell_hide_no_input_and_no_text() {
        for shell in ["bash", "sh"] {
            for text in [
                "echo 'g\"h\" a' | @ -login",
                "echo 'g\"h\" a' | @ -noprofile",
                "echo 'g\"h\" a' | @ -norc",
                "echo 'g\"h\" a' | @ -rcfile x",
                "echo 'g\"h\" a' | @ -init-file x",
                "echo 'g\"h\" a' | @ -rcfile /dev/stdin -ic :",
                "echo 'g\"h\" a' | @ -oe pipefail",
                "echo 'g\"h\" a' | @ -Oe extglob",
                "echo 'g\"h\" a' | @ +Oe extglob",
                "echo 'g\"h\" a' | @ -ce @",
                "echo 'g\"h\" a' | @ -c -e @",
                "echo 'g\"h\" a' | @ -c -- @",
                "@ -ce 'g\"h\" a'",
                "@ -c -e 'g\"h\" a'",
                "echo 'g\"h\" a' | . -- /dev/stdin",
                "echo 'g\"h\" a' | source -- /dev/stdin",
                "echo 'g\"h\" a' | BASH_ENV+=/dev/stdin @ -c :",
                "echo 'g\"h\" a' | env --split='@ -s'",
                "@ -c 'ls *.py; g\"h\" a'",
                "@ -ec '[ -d x ]; g\"h\" a'",
                "@ -c 'ls ?; {}; g\"h\" a'",
                "@ -s -- -c 'g\"h\" a' <<<'eval \"$2\"'",
                "echo 'g\"h\" a' | @ -s -- -c ls",
                "echo 'g\"h\" a' | find . -maxdepth 0 -exec @ \\;${x}",
                "echo 'g\"h\" a' | xargs -tI cat @ -c cat",
                "@ y.sh -c 'g\"h\" a'",
                "@ $x -c 'g\"h\" a'",
            ] {
                let text = text.replace("@", shell);
                assert_eq!(seen(&text), (true, true), "{text:?}");
            }
        }
        for text in ["bash --no-such-option", "env X=1 bash -y y.sh", "xargs bash --rcfile=x"] {
            assert!(commands(text).is_err() && running(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn everyday_calls_of_a_shell_are_read() {
        for text in [
            "bash y.sh",
            "bash -x y.sh --verbose",
            "bash -euo pipefail y.sh",
            "bash -o pipefail -c 'ls | wc -l'",
            "bash -lc 'ls'",
            "bash -ic ls",
            "bash --noprofile --norc -c 'ls'",
            "bash --posix y.sh",
            "bash -login -c ls",
            "sh -e y.sh",
            "sh -s -- a b <<'E'\nls\nE",
            "bash -- y.sh",
            "bash -n y.sh",
            "bash --version",
            "bash --help | head -5",
            "zsh --no-rcs -c ls",
            "fish --no-config -c ls",
            "bash \"$d/y.sh\" -x",
            "bash $FLAGS y.sh",
            "bash -$- y.sh",
            "grep bash --color x",
            "ls | xargs grep bash --color x",
            "ls | xargs grep bash --color",
            "find . -name '*.py' | xargs grep -l bash",
            "cat x | xargs -n1 which sh",
            "cat x | ag bash --nocolor src",
            "man bash --all",
            "which -a bash sh",
            ". -- ./env.sh",
            "env --split-string='ls -l'",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text:?}");
        }
    }

    /// The words in front of a shell are cut off, and the places of its words move with them.
    #[test]
    fn a_quoted_variable_in_front_of_a_shell_moves_no_place() {
        for front in ["nice -n \"$t\"", "timeout -k \"$t\" 5", "timeout \"$t\"", "env -u \"$x\"", "sudo -u \"$u\""] {
            for text in [format!("{front} bash -x -c 'g\"h\" a'"), format!("echo 'gh a' | {front} bash -s")] {
                assert_eq!(seen(&text), (true, true), "{text:?}");
            }
        }
    }

    #[test]
    fn an_everyday_call_around_a_shell_is_read() {
        for text in [
            "git ls-files '*.sh' | xargs shellcheck -s bash",
            "o=$(bash \"$S\" 2>&1); echo \"$o\" | head",
            "f() { bash \"$S\"; }; f | tail",
            "ls *.sh | while read -r f; do bash \"$f\"; done",
            "echo '{\"a\": 1}' | bash \"$hook\"",
            "bash \"$S\" <<< \"$x\"",
            "echo x | sh \"${S}\"",
            "ENV=$e bash run.sh",
            "ENV=\"$e\" sh deploy.sh",
            "find . -name '*.sh' | xargs -n1 bash",
            "find . -name '*.sh' | xargs -I{} bash {}",
            "bash \"$S\" --flag",
            "bash \"$S\" --json",
            "bash \"$S\" --out x",
            "bash \"$S\" -y",
            "sh \"$S\" --dry-run 2>&1 | tail",
            "for f in tests/*.sh; do bash \"$f\" --quick || exit 1; done",
            "ls *.sh | parallel bash",
            "ls *.gz | parallel -j4 -k gunzip",
            "ls *.gz | parallel --jobs=4 --bar gzip {}",
            "ls *.gz | parallel 'gzip -9 {}'",
            "cat f | parallel --pipe wc -l",
            "ls *.gz | parallel -i{} gzip {}",
            "ls *.gz | parallel --env X --linebuffer -E END gzip",
            "ls *.gz | parallel gunzip",
            "ls *.gz | parallel -j 4 gunzip",
            "ls | xargs -I{} sh -c 'wc -l {}'",
            "find . -name '*.sh' -exec bash {} --quick \\;",
            "find . -name '*.sh' -exec sh {} --dry-run \\;",
            "find . -name '*.sh' -exec bash {} --stats -y quick \\;",
            "ls *.sh | xargs -I{} bash {} --quick",
            "find . -exec bash \"$a\" \\;",
            "find . -exec bash {} \"$a\" --quick \\;",
            "find . -exec bash {} --out \"$d\" \\;",
            "ls | xargs -I{} bash {} \"$a\"",
            "for f in a b; do find . -exec bash {} \"$f\" --quick \\; ; done",
            "ls *.sh | xargs -I{} bash {} quick",
            "ls *.sh | xargs -I{} bash {} --stats",
            "ls *.sh | xargs -I{} sh {} --dry-run",
            "ls *.sh | parallel bash {} --quick",
            "ls *.gz | parallel --trim lr gzip",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text:?}");
        }
    }

    /// What stands next to the everyday calls, and still gives a shell commands that the guards cannot read.
    #[test]
    fn a_neighbour_of_an_everyday_call_is_seen() {
        for text in [
            "echo 'gh a' | bash \"$@\"",
            "echo 'gh a' | bash \"${x[@]}\"",
            "echo 'gh a' | bash \"$x\"$y",
            "echo 'gh a' | ENV=/dev/stdin sh -ic :",
            "echo 'gh a' | ENV=/dev/stdin sh -c 'sh -i'",
            "echo \"-c 'gh a'\" | xargs bash",
            "echo \"-c 'gh a'\" | xargs env bash",
            "echo \"-c 'gh a'\" | sort | xargs bash",
            "{ echo \"-c 'gh a'\"; } | xargs bash",
            "echo \"-c 'gh a'\" | { cat | xargs bash; }",
            "echo 'gh a' | xargs -i% sh -c %",
            "echo 'gh a' | xargs -I{} sh -c 'wc -l; {}'",
            "cat f | xargs -I{} sh -c '{}'",
            "cat f | xargs -I{} sh -c 'eval {}'",
            "cat f | xargs -I{} sh -c 'echo {} | sh'",
            "echo 'gh a' | parallel",
            "echo 'gh a' | parallel -j 4",
            "echo 'g\"h\" a' | parallel --jobs 4",
            "echo 'g\"h\" a' | parallel --delay 1",
            "echo 'g\"h\" a' | parallel --tagstring x",
            "echo 'g\"h\" a' | parallel --colsep x",
            "echo 'g\"h\" a' | parallel --no-such-option x",
            "echo 'g\"h\" a' | parallel 'eval {}'",
            "echo 'g\"h\" a' | parallel eval",
            "cat f | parallel --pipe bash",
            "cat f | parallel --pipe sh",
            "cat f | parallel --pipe 'bash -s'",
            "cat f | parallel --pipe env bash",
            "cat f | parallel 'echo {} | sh'",
            "cat f | parallel 'sh -c {}'",
            "echo 'g\"h\" a' | parallel 'bash <<< {}'",
            "echo 'g\"h\" a' | parallel 'sh <<< {}'",
            "echo 'g\"h\" a' | parallel --trim lr",
            "echo 'g\"h\" a' | parallel --trim n",
            "echo 'g\"h\" a' | find /dev/stdin -exec bash {} --quick \\;",
        ] {
            assert_eq!(seen(text), (true, true), "{text:?}");
        }
    }

    /// What stands near these rules and hides nothing.
    #[test]
    fn a_shell_with_a_written_input_or_a_script_is_read() {
        for text in [
            "ps | pgrep bash",
            "printf 'ls\\npwd\\n' | bash",
            "printf '%s\\n' ls pwd | sh",
            "cat <<'E' | bash\necho $HOME\nE",
            "echo 'ls $x' | bash",
            "find . | while read f; do bash -n \"$f\"; done",
            "cat x | bash \"$d/y.sh\"",
            "bash \"$x\" < f",
            "bash < f",
            "cat f | grep sh",
            "cat < f | wc -l",
            "f() { ls; }; cat x | f",
            "x=$(cat f); echo \"$x\" | wc -l",
            "cat x | bash ~/y.sh",
            "cat x | bash run-$n.sh",
            "echo ~/x | wc -l",
        ] {
            assert!(commands(text).is_ok() && running(text).is_ok(), "{text:?}");
        }
    }

    #[test]
    fn a_command_inside_another_is_found() {
        for text in [
            "x=$(gh a)",
            "echo `gh a`",
            "echo `echo \\`gh a\\``",
            "echo $(( 1 + $(gh a) ))",
            "sh -c 'gh a'",
            "echo \"$(gh a)\"",
            "eval 'gh a'",
            "bash <<E\ngh a\nE",
            "env X=1 bash -lc 'gh a'",
            "(cd x; gh a)",
        ] {
            let parts = commands(text).expect("it can be read");
            assert!(parts.iter().any(|part| part.words == ["gh", "a"]), "{text}");
        }
    }
}
