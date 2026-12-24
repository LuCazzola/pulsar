//! Reading a shell command: its simple commands, and the commands inside it. Text only: nothing runs here.
//!
//! One reader serves all guards. What has a form that it does not know is [`Unsure`], and then a guard takes the whole text as
//! something that may run.
use crate::pattern;

/// How deep quotes and brackets may lie in each other, and commands in commands.
const DEEPEST: usize = 40;
pub const LEVELS: usize = 5;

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
            Some(b'$') if mark == b'"' && text.get(at + 1) == Some(&b'(') => at = paren_end(text, at + 1, depth + 1)?,
            Some(_) => at += 1,
        }
    }
}

/// The index after the `)` that closes the `(` at `at`.
fn paren_end(text: &[u8], mut at: usize, depth: usize) -> Result<usize, Unsure> {
    let (mut open, mut waiting) = (0_usize, Vec::new());
    while let Some(c) = text.get(at) {
        match c {
            b'\\' => at += 2,
            b'\'' | b'"' | b'`' => at = quoted_end(text, at, depth + 1)?,
            b'<' if text[at..].starts_with(b"<<<") => at += 3,
            b'<' if text[at..].starts_with(b"<<") => match heredoc(text, at) {
                Some((name, tabs, end)) => {
                    waiting.push((name, tabs));
                    at = end;
                }
                None => at += 2,
            },
            b'\n' => {
                at += 1;
                for (name, tabs) in waiting.drain(..) {
                    at = body(text, at, name, tabs).1;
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

/// The name of the here-document that `<<` at `at` begins, whether its lines lose their tabs, and the index after the name.
fn heredoc(text: &[u8], at: usize) -> Option<(&[u8], bool, usize)> {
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
    (long > 0 && closed).then(|| (&text[at..end], tabs, end + usize::from(mark.is_some())))
}

/// The end of the text of a here-document that starts at `at`, and the index after its last line.
fn body(text: &[u8], at: usize, name: &[u8], tabs: bool) -> (usize, usize) {
    let mut line = at.min(text.len());
    while line < text.len() {
        let end = text[line..].iter().position(|c| *c == b'\n').map_or(text.len(), |long| line + long);
        let start = line + if tabs { text[line..end].iter().take_while(|c| **c == b'\t').count() } else { 0 };
        if &text[start..end] == name {
            return (line.saturating_sub(1).max(at), (end + 1).min(text.len()));
        }
        line = end + 1;
    }
    (text.len(), text.len())
}

/// The commands in `$(...)` and backquotes of a text that the shell expands.
fn commands_in(text: &str, found: &mut Vec<String>) -> Result<(), Unsure> {
    let (bytes, mut at) = (text.as_bytes(), 0);
    while let Some(c) = bytes.get(at) {
        at = match c {
            b'\\' => at + 2,
            b'$' if bytes.get(at + 1) == Some(&b'(') => {
                let end = paren_end(bytes, at + 1, 0)?;
                found.push(text[at + 2..end - 1].into());
                end
            }
            b'`' => {
                let end = quoted_end(bytes, at, 0)?;
                found.push(text[at + 1..end - 1].into());
                end
            }
            _ => at + 1,
        }
    }
    Ok(())
}

/// A text in double quotes as the program gets it.
fn unescaped(text: &str) -> String {
    let (mut out, mut signs) = (String::new(), text.chars().peekable());
    while let Some(c) = signs.next() {
        match signs.peek().copied().filter(|_| c == '\\') {
            Some('\n') => drop(signs.next()),
            Some(next @ ('"' | '\\' | '$' | '`')) => {
                signs.next();
                out.push(next);
            }
            _ => out.push(c),
        }
    }
    out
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
    /// The redirection that takes the next word.
    want: &'static str,
    waiting: Vec<Waiting>,
}

const REDIRECTIONS: [&str; 10] = ["<<<", "<<-", "<<", ">>", ">|", ">&", "<&", "<>", "<", ">"];

impl Reader {
    fn add(&mut self, text: &str) {
        self.word.get_or_insert_default().push_str(text);
    }

    fn end_word(&mut self) {
        let Some(word) = self.word.take() else { return };
        let quoted = std::mem::take(&mut self.quoted);
        match std::mem::take(&mut self.want) {
            "" => self.now.words.push(word),
            "<<<" => self.now.input.push(word),
            want @ ("<<" | "<<-") => {
                self.waiting.push(Waiting { part: self.parts.len(), name: word, tabs: want == "<<-", plain: quoted });
            }
            "<" | "<&" => {}
            ">&" if word == "-" || word.bytes().all(|c| c.is_ascii_digit()) => {} // to another output, and to no file
            _ => self.now.writes.push(word),
        }
    }

    fn end_part(&mut self, piped: bool) {
        self.end_word();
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
    }
}

/// The simple commands of a text.
pub fn read(text: &str) -> Result<Script, Unsure> {
    let bytes = text.as_bytes();
    let (mut to, mut inner, mut at) = (Reader::default(), Vec::new(), 0);
    while let Some(c) = bytes.get(at) {
        let next = bytes.get(at + 1);
        match c {
            b'\\' => {
                let sign = text[at + 1..].chars().next();
                if sign != Some('\n') {
                    to.add(sign.map(String::from).as_deref().unwrap_or(""));
                    to.quoted = true;
                }
                at += 1 + sign.map_or(0, char::len_utf8);
            }
            b'\'' => {
                let end = quoted_end(bytes, at, 0)?;
                let inside = &text[at + 1..end - 1];
                if to.word.as_ref().is_some_and(|word| word.ends_with('$')) && inside.contains('\\') {
                    return Err(Unsure); // $'...' can spell any text
                }
                to.add(inside);
                to.quoted = true;
                at = end;
            }
            b'"' => {
                let end = quoted_end(bytes, at, 0)?;
                let inside = &text[at + 1..end - 1];
                commands_in(inside, &mut inner)?;
                to.add(&unescaped(inside));
                to.quoted = true;
                at = end;
            }
            b'$' if next == Some(&b'(') => {
                let end = paren_end(bytes, at + 1, 0)?;
                inner.push(text[at + 2..end - 1].into());
                to.add("$()");
                at = end;
            }
            b'`' => {
                let end = quoted_end(bytes, at, 0)?;
                inner.push(text[at + 1..end - 1].into());
                to.add("$()");
                at = end;
            }
            b'<' | b'>' if next == Some(&b'(') => return Err(Unsure), // one command reads the output of another as a file
            b'<' | b'>' => {
                if to.word.as_ref().is_some_and(|word| !word.is_empty() && word.bytes().all(|c| c.is_ascii_digit())) {
                    to.word = None; // the number of an output
                }
                to.end_word();
                let want = REDIRECTIONS.into_iter().find(|one| text[at..].starts_with(one)).ok_or(Unsure)?;
                to.want = want;
                at += want.len();
            }
            b'#' if to.word.is_none() => at += bytes[at..].iter().position(|c| *c == b'\n').unwrap_or(bytes.len() - at),
            b'\n' => {
                to.end_part(false);
                at += 1;
                for one in std::mem::take(&mut to.waiting) {
                    let (end, after) = body(bytes, at, one.name.as_bytes(), one.tabs);
                    let inside = &text[at.min(end)..end];
                    if !one.plain {
                        commands_in(inside, &mut inner)?;
                    }
                    to.parts[one.part].input.push(inside.into());
                    at = after;
                }
            }
            b'&' if next == Some(&b'>') => {
                to.end_word();
                at += 1;
            }
            b'|' if next != Some(&b'|') => {
                to.end_part(true);
                at += if next == Some(&b'&') { 2 } else { 1 };
            }
            b'|' => {
                to.end_part(false);
                at += 2;
            }
            b';' | b'&' | b'(' | b')' => {
                to.end_part(false);
                at += 1;
            }
            b' ' | b'\t' => {
                to.end_word();
                at += 1;
            }
            _ => {
                let long = text[at..].chars().next().map_or(1, char::len_utf8);
                to.add(&text[at..at + long]);
                at += long;
            }
        }
    }
    to.end_part(false);
    let Reader { parts, lines, .. } = to;
    Ok(Script { lines: lines.into_iter().map(|line| line.into_iter().map(|at| parts[at].clone()).collect()).collect(), inner })
}

/// The name of a program without its folder.
pub fn base(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

pub const SHELLS: [&str; 7] = ["sh", "bash", "dash", "zsh", "ksh", "ash", "fish"];

/// Where the text of `sh -c <text>` stands in the arguments of a shell.
pub fn script_of(args: &[String]) -> Option<usize> {
    let is = |word: &String| word.strip_prefix('-').is_some_and(|on| on.ends_with('c') && on.bytes().all(|c| c.is_ascii_alphabetic()));
    args.iter().position(is).map(|at| at + 1)
}

/// Every simple command of a text, with those in `$(...)`, in `sh -c`, in `eval` and in the input of a shell. Each has a word.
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
            } else {
                inner.extend(script_of(args).and_then(|at| args.get(at)).cloned());
                inner.extend(part.input.iter().cloned());
            }
        }
        out.push(part);
    }
    for text in inner {
        collect(&text, level + 1, out);
    }
}

/// A text that cannot be read, split plainly rather than passed unread.
fn split(text: &str, out: &mut Vec<Part>) {
    let (text, mut part) = (text.replace(['\'', '"', '`'], " "), Part::default());
    for word in pattern!(r"[;&|()\n]+|[^\s;&|()]+").find_iter(&text).map(|found| found.as_str()) {
        if word.starts_with([';', '&', '|', '(', ')', '\n']) {
            out.extend(Some(std::mem::take(&mut part)).filter(|part| !part.words.is_empty()));
        } else {
            part.words.push(word.into());
        }
    }
    out.extend(Some(part).filter(|part| !part.words.is_empty()));
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(words("").is_empty() && words("  \n;;").is_empty());
    }

    #[test]
    fn a_here_document_ends_at_its_own_line_and_nowhere_else() {
        let script = read("cat <<A <<-'B' >f\n A\nx $(y)\nA\n\tz $(w)\n\tB\nls").expect("it can be read");
        let parts: Vec<Part> = script.lines.into_iter().flatten().collect();
        assert_eq!((&parts[0].input[..], &parts[0].writes[..]), (&[" A\nx $(y)".into(), "\tz $(w)".into()][..], &["f".into()][..]));
        assert_eq!((&parts[1].words[..], &script.inner[..]), (&["ls".into()][..], &["y".into()][..]));
        assert_eq!(words("cat <<A\nA\nls"), [["cat"], ["ls"]], "one with no line");
        assert_eq!(words("cat <<A\nls"), [["cat"]], "one with no end");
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
    fn no_text_brings_the_reader_down() {
        let signs = [
            "'", "\"", "`", "$(", ")", "(", "\\", "\n", "<<", "<<-", "<<<", "A", "é", " ", ";", "|", "&", ">", "<", "#", "$", "\t",
            "sh -c ",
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
    fn a_command_inside_another_is_found() {
        for text in [
            "x=$(gh a)",
            "echo `gh a`",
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
