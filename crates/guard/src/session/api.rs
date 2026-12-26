//! A call of `gh api`, read by the options that it has.
use crate::{Result, pattern, refuse};

#[derive(Debug, Default)]
pub struct Api {
    method: String,
    /// As it was written, without GitHub's own address and the `/` before it.
    pub path: String,
    pub fields: Vec<(String, String)>,
    /// The file that it sends, "" for none.
    pub input: String,
    /// The value of each option that has one: the place of its word, the long name of the option, and the value.
    pub values: Vec<(usize, &'static str, String)>,
    /// The place of the word that is the path.
    pub path_at: Option<usize>,
}

/// The options with a value, by their short name and their long one.
const VALUES: [(char, &str); 9] = [
    ('X', "method"),
    ('f', "raw-field"),
    ('F', "field"),
    ('H', "header"),
    ('q', "jq"),
    ('t', "template"),
    ('p', "preview"),
    (' ', "cache"),
    (' ', "input"),
];
const SWITCHES: [&str; 6] = ["include", "paginate", "slurp", "silent", "verbose", "help"];

impl Api {
    /// From the words after `gh api`. An option that this does not know could turn a read into a write, so it is refused.
    pub fn read(words: &[String]) -> Result<Api> {
        let (mut api, mut words) = (Api::default(), words.iter().enumerate());
        while let Some((at, word)) = words.next() {
            if let Some(long) = word.strip_prefix("--") {
                let (name, value) = long.split_once('=').map_or((long, None), |(name, value)| (name, Some(value.to_string())));
                if let Some((_, long)) = VALUES.iter().find(|(_, long)| *long == name) {
                    let (at, value) = value.map_or_else(|| next_of(&mut words, at), |value| (at, value));
                    api.set(at, long, value);
                } else if !SWITCHES.contains(&name) {
                    return unknown(word);
                }
            } else if let Some(mut short) = word.strip_prefix('-').filter(|short| !short.is_empty()) {
                // `-iXPUT` is `-i -X PUT`.
                while let Some(name) = short.chars().next() {
                    short = &short[name.len_utf8()..];
                    if let Some((_, long)) = VALUES.iter().find(|(one, _)| *one == name) {
                        let value = Some(short.trim_start_matches('=').to_string()).filter(|value| !value.is_empty());
                        let (at, value) = value.map_or_else(|| next_of(&mut words, at), |value| (at, value));
                        api.set(at, long, value);
                        break;
                    }
                    if name != 'i' && name != 'h' {
                        return unknown(word);
                    }
                }
            } else if api.path.is_empty() {
                let bare = pattern!(r"^https?://api\.github\.com").replace(word, "");
                api.path = bare.trim_start_matches('/').into();
                api.path_at = Some(at);
            } else if word.contains(['$', '`']) {
                return refuse("`gh api` takes one path: write each option of it in the command, not in a variable");
            }
        }
        if api.method.is_empty() {
            api.method = if api.fields.is_empty() && api.input.is_empty() { "GET" } else { "POST" }.into();
        }
        Ok(api)
    }

    fn set(&mut self, at: usize, name: &'static str, value: String) {
        self.values.push((at, name, value.clone()));
        match name {
            "method" => self.method = value.to_uppercase(),
            "raw-field" | "field" => {
                let (key, value) = value.split_once('=').unwrap_or((&value, ""));
                self.fields.push((key.into(), value.into()));
            }
            "input" => self.input = value,
            _ => {}
        }
    }

    pub fn reads(&self) -> bool {
        self.method == "GET"
    }

    pub fn deletes(&self) -> bool {
        self.method == "DELETE"
    }

    /// The repository that the path names, as written, "" for a path that names none, and the rest of the path, which is None
    /// for a path below no repository. `repos/$repo/issues/5` has both names in one variable.
    pub fn below(&self) -> (&str, Option<&str>) {
        let path = self.path.as_str();
        let in_one = pattern!(
            r"^repos/\$\{?\w+\}?/((?:issues|pulls|commits|milestones|actions|branches|contents|git|check-runs|labels|compare|releases|comments|events)\b.*)"
        );
        if let Some(found) = in_one.captures(path) {
            return ("", found.get(1).map(|rest| rest.as_str()));
        }
        let Some(found) = pattern!(r"^repos/([^/?]+/[^/?]+)(?:/|$|\?)").captures(path) else {
            return ("", None);
        };
        let name = found.get(1).map_or("", |name| name.as_str());
        let end = found.get(0).map_or(0, |whole| whole.end());
        let rest = if path[..end].ends_with('?') { &path[end - 1..] } else { &path[end..] };
        (name, Some(rest))
    }
}

/// The value that stands in the next word, and its place. At the end of the words there is none.
fn next_of<'a>(words: &mut impl Iterator<Item = (usize, &'a String)>, at: usize) -> (usize, String) {
    words.next().map_or((at, String::new()), |(at, word)| (at, word.clone()))
}

fn unknown(word: &str) -> Result<Api> {
    refuse(format!("`{}` is no option of `gh api` that the rules can read: leave it out", word.chars().take(40).collect::<String>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn api(words: &str) -> Api {
        Api::read(&words.split(' ').map(str::to_string).collect::<Vec<_>>()).expect("it is read")
    }

    #[test]
    fn each_form_of_an_option_is_read() {
        for words in
            ["-X PUT a", "-XPUT a", "-X=PUT a", "--method=put a", "a --method PUT", "-iXPUT a", "-X GET -X PUT a", "--paginate -X PUT a"]
        {
            assert_eq!((api(words).method.as_str(), api(words).path.as_str()), ("PUT", "a"), "{words}");
        }
        assert_eq!([api("a").method, api("a -f x=y=z").method, api("a --input f").method], ["GET", "POST", "POST"]);
        assert_eq!(api("a -f x=y=z -Fv=1 -X GET").fields, [("x".into(), "y=z".into()), ("v".into(), "1".into())]);
        assert_eq!(api("-H Accept:x --jq .a https://api.github.com/repos/o/r").path, "repos/o/r");
        for words in ["-Z a", "--hostname x a", "-iZ a"] {
            assert!(Api::read(&words.split(' ').map(str::to_string).collect::<Vec<_>>()).is_err(), "{words}");
        }
    }

    #[test]
    fn a_path_is_read_from_its_repository_on() {
        for (path, name, rest) in [
            ("repos/o/r/issues/5?x=1", "o/r", Some("issues/5?x=1")),
            ("repos/o/r", "o/r", Some("")),
            ("repos/o/r?x=1", "o/r", Some("?x=1")),
            ("repos/{owner}/{repo}/labels", "{owner}/{repo}", Some("labels")),
            ("repos/$repo/issues/$n", "", Some("issues/$n")),
            ("repos/${repo}/pulls", "", Some("pulls")),
            ("repositories/10/issues", "", None),
            ("user", "", None),
            ("repos/o", "", None),
        ] {
            assert_eq!(api(path).below(), (name, rest), "{path}");
        }
    }
}
