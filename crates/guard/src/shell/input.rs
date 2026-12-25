//! What a shell reads as commands from outside its own words: a pipe, the input of a group, or another file number.
//!
//! All of it must be written in the call, with no variable, no pattern and no file in it, and it is read as commands, so a guard
//! sees it. Any other input is refused.
use super::{CLOSERS, Part, Unsure, base, is_shell, last_part, lock_script, read_at, run_by_builtin, script_of};
use crate::running::{LEADS, PRINTS, is_assignment};
use crate::shell::names;

/// The words after which the commands of a group stand, which all get the input of the group.
pub(super) const OPENERS: [&str; 7] = ["{", "while", "until", "if", "for", "case", "select"];

/// Programs that only look up the name of another one.
const LOOKS_UP: [&str; 5] = ["pgrep", "pkill", "pidof", "which", "man"];

/// Programs and words of the shell that put out nothing, or only what stands in their words and their written input.
/// `cd` is none of them: `cd -`, and `cd` with `CDPATH`, put out the name of a folder.
const SHOWS: [&str; 14] = ["echo", "printf", "cat", "tee", ":", "true", "false", "read", "break", "continue", "set", "test", "for", "case"];

/// The program of a part, behind the words of the shell's grammar. None for the end of a group, and for `exec <<<...`.
fn program(words: &[String]) -> Option<usize> {
    let leads = |word: &str| LEADS.contains(&word) || CLOSERS.contains(&word) || is_assignment(word);
    words.iter().position(|word| !leads(word))
}

/// Where a shell, or a `.` of an input, stands in a command.
fn shell_at(words: &[String]) -> Option<usize> {
    let names = names(words).0;
    let is_one = |at: &usize| {
        let dot = [".", "source"].contains(&words[*at].as_str()) && words.get(at + 1).is_some_and(|file| !is_file(file));
        is_shell(&words[*at]) || dot
    };
    // `xargs` gives its input to the program as words.
    let named = names.iter().copied().take_while(|at| base(&words[*at]) != "xargs").find(is_one);
    // A program that a guard does not know, with a shell among its arguments.
    let handed = || {
        let last = *names.last()?;
        let name = base(&words[last]);
        let known = PRINTS.contains(&name) || LOOKS_UP.contains(&name) || names.iter().any(|at| base(&words[*at]) == "xargs");
        (last + 1..words.len()).find(|at| !known && is_shell(&words[*at]))
    };
    named.or_else(handed)
}

/// A word without its expansions: what stands there whatever they give.
fn unexpanded(word: &str) -> String {
    let (mut out, mut rest) = (String::new(), word.chars().peekable());
    while let Some(c) = rest.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        if rest.peek().is_some_and(|next| *next == '{' || *next == '(') {
            let mut depth = 0_usize;
            for next in rest.by_ref() {
                match next {
                    '{' | '(' => depth += 1,
                    '}' | ')' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                if depth == 0 {
                    break;
                }
            }
        } else if rest.next_if(|next| next.is_ascii_digit() || "@*#?$!-".contains(*next)).is_none() {
            while rest.next_if(|next| next.is_alphanumeric() || *next == '_').is_some() {}
        }
    }
    out
}

/// Whether a word can be empty, or anything: it is all expansions, or a pattern, or the name that `find` puts in for `{}`.
/// The reader ends a word at a `(`, so `@(`, `+(` and `!(` leave their first sign at its end.
fn is_open(word: &str) -> bool {
    let pattern = word.contains(['*', '?', '[']) || word.contains("{}") || word.len() > 1 && word.ends_with(['@', '+', '!']);
    !word.is_empty() && (unexpanded(word).is_empty() || pattern)
}

/// Whether a word surely names a file that is not an input of the process. The folder says nothing, because a `cd` can have gone
/// anywhere: `cd /dev; bash stdin`. So the last part of the name decides.
fn is_file(word: &str) -> bool {
    let (part, letters) = last_part(word);
    // `~`, `~+` and `~-` are the value of a variable.
    if is_open(word) || part == word && word.starts_with('~') {
        return false;
    }
    let number = letters.chars().all(|c| c.is_ascii_digit()); // a file number, in `/dev/fd`
    let streams = ["stdin", "stdout", "stderr"];
    if part.contains('$') {
        let fits = |name: &&str| {
            let mut rest = name.chars();
            letters.chars().all(|letter| rest.any(|c| c == letter))
        };
        return !number && !streams.iter().any(fits);
    }
    !streams.contains(&part) && (part.is_empty() || !number)
}

/// The signs that stand for a word of the input, as the options of `xargs` name them: `-I %`, `-tI%`, `-i%` and `--repl=%`.
fn places(options: &[String]) -> Vec<&str> {
    let place = |at: usize| {
        let option = options[at].strip_prefix('-')?;
        if let Some(long) = option.strip_prefix('-') {
            return long.split_once('=').filter(|(name, _)| "replace".starts_with(name)).map(|(_, value)| value);
        }
        let sign = option.find(['I', 'i'])?;
        let joined = &option[sign + 1..];
        let next = joined.is_empty() && option[sign..].starts_with('I');
        if next { options.get(at + 1).map(String::as_str) } else { Some(joined) }
    };
    (0..options.len()).filter_map(place).filter(|place| !place.is_empty()).chain(["{}"]).collect()
}

/// Whether `xargs` or `parallel` makes commands of its input: `xargs sh -c`, or `parallel` with no program of its own.
fn makes_commands(words: &[String]) -> bool {
    let names = names(words).0;
    if names.last().is_some_and(|last| base(&words[*last]) == "parallel") {
        return true;
    }
    let Some(from) = names.iter().copied().find(|at| ["xargs", "parallel"].contains(&base(&words[*at]))) else { return false };
    // Also the words behind the shell: the sign of `-I` can be the name of one. A place too many only refuses more.
    let places = places(&words[from + 1..]);
    let has_place = |text: &String| places.iter().any(|place| text.contains(place));
    (from + 1..words.len()).filter(|at| is_shell(&words[*at])).any(|at| {
        let args = &words[at + 1..];
        match script_of(args) {
            // With nothing behind `-c`, or with the place of a word in it, the text is the input.
            Some(text) => args.get(text).is_none_or(has_place),
            // Words of the input come behind the shell. With no file in front of them, they are its options, such as `-c`.
            // `bash -n` runs nothing, so there the words are files that it only reads.
            None => {
                let no_exec = |arg: &String| arg.starts_with('-') && !arg.starts_with("--") && arg.contains('n');
                let no_file = args.iter().all(|arg| arg.starts_with(['-', '+']) || has_place(arg));
                reads_input(args) || no_file && !args.iter().any(no_exec)
            }
        }
    })
}

/// Whether `env -S` makes words, a shell and its options among them, of one text.
fn splits_a_string(words: &[String]) -> bool {
    let is_option =
        |word: &String| word.starts_with("--split-string") || word.starts_with('-') && !word.starts_with("--") && word.contains('S');
    names(words).0.iter().any(|at| base(&words[*at]) == "env") && words.iter().any(is_option)
}

/// Whether a shell reads a file of commands in front of its text or its script, which can be its input.
fn has_a_start_file(words: &[String]) -> bool {
    let is_option = |two: &[String]| ["--rcfile", "--init-file"].contains(&two[0].as_str()) && !is_file(&two[1]);
    words.iter().any(|word| is_shell(word)) && words.windows(2).any(is_option)
}

/// Whether a call names an input as the start file of a shell: `BASH_ENV`, and `ENV` for an interactive `sh`.
fn sets_a_start_file(parts: &[Part]) -> bool {
    let shell = || parts.iter().any(|part| shell_at(&part.words).is_some());
    let words = || parts.iter().flat_map(|part| &part.words);
    words().filter_map(|word| word.split_once('=')).any(|(name, file)| {
        // `ENV=$stage make` is an ordinary call, so `ENV` counts only where a shell stands.
        (name == "BASH_ENV" || name == "ENV" && shell()) && !is_file(file)
    })
}

/// Whether a command takes commands from its input.
fn takes_commands(words: &[String], level: usize) -> bool {
    // `bash -c 'bash'` hands its input on. A text that cannot be read may do so.
    let hands_on = |text: &String| {
        let read = read_at(text, level + 1);
        read.map_or(true, |script| script.lines.iter().flatten().any(|part| takes_commands(&part.words, level + 1)))
    };
    // Most commands have none of these words, and each look for a name takes time.
    let may = |word: &String| is_shell(word) || [".", "source", "flock", "xargs", "parallel", "trap", "env"].contains(&base(word));
    if !words.iter().any(may) {
        return false;
    }
    if let Some(text) = lock_script(words) {
        return hands_on(text);
    }
    if makes_commands(words) || splits_a_string(words) || has_a_start_file(words) {
        return true;
    }
    // `trap bash EXIT` starts it later, with the input that the command has there.
    if names(words).0.iter().any(|at| base(&words[*at]) == "trap")
        && run_by_builtin(&Part { words: words.to_vec(), ..Part::default() }).iter().any(hands_on)
    {
        return true;
    }
    let Some(at) = shell_at(words) else { return false };
    let args = &words[at + 1..];
    if !is_shell(&words[at]) {
        return true; // `. /dev/stdin`
    }
    if let Some(text) = script_of(args) {
        return args.get(text).is_some_and(hands_on);
    }
    reads_input(args)
}

/// Whether a shell with these arguments, and no `-c`, can read its commands from its input. Both guards ask here.
pub(crate) fn reads_input(args: &[String]) -> bool {
    // With `-n` it runs nothing, so then an open word behind it is taken for the script.
    let mut no_exec = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if is_open(arg) {
            return !no_exec; // it can be empty, or `-s`
        }
        let short = arg.starts_with('-') && !arg.starts_with("--");
        no_exec = (no_exec || short && arg.contains('n')) && !arg.starts_with('+');
        match arg.as_str() {
            "--version" | "--help" => return false,
            // The end of `find -exec`, and no script.
            ";" | "+" => return !no_exec,
            "-" => return !no_exec,
            "--" => return !no_exec && args.next().is_none_or(|file| !is_file(file)),
            _ if short && arg.contains('s') => return !no_exec,
            "--rcfile" | "--init-file" => {
                if args.next().is_some_and(|value| is_open(value)) {
                    return !no_exec;
                }
            }
            _ if (short || arg.starts_with('+')) && arg.ends_with(['o', 'O']) => {
                // `-o pipefail`
                if args.next().is_some_and(|value| is_open(value)) {
                    return !no_exec;
                }
            }
            _ if arg.starts_with(['-', '+']) => {}
            file => return !no_exec && !is_file(file),
        }
    }
    !no_exec
}

/// A text as `printf` or `echo -e` puts it out. A sign that is spelled by its number can be any, so it is refused.
pub(crate) fn interpreted(text: &str) -> Result<String, Unsure> {
    let (mut out, mut rest) = (String::new(), text.chars());
    while let Some(c) = rest.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match rest.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some('x' | 'u' | 'U' | 'c' | '0'..='7') => return Err(Unsure::Input),
            next => out.extend(['\\'].into_iter().chain(next)),
        }
    }
    Ok(out)
}

/// What a part puts out.
struct Written {
    texts: Vec<String>,
    /// It is `echo` or `printf`, or has an input, and so puts something out.
    emits: bool,
    /// Its output has no new line at its end, so the next one goes on in the same line.
    unterminated: bool,
}

/// The texts that are written for a part, or in the words of one that puts them out.
fn written(part: &Part) -> Result<Written, Unsure> {
    if part.hidden_input {
        return Err(Unsure::Input);
    }
    let mut out = Written { texts: part.input.clone(), emits: !part.input.is_empty(), unterminated: false };
    let Some(at) = program(&part.words) else { return Ok(out) };
    let name = base(&part.words[at]);
    if !["echo", "printf"].contains(&name) {
        return Ok(out);
    }
    if part.hidden.iter().any(|word| *word > at) {
        return Err(Unsure::Input);
    }
    let mut args: Vec<&str> = part.words[at + 1..].iter().map(String::as_str).collect();
    out.emits = true;
    if name == "echo" {
        let is_option = |arg: &&&str| arg.len() > 1 && arg.starts_with('-') && arg[1..].bytes().all(|c| b"neE".contains(&c));
        let options = args.iter().take_while(is_option).count();
        out.unterminated = args[..options].iter().any(|option| option.contains('n'));
        args.drain(..options);
        let joined = args.join(" ");
        let read = interpreted(&joined)?;
        if read != joined {
            out.texts.push(read);
        }
        out.texts.extend(args.iter().map(|arg| arg.to_string()));
        out.texts.push(joined);
        return Ok(out);
    }
    match args.first() {
        Some(&"--") => _ = args.remove(0),
        Some(&"-v") => return Ok(out), // into a variable
        Some(option) if option.len() > 1 && option.starts_with('-') => return Err(Unsure::Input),
        _ => {}
    }
    if args.is_empty() {
        return Ok(out);
    }
    let format = args.remove(0);
    if format.contains('%') {
        // Each word as it is: one alone, or each on its line.
        out.unterminated = format == "%s";
        if !(format == "%s\\n" || format == "%s" && args.len() <= 1) {
            return Err(Unsure::Input);
        }
    } else {
        // `printf` takes the `\` out of `\"` and of other signs, so only those that `interpreted` knows may stand there.
        let mut signs = format.split('\\').skip(1);
        while let Some(sign) = signs.next() {
            if sign.is_empty() {
                signs.next(); // `\\`
            } else if !sign.starts_with(['n', 't']) {
                return Err(Unsure::Input);
            }
        }
        let format = interpreted(format)?;
        out.unterminated = !format.ends_with('\n');
        out.texts.push(format);
    }
    out.texts.extend(args.iter().map(|arg| arg.to_string()));
    out.texts.push(args.join(" "));
    Ok(out)
}

/// Whether all that a part puts out is in the text.
fn shows(part: &Part) -> bool {
    let Some(at) = program(&part.words) else { return true };
    let name = base(&part.words[at]);
    let args = &part.words[at + 1..];
    match name {
        // `cat file` and `cat < file` put out what the text does not show, and `set` alone all variables.
        "cat" => !part.from_file && args.iter().all(|arg| arg.starts_with('-')),
        "tee" => !part.from_file,
        "set" => !args.is_empty(),
        _ => SHOWS.contains(&name),
    }
}

/// Whether the error messages of a part can repeat no word of the call. `echo`, `printf` and the end of a group have none.
fn is_quiet(part: &Part) -> bool {
    // A redirection that fails names its file.
    let no_file = !part.from_file && part.writes.iter().all(|file| file.starts_with("/dev/"));
    let Some(at) = program(&part.words) else {
        return no_file && part.words.iter().all(|word| word == "{" || CLOSERS.contains(&word.as_str()));
    };
    let option = part.words.get(at + 1).is_some_and(|arg| arg.starts_with('-'));
    no_file && (base(&part.words[at]) == "echo" || base(&part.words[at]) == "printf" && !option)
}

/// What stands around the parts of a script.
pub(super) struct Around {
    /// A pipe goes into a group.
    pub into_group: bool,
    /// It defines a function.
    pub defines: bool,
}

/// Whether a command in `$(...)`, or in one of those in it, takes commands from its input, which is that of the command around it.
fn takes_inside(inner: &[String], level: usize) -> bool {
    level < super::LEVELS
        // A shell has one of these in its call, and reading each text once more costs time.
        && inner.iter().filter(|text| ["sh", "SH", ".", "source", "parallel"].iter().any(|sign| text.contains(sign))).any(|text| {
            read_at(text, level + 1).is_ok_and(|script| {
                script.lines.iter().flatten().any(|part| takes_commands(&part.words, level + 1))
                    || takes_inside(&script.inner, level + 1)
            })
        })
}

/// The texts that a shell of this script can get as commands from outside.
pub(super) fn from_outside(
    parts: &[Part],
    lines: &[Vec<usize>],
    inner: &[String],
    around: Around,
    level: usize,
) -> Result<Vec<String>, Unsure> {
    if sets_a_start_file(parts) {
        return Err(Unsure::Input);
    }
    let takes: Vec<bool> = parts.iter().map(|part| takes_commands(&part.words, level)).collect();
    let any = takes.contains(&true);
    // A shell in a function or in `$(...)` can get the input of any command, so then each input counts.
    let fed = lines.iter().any(|line| line.len() > 1) || around.into_group || parts.iter().any(|part| !part.input.is_empty());
    let unplaced = around.defines && any || fed && takes_inside(inner, level);
    if !any && !unplaced {
        return Ok(Vec::new());
    }
    // Anybody can write into the pipe of a `coproc`.
    if parts.iter().any(|part| part.words.iter().any(|word| word == "coproc")) {
        return Err(Unsure::Input);
    }
    // What goes into a pipe in front of a shell, and whether a whole group does, whose commands are not told apart.
    let (mut piped, mut all) = (vec![false; parts.len()], around.into_group);
    for line in lines {
        let shell = line.iter().rposition(|at| takes[*at] && !parts[*at].pattern);
        let Some(last) = (if unplaced { line.len().checked_sub(1) } else { shell }) else { continue };
        for at in &line[..last] {
            piped[*at] = true;
            all |= program(&parts[*at].words).is_none();
        }
    }
    // A file that is the input of a group, or of `exec`, is that of a `cat` in it with no pipe in front.
    let of_a_group = |part: &Part| program(&part.words).is_none() || part.words.iter().any(|word| word == "exec");
    let file_around = parts.iter().any(|part| part.from_file && of_a_group(part));
    let mut firsts = vec![false; parts.len()];
    lines.iter().filter_map(|line| line.first()).for_each(|at| firsts[*at] = true);
    let (mut out, mut emitters, mut unterminated) = (Vec::new(), 0, false);
    // Whether the error output of a part goes into the pipe, and whether a message there can have words of the call.
    let (mut errors, mut noisy) = (false, parts.iter().any(|part| program(&part.words).is_some_and(|at| part.words[at] == "set")));
    for (at, part) in parts.iter().enumerate() {
        // The input of a group goes to a command in it, and that of `exec` to each one after it.
        // `exec` can stand behind a word that is empty when it runs: `$x exec 3<<<...`.
        let group = !part.input.is_empty() && (unplaced || of_a_group(part));
        // What a shell puts out is not written in the call, so it is no input of another one. With a group, which of
        // several shells it holds is not told apart.
        let gives_on = piped[at] || all && takes.iter().filter(|one| **one).count() > 1;
        if takes[at] && (part.hidden_input || gives_on) {
            return Err(Unsure::Input);
        }
        if (all || piped[at]) && !takes[at] {
            let reads_first = || firsts[at] && program(&part.words).is_some_and(|at| ["cat", "tee"].contains(&base(&part.words[at])));
            errors |= part.errors_too;
            noisy |= !is_quiet(part);
            if !shows(part) || file_around && reads_first() {
                return Err(Unsure::Input);
            }
            let written = written(part)?;
            emitters += usize::from(written.emits);
            unterminated |= written.unterminated;
            out.extend(written.texts);
        } else if group {
            if part.hidden_input {
                return Err(Unsure::Input);
            }
            out.extend(part.input.iter().cloned());
        }
    }
    // An error message repeats a word of the call, and `set -x` puts out `PS4` in front of each command.
    if errors && noisy {
        return Err(Unsure::Input);
    }
    // `xargs` takes one level of quotes off what it reads, so the commands are not the text as it stands.
    let is_taken_apart = parts.iter().any(|part| makes_commands(&part.words));
    if is_taken_apart && out.iter().any(|text| text.contains(['\'', '"', '\\'])) {
        return Err(Unsure::Input);
    }
    // Two texts in one line make words that neither has: `echo -n g; echo h`.
    if unterminated && (all || emitters > 1) {
        return Err(Unsure::Input);
    }
    Ok(out)
}
