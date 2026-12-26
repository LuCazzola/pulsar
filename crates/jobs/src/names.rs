//! The private words of a place: its host, addresses, user, account and folders. They are taken out of each text before an
//! agent, an issue or the page can read it. A file that holds one and cannot be cleaned is held back.
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

use base::computer::variable;
use base::programs::{command, end_of};
use base::text::pattern;
use base::{Computer, Fault, Result};
use regex::{Regex, RegexBuilder, bytes};

use crate::place::{self, Place};
use crate::there::{Seen, There};

pub const HIDDEN: &str = "[hidden]";
/// In the place of a folder of the person: its path holds the name of their user. What lies below it stays.
const A_FOLDER: &str = "[a folder of this computer]";
/// To hide these would hide half of each log, and none of them tells which computer it is.
const USUAL: &str = "gpu gpus cpu cpus normal debug long short batch main all default home root user users scratch work data local \
    localhost localdomain tmp temp test tests admin guest login node nodes compute cluster server host internal private storage projects \
    project group shared share pulsar jobs job queue high low small large ubuntu debian docker python opt usr var mnt media srv net org \
    com edu gov lan none interactive production public general standard free prod dev";
/// From this many signs a word is hidden where it stands alone, anywhere, and looked for in a binary file.
const WHOLE: usize = 2;
const ANYWHERE: usize = 4;
const IN_BYTES: usize = 5;
/// A file is read in pieces. Each one begins with the end of the last, so that no word is cut in two.
const PIECE: u64 = 4_000_000;
const OVERLAP: usize = 400;
/// What a pattern of the person's words may take: they can hide many.
const PATTERN_BYTES: usize = 200_000_000;

fn is_usual(word: &str) -> bool {
    USUAL.split_whitespace().any(|usual| usual == word)
}

/// A computer's name and its parts. An address stays whole.
fn split_host(host: &str) -> Vec<String> {
    let number = !host.is_empty() && host.chars().all(|c| c.is_ascii_digit() || c == '.');
    if number || host.contains(':') && host.chars().all(|c| c.is_ascii_hexdigit() || c == ':') {
        return vec![host.into()];
    }
    let labels: Vec<&str> = host.split('.').collect();
    let mut out = vec![host.to_string()];
    if labels.len() > 2 {
        out.push(labels[1..].join("."));
    }
    out.extend(labels.into_iter().map(str::to_string));
    out
}

/// A folder, and the first name in it: on a shared disk often that of the centre or the group.
fn split_path(path: &str) -> Vec<String> {
    let inner = path.trim_matches('/');
    let first = inner.split('/').next().unwrap_or("");
    let mut out = vec![path.trim_end_matches('/').to_string()];
    if first != "~" && first != inner {
        out.push(first.into());
    }
    out
}

/// Those of this computer.
pub fn words_here(computer: &Computer) -> Vec<String> {
    let mut found: Vec<String> = ["LOGNAME", "USER"].into_iter().filter_map(variable).collect();
    if found.is_empty() {
        found.push(end_of(command("id", &["-un"], None), None).text());
    }
    found.extend(split_path(&computer.home.to_string_lossy()));
    found.extend(split_host(&rustix::system::uname().nodename().to_string_lossy()));
    found
}

/// Every private word that is known of a place and of this computer, in small letters, without the short names that agents
/// use. `more`: other computers of the place.
pub fn words_of(computer: &Computer, place: &Place, seen: Option<&Seen>, more: &[String]) -> Vec<String> {
    let (private, mut found) = (place.private(), words_here(computer));
    if let Some(seen) = seen {
        found.extend(seen.hosts.iter().flat_map(|host| split_host(host)));
        found.extend(split_path(&seen.home));
        found.push(seen.user.clone());
    }
    found.extend(more.iter().map(String::as_str).chain(private.ssh.split('@')).flat_map(split_host));
    let images = place.images().values().filter(|pin| pin.starts_with(['/', '~'])).filter_map(|pin| pin.split('@').next());
    let folders = place.data().values().chain(place.programs()).chain([&private.folder]).map(String::as_str);
    found.extend(folders.chain(images).flat_map(split_path));
    found.extend([&private.account, &private.partition, &private.qos].into_iter().chain(&private.hide).cloned());
    let mut found: Vec<String> = found.into_iter().map(|word| word.to_lowercase()).collect();
    found.retain(|word| !word.is_empty() && !place.data().contains_key(word) && !place.images().contains_key(word));
    found.sort();
    found.dedup();
    found
}

/// Whether a word stays in the texts, because it is too usual or too short.
pub fn is_open(word: &str) -> bool {
    word.chars().count() < WHOLE || is_usual(word)
}

/// The words, ready to be taken out of a text.
pub struct Names {
    /// Hidden wherever they stand.
    anywhere: Option<Regex>,
    /// Hidden where no letter and no digit stands beside them.
    alone: Option<Regex>,
    bytes: Option<bytes::Regex>,
}

impl Names {
    /// The words are in small letters.
    pub fn new(words: &[String]) -> Result<Names> {
        let mut words: Vec<&str> = words.iter().map(String::as_str).filter(|word| !is_open(word)).collect();
        words.sort_by_key(|word| std::cmp::Reverse(word.chars().count())); // the longest first: it holds the others
        let forms = |good: &dyn Fn(usize) -> bool| {
            let parts: Vec<String> = words.iter().filter(|word| good(word.chars().count())).map(|word| form_of(word)).collect();
            Some(parts.join("|")).filter(|form| !form.is_empty())
        };
        let fault = |error: regex::Error| Fault::new(format!("the private words of the place make no pattern: {error}"));
        let text = |form: String| RegexBuilder::new(&form).case_insensitive(true).size_limit(PATTERN_BYTES).build().map_err(fault);
        let in_bytes =
            |form: String| bytes::RegexBuilder::new(&form).case_insensitive(true).size_limit(PATTERN_BYTES).build().map_err(fault);
        Ok(Names {
            anywhere: forms(&|signs| signs >= ANYWHERE).map(text).transpose()?,
            alone: forms(&|signs| signs < ANYWHERE).map(text).transpose()?,
            bytes: forms(&|signs| signs >= IN_BYTES).map(in_bytes).transpose()?,
        })
    }

    pub fn clean(&self, text: &str) -> String {
        let text = self.anywhere.as_ref().map_or_else(|| text.into(), |words| words.replace_all(text, HIDDEN));
        let Some(words) = &self.alone else { return text.into_owned() };
        let beside = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
        let (mut out, mut kept, mut at) = (String::new(), 0, 0);
        while let Some(found) = words.find_at(&text, at) {
            if beside(text[..found.start()].chars().next_back()) || beside(text[found.end()..].chars().next()) {
                at = found.start() + text[found.start()..].chars().next().map_or(1, char::len_utf8);
                continue;
            }
            out.push_str(&text[kept..found.start()]);
            out.push_str(HIDDEN);
            (kept, at) = (found.end(), found.end());
        }
        out.push_str(&text[kept..]);
        out
    }

    /// The lines of a log, without private words and without a terminal's signs. A line that was cut can hold half a name, so
    /// it goes: the first one of a part from the middle, and the last one while the log still grows.
    pub fn of_log(&self, data: &[u8], from_start: bool, ended: bool) -> String {
        static SIGNS: LazyLock<Regex> = LazyLock::new(|| pattern(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b[^\[]|[\x00-\x08\x0b-\x1f\x7f]"));
        let text = String::from_utf8_lossy(data).replace('\r', "\n");
        let text = SIGNS.replace_all(&text, "");
        let lines: Vec<&str> = text.split('\n').collect();
        let (first, last) = (usize::from(!from_start), lines.len() - usize::from(!ended));
        self.clean(lines.get(first..last).unwrap_or_default().join("\n").trim_matches('\n'))
    }

    /// Whether a file of any size and kind holds a private word as it is written.
    pub fn in_file(&self, path: &Path) -> std::io::Result<bool> {
        let Some(words) = &self.bytes else { return Ok(false) };
        let (mut file, mut held) = (File::open(path)?, Vec::new());
        while file.by_ref().take(PIECE).read_to_end(&mut held)? > 0 {
            if words.is_match(&held) {
                return Ok(true);
            }
            held.drain(..held.len().saturating_sub(OVERLAP));
        }
        Ok(false)
    }
}

/// What names a machine, to take out of a text before it leaves this computer for GitHub, the control page or a session.
pub struct Leaving {
    /// None when the words make no pattern: then no text leaves.
    names: Option<Vec<Names>>,
    paths: Option<Regex>,
}

impl Leaving {
    /// The words of each place and of this computer, as they are known now. `repository` is its `owner/name` on GitHub:
    /// those two words stand there already, and a text about the repository must stay readable where the user of a machine
    /// has the same name.
    pub fn here(computer: &Computer, repository: &str) -> Leaving {
        let public: Vec<String> = repository.split('/').map(str::to_lowercase).collect();
        let pattern_of = |mut words: Vec<String>| {
            words.retain(|word| !public.contains(word));
            Names::new(&words)
        };
        let places = place::every(computer).0;
        let of_places =
            places.iter().map(|place| pattern_of(words_of(computer, place, There::new(computer, place).facts().seen.as_ref(), &[])));
        let mine = words_here(computer).iter().map(|word| word.to_lowercase()).collect();
        let names = of_places.chain([pattern_of(mine)]).collect::<Result<Vec<_>>>().ok();
        let folders = [&computer.home, &computer.state, &computer.config];
        let written = folders.into_iter().flat_map(|folder| [Some(folder.clone()), folder.canonicalize().ok()]).flatten();
        let mut roots: Vec<String> = written.map(|folder| folder.to_string_lossy().trim_end_matches('/').to_string()).collect();
        roots.retain(|root| !root.is_empty());
        roots.sort_by_key(|root| std::cmp::Reverse(root.len()));
        roots.dedup();
        let roots: Vec<String> = roots.iter().map(|root| regex::escape(root)).collect();
        // Only the whole name of a folder counts: what goes on with a letter, such as `alice` after `al`, is another one.
        let paths = (!roots.is_empty()).then(|| pattern(&format!(r"(?:{})(?P<after>$|\.(?:\s|$)|[^\w.-])", roots.join("|"))));
        Leaving { names, paths }
    }

    /// The text as it may leave. A setting, a command and a file of a repository stay as they are.
    pub fn fit(&self, text: &str) -> String {
        let Some(names) = &self.names else { return HIDDEN.into() };
        let text = self.paths.as_ref().map_or_else(|| text.into(), |paths| paths.replace_all(text, format!("{A_FOLDER}${{after}}")));
        names.iter().fold(text.into_owned(), |text, names| names.clean(&text))
    }
}

/// The pattern of one word. The next computer of a row, such as `rack17`, says as much as this one.
fn form_of(word: &str) -> String {
    let (row, number) = word.split_at(word.find(|c: char| c.is_ascii_digit()).unwrap_or(word.len()));
    let is_row = row.len() >= 2
        && row.chars().all(|c| c.is_ascii_lowercase() || c == '-')
        && !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit());
    if is_row && !is_usual(row) { format!("{}[0-9]+", regex::escape(row)) } else { regex::escape(word) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_leaves_without_a_path_or_a_name_of_this_computer() {
        let folder = tempfile::tempdir().expect("a folder");
        let home = folder.path().join("home/zofiaq");
        let timer = base::systemd::Systemd { units: home.join("units"), live: false };
        let computer = Computer::at(&home, home.join("state"), home.join("config"), timer, Vec::new());
        let leaving = Leaving::here(&computer, "acme/demo");
        let said = leaving.fit(&format!("{}/state/page/demo/results.json: Is a directory", home.display()));
        assert_eq!(said, "[a folder of this computer]/page/demo/results.json: Is a directory");
        assert_eq!(leaving.fit(&format!("{}/x", home.display())), "[a folder of this computer]/x");
        assert_eq!(leaving.fit(&format!("in {}.", home.display())), "in [a folder of this computer].");
        assert_eq!(leaving.fit(&format!("`{}`: gone", home.display())), "`[a folder of this computer]`: gone");
        let other = format!("{}ue/x: no such file", home.display());
        assert!(leaving.fit(&other).ends_with("ue/x: no such file") && !leaving.fit(&other).starts_with("[a folder"), "{other}");
        for harmless in [
            "`[sandbox] deny_read` of .skills/pulsar/config.toml has a fault",
            "run `pulsar place test far`",
            "crates/page/src/state.rs:12: a mistake",
            "~/.config/pulsar/demo.toml: `target` is no branch",
            "The checks of this repository failed: cargo test -p page",
        ] {
            assert_eq!(leaving.fit(harmless), harmless);
        }
    }

    /// A half name at a cut, a name across two pieces of a large file, a short name inside other words.
    #[test]
    fn a_name_on_the_edge_of_what_is_read() {
        let names = |words: &[&str]| Names::new(&words.iter().map(ToString::to_string).collect::<Vec<_>>()).expect("a pattern");
        let found = names(&["zofia", "ann", "gpu", "ab1"]);
        assert_eq!(found.of_log(b"fia was here\nok ann, annual gpu\nby zof", false, false), "ok [hidden], annual gpu");
        assert_eq!(found.of_log(b"by zofia", true, true), "by [hidden]");
        assert_eq!(found.of_log(b"\x1b[31mzo\x1b[0mfia\x07", true, true), "[hidden]");
        assert_eq!(found.of_log(b"half", false, false), "");
        assert_eq!(found.clean("ann ann_AB99 cab1 ZOFIA's annann ann"), "[hidden] [hidden]_[hidden] cab1 [hidden]'s annann [hidden]");
        let row = names(&split_host("lrow0123.example.org").iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(row.clean("on LROW0999 of lrow0123.example.org"), "on [hidden] of [hidden]");
        assert_eq!(names(&[]).clean("zofia"), "zofia");

        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("large");
        let mut bytes = vec![0; PIECE as usize - 2];
        bytes.extend(b"Zofia");
        std::fs::write(&file, &bytes).expect("a file");
        assert!(found.in_file(&file).expect("it is read") && !names(&["maria"]).in_file(&file).expect("it is read"));
        assert_eq!((split_host("192.0.2.7"), split_host("fe80::1")), (vec!["192.0.2.7".to_string()], vec!["fe80::1".to_string()]));
        assert_eq!(split_path("/centre/zofia/"), ["/centre/zofia", "centre"]);
        assert_eq!(split_path("~/jobs"), ["~/jobs"]);
    }
}
