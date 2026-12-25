//! What a shell reads as commands from outside its own words: a pipe, the input of a group, or another file number.
//!
//! What is written there is read as commands, so a guard sees it. A source that the text does not show is refused.
use super::{CLOSERS, Part, SHELLS, Unsure, base, read_at, script_of};
use crate::running::{LEADS, PRINTS, is_assignment};
use crate::shell::names;

/// The words after which the commands of a group stand, which all get the input of the group.
pub(super) const OPENERS: [&str; 7] = ["{", "while", "until", "if", "for", "case", "select"];

/// Programs and words of the shell that put out nothing, or only what stands in their words and their written input.
const SHOWS: [&str; 15] =
    ["echo", "printf", "cat", "tee", ":", "true", "false", "cd", "read", "break", "continue", "set", "test", "for", "case"];

/// The program of a part, behind the words of the shell's grammar. None for the end of a group, and for `exec <<<...`.
fn program(words: &[String]) -> Option<usize> {
    let leads = |word: &str| LEADS.contains(&word) || CLOSERS.contains(&word) || is_assignment(word);
    words.iter().position(|word| !leads(word))
}

/// Where a shell, or a `.` of a file number, stands in a command.
fn shell_at(words: &[String]) -> Option<usize> {
    let names = names(words).0;
    let from_input = |at: usize| words.get(at + 1).is_some_and(|file| is_input(file));
    let is_one = |at: &usize| {
        let name = base(&words[*at]);
        SHELLS.contains(&name) || [".", "source"].contains(&words[*at].as_str()) && from_input(*at)
    };
    // `xargs` gives its input to the program as words.
    let named = names.iter().copied().take_while(|at| base(&words[*at]) != "xargs").find(is_one);
    // A program that a guard does not know, with a shell among its arguments.
    let handed = || {
        let last = *names.last()?;
        let known = PRINTS.contains(&base(&words[last])) || names.iter().any(|at| base(&words[*at]) == "xargs");
        (last + 1..words.len()).find(|at| !known && SHELLS.contains(&base(&words[*at])))
    };
    named.or_else(handed)
}

fn is_input(file: &str) -> bool {
    file.starts_with("/dev/") || file.starts_with("/proc/")
}

/// Whether a command takes commands from its input.
fn takes_commands(words: &[String], level: usize) -> bool {
    let Some(at) = shell_at(words) else { return false };
    let args = &words[at + 1..];
    if !SHELLS.contains(&base(&words[at])) {
        return true; // `. /dev/stdin`
    }
    if let Some(text) = script_of(args) {
        // `bash -c 'bash'` hands its input on. A text that cannot be read may do so.
        let inside = args.get(text).map(|text| read_at(text, level + 1));
        return inside.is_some_and(|read| {
            read.map_or(true, |script| script.lines.iter().flatten().any(|part| takes_commands(&part.words, level + 1)))
        });
    }
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let short = arg.starts_with('-') && !arg.starts_with("--");
        match arg.as_str() {
            "--version" | "--help" => return false,
            "-" => return true,
            "--" => return args.next().is_none_or(|file| is_input(file)),
            "--rcfile" | "--init-file" => _ = args.next(),
            _ if short && arg.contains('s') => return true,
            _ if (short || arg.starts_with('+')) && arg.ends_with(['o', 'O']) => _ = args.next(), // `-o pipefail`
            _ if arg.starts_with(['-', '+']) => {}
            file => return is_input(file),
        }
    }
    true
}

/// The texts that are written for a part, or in the words of one that puts them out.
fn written(part: &Part) -> Vec<String> {
    let mut out = part.input.clone();
    if let Some(at) = program(&part.words)
        && ["echo", "printf"].contains(&base(&part.words[at]))
    {
        let mut args: Vec<&String> = part.words[at + 1..].iter().skip_while(|arg| arg.starts_with('-')).collect();
        if base(&part.words[at]) == "printf" && args.first().is_some_and(|format| format.contains('%')) {
            args.remove(0);
        }
        out.extend(args.iter().map(|arg| arg.to_string()));
        out.push(args.into_iter().map(String::as_str).collect::<Vec<_>>().join(" "));
    }
    out
}

/// Whether all that a part puts out is in the text.
fn shows(part: &Part) -> bool {
    let Some(at) = program(&part.words) else { return true };
    let name = base(&part.words[at]);
    // `cat file` puts out what the text does not show.
    SHOWS.contains(&name) && (name != "cat" || part.words[at + 1..].iter().all(|arg| arg.starts_with('-')))
}

/// The texts that a shell of this script can get as commands from outside. `into_group` says that a pipe goes into a group.
pub(super) fn from_outside(parts: &[Part], lines: &[Vec<usize>], into_group: bool, level: usize) -> Result<Vec<String>, Unsure> {
    let takes: Vec<bool> = parts.iter().map(|part| takes_commands(&part.words, level)).collect();
    if !takes.contains(&true) {
        return Ok(Vec::new());
    }
    // What goes into a pipe in front of a shell, and whether a whole group does, whose commands are not told apart.
    let (mut piped, mut all) = (vec![false; parts.len()], into_group);
    for line in lines {
        let Some(last) = line.iter().rposition(|at| takes[*at] && !parts[*at].pattern) else { continue };
        for at in &line[..last] {
            piped[*at] = true;
            all |= program(&parts[*at].words).is_none();
        }
    }
    let mut out = Vec::new();
    for (at, part) in parts.iter().enumerate() {
        // The input of a group goes to a command in it, and that of `exec` to each one after it.
        // `exec` can stand behind a word that is empty when it runs: `$x exec 3<<<...`.
        let group = !part.input.is_empty() && (program(&part.words).is_none() || part.words.iter().any(|word| word == "exec"));
        if (all || piped[at]) && !takes[at] {
            if !shows(part) {
                return Err(Unsure::Input);
            }
            out.extend(written(part));
        } else if group {
            out.extend(part.input.iter().cloned());
        }
    }
    Ok(out)
}
