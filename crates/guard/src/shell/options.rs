//! What a shell does with its arguments, read as bash reads them. An option that is not known here is refused.
//!
//! Where a word can be anything, such as `$x`, the answer is the one that lets a shell read the most.
use super::Unsure;
use super::input::{is_file, is_open, unexpanded};

/// The long options of bash, `--no-config` of fish and `--no-rcs` of zsh. Bash takes each also with one `-`, in front of the
/// short options.
const LONG: [&str; 17] = [
    "debug",
    "debugger",
    "login",
    "noediting",
    "noprofile",
    "norc",
    "posix",
    "pretty-print",
    "restricted",
    "verbose",
    "wordexp",
    "no-config",
    "no-rcs",
    // These print something, and the shell runs no command.
    "help",
    "version",
    "dump-strings",
    "dump-po-strings",
];
/// The long options of bash that take the next word: a file of commands, which it reads first.
const START_FILE: [&str; 2] = ["rcfile", "init-file"];
/// The letters of the short options of bash and dash that change nothing here.
const LETTERS: &str = "abefhkmptuvxBCEHIPTVlr";

#[derive(Debug, Default)]
pub(crate) struct Arguments<'a> {
    /// Where the text of `-c` stands, which can be behind the last argument. A `-c` behind a script, or behind `-s`, counts too:
    /// what runs there can run what it gets.
    pub text: Option<usize>,
    /// Its commands can come from its input. Never so with a `-c` of its own.
    pub from_input: bool,
    /// The file of `--rcfile` or `--init-file`.
    pub start_file: Option<&'a str>,
    /// `-n`, `--version` and the like: it runs no command.
    pub runs_nothing: bool,
    /// It is interactive, or a word of it can be anything, `-i` among it.
    pub interactive: bool,
}

/// The options that are on, while they are read.
#[derive(Default)]
struct Read {
    command: bool,
    input: bool,
    no_exec: bool,
    /// An interactive shell ignores `-n`.
    interactive: bool,
    prints: bool,
    /// A word in front of the script can be anything, `-s` among it.
    anything: bool,
    /// The name that `find` or `xargs` puts in for `{}` stands in front of the script, so it can be the script.
    placed: bool,
}

impl Read {
    fn runs_nothing(&self) -> bool {
        self.prints || self.no_exec && !self.interactive
    }
}

/// Reads the words behind the name of a shell.
pub(crate) fn arguments(args: &[String]) -> Result<Arguments<'_>, Unsure> {
    let (mut read, mut start_file) = (Read::default(), None);
    // Bash takes a long option with one `-` only in front of the first short one.
    let mut leading = true;
    let mut at = 0;
    'words: while let Some(arg) = args.get(at) {
        at += 1;
        // Behind `-c`, a word that is no option is the text, whatever signs it has.
        if !read.command && (is_open(arg) || arg.starts_with(['-', '+']) && arg.contains('$')) {
            if read.runs_nothing() {
                at -= 1; // the script
                break;
            }
            read.anything = true;
            read.placed |= arg.contains("{}") && !arg.starts_with(['-', '+']);
            continue;
        }
        // The `;` and `+` end `find -exec`, also with an empty variable on them, and are no script.
        if arg == "-" || arg == "--" || [";", "+"].contains(&unexpanded(arg).as_str()) {
            break;
        }
        if !arg.starts_with(['-', '+']) {
            at -= 1;
            break;
        }
        let long = arg.strip_prefix("--").or_else(|| arg.strip_prefix('-').filter(|_| leading));
        if long.is_some_and(|name| START_FILE.contains(&name)) {
            start_file = args.get(at).map(String::as_str);
            read.anything |= start_file.is_some_and(is_open);
            at += 1;
            continue;
        }
        if let Some(name) = long.filter(|name| LONG.contains(name)) {
            read.prints |= ["help", "version", "dump-strings", "dump-po-strings"].contains(&name);
            continue;
        }
        if arg.starts_with("--") {
            // `bash {} --quick`: an option that bash does not have is one of the script.
            if read.placed {
                at -= 1; // the script
                break;
            }
            return Err(Unsure::Option);
        }
        leading = false;
        let on = arg.starts_with('-');
        for letter in arg.chars().skip(1) {
            match letter {
                'c' => read.command = true, // also `+c`
                's' => read.input = true,
                'n' => read.no_exec = on,
                'i' => read.interactive = on,
                'D' => read.prints = true,
                // Each takes the next word, from any place in the option.
                'o' | 'O' => {
                    if let Some(value) = args.get(at) {
                        read.anything |= is_open(value);
                        read.no_exec |= on && letter == 'o' && value == "noexec";
                        at += 1;
                    }
                }
                _ if LETTERS.contains(letter) => {}
                _ if read.placed => {
                    at -= 1; // as above
                    break 'words;
                }
                _ => return Err(Unsure::Option),
            }
        }
    }
    let runs_nothing = read.runs_nothing();
    let rest = args.get(at..).unwrap_or_default();
    let (text, from_input) = if read.command {
        (Some(at), false)
    } else {
        let script = rest.first().filter(|_| !read.input);
        (behind_a_script(rest).map(|text| at + text), read.anything || script.is_none_or(|file| !is_file(file)))
    };
    Ok(Arguments {
        text,
        from_input: !runs_nothing && from_input,
        start_file,
        runs_nothing,
        interactive: read.interactive || read.anything,
    })
}

/// Where the text of a `-c` stands that is an argument of a script.
fn behind_a_script(rest: &[String]) -> Option<usize> {
    let is_one = |word: &String| word.strip_prefix('-').is_some_and(|on| on.ends_with('c') && on.bytes().all(|c| c.is_ascii_alphabetic()));
    rest.iter().position(is_one).map(|at| at + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<(Option<usize>, bool, bool), Unsure> {
        let words: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        arguments(&words).map(|got| (got.text, got.from_input, got.runs_nothing))
    }

    #[test]
    fn the_options_of_a_shell_are_read_as_bash_reads_them() {
        for (args, text) in [("-c ls", 1), ("-lc ls", 1), ("-ce ls", 1), ("-c -e ls", 2), ("-c -- ls", 2), ("-co pipefail ls", 2)] {
            assert_eq!(read(args), Ok((Some(text), false, false)), "{args}");
        }
        for args in ["", "-s a", "-login", "-noprofile", "-norc", "-rcfile x", "-oe pipefail", "+Oe extglob", "-euo pipefail", "- "] {
            assert_eq!(read(args), Ok((None, true, false)), "{args}");
        }
        for args in ["y.sh", "-x y.sh --no-such-option", "-euo pipefail y.sh a", "-- y.sh", "-n $x", "--version", "--help", "-n y.sh"] {
            assert!(read(args).is_ok_and(|(text, input, _)| text.is_none() && !input), "{args}");
        }
        for args in ["-c ls*", "-c [a]", "-ec {}", "-c $x"] {
            assert_eq!(read(args), Ok((Some(1), false, false)), "{args}");
        }
        for args in ["{} --quick", "{} --dry-run", "{} -y", "./{} -y a", "{} quick"] {
            assert_eq!(read(args), Ok((None, true, false)), "{args}");
        }
        assert_eq!(read("-s -- -c ls"), Ok((Some(3), true, false)));
        assert_eq!(read("-in"), Ok((None, true, false))); // an interactive shell ignores `-n`
        for args in ["--no-such-option", "-y", "--rcfile=x", "-x -login"] {
            assert_eq!(read(args), Err(Unsure::Option), "{args}");
        }
    }
}
