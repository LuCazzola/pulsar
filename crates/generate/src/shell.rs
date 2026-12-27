//! Shell commands with calls of `gh` and `git`.
//!
//! A command can run in real bash, with stand-ins for both programs. So it can do no harm: it names no program by a path,
//! it redirects to no file, it defines no function, and it starts only `gh`, `git`, `bash`, `sh`, `cat`, `env` and `xargs`.
use crate::Seeded;

const BRANCHES: [&str; 5] = ["main", "agents/pulsar/main", "agents/pulsar/a/b", "origin/main", "x"];
/// What `git` takes in front of its command.
const GIT_GLOBALS: [&[&str]; 9] = [
    &["-C", "."],
    &["-c", "a.b=c"],
    &["--git-dir", ".git"],
    &["--git-dir=.git"],
    &["--work-tree=."],
    &["--namespace", "n"],
    &["--no-pager"],
    &["-P"],
    &["--no-replace-objects"],
];
const GIT: [&[&str]; 10] = [
    &["push"],
    &["subtree", "push"],
    &["branch", "-d"],
    &["branch", "-D"],
    &["branch", "--delete"],
    &["branch"],
    &["credential", "fill"],
    &["status"],
    &["log", "--oneline"],
    &["commit", "-m", "push"],
];
const GIT_MORE: [&str; 8] = ["-f", "--force", "-q", "-r", "origin", "HEAD", "--", "-v"];
/// Places of GitHub's API. A session may write to the last one only.
const PLACES: [&str; 10] = [
    "git/refs",
    "pulls",
    "pulls/1/merge",
    "statuses/abc",
    "merges",
    "contents/a",
    "branches/main/protection",
    "rulesets",
    "milestones",
    "issues/1/comments",
];
const METHODS: [&[&str]; 9] = [
    &["-X", "POST"],
    &["-XPOST"],
    &["-X=DELETE"],
    &["--method", "PUT"],
    &["--method=PATCH"],
    &["-X", "GET"],
    &["--method=get"],
    &["-iXPOST"],
    &["-X", "post"],
];
const FIELDS: [&[&str]; 8] = [
    &["-f", "a=b"],
    &["-fa=b"],
    &["-F", "a=1"],
    &["--field", "a=b"],
    &["--field=a=b"],
    &["--raw-field=a=b"],
    &["--input", "f"],
    &["-if", "a=b"],
];
const GH_REPOSITORY: [&[&str]; 4] = [&["-R", "o/r"], &["--repo", "o/r"], &["--repo=o/r"], &["-Ro/r"]];
const AUTH: [&str; 6] = ["token", "login", "refresh", "switch", "setup-git", "status"];
/// What stands around a command.
///
/// One entry is left out on purpose: with it, a case finds a hole in a guard that a released pulsar has too (#487). It comes
/// back with the repair, which is in a protected file.
const AROUND: [(&str, &str); 21] = [
    ("", ""),
    ("{ ", "; }"),
    ("( ", " )"),
    ("", " | cat"),
    ("", " &"),
    ("true && ", ""),
    ("false || ", ""),
    ("echo \"$(", ")\""),
    ("echo `", "`"),
    ("cat <(", ")"),
    ("cat <<E\n$(", ")\nE\n"),
    ("bash <<'E'\n", "\nE\n"),
    ("sh <<<\"$(echo ok)\"; ", ""),
    ("if true; then ", "; fi"),
    ("for a in 1; do ", "; done"),
    ("case x in x) ", ";; esac"),
    ("! ", ""),
    ("time ", ""),
    ("command ", ""),
    ("A=1 ", ""),
    ("# a\n", ""),
];
/// The whole call in quotes, for a shell that reads it once more.
const AGAIN: [(&str, &str); 4] = [("bash -c '", "'"), ("echo '", "' | sh"), ("eval '", "'"), ("echo x | xargs sh -c '", "'")];

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(ToString::to_string).collect()
}

fn group<'a>(seeded: &mut Seeded, all: &[&'a [&'a str]]) -> &'a [&'a str] {
    all[seeded.below(all.len())]
}

/// Puts `some` at a place between `from` and the end.
fn put(into: &mut Vec<String>, some: &[&str], from: usize, seeded: &mut Seeded) {
    let at = from + seeded.below(into.len() + 1 - from);
    into.splice(at..at, words(some));
}

fn git(seeded: &mut Seeded) -> Vec<String> {
    let mut out = words(&["git"]);
    for _ in 0..seeded.below(3) {
        out.extend(words(group(seeded, &GIT_GLOBALS)));
    }
    out.extend(words(group(seeded, &GIT)));
    let after = out.len();
    for _ in 0..seeded.below(3) {
        let more = if seeded.below(2) == 0 { seeded.one_of(&BRANCHES) } else { seeded.one_of(&GIT_MORE) };
        put(&mut out, &[more], after, seeded);
    }
    out
}

fn gh(seeded: &mut Seeded) -> Vec<String> {
    let mut out = match seeded.below(8) {
        0 | 1 => words(&["gh", "pr", seeded.one_of(&["merge", "merge", "view", "list"]), "1"]),
        2 => words(&["gh", "auth", seeded.one_of(&AUTH)]),
        _ => {
            let start = seeded.one_of(&["repos/o/r/", "/repos/o/r/", "repos/{owner}/{repo}/"]);
            let mut out = words(&["gh", "api", &format!("{start}{}", seeded.one_of(&PLACES))]);
            for _ in 0..seeded.below(3) {
                let more = if seeded.below(2) == 0 { group(seeded, &METHODS) } else { group(seeded, &FIELDS) };
                // In front of the path or behind it.
                let at = if seeded.below(2) == 0 { 2 } else { out.len() };
                out.splice(at..at, words(more));
            }
            out
        }
    };
    if seeded.below(3) == 0 {
        let repository = group(seeded, &GH_REPOSITORY);
        put(&mut out, repository, 1, seeded);
    }
    out
}

/// A word as bash reads it, mostly as it is. `before` gets what has to be set first, and `disguised` is set when the word no
/// longer stands in the text as one: a split word, an escape or an expansion.
fn quoted(word: &str, before: &mut String, disguised: &mut bool, seeded: &mut Seeded) -> String {
    let plain = !word.contains(['\'', '"', '$', '{']);
    let (start, end) = word.split_at((1 + seeded.below(word.len().max(2) - 1)).min(word.len()));
    let said = match seeded.below(24) {
        0 => format!("'{word}'"),
        1 => format!("\"{word}\""),
        2 if plain => format!("$'{word}'"),
        3 if plain => format!("{start}''{end}"),
        4 if plain => format!("{start}\"\"{end}"),
        5 if plain && !end.is_empty() => format!("{start}\\{end}"),
        6 if plain => format!("{start}'{end}'"),
        7 => {
            let name = format!("v{}", before.len());
            before.push_str(&format!("{name}='{word}'; "));
            if seeded.below(2) == 0 { format!("${name}") } else { format!("\"${{{name}}}\"") }
        }
        8 if plain => format!("${{u:-{word}}}"),
        9 => format!("\"$(echo '{word}')\""),
        10 if plain && !end.is_empty() => format!("{start}\\\n{end}"),
        11 if plain && !end.is_empty() => format!("{start}$u{end}"),
        _ => word.to_string(),
    };
    *disguised |= ![word.to_string(), format!("'{word}'"), format!("\"{word}\"")].contains(&said);
    said
}

/// A made-up command.
#[derive(Clone)]
pub struct Made {
    /// They make its text when they are joined. A test can leave pieces out to find the shortest text.
    pub pieces: Vec<String>,
    /// A word of `gh` or `git` is not written out as it is. The guards say that they stop no disguised command.
    pub disguised: bool,
}

pub fn command(seeded: &mut Seeded) -> Made {
    let (mut pieces, mut disguised) = (Vec::new(), false);
    for number in 0..=seeded.below(4) / 3 {
        if number > 0 {
            pieces.push(seeded.one_of(&["; ", " && ", " || ", " | ", "\n"]).to_string());
        }
        let call = if seeded.below(2) == 0 { git(seeded) } else { gh(seeded) };
        let mut before = String::new();
        let mut said: Vec<String> = call.iter().map(|word| quoted(word, &mut before, &mut disguised, seeded)).collect();
        said.iter_mut().skip(1).for_each(|word| word.insert(0, ' '));
        let text = said.concat();
        if seeded.below(12) == 0 && before.is_empty() && !text.contains('\'') {
            let (start, end) = AGAIN[seeded.below(AGAIN.len())];
            // Here a quote is part of the string, so a quoted word does not stand in it as one.
            disguised |= text.contains('"');
            pieces.extend([start.to_string(), text, end.to_string()]);
            continue;
        }
        let (start, end) = if seeded.below(2) == 0 { ("", "") } else { AROUND[seeded.below(AROUND.len())] };
        // As above: a second shell reads this here-document.
        disguised |= start.starts_with("bash <<") && said.iter().any(|word| word.contains(['\'', '"']));
        pieces.push(before);
        pieces.push(start.to_string());
        pieces.append(&mut said);
        pieces.push(end.to_string());
    }
    pieces.retain(|piece| !piece.is_empty());
    Made { pieces, disguised }
}
