//! The one rule for a call to GitHub that is judged by its words: a word that decides is written out.
//!
//! The judged calls are each `gh` and azimuth's two scripts. A word with a variable, a `$(...)` or a pattern of file names can be
//! another state, repository or option than the rules take it for. So it passes only where it is a text, whatever it says, and
//! where the shell keeps it one word.
use super::api::Api;
use super::github::{noun_and_verb, runs};
use crate::running::is_assignment;
use crate::shell::base;
use crate::{Result, pattern, refuse};

const HOW: &str = "a call to GitHub is judged by its words, so write out each word of the call, with no variable and no `*` or `?` \
    outside quotes. Only these can be a variable, in quotes: a text, as `--comment \"$text\"`, `--body \"$text\"` or `-f \
    body=\"$text\"`, a `--jq`, and on a read the number behind a path, as `\"repos/{owner}/{repo}/milestones/$n\"`. A text from a \
    file goes in with `-F body=@<file>`";

const SCRIPTS: [&str; 2] = ["set_state.py", "edit_ticket.py"];
/// The options of the scripts whose value is a text.
const SCRIPT_TEXTS: [&str; 5] = ["--comment", "--verified", "--where", "--repro", "--cause"];
/// What runs the words behind it for each file that `find` has, and puts the file's name in for `{}`.
const FOUND: [&str; 4] = ["-exec", "-execdir", "-ok", "-okdir"];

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
        let sets = words.iter().all(|word| is_assignment(word))
            || words.first().is_some_and(|word| ["export", "declare", "typeset", "readonly"].contains(&word.as_str()));
        for (at, word) in words.iter().enumerate() {
            let found = at > 0 && FOUND.contains(&words[at - 1].as_str());
            let gh = base(word) == "gh" && (found || runs(words, at));
            let interpreter = words[..at].iter().rev().find(|word| !word.starts_with('-'));
            let script = SCRIPTS.contains(&base(word))
                && (found || runs(words, at) || interpreter.is_some_and(|word| base(word).starts_with("python")));
            // `GH_REPO=$r` names the repository, also in a command of its own.
            let names_it = (word.starts_with("GH_REPO=") || word.starts_with("GH_HOST="))
                && self.hidden.contains(&at)
                && (sets || words[at..].iter().any(|word| base(word) == "gh"));
            if names_it {
                return refuse(HOW);
            }
            if !gh && !script {
                continue;
            }
            // Words that another program adds are in no rule's sight.
            let added = words[..at].iter().any(|word| ["xargs", "parallel"].contains(&base(word)))
                || words[..at].iter().any(|word| FOUND.contains(&word.as_str())) && words[at + 1..].iter().any(|word| word.contains("{}"));
            if added {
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

/// A path with a query, such as `repos/o/r/contents/a?ref=main`, written without quotes. For the shell the `?` is a pattern
/// of file names, and whatever file it finds differs from the word in that one sign: it is a path still, and no option.
fn is_a_query(word: &str) -> bool {
    pattern!(r"^repos/[^?*\[$`]+\?[^?*\[$`]*$").is_match(word)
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
    let number = pattern!(r"^repos/(\{owner\}|[\w.-]+)/(\{repo\}|[\w.-]+)/milestones/\$\{\w+\}(/labels)?$");
    if call.reads() && call.fields.is_empty() && number.is_match(&call.path) {
        open.extend(call.path_at.map(|at| from + at));
    }
    Ok(open)
}
