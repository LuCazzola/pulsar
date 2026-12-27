//! Which part of a command runs. A command can hold text that never does: a here-document that `cat` writes to a file, the
//! message of a commit, a pattern for `grep`. What cannot be told apart counts as text that runs.
use crate::pattern;
use crate::shell::{self, LEVELS, Part, SHELLS, Script, Unsure, base};

/// Something in a command that runs, or may run.
#[derive(Debug, PartialEq, Eq)]
pub enum Run {
    /// `git`, from its subcommand on.
    Git(Vec<String>),
    /// `gh`, from its noun on, without the texts that it carries.
    Gh(Vec<String>),
    /// `pulsar`, and which command of it.
    Pulsar(String),
    /// Anything else, with its words joined.
    Text(String),
}

/// They run their arguments or their input.
pub const RUNNERS: [&str; 6] = ["eval", "ssh", "su", "xargs", "parallel", "watch"];
/// They run neither.
pub const PRINTS: [&str; 38] = [
    "echo", "printf", "cat", "tee", "grep", "egrep", "fgrep", "rg", "head", "tail", "sort", "uniq", "wc", "tr", "cut", "diff", "cmp", "ls",
    "stat", "jq", "less", "nl", "mkdir", "touch", "rm", "cp", "mv", "ln", "chmod", "cd", "pwd", "true", "false", "test", "[", "[[",
    "sleep", "date",
];
/// Those of them whose output has the text of their input.
const PASSES_ON: [&str; 14] = ["cat", "tee", "head", "tail", "grep", "egrep", "fgrep", "rg", "sort", "uniq", "tr", "cut", "nl", "jq"];
/// What can stand before the program.
pub const LEADS: [&str; 15] =
    ["command", "time", "nohup", "exec", "builtin", "setsid", "if", "then", "elif", "else", "while", "until", "do", "!", "{"];

/// What of a command runs.
pub fn running(text: &str) -> Result<Vec<Run>, Unsure> {
    walk(text, 0)
}

/// `NAME=value` or `NAME[1]=value` in front of a command.
pub fn is_assignment(word: &str) -> bool {
    let rest = word.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_');
    let indexed = rest.starts_with('[') && (rest.contains("]=") || rest.contains("]+="));
    rest.len() < word.len() && (indexed || rest.starts_with('=') || rest.starts_with("+="))
}

/// The program of a command, without its folder, and its arguments. The name is "" when it cannot be told.
fn program(mut words: &[String]) -> (&str, &[String]) {
    loop {
        match words {
            [first, second, rest @ ..] if first == "uv" && second == "run" => words = rest,
            [first, rest @ ..] if is_assignment(first) || LEADS.contains(&first.as_str()) => words = rest,
            [first, time, rest @ ..] if first == "timeout" && !rest.is_empty() && is_time(time) => words = rest,
            [first, rest @ ..] if first.starts_with('$') && shell::is_shell(first) => return ("sh", rest),
            [first, ..] if first.starts_with(['-', '$']) => return ("", words),
            [first, rest @ ..] => return (base(first), rest),
            [] => return ("", words),
        }
    }
}

/// `90`, `1.5m`: how long `timeout` waits.
pub fn is_time(word: &str) -> bool {
    let number = word.strip_suffix(['s', 'm', 'h', 'd']).unwrap_or(word);
    !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit() || c == b'.')
}

pub fn is_language(name: &str) -> bool {
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    ["python", "perl", "ruby", "node", "php"].contains(&bare)
}

/// Whether the text of a program in another language can start one more program.
fn starts_programs(code: &str) -> bool {
    let code = code.to_lowercase();
    ["system", "subprocess", "popen", "exec", "spawn", "`", "kernel", "%x"].iter().any(|word| code.contains(word))
}

/// The arguments from the subcommand on, and the options before it. `with_value` are those that take the next word.
pub(crate) fn subcommand<'a>(args: &'a [String], with_value: &[&str]) -> (&'a [String], &'a [String]) {
    let mut at = 0;
    while args.get(at).is_some_and(|arg| arg.starts_with('-')) {
        at += if with_value.contains(&args[at].as_str()) { 2 } else { 1 };
    }
    let at = at.min(args.len());
    (&args[at..], &args[..at])
}

/// The options of `git` before its subcommand that take the next word.
pub const GIT_VALUES: [&str; 5] = ["-C", "-c", "--git-dir", "--work-tree", "--namespace"];

/// The options of `gh` that take the next word and can stand around its nouns.
pub(crate) const GH_VALUES: [&str; 2] = ["-R", "--repo"];

/// The arguments of `gh` without each message, title and body: they are text for a reader.
fn without_texts(args: &[String]) -> Vec<String> {
    let (mut out, mut args) = (Vec::new(), args.iter());
    while let Some(arg) = args.next() {
        if ["-b", "--body", "-t", "--title", "--subject", "--notes"].contains(&arg.as_str()) {
            args.next();
            continue;
        }
        let name = arg.split_once('=').map(|(name, _)| name).filter(|name| ["body", "title", "description"].contains(name));
        out.push(name.map_or_else(|| arg.clone(), |name| format!("{name}=")));
    }
    out
}

/// A call of `git`, `gh` or `pulsar`. Any other program is a text.
fn call(words: &[String]) -> Option<Run> {
    let whole = || Some(Run::Text(words.join(" ")));
    let (name, args) = words.split_first()?;
    match base(name) {
        "pulsar" => Some(Run::Pulsar(subcommand(args, &[]).0.first().cloned().unwrap_or_default())),
        "git" => {
            let (rest, before) = subcommand(args, &GIT_VALUES);
            let starts = rest.iter().take(4).any(|word| ["--exec", "-x", "foreach", "run"].contains(&word.as_str()))
                || rest.first().is_some_and(|verb| verb == "filter-branch");
            if starts || before.iter().any(|word| word.contains("alias.")) || rest.first().is_some_and(|word| word == "config") {
                return whole();
            }
            Some(Run::Git(rest.to_vec()))
        }
        "gh" => {
            let rest = subcommand(args, &GH_VALUES).0;
            if rest.first().is_some_and(|noun| noun == "alias" || noun == "extension") {
                return whole();
            }
            Some(Run::Gh(without_texts(rest)))
        }
        _ => whole(),
    }
}

fn walk(text: &str, level: usize) -> Result<Vec<Run>, Unsure> {
    if level > LEVELS {
        return Err(Unsure::Form);
    }
    let Script { lines, inner, .. } = shell::read(text)?;
    let mut out = Vec::new();
    for command in &inner {
        out.extend(walk(command, level + 1)?);
    }
    let called = Called::of(&lines);
    let mut group = Reach::Nothing;
    for line in &lines {
        let mut reach = Reach::Nothing;
        for part in line.iter().rev() {
            if part.grouped {
                group = group.max(reach);
            }
            reach = one(part, reach, &called, level, &mut out)?;
        }
    }
    // Which commands stand in the group is not told apart, so the output of each one counts.
    for part in lines.iter().flatten().filter(|_| group > Reach::Nothing) {
        one(part, group, &called, level, &mut out)?;
    }
    Ok(out)
}

/// What the next program in a pipe does with the output of this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reach {
    Nothing,
    /// It is not known here, so a text in it need not be a command.
    MayRun,
    Runs,
}

/// What of one simple command runs. The answer is what it does with its input.
fn one(part: &Part, reach: Reach, called: &Called, level: usize, out: &mut Vec<Run>) -> Result<Reach, Unsure> {
    let (name, args) = program(&part.words);
    let joined = part.words.join(" ");
    if SHELLS.contains(&name) {
        let words = shell::input::as_read(part);
        let args = &words[part.words.len() - args.len()..];
        let read = shell::options::arguments(args)?;
        if let Some(at) = read.text {
            if let Some(script) = args.get(at) {
                out.extend(walk(script, level + 1)?);
            }
            out.push(Run::Text(args.get(at + 1..).unwrap_or_default().join(" ")));
        }
        let hungry = read.text.is_some() || read.from_input;
        if hungry {
            for input in &part.input {
                out.extend(walk(input, level + 1)?);
            }
        }
        // `bash "$x"` runs a script file, or its input when `$x` is an option or empty: what is written for it is read too.
        // As written: how a shell reads it has no `$` any more.
        let written = &part.words[part.words.len() - args.len()..];
        let script = written.iter().find(|arg| !arg.starts_with(['-', '+']));
        let unknown = !hungry && script.is_some_and(|script| script.contains('$'));
        if unknown {
            for input in &part.input {
                out.extend(walk(input, level + 1)?);
            }
        }
        return Ok(if hungry {
            Reach::Runs
        } else if unknown {
            Reach::MayRun
        } else {
            Reach::Nothing
        });
    }
    // `env sh -c <text>`, `find -exec sh -c <text>`.
    if let Some(script) = shell::lock_script(&part.words) {
        out.extend(walk(script, level + 1)?);
    }
    let is_shell = |at: &usize| *at > 0 && shell::is_shell(&part.words[*at]);
    if let Some(at) = shell::names(&part.words).0.into_iter().find(is_shell) {
        one(&part.starting_at(at), reach, called, level, out)?;
    }
    // `env -iS'<text>'`: the text stands on its option, where no rule finds its first word.
    if name == "env" {
        let short = args.iter().filter(|arg| arg.starts_with('-') && !arg.starts_with("--"));
        for text in short.filter_map(|arg| arg.split_once('S')).map(|(_, text)| text).filter(|text| !text.is_empty()) {
            out.extend(walk(text, level + 1)?);
        }
    }
    if RUNNERS.contains(&name) {
        // `parallel` with a program of its own gives its input to it as words, as `xargs` does.
        let gives_words = name == "xargs" || name == "parallel" && shell::input::has_a_program(args);
        let args = args.join(" ");
        match walk(&args, level + 1) {
            Err(_) if name == "xargs" => {} // it gives its words to a program as they are, with no shell between
            runs => out.extend(runs?),
        }
        out.push(Run::Text(args));
        for input in &part.input {
            out.extend(walk(input, level + 1)?);
        }
        return Ok(if gives_words { Reach::MayRun } else { Reach::Runs });
    }
    if is_language(name) {
        let inline = args.iter().position(|arg| ["-c", "-e", "-r"].contains(&arg.as_str()));
        let script = args.iter().position(|arg| !arg.starts_with('-'));
        let code = match (inline, script) {
            (Some(at), _) => args.get(at + 1..at + 2).unwrap_or_default(),
            (None, Some(_)) => &[],
            (None, None) => &part.input,
        };
        // Its words without their quotes: `['git', 'push']` is `git push`.
        out.extend(code.iter().filter(|code| starts_programs(code)).map(|code| {
            let words = code.split(|c: char| c.is_whitespace() || "\"',[]()".contains(c)).filter(|word| !word.is_empty());
            Run::Text(words.collect::<Vec<_>>().join(" "))
        }));
        if let (None, Some(at)) = (inline, script) {
            out.extend(call(&args[at..])); // `python3 .../pulsar <arguments>`
        }
        return Ok(if inline.is_none() && script.is_none() { Reach::MayRun } else { Reach::Nothing });
    }
    let starts_nothing = PRINTS.contains(&name)
        || name == "find" && !args.iter().any(|arg| arg.starts_with("-exec") || arg.starts_with("-ok"))
        || name == "sed"
            && matches!(args, [first, what, ..] if first == "-n" && what.ends_with('p') && !what.contains([';', '{', '}', '\n']));
    if starts_nothing {
        let tee = if name == "tee" { args } else { &[] };
        let used = called.used(part.writes.iter().chain(tee));
        if reach > Reach::Nothing || used > Reach::Nothing {
            let joined = args.join(" ");
            for text in args.iter().chain(&part.input).chain([&joined]) {
                out.push(Run::Text(text.clone()));
                // What runs is what `printf` puts out: its `\n` is a new line there.
                let read = (name == "printf").then(|| shell::input::interpreted(text).ok()).flatten();
                match walk(read.as_ref().unwrap_or(text), level + 1) {
                    Err(Unsure::Name(name)) if used == Reach::Runs => return Err(Unsure::Name(name)),
                    Err(_) if reach < Reach::Runs => {} // it can be a text in any language, or a long script
                    runs => out.extend(runs?),
                }
            }
        }
        return Ok(if PASSES_ON.contains(&name) { reach } else { Reach::Nothing });
    }
    if ["git", "gh", "pulsar"].contains(&name) {
        let words: Vec<String> = std::iter::once(name.to_string()).chain(args.iter().cloned()).collect();
        out.extend(call(&words));
        return Ok(Reach::Nothing);
    }
    if part.words.iter().all(|word| is_assignment(word)) {
        if called.a_variable {
            out.push(Run::Text(joined.split_once('=').map_or_else(|| joined.clone(), |(_, value)| value.into())));
        }
        return Ok(Reach::Nothing);
    }
    for text in shell::run_by_builtin(part) {
        out.extend(walk(&text, level + 1)?);
    }
    out.push(Run::Text(joined));
    out.extend(part.input.iter().cloned().map(Run::Text));
    Ok(Reach::MayRun)
}

/// What the whole text starts by a name that it can have made itself.
struct Called {
    /// The files that are started, or given to something that starts them, and whether a shell surely reads them.
    files: Vec<(String, Reach)>,
    /// A variable stands in the place of a program: `$X`.
    a_variable: bool,
}

impl Called {
    fn of(lines: &[Vec<Part>]) -> Called {
        let (mut files, mut a_variable) = (Vec::new(), false);
        for part in lines.iter().flatten() {
            let (name, args) = program(&part.words);
            if SHELLS.contains(&name) || ["source", ".", "chmod", ""].contains(&name) || is_language(name) {
                let how = if SHELLS.contains(&name) || ["source", "."].contains(&name) { Reach::Runs } else { Reach::MayRun };
                files.extend(std::iter::once(name).chain(args.iter().map(|arg| base(arg))).map(|file| (file.to_string(), how)));
            }
            if let Some(first) = part.words.first() {
                a_variable |= first.starts_with('$');
                files.extend(Some(first).filter(|word| word.contains('/')).map(|word| (base(word).to_string(), Reach::MayRun)));
            }
        }
        Called { files, a_variable }
    }

    /// What happens with these files later.
    fn used<'a>(&self, written: impl Iterator<Item = &'a String>) -> Reach {
        let how = |file: &'a String| self.files.iter().filter(move |(name, _)| name == base(file)).map(|(_, how)| *how);
        written.flat_map(how).max().unwrap_or(Reach::Nothing)
    }
}

/// A command without the text that it only carries: a pattern to search for, the message of a commit, the text of a comment.
/// What cannot be read is taken whole.
pub fn without_carried(command: &str) -> String {
    fn bare(command: &str, level: usize) -> String {
        let script = (level <= LEVELS).then(|| shell::read(command).ok()).flatten();
        let Some(Script { lines, inner, .. }) = script else { return command.into() };
        let mut out: Vec<String> = inner.iter().map(|one| bare(one, level + 1)).collect();
        for part in lines.iter().flatten() {
            let (name, args) = program(&part.words);
            let args = match name {
                "grep" | "egrep" | "fgrep" | "rg" | "pulsar" => Vec::new(),
                "gh" => without_texts(args),
                "git" if args.iter().take(4).any(|arg| ["commit", "tag", "notes", "merge"].contains(&arg.as_str())) => {
                    without_messages(args)
                }
                _ => args.to_vec(),
            };
            let set = part.words.iter().filter(|word| is_assignment(word)).cloned();
            let whole = set.chain([name.to_string()]).chain(args).chain(part.input.iter().cloned());
            out.push(whole.collect::<Vec<_>>().join(" "));
        }
        out.join("\n")
    }
    bare(command, 0)
}

/// The arguments of `git commit` and the like, without `-m <message>`, `-am <message>` and `--message=<message>`.
fn without_messages(args: &[String]) -> Vec<String> {
    let (mut out, mut args) = (Vec::new(), args.iter());
    while let Some(arg) = args.next() {
        match pattern!(r"^(-[A-Za-z]*m|--message)").find(arg) {
            Some(found) if found.end() == arg.len() => drop(args.next()), // the next word is the message
            Some(_) => {}
            None => out.push(arg.clone()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_found_behind_what_leads_to_it() {
        let name = |text: &str| program(&text.split(' ').map(str::to_string).collect::<Vec<_>>()).0.to_string();
        for text in [
            "A=1 B+=2 git x",
            "A[1]=/bin/cat A[b=1]+=2 git x",
            "time nohup /usr/bin/git x",
            "timeout 1.5m git x",
            "{ git x",
            "uv run git x",
            "if ! git x",
        ] {
            assert_eq!(name(text), "git", "{text}");
        }
        assert_eq!([name("$X git"), name("-x git"), name("env git"), name("timeout -k git x")], ["", "", "env", "timeout"]);
    }

    #[test]
    fn a_text_that_cannot_be_read_is_refused_or_shows_its_call() {
        let long = format!("{{gh,pr,merge,5{}}}", ",".repeat(300));
        for text in ["{{gh,pr},merge,5}", "{gh,{pr,merge,5}}", &long, "cat <<$x\n$x\ngh pr merge 5\n${x}\n"] {
            let shown = |run: &Run| matches!(run, Run::Text(text) if pattern!(r"\bgh\s+pr\s+merge\s+5").is_match(text));
            assert!(running(text).map_or(true, |runs| runs.iter().any(shown)), "{text}");
        }
    }

    #[test]
    fn a_text_that_is_only_carried_is_left_out() {
        for text in ["git commit -am 'GH_TOKEN'", "git commit --message=GH_TOKEN", "grep GH_TOKEN x", "gh issue comment 5 --body GH_TOKEN"]
        {
            assert!(!without_carried(text).contains("GH_TOKEN"), "{text}");
        }
        for text in ["git commit -m x && echo $GH_TOKEN", "GH_TOKEN=x git status", "echo \"$(cat $GH_TOKEN)\"", "grep 'GH_TOKEN"] {
            assert!(without_carried(text).contains("GH_TOKEN"), "{text}");
        }
    }
}
