//! Reading a shell command: its simple commands, and the commands inside it. Text only: nothing runs here.
//!
//! One reader serves all guards. What has a form that it does not know is [`Unsure`], and then a guard takes the whole text as
//! something that may run.
use std::collections::BTreeSet;

use crate::pattern;
use crate::running::{LEADS, is_assignment};

/// How deep quotes and brackets may lie in each other, and commands in commands.
const DEEPEST: usize = 40;
pub const LEVELS: usize = 5;
/// The most words of one `{a,b}`. Each has all that is around it, so a long text could fill the memory, and a guard that dies
/// refuses nothing.
const MOST_WORDS: usize = 200;

/// The command has a form that this does not read.
#[derive(Debug)]
pub struct Unsure;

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
}

#[derive(Debug, Default)]
pub struct Script {
    /// The parts of each pipeline.
    pub lines: Vec<Vec<Part>>,
    /// The commands in `$(...)` and backquotes. They run first.
    pub inner: Vec<String>,
}

/// The index after the quoted text that starts at `at`.
fn quoted_end(text: &[u8], at: usize, depth: usize) -> Result<usize, Unsure> {
    if depth > DEEPEST {
        return Err(Unsure);
    }
    let (mark, mut at) = (text[at], at + 1);
    loop {
        match text.get(at) {
            None => return Err(Unsure),
            Some(c) if *c == mark => return Ok(at + 1),
            Some(b'\\') if mark != b'\'' => at += 2,
            Some(b'`') if mark == b'"' => at = quoted_end(text, at, depth + 1)?,
            Some(b'$') if mark == b'"' => {
                at = match text.get(at + 1) {
                    Some(b'(') => paren_end(text, at + 1, depth + 1)?,
                    Some(b'{') => brace_end(text, at + 1, true, depth + 1)?,
                    Some(b'[') => return Err(Unsure), // the old form of arithmetic
                    _ => at + 1,
                }
            }
            Some(_) => at += 1,
        }
    }
}

/// The index after the `}` that closes the `{` at `at`, in `${...}`. A `#` in it begins no comment, and `<<` no here-document.
fn brace_end(text: &[u8], at: usize, in_quotes: bool, depth: usize) -> Result<usize, Unsure> {
    let named = text.get(at + 1).is_some_and(|c| c.is_ascii_alphanumeric() || b"_#!@*?$-".contains(c));
    if depth > DEEPEST || !named {
        return Err(Unsure); // `${ command; }` runs the command
    }
    let mut at = at + 1;
    loop {
        at = match (text.get(at), text.get(at + 1)) {
            (None, _) => return Err(Unsure),
            (Some(b'}'), _) => return Ok(at + 1),
            (Some(b'\\'), _) => at + 2,
            // In double quotes it is a quote after some operators only, and `$'...'` has its own escapes.
            (Some(b'\''), _) if in_quotes || text[at - 1] == b'$' => return Err(Unsure),
            (Some(b'\'' | b'"' | b'`'), _) => quoted_end(text, at, depth + 1)?,
            (Some(b'$'), Some(b'(')) => paren_end(text, at + 1, depth + 1)?,
            (Some(b'$'), Some(b'{')) => brace_end(text, at + 1, in_quotes, depth + 1)?,
            (Some(b'$'), Some(b'[')) => return Err(Unsure),
            _ => at + 1,
        }
    }
}

/// The index after the `)` that closes the `(` at `at`. An end that is too late does no harm, because the text between is read
/// as commands. One that is too early does.
fn paren_end(text: &[u8], mut at: usize, depth: usize) -> Result<usize, Unsure> {
    let (mut open, mut waiting) = (0_usize, Vec::new());
    while let Some(c) = text.get(at) {
        let starts = at == 0 || b" \t\n;&|()".contains(&text[at - 1]);
        match c {
            b'\\' => at += 2,
            b'\'' | b'"' | b'`' => at = quoted_end(text, at, depth + 1)?,
            b'$' if text.get(at + 1) == Some(&b'{') => at = brace_end(text, at + 1, false, depth + 1)?,
            b'#' if starts => at += line_long(&text[at..]),
            b'c' if starts && text[at..].starts_with(b"case") => return Err(Unsure), // the `)` after its pattern closes nothing
            b'<' if text[at..].starts_with(b"<<<") => at += 3,
            b'<' if text[at..].starts_with(b"<<") => {
                let (name, tabs, plain, end) = heredoc(text, at).ok_or(Unsure)?;
                waiting.push((name, tabs, plain));
                at = end;
            }
            b'\n' => {
                at += 1;
                for (name, tabs, plain) in waiting.drain(..) {
                    let (end, after) = body(text, at, name, tabs, plain).ok_or(Unsure)?;
                    if ends_early(&text[at.min(end)..end], name) {
                        return Err(Unsure);
                    }
                    at = after;
                }
            }
            b'(' => {
                open += 1;
                at += 1;
            }
            b')' => {
                at += 1;
                open = open.saturating_sub(1);
                if open == 0 {
                    return Ok(at);
                }
            }
            _ => at += 1,
        }
    }
    Err(Unsure)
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
            b'$' if bytes.get(at + 1) == Some(&b'{') && bytes.get(at + 2).is_some_and(|c| b" \t\n|(".contains(c)) => return Err(Unsure),
            b'`' => {
                let end = quoted_end(bytes, at, 0)?;
                let inside = &text[at + 1..end - 1];
                if inside.contains("\\\"") {
                    return Err(Unsure); // in double quotes it is a quote, and in a here-document it is not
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
fn holds_a_command(text: &str) -> bool {
    text.contains('`') || ["$(", "${ ", "${\t", "${\n", "${|"].iter().any(|start| text.contains(start))
}

/// Whether the shell expands the value of a variable once more here, with the commands that slept in its quotes.
fn wakes(word: &str) -> bool {
    ["PS4", "BASH_ENV", "@P}"].iter().any(|name| word.contains(name))
}

/// The words of `a{b,c}`. `marks` are the places of its `{`, `,` and `}` without quotes.
fn spread(word: &str, marks: &[usize]) -> Result<Vec<String>, Unsure> {
    let sign = |at: usize| word.as_bytes()[at];
    let is_range = |from: usize| matches!(word.as_bytes()[from + 1..], [first, b'.', b'.', ..] if first.is_ascii_alphabetic());
    if marks.windows(2).any(|two| sign(two[0]) == b'{' && sign(two[1]) == b'}' && is_range(two[0])) {
        return Err(Unsure); // `g{h..h}` is `gh`. Numbers spell no program
    }
    let Some(first) = marks.iter().position(|at| sign(*at) == b'{') else { return Ok(vec![word.into()]) };
    let commas = marks[first..].iter().skip_while(|at| sign(**at) != b',');
    if !commas.clone().any(|at| sign(*at) == b'}') {
        return Ok(vec![word.into()]);
    }
    let end = commas.copied().find(|at| sign(*at) == b'}').ok_or(Unsure)?;
    let others = marks.iter().filter(|at| b"{}".contains(&sign(**at))).count();
    // More than one, one in the other, or a variable around it, which goes into each word and can be empty.
    if others != 2 || marks.len() > MOST_WORDS || word.contains('$') {
        return Err(Unsure);
    }
    let (before, mut from, mut out) = (&word[..marks[first]], marks[first] + 1, Vec::new());
    for at in marks.iter().filter(|at| **at > marks[first] && **at <= end) {
        out.push(format!("{before}{}{}", &word[from..*at], &word[end + 1..]));
        from = at + 1;
    }
    out.retain(|word| !word.is_empty());
    Ok(out)
}

/// What `${name:-value}` can put in its place, as a command: without the name and the operator.
fn value_in(inside: &str) -> &str {
    let value = inside.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || "_#!@*?$-".contains(c));
    value.trim_start_matches(|c: char| c.is_whitespace() || ":-+=?#%/^,".contains(c))
}

/// A text with another one in the place of each expansion. `put` gets the inside of a `${...}`, the name behind a `$`, or "" for a
/// command. The commands come beside it, filled in too. It takes one look at each sign, so a long text costs little. What has no end
/// stays as it is.
fn filled(text: &str, put: fn(&str) -> &str) -> (String, Vec<String>) {
    #[derive(PartialEq)]
    enum Open {
        Command,
        Backquote,
        /// With a backslash: it lies in other backquotes, or in quotes that something else runs.
        Escaped,
        Brace,
        Bracket,
    }
    const MOST_OPEN: usize = 1_000; // each one can move all that it holds
    let (mut out, mut commands, mut open, mut at) = (String::new(), Vec::new(), Vec::<(Open, usize)>::new(), 0);
    let mut backquote = None; // where in `open` it stands. There is one at most
    while let Some(c) = text[at..].chars().next() {
        if let Some(from) = backquote.take_if(|_| c == '`') {
            open.truncate(from + 1); // the next one ends it, whatever is open in it
        }
        let (rest, last) = (&text[at + c.len_utf8()..], open.last().map(|(what, _)| what));
        let begins = match (c, rest.as_bytes().first()) {
            _ if open.len() >= MOST_OPEN => None,
            ('$', Some(b'(')) => Some((Open::Command, 2)),
            ('$', Some(b'{')) => Some((Open::Brace, 2)),
            ('`', _) if last != Some(&Open::Backquote) => Some((Open::Backquote, 1)),
            ('\\', Some(b'`')) if last != Some(&Open::Escaped) => Some((Open::Escaped, 2)),
            ('(', _) if last.is_some() => Some((Open::Bracket, 1)),
            _ => None,
        };
        if let Some((what, long)) = begins {
            if what == Open::Backquote {
                backquote = Some(open.len());
            }
            open.push((what, out.len()));
            out.push_str(&text[at..at + long]);
            at += long;
            continue;
        }
        at += c.len_utf8();
        match (c, last) {
            ('\\', _) if !rest.starts_with('`') => at += usize::from(rest.starts_with('\n')),
            ('$', _) if name_long(rest.as_bytes()) > 0 => {
                let long = name_long(rest.as_bytes());
                out.push_str(put(&rest[..long]));
                at += long;
            }
            ('$', _) if rest.starts_with(['\'', '"']) => {} // the shell drops it, so `$''gh` is `gh`
            // In a command, a `)` in quotes closes nothing. Where they hold an expansion, they can be the end of quotes around it.
            ('\'', Some(Open::Command | Open::Bracket)) => {
                let quoted = rest.split_once('\'').map(|(quoted, _)| quoted).filter(|quoted| !quoted.contains(['$', '`']));
                at += quoted.map_or(0, |quoted| quoted.len() + 1);
            }
            (')', Some(Open::Command)) | ('`', Some(Open::Backquote)) | ('\\', Some(Open::Escaped)) | ('}', Some(Open::Brace)) => {
                let (what, from) = open.pop().expect("the last one was just seen");
                let mut inside = out.split_off(from);
                at += usize::from(what == Open::Escaped);
                if what == Open::Brace {
                    let inside = inside.split_off(2);
                    let value = put(&inside);
                    out.push_str(value);
                    // The `${` and the `}` can be only signs in quotes, with commands between them. What `value` has is not lost,
                    // and a copy of it for each level of a deep nest would fill the memory.
                    if value.is_empty() && inside.contains(char::is_whitespace) {
                        commands.push(inside);
                    }
                } else {
                    out.push_str(put(""));
                    commands.push(inside.split_off(if what == Open::Backquote { 1 } else { 2 }));
                }
            }
            _ => {
                if (c, last) == (')', Some(&Open::Bracket)) {
                    open.pop();
                }
                out.push(c);
            }
        }
    }
    (out, commands)
}

/// Of `name:-value`: whether it has the `:`, its sign, and the value. None where the shell puts no such value.
fn value_for(inside: &str) -> Option<(bool, char, &str)> {
    let rest = &inside[name_long(inside.as_bytes())..];
    let rest = rest.strip_prefix('[').and_then(|index| index.split_once(']')).map_or(rest, |(_, rest)| rest);
    let (colon, rest) = rest.strip_prefix(':').map_or((false, rest), |rest| (true, rest));
    let sign = rest.chars().next().filter(|sign| "-=+".contains(*sign))?;
    Some((colon, sign, &rest[1..]))
}

/// What an expansion gives when no variable has a value.
fn when_unset(inside: &str) -> &str {
    value_for(inside).filter(|(_, sign, _)| *sign != '+').map_or("", |(_, _, value)| value)
}

/// What an expansion gives when each variable is set. Its own text is not known here, so it counts as empty.
fn when_set(inside: &str) -> &str {
    value_for(inside).filter(|(colon, sign, _)| *colon || *sign == '+').map_or("", |(_, _, value)| value)
}

/// Whether an expansion stands inside the name of a program, which is the part behind the last `/`, or can give the name. One in
/// front is no question: [`base`] leaves it out. A word that is no `program` can be one behind `env` and the like, so there only
/// the names that a guard looks for count.
fn hides_a_name(word: &str, program: bool) -> bool {
    const EMPTY: &str = "\0";
    const VALUE: &str = "\u{1}";
    fn sign(inside: &str) -> &'static str {
        let value = value_for(inside).map_or("", |(_, _, value)| value.trim_matches(['\0', ' ', '\t', '\n']));
        // One of more words is read as a command of its own.
        if value.is_empty() || value.contains(char::is_whitespace) { EMPTY } else { VALUE }
    }
    fn name(text: &str) -> &str {
        text.rsplit('/').next().unwrap_or(text)
    }
    if !word.contains(['$', '`']) {
        return false;
    }
    let (shape, _) = filled(word, |inside| sign(inside));
    let hidden = name(&shape).contains(VALUE) || name(&shape).trim_start_matches(EMPTY).contains(EMPTY);
    let is_looked_for = |put| {
        let (text, _) = filled(word, put);
        ["gh", "git", "pulsar", "eval"].iter().chain(&SHELLS).any(|one| *one == name(text.trim()))
    };
    hidden && (program || is_looked_for(when_unset) || is_looked_for(when_set))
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
    /// The word has a `$` or a backquote that its quotes keep from the shell.
    sleeps: bool,
    /// Some word so far has a command that sleeps like this, and some word wakes one.
    asleep: bool,
    woken: bool,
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
    /// In the list of `name=(...)`, up to its `)`.
    list: bool,
}

const REDIRECTIONS: [&str; 10] = ["<<<", "<<-", "<<", ">>", ">|", ">&", "<&", "<>", "<", ">"];

impl Reader {
    fn add(&mut self, text: &str) {
        self.word.get_or_insert_default().push_str(text);
    }

    fn end_word(&mut self) -> Result<(), Unsure> {
        let Some(word) = self.word.take() else { return Ok(()) };
        let (quoted, marks) = (std::mem::take(&mut self.quoted), std::mem::take(&mut self.marks));
        let asleep = std::mem::take(&mut self.sleeps) && holds_a_command(&word);
        if asleep && word.contains('[') {
            return Err(Unsure); // `printf -v`, `test -v`, `((x))` and more run it when it is the index of an array
        }
        self.asleep |= asleep;
        self.woken |= wakes(&word);
        match std::mem::take(&mut self.want) {
            "" => {
                let program = !self.list && self.now.words.iter().all(|word| LEADS.contains(&word.as_str()) || is_assignment(word));
                if hides_a_name(&word, program && !is_assignment(&word)) {
                    return Err(Unsure); // `g${x}h` and `${x:-gh}` are `gh`
                }
                self.regex = word == "=~" || self.regex && word != "]]";
                self.now.words.extend(spread(&word, &marks)?);
            }
            "<<<" => self.now.input.push(word),
            want @ ("<<" | "<<-") => {
                self.waiting.push(Waiting { part: self.parts.len(), name: word, tabs: want == "<<-", plain: quoted });
            }
            "<" | "<&" => {}
            ">&" if quoted && word.contains(['$', '`', '(']) => return Err(Unsure), // the shell expands it twice, also in '...'
            ">&" if word == "-" || word.bytes().all(|c| c.is_ascii_digit()) => {}   // to another output, and to no file
            _ => self.now.writes.push(word),
        }
        Ok(())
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
        let mut part = std::mem::take(&mut self.now);
        part.grouped = piped && part.words.first().is_none_or(|word| ["}", "done", "fi", "esac"].contains(&word.as_str()));
        if !part.words.is_empty() || !part.input.is_empty() || part.grouped {
            self.line.push(self.parts.len());
        }
        self.parts.push(part); // also an empty one: a here-document can wait for its number
        if !piped && !self.line.is_empty() {
            self.lines.push(std::mem::take(&mut self.line));
        }
        Ok(())
    }
}

/// The simple commands of a text.
pub fn read(text: &str) -> Result<Script, Unsure> {
    if text.contains("$\\\n") || text.contains("<\\\n") {
        return Err(Unsure); // a sign of two characters, over two lines
    }
    let bytes = text.as_bytes();
    let (mut to, mut inner, mut at) = (Reader::default(), Vec::new(), 0);
    let mut escapes = false; // the next quotes are those of `$'...'`
    while let Some(c) = bytes.get(at) {
        let next = bytes.get(at + 1);
        match c {
            // A list has only words. The shell reports a sign like these, drops the line and runs the next one.
            b'<' | b'>' | b'&' | b'|' | b';' | b'(' if to.list => return Err(Unsure),
            // The shell takes the name of a here-document as it is written, and here a `$x` becomes `${x}`.
            b'$' | b'`' if to.names() => return Err(Unsure),
            b'\\' => {
                let sign = text[at + 1..].chars().next();
                if sign != Some('\n') {
                    to.add(sign.map(String::from).as_deref().unwrap_or(""));
                    to.quoted = true;
                    to.sleeps |= matches!(sign, Some('$' | '`'));
                }
                at += 1 + sign.map_or(0, char::len_utf8);
            }
            b'\'' if to.pattern.is_some() => return Err(Unsure), // in arithmetic it is not always a quote
            b'\'' => {
                let end = quoted_end(bytes, at, 0)?;
                let inside = &text[at + 1..end - 1];
                if std::mem::take(&mut escapes) && inside.contains('\\') {
                    return Err(Unsure); // $'...' can spell any text
                }
                if to.brackets > 0 && (inside.contains("$(") || inside.contains('`')) {
                    return Err(Unsure); // the shell runs it in the index of an array, also from these quotes
                }
                to.add(inside);
                to.quoted = true;
                to.sleeps |= inside.contains(['$', '`']);
                at = end;
            }
            b'"' => {
                let end = quoted_end(bytes, at, 0)?;
                let inside = &text[at + 1..end - 1];
                if to.names() && inside.contains(['$', '`']) {
                    return Err(Unsure);
                }
                commands_in(inside, &mut inner)?;
                to.add(&from_quotes(inside));
                to.quoted = true;
                to.sleeps |= inside.contains("\\$") || inside.contains("\\`");
                at = end;
            }
            b'$' if next == Some(&b'(') => {
                let end = paren_end(bytes, at + 1, 0)?;
                if !to.waiting.is_empty() && bytes[at..end].contains(&b'\n') {
                    return Err(Unsure); // the line of a here-document ends in here
                }
                inner.push(substituted(text, at, end).into());
                to.add("$()");
                at = end;
            }
            b'$' if next == Some(&b'[') => return Err(Unsure), // the old form of arithmetic
            b'$' if next == Some(&b'{') => {
                let end = brace_end(bytes, at + 1, false, 0)?;
                let inside = &text[at + 2..end - 1];
                commands_in(inside, &mut inner)?;
                if inside.contains(char::is_whitespace) {
                    inner.push(value_in(inside).into()); // the shell splits it into words, and they can be a command
                }
                to.add(&text[at..end].replace(['\'', '"', '\\'], ""));
                at = end;
            }
            // The shell drops the sign in front of quotes, so `$''gh` is `gh`.
            b'$' if matches!(next, Some(b'\'' | b'"')) => {
                escapes = next == Some(&b'\'');
                at += 1;
            }
            b'$' if name_long(&bytes[at + 1..]) > 0 => {
                let end = at + 1 + name_long(&bytes[at + 1..]);
                to.add(&format!("${{{}}}", &text[at + 1..end])); // it can be empty, and what follows is then the name of a program
                at = end;
            }
            b'`' => {
                let end = quoted_end(bytes, at, 0)?;
                inner.push(unescaped(&text[at + 1..end - 1], &['\\', '$', '`']));
                to.add("$()");
                at = end;
            }
            b'<' | b'>' if next == Some(&b'(') => return Err(Unsure), // one command reads the output of another as a file
            b'<' | b'>' => {
                if !to.quoted && to.word.as_ref().is_some_and(|word| !word.is_empty() && word.bytes().all(|c| c.is_ascii_digit())) {
                    to.word = None; // the number of an output
                }
                to.end_word()?;
                let want = REDIRECTIONS.into_iter().find(|one| text[at..].starts_with(one)).ok_or(Unsure)?;
                if ["<<", "<<-"].contains(&want) && to.is_doubtful() {
                    return Err(Unsure);
                }
                to.want = want;
                at += want.len();
            }
            b'#' if to.word.is_none() && to.is_doubtful() => return Err(Unsure),
            b'#' if to.word.is_none() => at += line_long(&bytes[at..]),
            b'\n' => {
                to.end_part(false)?;
                at += 1;
                for one in std::mem::take(&mut to.waiting) {
                    let (end, after) = body(bytes, at, one.name.as_bytes(), one.tabs, one.plain).ok_or(Unsure)?;
                    let inside = &text[at.min(end)..end];
                    if !one.plain {
                        commands_in(inside, &mut inner)?;
                    }
                    to.parts[one.part].input.push(inside.into());
                    at = after;
                }
            }
            b'&' if next == Some(&b'>') => {
                to.end_word()?;
                at += 1;
            }
            b'|' if next != Some(&b'|') => {
                to.end_part(true)?;
                at += if next == Some(&b'&') { 2 } else { 1 };
            }
            b'|' => {
                to.end_part(false)?;
                at += 2;
            }
            b';' | b'&' | b'(' | b')' => {
                to.end_part(false)?;
                match c {
                    b'(' => {
                        to.open(&text[..at]);
                        if to.list && !to.waiting.is_empty() {
                            return Err(Unsure); // with a fault in the list, the here-document of this line never begins
                        }
                    }
                    // For the shell the word goes on behind a list, so a `#` begins no comment there, and no word begins.
                    b')' if to.list && next.is_some_and(|c| !b" \t\n;&|<>)".contains(c)) => return Err(Unsure),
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
                    b'[' => to.brackets += 1,
                    b']' => to.brackets = to.brackets.saturating_sub(1),
                    b'{' | b',' | b'}' => to.marks.push(to.word.as_ref().map_or(0, String::len)),
                    _ => {}
                }
                let long = text[at..].chars().next().map_or(1, char::len_utf8);
                to.add(&text[at..at + long]);
                at += long;
            }
        }
    }
    to.end_part(false)?;
    if !to.waiting.is_empty() {
        return Err(Unsure); // a here-document with no text
    }
    if to.asleep && to.woken {
        return Err(Unsure);
    }
    let Reader { parts, lines, .. } = to;
    Ok(Script { lines: lines.into_iter().map(|line| line.into_iter().map(|at| parts[at].clone()).collect()).collect(), inner })
}

/// The name of a program without its folder, and without a `$(...)` or `${...}` in front of it, which can be empty.
pub fn base(word: &str) -> &str {
    word.rsplit(['/', ')', '}']).next().unwrap_or(word)
}

pub const SHELLS: [&str; 7] = ["sh", "bash", "dash", "zsh", "ksh", "ash", "fish"];

/// Where the text of `sh -c <text>` stands in the arguments of a shell.
pub fn script_of(args: &[String]) -> Option<usize> {
    let is = |word: &String| word.strip_prefix('-').is_some_and(|on| on.ends_with('c') && on.bytes().all(|c| c.is_ascii_alphabetic()));
    args.iter().position(is).map(|at| at + 1)
}

/// The texts that a builtin of the shell runs as commands: the arguments of `trap` and the like, and the input of `.`.
pub fn run_by_builtin(part: &Part) -> Vec<String> {
    let words = &part.words;
    let mut out = Vec::new();
    if let Some(at) = words.iter().position(|word| ["trap", "alias", "mapfile", "readarray", "compgen"].contains(&base(word))) {
        let args = &words[at + 1..];
        out.extend(args.iter().filter(|arg| !arg.starts_with('-')).map(|arg| match arg.split_once('=') {
            Some((_, value)) if base(&words[at]) == "alias" => value.to_string(),
            _ => arg.clone(),
        }));
        // `mapfile -tC<text>`, or the text is the next word.
        let option = |arg: &String| arg.strip_prefix('-').and_then(|options| options.split_once('C')).map(|(_, text)| text.to_string());
        if let Some((at, text)) = args.iter().enumerate().find_map(|(at, arg)| Some((at, option(arg)?))) {
            out.push([&[text], &args[at + 1..]].concat().join(" "));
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

/// Every simple command of a text, with those in `$(...)`, in `sh -c`, in `eval`, in `trap` and in the input of a shell. Each has
/// a word.
pub fn commands(text: &str) -> Vec<Part> {
    let mut out = Vec::new();
    collect(text, 0, &mut out);
    out
}

fn collect(text: &str, level: usize, out: &mut Vec<Part>) {
    let Some(script) = (level <= LEVELS).then(|| read(text).ok()).flatten() else {
        return split(text, out);
    };
    let mut inner = script.inner;
    for part in script.lines.into_iter().flatten().filter(|part| !part.words.is_empty()) {
        if let Some(shell) = part.words.iter().position(|word| base(word) == "eval" || SHELLS.contains(&base(word))) {
            let args = &part.words[shell + 1..];
            if base(&part.words[shell]) == "eval" {
                inner.push(args.join(" "));
                inner.extend(part.input.iter().cloned()); // `eval . /dev/stdin`
            } else {
                inner.extend(script_of(args).and_then(|at| args.get(at)).cloned());
                inner.extend(part.input.iter().cloned());
            }
        }
        inner.extend(run_by_builtin(&part));
        out.push(part);
    }
    for text in inner {
        collect(&text, level + 1, out);
    }
}

/// The texts in which [`filled`] finds each expansion of a text that cannot be read.
///
/// A `\` at the end of a line joins it to the next one, but not in a comment, behind another `\`, or after a fault, where the shell
/// starts anew. So the lines are joined in one text and apart in another. A backquote in quotes, in a comment or in a here-document
/// begins nothing, and then each one behind it pairs with the wrong one. So the first one is also left out: that is the only other
/// way to pair them.
fn pairings(text: &str) -> BTreeSet<String> {
    let mut texts = BTreeSet::from([text.to_string(), pattern!(r"\\+\n").replace_all(text, "\n").into()]);
    // The wrong one and a pair are three.
    for text in texts.clone().into_iter().filter(|text| text.matches('`').count() > 2) {
        for mark in [pattern!(r"(^|[^\\])`"), pattern!(r"()\\`")] {
            texts.insert(mark.replace(&text, "$1").into());
        }
    }
    texts
}

/// A text that cannot be read, in each way that the shell can take it. In the second one no `\` is left, so the lines are apart. In
/// the third one each part of a `{a,b}` is a word. Of a range such as `{h..k}` the first letter stays, because the program is the
/// first word. In the others each expansion is filled in: when no variable has a value, and when each has one.
pub fn ways(text: &str) -> Vec<String> {
    let text = pattern!(r"\{([A-Za-z])\.\.[^{}]*\}").replace_all(text, "$1");
    let mut ways = vec![joined(&text), joined(&text.replace('\\', "")), joined(&text.replace(['{', ',', '}'], " "))];
    for text in pairings(&text) {
        for put in [when_unset, when_set] {
            let (text, commands) = filled(&text, put);
            ways.push(joined(&[vec![text], commands].concat().join("\n")));
        }
    }
    ways
}

/// A text without what the shell takes away before it runs a word: `g'h'` is `gh`, and `${x:-gh}` and `$1gh` can be. A line that
/// begins with the name of a here-document is there a second time without it, because bash can run the rest.
fn joined(text: &str) -> String {
    let mut text = text.replace("\\\n", "");
    let names: BTreeSet<String> = pattern!(r#"(?:^|[^<])<<-?[ \t]*('[^'\n]+'|"[^"\n]+"|[^\s;&|()<>]+)"#)
        .captures_iter(&text)
        .map(|found| found[1].replace(['\'', '"', '\\'], ""))
        .filter(|name| !name.is_empty())
        .collect();
    let cut = |line: &str, name: &String| line.trim_start_matches('\t').strip_prefix(name.as_str()).map(str::to_string);
    let rest: Vec<String> = names.iter().flat_map(|name| text.lines().filter_map(move |line| cut(line, name))).collect();
    text = [vec![text], rest].concat().join("\n");
    let text = pattern!(r#"\$(['"])"#).replace_all(&text, "$1");
    let text = pattern!(r#"\$([0-9!@*?#$-]|[A-Za-z_]\w*(['"\\]))"#).replace_all(&text, " $2").replace(['\'', '"', '\\'], "");
    // The start of a command: `mapfile -C'gh x'`, `alias a='gh x'`, `. /dev/stdin <<<'gh x'`.
    let text = pattern!(r"(\s-[A-Za-z0-9]*?C|\balias\s+[^\s=]+=|<<<)").replace_all(&text, "$1 ");
    pattern!(r"\$\{\w+[^\w\s]+|[`}]").replace_all(&text, " ").into()
}

/// A text that cannot be read, split plainly rather than passed unread: once with a space for each quote, and in its [`ways`]. A `#`
/// in front can be the end of a word before it, and no comment.
fn split(text: &str, out: &mut Vec<Part>) {
    let mut found = BTreeSet::new();
    for text in [text.replace(['\'', '"', '`'], " ")].into_iter().chain(ways(text)) {
        for line in text.split([';', '&', '|', '(', ')', '\n']) {
            let words: Vec<String> = line.split_whitespace().skip_while(|word| word.starts_with('#')).map(str::to_string).collect();
            if !words.is_empty() && !found.contains(&words) {
                found.insert(words.clone());
                out.push(Part { words, ..Part::default() });
            }
        }
    }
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
    fn a_command_is_split_as_the_shell_does() {
        assert_eq!(
            words(r#"A=1 "b c"'d'\ e; f&&g||h | i & j"#),
            [vec!["A=1", "b cd e"], vec!["f"], vec!["g"], vec!["h"], vec!["i"], vec!["j"]]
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
        for text in ["a 'b", "a \"b", "a `b", "a $(b", "a <(b)", "a $'\\x67it'", "\"\\", &deep, &deeper] {
            assert!(read(text).is_err(), "{}", &text[..text.len().min(20)]);
        }
        assert_eq!(commands("a 'b; gh x").len(), 2, "it is still split");
    }

    #[test]
    fn a_text_in_braces_stays_one_word_and_ends_at_its_brace() {
        assert_eq!(words("a ${x:-b #c}d; e"), [vec!["a", "${x:-b #c}d"], vec!["e"]]);
        assert_eq!(words(r#"a "${x:-"b #c"}" ${#x[@]} ${x%'}'} ${x:-${y#\}}}; e"#).len(), 2);
        assert_eq!(read("${x:-$(y)} \"${x:-`z`}\"").expect("it can be read").inner, ["y", "z"]);
        assert_eq!(read("${x:- gh a}").expect("it can be read").inner, ["gh a"], "the shell runs it when x is empty");
        for text in ["${ gh a; }", "\"${ gh a; }\"", "${x:-a", "\"${x:-'a'}\"", "${x:-$'\\''}"] {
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
        assert!(["a {b,{c,d}}", "a {b,c}{d,e}", &format!("a {{{}}}", ",".repeat(100_000))].iter().all(|text| read(text).is_err()));
        assert_eq!(words("echo \"$(cat <<'E'\nx E\nE\n)\"\nls").len(), 2);
        assert_eq!(words("a >&2 2>&1 >&$x"), [["a"]]);
    }

    /// Whether `gh a` is one of its commands.
    fn calls(text: &str) -> bool {
        commands(text).iter().any(|part| matches!(&part.words[..], [gh, a, ..] if base(gh) == "gh" && a == "a"))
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
        let quoted = commands("cat \\1<<2\n$(gh a)\n2\n");
        assert!(quoted.iter().any(|part| part.words == ["gh", "a"]), "the text of this one is expanded");
    }

    /// Whether the guard of the session sees `gh a`, and whether that of the role does.
    fn seen(text: &str) -> (bool, bool) {
        let role = running(text).iter().any(|run| match run {
            Run::Gh(args) => args.first().is_some_and(|noun| noun == "a"),
            Run::Text(text) => pattern!(r"(^|\W)gh\s+a\b").is_match(text),
            _ => false,
        });
        let words = |part: &Part| part.words.windows(2).any(|two| base(&two[0]) == "gh" && two[1] == "a");
        (commands(text).iter().any(words), role)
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
            ("PS4='$(", ")'; set -x; :"),
            ("BASH_ENV='$(", ")' bash -c :"),
            ("x='$(", ")'; echo \"${x@P}\""),
            ("trap '", "' EXIT"),
            ("${x}trap -- '", "' EXIT"),
            ("alias a='", "'"),
            ("mapfile -C '", "' -c 1 a"),
            ("readarray -tC'", "' a"),
            ("compgen -C '", "' a"),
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
            assert!(read(&format!("{name} a")).is_err(), "{name}");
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

    #[test]
    fn a_harmless_text_near_these_can_still_be_read() {
        for text in [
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
            assert!(read(text).is_ok(), "{text}");
        }
        let message = commands("git -C . commit -F - <<'E'\ngh a\nE");
        assert_eq!(message.len(), 1, "a `.` that is a folder runs no input");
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

    #[test]
    fn a_name_is_found_behind_its_folder_and_an_empty_expansion() {
        for text in ["/usr/bin/gh a", "$(true)gh a", "`true`gh a", "${x}gh a", "$(true)/bin/${x}gh a"] {
            assert!(commands(text).iter().any(|part| base(&part.words[0]) == "gh"), "{text}");
        }
    }

    #[test]
    fn a_command_inside_another_is_found() {
        for text in [
            "x=$(gh a)",
            "echo `gh a`",
            "echo `echo \\`gh a\\``",
            "echo $(( 1 + $(gh a) ))",
            "a['$(gh a)']=1",
            "sh -c 'gh a'",
            "echo \"$(gh a)\"",
            "eval 'gh a'",
            "bash <<E\ngh a\nE",
            "env X=1 bash -lc 'gh a'",
            "(cd x; gh a)",
        ] {
            assert!(commands(text).iter().any(|part| part.words == ["gh", "a"]), "{text}");
        }
    }
}
