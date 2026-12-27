//! The one rule for a call to GitHub that is judged by its words: a word that decides is written out.
//!
//! The judged calls are each `gh` and azimuth's two scripts. A word with a variable, a `$(...)` or a pattern of file names can be
//! another state, repository or option than the rules take it for. So it passes only where it is a text, whatever it says, and
//! where the shell keeps it one word.
use super::Session;
use super::api::Api;
use super::github::{HOW_TO_STAY, git_verb, is_script, noun_and_verb, runs, script_at};
use crate::running::{LEADS, PRINTS, is_assignment, is_language};
use crate::shell::{Part, base, can_be_a_printer, holds_a_command, is_shell, names};
use crate::{Result, pattern, refuse};

const HOW: &str = "a call to GitHub is judged by its words, so write out each word of the call, with no variable and no `*` or `?` \
    outside quotes. Only these can be a variable, in quotes: a text, as `--comment \"$text\"`, `--body \"$text\"` or `-f \
    body=\"$text\"`, a `--jq`, and on a read the number behind a path, as `\"repos/{owner}/{repo}/milestones/$n\"`. A text from a \
    file goes in with `-F body=@<file>`";

const ALONE: &str = "a call to GitHub is judged by its words, so write it as a command of its own: not in a text that another program \
    runs, such as `watch`, `ssh`, `xargs` or `env -S`";

/// The options of the scripts whose value is a text.
const SCRIPT_TEXTS: [&str; 5] = ["--comment", "--verified", "--where", "--repro", "--cause"];
/// What runs the words behind it for each file that `find` has, and puts the file's name in for `{}`.
const FOUND: [&str; 4] = ["-exec", "-execdir", "-ok", "-okdir"];
/// The builtins that give a variable to the commands behind them.
const SETTING: [&str; 5] = ["export", "declare", "typeset", "readonly", "local"];
/// Programs that run a text again, as a shell does or nearly. `env` does it with `-S`. The guard opens none of these texts.
const RERUN: [&str; 9] = ["watch", "parallel", "ssh", "su", "runuser", "sg", "script", "tmux", "screen"];
/// The folder of azimuth's scripts, in a path.
const SCRIPT_FOLDER: &str = r"azimuth/(\.?/)*tools/";
/// The variables with which `gh` names another repository.
const ELSEWHERE: [&str; 2] = ["GH_REPO", "GH_HOST"];
/// The variables that move the folder of `gh`'s settings. Each program uses them, so they count only for a call to GitHub.
const SETTINGS_FOLDER: [&str; 2] = ["HOME", "XDG_CONFIG_HOME"];
const HOW_TO_KEEP: &str = "`HOME` and `XDG_CONFIG_HOME` say where `gh` reads its settings, and those can name another repository. Leave \
    them as they are for a call to GitHub. Another program can get its own: write it as a command without the call";

/// The places of the words of one command that are not written out.
#[derive(Debug, Default)]
pub struct Unseen {
    pub hidden: Vec<usize>,
    /// Those of them that the shell can make into several words.
    pub several: Vec<usize>,
}

impl Unseen {
    /// Refuse a call in these words that has a word which decides and is not written out.
    pub fn in_a_call(&self, words: &[String]) -> Result {
        if runs_a_text_with_a_call(words) {
            return refuse(ALONE);
        }
        let first = script_at(words);
        for (at, word) in words.iter().enumerate() {
            // A wrapper that no list knows can stand in front, so each `gh` counts that no other program only reads.
            let gh = base(word) == "gh" && !is_assignment(word) && !only_reads(words, at);
            // The name of a script, made by a variable or a pattern.
            if self.hidden.contains(&at) && pattern!(SCRIPT_FOLDER).is_match(word) && !only_reads(words, at) {
                return refuse(HOW);
            }
            // `env` hands its words to the shell, and so to each `gh` in the text of the shell.
            let shell = is_shell(word) && starts(words, at) && words[..at].iter().any(|word| base(word) == "env");
            // Each script that runs counts: one that is only read can stand in front of it.
            let script = first == Some(at) || is_script(word) && !only_reads(words, at);
            let run = gh || shell || script && !only_reads(words, at);
            if run && self.hidden.iter().any(|place| *place < at && !self.is_a_value(words, *place)) {
                return refuse(HOW);
            }
            if !gh && !script {
                continue;
            }
            // Words that another program adds are in no rule's sight.
            let added = words[..at].iter().any(|word| ["xargs", "parallel"].contains(&base(word)))
                || words[..at].iter().any(|word| FOUND.contains(&word.as_str())) && words[at + 1..].iter().any(|word| word.contains("{}"));
            // A program that only reads takes them as the names of files.
            if added && !only_reads(words, at) {
                return refuse(HOW);
            }
            let open = if script { values_of(words, at, &SCRIPT_TEXTS) } else { gh_texts(words, at)? };
            let decides =
                |place: &usize| *place > at && !is_a_query(&words[*place]) && (self.several.contains(place) || !open.contains(place));
            if self.hidden.iter().any(decides) {
                return refuse(HOW);
            }
        }
        Ok(())
    }

    /// Whether the unwritten word at `place`, in front of a program, is the value of a variable that is written by its name. The
    /// shell keeps it one word in front of the command, and behind `env` only when quotes hold it.
    fn is_a_value(&self, words: &[String], place: usize) -> bool {
        let leading = words[..place].iter().all(|word| is_assignment(word) || LEADS.contains(&word.as_str()));
        is_assignment(&words[place]) && (leading || !self.several.contains(&place))
    }
}

/// Programs of [`RERUN`] that also run what comes to them as their input: a shell on the other side, or their own commands.
const RUN_THEIR_INPUT: [&str; 6] = ["ssh", "su", "runuser", "sg", "script", "tmux"];
/// What makes the shell on the other side of `ssh` read a word in another way than the guard reads it here.
const SPLITS: [char; 16] = [' ', '\t', '\n', '"', '\'', '\\', '$', '`', ';', '&', '|', '<', '>', '(', '{', '*'];

/// Refuse a program that runs its input when the call writes a `gh` or a script into that input.
pub fn fed_a_call(parts: &[Part], line: &Line) -> Result {
    let runs_its_input = |part: &Part| {
        let is_one = |(at, word): (usize, &String)| RUN_THEIR_INPUT.contains(&base(word)) && !carried(&part.words, at, line);
        part.words.iter().enumerate().any(is_one)
    };
    for (at, part) in parts.iter().enumerate().filter(|(_, part)| runs_its_input(part)) {
        // What stands in front of it in the same pipe.
        let upstream = parts[..at].iter().rev().take_while(|before| before.goes_on);
        let printed = upstream.clone().flat_map(|before| {
            let prints = names(&before.words).0.into_iter().find(|name| ["echo", "printf", "jq"].contains(&base(&before.words[*name])));
            prints.map_or(&[][..], |name| &before.words[name + 1..])
        });
        let inputs = upstream.flat_map(|before| &before.input).chain(&part.input);
        if names_a_call(inputs.chain(printed)) {
            return refuse(ALONE);
        }
    }
    Ok(())
}

/// What all the commands of one line do, for a setting that lasts beyond its own command.
#[derive(Debug, Default, Clone, Copy)]
pub struct Line {
    /// One of them calls GitHub.
    calls: bool,
    /// One of them is a shell that reads its input, and a text of the line names a call.
    feeds: bool,
    /// A text of the line names a call.
    names: bool,
    /// Something in the line runs what another command prints, so there even `echo` gives its words on.
    piped: bool,
    /// The line has a `$(...)`, a `<(...)` or backticks, whose output can become a command: there a printer gives its words on.
    substituted: bool,
    /// The command that is judged now gives its output to a program that can run it: a printer gives its words on there, too.
    pub(super) onward: bool,
}

impl Line {
    pub fn of(parts: &[Part]) -> Line {
        let takes = |word: &String| ["xargs", "parallel", "source", "."].contains(&base(word));
        let runs = |words: &[String]| names(words).0.into_iter().any(|at| takes(&words[at]));
        let piped = parts.iter().any(|part| part.input.is_empty() && reads_input(&part.words) || runs(&part.words));
        let mut texts = parts.iter().flat_map(|part| part.words.iter().chain(&part.input));
        let substituted = texts.any(|text| holds_a_command(text)) || parts.iter().any(|part| part.reads_output);
        let line = Line { piped, substituted, ..Line::default() };
        // The line is read further only for a command that moves the folder: the guard answers each command.
        let moves = |word: &String| assigned(word).is_some_and(|name| SETTINGS_FOLDER.contains(&name));
        if !parts.iter().any(|part| part.words.iter().any(moves)) {
            return line;
        }
        let names = parts.iter().any(|part| names_a_call(part.words.iter().chain(&part.input)));
        let calls = parts.iter().any(|part| calls(&part.words, 0, &Line { onward: part.goes_on, ..line }));
        Line { calls, feeds: names && piped, names, ..line }
    }

    /// Whether the word at `at` stays a text: a program that only reads or prints stands in front, and nothing runs what it prints.
    pub(super) fn keeps(&self, words: &[String], at: usize) -> bool {
        // `jq --args` prints its words, as `echo` does.
        let prints = || program_of(words, at).is_some_and(|name| ["echo", "printf", "jq"].contains(&base(&words[name])));
        // `printf -v x` puts its words into a variable, which a later command runs.
        let stores = || {
            program_of(words, at)
                .is_some_and(|name| base(&words[name]) == "printf" && words[name + 1..=at].iter().any(|word| word.starts_with("-v")))
        };
        !self.piped && only_reads(words, at) && !((self.substituted || self.onward) && prints() || stores())
    }
}

impl Session<'_> {
    /// The one rule for a setting that points `gh` elsewhere, with a value that is written out or not. A word that gives one of
    /// these variables a value counts wherever it stands, unless the program in front only reads or carries it: a wrapper,
    /// a block or a shell in front changes nothing.
    pub(super) fn in_the_setting(&self, words: &[String]) -> Result {
        let leads = |word: &String| LEADS.contains(&word.as_str()) || word.starts_with('-') || is_assignment(word);
        let builtin = words.iter().position(|word| !leads(word)).filter(|at| SETTING.contains(&words[*at].as_str()));
        // Such a setting holds for the commands behind it, too.
        let lasts = builtin.is_some() || words.iter().all(leads);
        for (at, word) in words.iter().enumerate() {
            let hidden = self.unseen.hidden.contains(&at);
            let Some(name) = assigned(word) else {
                // `export "$x"`: the value of `x` has the name.
                if hidden && builtin.is_some_and(|builtin| at > builtin) && !word.starts_with('-') {
                    return refuse(HOW);
                }
                continue;
            };
            if carried(words, at, &self.line) {
                continue;
            }
            if ELSEWHERE.contains(&name) {
                // `GH_REPO+=x` adds to what the guard does not know.
                if hidden || word.contains("+=") {
                    return refuse(HOW);
                }
                let value = word.split_once('=').map_or("", |(_, value)| value);
                if self.is_foreign_setting(name, value) {
                    return refuse(HOW_TO_STAY);
                }
            } else if SETTINGS_FOLDER.contains(&name) && self.gets_a_call(words, at, lasts) {
                return refuse(HOW_TO_KEEP);
            }
        }
        Ok(())
    }

    fn is_foreign_setting(&self, name: &str, value: &str) -> bool {
        if name == "GH_HOST" {
            return !value.eq_ignore_ascii_case("github.com");
        }
        // `gh` also takes `HOST/OWNER/REPO`: only the host of GitHub can stand in front.
        let value = value.trim_end_matches('/');
        let value = value.strip_prefix("https://").unwrap_or(value);
        self.is_foreign_name(value.strip_prefix("github.com/").unwrap_or(value))
    }

    /// Whether a call to GitHub gets the value that the word at `at` gives: a `gh` or a script behind it, or a shell behind
    /// it whose text has one. A setting that lasts also reaches the other commands of the line.
    fn gets_a_call(&self, words: &[String], at: usize, lasts: bool) -> bool {
        let rest = &words[at + 1..];
        let shell = rest.iter().any(|word| runs_a_text(word));
        calls(words, at + 1, &self.line)
            || shell && (names_a_call(rest.iter().chain([&self.typed])) || self.typed.is_empty() && reads_input(rest) && self.line.names)
            || lasts && (self.line.calls || self.line.feeds)
    }
}

/// Whether this command can write one of Bash's two tables that say what runs for a name: of aliases, and of the paths of
/// programs, as `hash -p` sets them. A word names one with `+=`, `declare`, `read`, `printf -v` or a form that no list has,
/// or the shell assigns it while it expands a text, as `${BASH_CMDS[cat]:=/usr/bin/env}`. A program that carries the word
/// writes nothing, and `BASH_ALIASES[ll]=` renames no printer.
pub(super) fn writes_a_name_table(part: &Part, line: &Line) -> bool {
    let words = &part.words;
    // The shell assigns before the program starts, so it does not matter which program gets the text.
    let assigns = |text: &String| pattern!(r"\$\{BASH_(ALIASES|CMDS)\[.*\]:?=").is_match(text);
    if part.hidden.iter().any(|at| assigns(&words[*at]))
        || part.writes.iter().any(assigns)
        || part.hidden_input && part.input.iter().any(assigns)
    {
        return true;
    }
    // The rest is looked at only for such a word: the guard answers each command.
    words.iter().enumerate().filter(|(_, word)| word.contains("BASH_")).any(|(at, word)| {
        // A `$x` in front can be empty, or a builtin that assigns.
        let expanded = names(words).0.into_iter().any(|program| program < at && words[program].starts_with('$'));
        let element = word.strip_prefix("BASH_ALIASES[").or_else(|| word.strip_prefix("BASH_CMDS["));
        let key = element.filter(|_| is_assignment(word)).and_then(|rest| rest.split_once(']'));
        // `printf` takes the name in the same word as its option too: `-vBASH_ALIASES[echo]`.
        pattern!(r"^(-v|[A-Za-z_][A-Za-z0-9_]*=)?BASH_(ALIASES|CMDS)(?-u:\b)").is_match(word)
            && (expanded || !carried(words, at, line))
            && key.is_none_or(|(key, _)| can_be_a_printer(key))
    })
}

/// Whether a `gh` or a script of azimuth runs from the word at `from` on.
fn calls(words: &[String], from: usize, line: &Line) -> bool {
    (from..words.len()).any(|at| (base(&words[at]) == "gh" || is_script(&words[at])) && !carried(words, at, line))
}

fn runs_a_text(word: &str) -> bool {
    is_shell(word) || ["eval", "flock"].contains(&base(word))
}

/// Whether one of these words is a shell that runs what it gets as input: with options only behind it, with `-s`, or with
/// `/dev/stdin` as its script.
fn reads_input(words: &[String]) -> bool {
    let Some(shell) = words.iter().rposition(|word| is_shell(word)) else { return false };
    let rest = &words[shell + 1..];
    rest.iter().all(|word| word.starts_with('-')) || rest.iter().any(|word| word == "-s" || word == "/dev/stdin")
}

fn names_a_call<'a>(mut texts: impl Iterator<Item = &'a String>) -> bool {
    texts.any(|text| base(text) == "gh" || is_script(text) || text_names_a_call(text, false))
}

/// The commands of `git` that run none of their words. `bisect run` and `rebase -x` do.
const GIT_CARRIES: [&str; 8] = ["add", "commit", "diff", "grep", "log", "merge", "notes", "tag"];

/// Whether the word at `at` only goes to a program that runs none of its words: one that reads or prints, a command of `git`
/// that carries them, `gh`, `pulsar`, or a script of azimuth. What prints does not count in a line that runs what is printed.
fn carried(words: &[String], at: usize, line: &Line) -> bool {
    if line.keeps(words, at) {
        return true;
    }
    program_of(words, at).is_some_and(|name| {
        let base = base(&words[name]);
        base == "git" && GIT_CARRIES.contains(&git_verb(&words[name..]))
            || ["gh", "pulsar"].contains(&base)
            || is_language(base) && words[name + 1..at].iter().any(|word| is_script(word))
    })
}

/// The place of the program that gets the word at `at`, when that word is not a program itself.
fn program_of(words: &[String], at: usize) -> Option<usize> {
    let programs = names(words).0;
    // What `find` runs is a program, though `find` stands in front of it.
    programs.iter().rfind(|name| **name < at).filter(|_| !programs.contains(&at)).copied()
}

/// The name in `NAME=value` or `NAME+=value`.
fn assigned(word: &str) -> Option<&str> {
    is_assignment(word).then(|| word.split(['=', '+', '[']).next()).flatten()
}

/// Whether a program that only reads or prints stands in front of the word at `at`: `grep -r gh`, `git grep gh`, `find -name gh`.
pub(super) fn only_reads(words: &[String], at: usize) -> bool {
    program_of(words, at).is_some_and(|name| {
        let base = base(&words[name]);
        let verb = words.get(name + 1).map_or("", String::as_str);
        PRINTS.contains(&base) || base == "find" || base == "git" && ["grep", "diff", "add"].contains(&verb) || prints_lines(&words[name..])
    })
}

/// `sed -n '1,20p' <files>`: it prints lines. Another script of `sed` can run a command, so no other form counts.
fn prints_lines(words: &[String]) -> bool {
    let [sed, quiet, lines, files @ ..] = words else { return false };
    base(sed) == "sed"
        && quiet == "-n"
        && !files.iter().any(|file| file.starts_with('-'))
        && pattern!(r"^[0-9]+(,([0-9]+|\$))?p$").is_match(lines)
}

/// Whether a program that runs a text has one that names `gh` or one of azimuth's scripts. What it does with the text, and with
/// the words that it adds, is in no rule's sight, so the text is refused whatever it says.
fn runs_a_text_with_a_call(words: &[String]) -> bool {
    let (mut again, mut handed, mut env) = (false, false, false);
    for (at, word) in words.iter().enumerate() {
        let reads = only_reads(words, at);
        // `ssh` and `watch` join their words with a blank, and a shell reads the line again: `ssh host gh issue 'view 6'`.
        let behind = &words[at + 1..];
        if ["ssh", "watch"].contains(&base(word))
            && !reads
            && names_a_call(behind.iter())
            && behind.iter().any(|word| word.contains(SPLITS))
        {
            return true;
        }
        env |= base(word) == "env" && !reads;
        // `env -S <text>`, also as `-iS<text>` and `--split-string=<text>`.
        let split = env && (word.starts_with("--s") || word.starts_with('-') && !word.starts_with("--") && word.contains('S'));
        // `xargs` and `find` give their words on as they are, so behind them a program that only reads stays harmless.
        let joined = again && after_c(word).is_some_and(|text| text_names_a_call(text, false));
        if joined || (again || split || handed && !reads) && text_names_a_call(word, split) {
            return true;
        }
        again |= !reads && (split || RERUN.contains(&base(word)));
        // What stands in front of `-exec` is `find`, which only reads by itself.
        handed |= FOUND.contains(&word.as_str()) || !reads && base(word) == "xargs";
    }
    false
}

/// The text that is joined to `-c`, also behind other options of the same word, as in `-qc<text>`. Else `c` stands in front of
/// the first name in the text, and hides it.
fn after_c(word: &str) -> Option<&str> {
    word.strip_prefix('-').filter(|options| !options.starts_with('-'))?.split_once('c').map(|(_, text)| text)
}

/// Whether the word is a text, and not the bare name of a program or a path, and names a call. The quotes and the `\_` that the program
/// takes out of the text are taken out first.
fn text_names_a_call(word: &str, split: bool) -> bool {
    let attached = match word.strip_prefix('-') {
        Some(option) if option.starts_with('-') => option.split_once('=').map(|(_, text)| text),
        Some(option) if split => option.split_once('S').map(|(_, text)| text),
        _ => None,
    };
    let text = attached.unwrap_or(word);
    if attached.is_none() && text.chars().all(|c| c.is_alphanumeric() || "_-./@".contains(c)) {
        return false;
    }
    let mut plain = text.to_string();
    for space in ["\\_", "\\t", "\\n"] {
        plain = plain.replace(space, " ");
    }
    plain.retain(|c| !"\"'\\".contains(c));
    // The pattern is made only for such a text: the guard answers each command.
    pattern!(r"(^|[^A-Za-z0-9_-])gh([^A-Za-z0-9_-]|$)|set_state\.py|edit_ticket\.py|azimuth/tools/").is_match(&plain)
}

/// Whether the word at `at` can start a program: of the command, or of what `find` runs for each file.
fn starts(words: &[String], at: usize) -> bool {
    let found = words[..at].iter().rposition(|word| FOUND.contains(&word.as_str()));
    runs(words, at) || found.is_some_and(|found| runs(&words[found + 1..], at - found - 1))
}

/// The places behind `at` where one of these options has its value, in the next word or in its own. The word in front of the
/// option is no option that could take the option as its value: `--label --body "$x"` gives `gh` the flag `$x`.
fn values_of(words: &[String], at: usize, options: &[&str]) -> Vec<usize> {
    let mut found = Vec::new();
    for place in at + 1..words.len() {
        let (word, before) = (words[place].as_str(), words[place - 1].as_str());
        let free = |before: &str| !before.starts_with('-') || before.contains('=');
        if options.contains(&word) && free(before) {
            found.push(place + 1);
        } else if free(before)
            && options.iter().any(|option| {
                let rest = word.strip_prefix(option);
                rest.is_some_and(|rest| if option.starts_with("--") { rest.starts_with('=') } else { !rest.is_empty() })
            })
        {
            found.push(place);
        }
    }
    found
}

/// A path with a query, such as `repos/o/r/contents/a?ref=main`, written without quotes. For the shell the `?` is a pattern of
/// one sign, so a file can put another sign there. With `name=value` behind it, that sign makes no other number: `issues/5?`
/// finds a file `issues/56`, and `issues/5?page=1` at most `issues/56page=1`, which is no issue.
fn is_a_query(word: &str) -> bool {
    pattern!(r"^repos/[^?*\[$`]+\?[A-Za-z_]+=[^?*\[$`/]*$").is_match(word)
}

/// The places of the words of the `gh` at `at` that can be unwritten.
fn gh_texts(words: &[String], at: usize) -> Result<Vec<usize>> {
    let places = noun_and_verb(words, at);
    let word = |place: usize| places.get(place).map_or("", |at| words[*at].as_str());
    if word(0) != "api" {
        let options: &[&str] = match word(1) {
            "comment" | "create" | "edit" => &["-b", "--body", "-t", "--title", "-F", "--body-file"],
            "close" | "reopen" => &["-c", "--comment"],
            _ => &["-q", "--jq", "-t", "--template"],
        };
        return Ok(values_of(words, at, options));
    }
    let from = places[0] + 1;
    let call = Api::read(&words[from..])?;
    let text = |name: &str, value: &str| match name {
        "jq" | "template" => true,
        "raw-field" => value.starts_with("body=") || value.starts_with("title="),
        // `-F` reads the file behind a `@`, so the `@` is written out.
        "field" => value.starts_with("body=@"),
        _ => false,
    };
    let mut open: Vec<usize> = call.values.iter().filter(|(_, name, value)| text(name, value)).map(|(at, ..)| from + at).collect();
    // A read of a milestone may have a variable for its number: only the owner writes there. Who wrote an issue or a pull
    // request is checked by its number, so that one is written out.
    // The pattern is made only for a path with a variable: the guard answers each command.
    if call.reads()
        && call.fields.is_empty()
        && call.path.contains('$')
        && pattern!(r"^repos/(\{owner\}|[\w.-]+)/(\{repo\}|[\w.-]+)/milestones/\$\{\w+\}(/labels)?$").is_match(&call.path)
    {
        open.extend(call.path_at.map(|at| from + at));
    }
    Ok(open)
}
