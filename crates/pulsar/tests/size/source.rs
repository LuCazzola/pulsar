//! The Rust sources of a folder of crates, read as tokens: which lines are code, tests or comments. The command `count` and
//! the check of `tests/size.rs` share this file. It is no compiler: it knows comments, strings and `#[cfg(test)]`, and no more.
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(PartialEq)]
pub enum Kind {
    Word,
    Text,
    Mark,
}

pub struct Token {
    pub kind: Kind,
    pub text: String,
    pub line: usize,
    /// In a test file, or in an item under `#[cfg(test)]` or `#[test]`.
    pub test: bool,
}

pub struct Source {
    pub path: PathBuf,
    pub tokens: Vec<Token>,
    /// For each line: whether it has code, a comment, and whether it is test code.
    lines: Vec<(bool, bool, bool)>,
}

pub struct Crate {
    pub name: String,
    pub sources: Vec<Source>,
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Count {
    pub code: usize,
    pub tests: usize,
    pub comments: usize,
}

impl Count {
    pub fn add(&mut self, other: Count) {
        self.code += other.code;
        self.tests += other.tests;
        self.comments += other.comments;
    }
}

impl Source {
    /// A line with code and a comment is a line of code. Empty lines count for nothing.
    pub fn count(&self) -> Count {
        let mut count = Count::default();
        for &(code, comment, test) in &self.lines {
            match (code, comment) {
                (true, _) if test => count.tests += 1,
                (true, _) => count.code += 1,
                (false, true) => count.comments += 1,
                _ => {}
            }
        }
        count
    }
}

/// Every crate under `root`, each with its `.rs` files, in the order of their names.
pub fn crates(root: &Path) -> Vec<Crate> {
    let mut folders: Vec<PathBuf> = entries(root).into_iter().filter(|path| path.join("Cargo.toml").is_file()).collect();
    folders.sort();
    folders.into_iter().map(read_crate).collect()
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    let listed = fs::read_dir(folder).unwrap_or_else(|error| panic!("cannot read {}: {error}", folder.display()));
    listed.map(|entry| entry.expect("an entry of a folder").path()).collect()
}

fn rust_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for path in entries(folder) {
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "target") {
                rust_files(&path, found);
            }
        } else if path.extension().is_some_and(|end| end == "rs") {
            found.push(path);
        }
    }
}

fn read_crate(folder: PathBuf) -> Crate {
    let name = folder.file_name().expect("a crate has a folder name").to_string_lossy().into_owned();
    let mut paths = Vec::new();
    rust_files(&folder, &mut paths);
    paths.sort();
    let mut sources = Vec::new();
    let mut test_files = BTreeSet::new();
    for path in paths {
        let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        let mut source = parse(path, &text);
        let outside_src = source.path.strip_prefix(&folder).is_ok_and(|inner| !inner.starts_with("src"));
        if outside_src {
            mark_test(&mut source, 0, usize::MAX);
        }
        test_files.extend(mark_test_items(&mut source));
        sources.push(source);
    }
    // A file that a test module names is test code too, and so is what that file names.
    let mut done = BTreeSet::new();
    while let Some(next) = test_files.difference(&done).next().cloned() {
        if let Some(source) = sources.iter_mut().find(|source| source.path == next) {
            mark_test(source, 0, usize::MAX);
            test_files.extend(mark_test_items(source));
        }
        done.insert(next);
    }
    Crate { name, sources }
}

fn mark_test(source: &mut Source, first: usize, last: usize) {
    for token in source.tokens.iter_mut().filter(|token| (first..=last).contains(&token.line)) {
        token.test = true;
    }
    for (_, line) in source.lines.iter_mut().enumerate().filter(|(at, _)| (first..=last).contains(at)) {
        line.2 = true;
    }
}

/// Marks each item under a test attribute, and gives the files that such an item, or a whole test file, takes in.
pub fn mark_test_items(source: &mut Source) -> Vec<PathBuf> {
    let mut spans = Vec::new();
    for at in 0..source.tokens.len() {
        if let Some(after) = test_attribute(&source.tokens, at) {
            let end = item_end(&source.tokens, after);
            spans.push((source.tokens[at].line, source.tokens[end].line));
        }
    }
    for (first, last) in spans {
        mark_test(source, first, last);
    }
    let folder = source.path.parent().expect("a file is in a folder");
    let stem = source.path.file_stem().expect("a Rust file has a name");
    let below = if ["lib", "main", "mod"].iter().any(|name| stem == *name) { folder.to_owned() } else { folder.join(stem) };
    let tokens = &source.tokens;
    let mut taken = Vec::new();
    for (at, token) in tokens.iter().enumerate().filter(|(_, token)| token.test) {
        let word = |step: usize| tokens.get(at + step).map_or("", |token| token.text.as_str());
        if token.text == "mod" && word(2) == ";" {
            taken.push(below.join(format!("{}.rs", word(1))));
            taken.push(below.join(word(1)).join("mod.rs"));
        } else if token.text == "include" && word(1) == "!" {
            taken.push(folder.join(word(3)));
        }
    }
    taken
}

/// When a `#[test]` or a `#[cfg(test)]` starts at `at`, the place of the token after it.
fn test_attribute(tokens: &[Token], at: usize) -> Option<usize> {
    if tokens[at].text != "#" || tokens.get(at + 1)?.text != "[" {
        return None;
    }
    let end = closing(tokens, at + 1);
    let inside: Vec<&str> = tokens[at + 2..end].iter().map(|token| token.text.as_str()).collect();
    let test = inside == ["test"] || (inside.first() == Some(&"cfg") && inside.contains(&"test") && !inside.contains(&"not"));
    test.then_some(end + 1)
}

/// The bracket that closes the one at `open`, or the last token.
fn closing(tokens: &[Token], open: usize) -> usize {
    let mut depth = 0;
    for (at, token) in tokens.iter().enumerate().skip(open) {
        match (&token.kind, token.text.as_str()) {
            (Kind::Mark, "(" | "[" | "{") => depth += 1,
            (Kind::Mark, ")" | "]" | "}") => {
                depth -= 1;
                if depth == 0 {
                    return at;
                }
            }
            _ => {}
        }
    }
    tokens.len() - 1
}

/// Where the item that starts at `at` ends: at its `;`, or at the bracket that closes its body.
fn item_end(tokens: &[Token], mut at: usize) -> usize {
    while at < tokens.len() {
        match (&tokens[at].kind, tokens[at].text.as_str()) {
            (Kind::Mark, "{") => return closing(tokens, at),
            (Kind::Mark, "(" | "[") => at = closing(tokens, at),
            (Kind::Mark, ";") => return at,
            _ => {}
        }
        at += 1;
    }
    tokens.len() - 1
}

pub fn parse(path: PathBuf, text: &str) -> Source {
    let chars: Vec<char> = text.chars().collect();
    let mut lines = vec![(false, false, false); text.lines().count() + 2];
    let mut tokens = Vec::new();
    let (mut at, mut line) = (0, 1);
    let ahead = |at: usize| chars.get(at).copied().unwrap_or('\0');
    let word = |c: char| c.is_alphanumeric() || c == '_';
    while at < chars.len() {
        let (start, first_line, c) = (at, line, chars[at]);
        if c.is_whitespace() {
            line += usize::from(c == '\n');
            at += 1;
            continue;
        }
        let mut token = None;
        let mut comment = false;
        if c == '/' && ahead(at + 1) == '/' {
            comment = true;
            while at < chars.len() && chars[at] != '\n' {
                at += 1;
            }
        } else if c == '/' && ahead(at + 1) == '*' {
            comment = true;
            let mut depth = 0;
            while at < chars.len() {
                match (chars[at], ahead(at + 1)) {
                    ('/', '*') => (depth, at) = (depth + 1, at + 2),
                    ('*', '/') => (depth, at) = (depth - 1, at + 2),
                    _ => at += 1,
                }
                if depth == 0 {
                    break;
                }
            }
        } else if let Some((body, end)) = quoted(&chars, at) {
            token = Some((Kind::Text, body));
            at = end;
        } else if c == '\'' && (ahead(at + 1) == '\\' || ahead(at + 2) == '\'') {
            at += if ahead(at + 1) == '\\' { 3 } else { 2 };
            while at < chars.len() && chars[at] != '\'' {
                at += 1;
            }
            at += 1;
            token = Some((Kind::Mark, "'".to_owned()));
        } else if word(c) {
            while word(ahead(at)) {
                at += 1;
            }
            token = Some((Kind::Word, chars[start..at].iter().collect()));
        } else {
            at += 1;
            token = Some((Kind::Mark, c.to_string()));
        }
        // Each line that the piece covers with more than space gets its kind.
        for piece in chars[start..at.min(chars.len())].split(|&c| c == '\n') {
            if piece.iter().any(|c| !c.is_whitespace()) {
                if comment {
                    lines[line].1 = true;
                } else {
                    lines[line].0 = true;
                }
            }
            line += 1;
        }
        line -= 1;
        if let Some((kind, text)) = token {
            tokens.push(Token { kind, text, line: first_line, test: false });
        }
    }
    Source { path, tokens, lines }
}

/// A string that starts at `at`, plain, raw or of bytes: what is in it, and the place after it.
fn quoted(chars: &[char], at: usize) -> Option<(String, usize)> {
    let mut open = at;
    while open < at + 2 && matches!(chars.get(open), Some('b' | 'c' | 'r')) {
        open += 1;
    }
    let raw = chars[at..open].contains(&'r');
    let mut hashes = 0;
    while raw && chars.get(open) == Some(&'#') {
        (open, hashes) = (open + 1, hashes + 1);
    }
    if chars.get(open) != Some(&'"') {
        return None;
    }
    let mut end = open + 1;
    while end < chars.len() {
        if !raw && chars[end] == '\\' {
            end += 2;
            continue;
        }
        if chars[end] == '"' && (1..=hashes).all(|step| chars.get(end + step) == Some(&'#')) {
            break;
        }
        end += 1;
    }
    let body = chars[open + 1..end.min(chars.len())].iter().collect();
    Some((body, (end + 1 + hashes).min(chars.len())))
}
