//! What a person or a skill reads about pulsar is held against the program: each command and option that `README.md`, `docs/`
//! and `skills/` name exists, each link leads somewhere, and nothing asks for the Python program.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use github::milestones::Preference;

/// The lines that may name Python: the file, and words of the line. Each is about the version before, or about the project of
/// somebody else.
const ABOUT_PYTHON: &[(&str, &str)] = &[("docs/safety.md", "azimuth's `open_ticket.py`")];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Each text by its path from the top of the repository.
fn texts() -> Vec<(String, String)> {
    let mut paths = vec!["README.md".to_string()];
    for folder in ["docs", "skills"] {
        for entry in fs::read_dir(root().join(folder)).expect("the folder") {
            let entry = entry.expect("an entry");
            let name = entry.file_name().into_string().expect("a plain name");
            if folder == "skills" {
                paths.push(format!("{folder}/{name}/SKILL.md"));
            } else if name.ends_with(".md") {
                paths.push(format!("{folder}/{name}"));
            }
        }
    }
    paths.sort();
    paths.into_iter().map(|path| (path.clone(), fs::read_to_string(root().join(&path)).expect("a text"))).collect()
}

/// The code of a text: each line of a block, with the lines that a `\` joins, and each span between backticks.
fn code(text: &str) -> Vec<String> {
    let (mut found, mut prose, mut joined, mut block) = (Vec::new(), String::new(), String::new(), false);
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            block = !block;
        } else if block {
            match line.strip_suffix('\\') {
                Some(start) => joined.push_str(start),
                None => found.push(std::mem::take(&mut joined) + line),
            }
        } else {
            prose.push_str(line);
            prose.push(' ');
        }
    }
    found.extend(prose.split('`').skip(1).step_by(2).map(str::to_string));
    found
}

/// What `pulsar <path> --help` prints, or None when there is no such command.
fn help<'a>(known: &'a mut BTreeMap<Vec<String>, Option<String>>, path: &[String]) -> Option<&'a str> {
    known
        .entry(path.to_vec())
        .or_insert_with(|| {
            let said = Command::new(env!("CARGO_BIN_EXE_pulsar")).args(path).arg("--help").env_clear().output().expect("the program");
            said.status.success().then(|| String::from_utf8_lossy(&said.stdout).into_owned())
        })
        .as_deref()
}

/// The words after each `pulsar` in a piece of code, up to the end of that command.
fn calls(code: &str) -> Vec<Vec<&str>> {
    let words: Vec<&str> = code.split_whitespace().collect();
    let is_pulsar = |word: &str| word == "pulsar" || word.ends_with("/bin/pulsar");
    let ends = |word: &str| ["--", "|", "&&", ";", "#"].contains(&word);
    words
        .iter()
        .enumerate()
        .filter(|(_, word)| is_pulsar(word))
        .map(|(at, _)| words[at + 1..].iter().copied().take_while(|word| !ends(word)).collect())
        .collect()
}

/// What is wrong with one call of the program.
fn wrong(known: &mut BTreeMap<Vec<String>, Option<String>>, words: &[&str]) -> Option<String> {
    let plain =
        |word: &str| !word.is_empty() && word.chars().all(|sign| sign.is_ascii_lowercase() || sign == '-') && !word.starts_with('-');
    let mut path: Vec<String> = Vec::new();
    for word in words {
        let word = word.trim_end_matches([',', '.', ':', ')']);
        let takes_commands = path.is_empty() || help(known, &path).is_some_and(|text| text.contains("\nCommands:"));
        if !takes_commands || !plain(word) {
            break;
        }
        path.push(word.to_string());
        if help(known, &path).is_none() {
            return Some(format!("there is no command `pulsar {}`", path.join(" ")));
        }
    }
    let text = help(known, &path).expect("a command that was just found").to_string();
    let has: BTreeSet<&str> = text.split(|sign: char| !(sign.is_ascii_alphanumeric() || sign == '-')).collect();
    words
        .iter()
        .map(|word| word.trim_matches(['[', ']', '(', ')', ',', '.']))
        .filter_map(|word| word.split('=').next())
        .find(|word| word.starts_with('-') && word.len() > 1 && !has.contains(word))
        .map(|option| format!("`pulsar {}` has no option `{option}`", path.join(" ")))
}

#[test]
fn each_command_and_option_in_the_texts_exists() {
    let mut known = BTreeMap::new();
    let mut faults = Vec::new();
    let mut seen = 0;
    for (path, text) in texts() {
        for piece in code(&text) {
            for words in calls(&piece) {
                seen += 1;
                faults.extend(wrong(&mut known, &words).map(|fault| format!("{path}: {fault}")));
            }
        }
    }
    assert!(seen > 50, "the texts name the program only {seen} times: the reader of code is broken");
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn a_command_and_an_option_that_do_not_exist_are_found() {
    let mut known = BTreeMap::new();
    for (code, fault) in [
        ("pulsar frobnicate", "no command `pulsar frobnicate`"),
        ("~/.local/share/pulsar/bin/pulsar place frobnicate x", "no command `pulsar place frobnicate`"),
        ("pulsar stop <constellation> [--soon]", "`pulsar stop` has no option `--soon`"),
    ] {
        let said = wrong(&mut known, &calls(code)[0]);
        assert!(said.as_deref().is_some_and(|said| said.contains(fault)), "{code}: {said:?}");
    }
    for code in ["pulsar stop <constellation> --round", "pulsar job start --issue 12 --hours 6 -- python train.py --epochs 3"] {
        assert_eq!(wrong(&mut known, &calls(code)[0]), None, "{code}");
    }
}

/// The name of a heading in a link, as GitHub makes it.
fn anchors(text: &str) -> BTreeSet<String> {
    let mut block = false;
    let mut found = BTreeSet::new();
    for line in text.lines() {
        block ^= line.starts_with("```");
        let Some(heading) = line.strip_prefix('#').filter(|_| !block) else { continue };
        let name: String = heading
            .trim_start_matches('#')
            .trim()
            .to_lowercase()
            .chars()
            .filter(|sign| sign.is_alphanumeric() || [' ', '-', '_'].contains(sign))
            .map(|sign| if sign == ' ' { '-' } else { sign })
            .collect();
        let again = (1..).map(|number| format!("{name}-{number}"));
        let free = std::iter::once(name.clone()).chain(again).find(|one| !found.contains(one)).expect("a free name");
        found.insert(free);
    }
    found
}

#[test]
fn each_link_inside_the_repository_leads_somewhere() {
    let mut faults = Vec::new();
    for (path, text) in texts() {
        let after = |mark: &str, end: char| {
            text.split(mark).skip(1).filter_map(|rest| rest.split_once(end).map(|(target, _)| target.to_string())).collect::<Vec<_>>()
        };
        for target in [after("](", ')'), after("src=\"", '"'), after("href=\"", '"')].concat() {
            if target.contains("://") || target.starts_with("mailto:") {
                continue;
            }
            let (file, anchor) = target.split_once('#').unwrap_or((&target, ""));
            let at = if file.is_empty() { root().join(&path) } else { root().join(&path).parent().expect("a folder").join(file) };
            if !at.exists() {
                faults.push(format!("{path}: {target} leads to no file"));
            } else if !anchor.is_empty() && !fs::read_to_string(&at).is_ok_and(|text| anchors(&text).contains(anchor)) {
                faults.push(format!("{path}: {target} leads to no heading"));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn the_texts_ask_for_no_python() {
    let mut faults = Vec::new();
    let mut used = BTreeSet::new();
    for (path, text) in texts() {
        for (number, line) in text.lines().enumerate() {
            let low = line.to_lowercase();
            let names = ["python", "openssl", "pulsar_core"].iter().any(|word| low.contains(word))
                || low.split(|sign: char| !(sign.is_alphanumeric() || sign == '.')).any(|word| word.trim_end_matches('.').ends_with(".py"));
            if !names {
                continue;
            }
            match ABOUT_PYTHON.iter().position(|(file, words)| *file == path && line.contains(words)) {
                Some(at) => {
                    used.insert(at);
                }
                None => faults.push(format!("{path}:{}: {line}", number + 1)),
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    assert_eq!(used.len(), ABOUT_PYTHON.len(), "an exception in this test names a line that is gone");
}

/// The plugin of 0.4.0 holds its skills and its hooks. The program has all else inside.
#[test]
fn a_skill_needs_no_other_file_of_the_plugin() {
    for (path, text) in texts() {
        for rest in text.split("CLAUDE_PLUGIN_ROOT}/").skip(1) {
            assert!(rest.starts_with("skills/") || rest.starts_with("hooks/"), "{path} needs {}", &rest[..rest.len().min(40)]);
        }
    }
}

/// A person who updated looks here for the way back.
#[test]
fn the_readme_and_the_changelog_name_the_way_back() {
    for path in ["README.md", "CHANGELOG.md"] {
        let text = fs::read_to_string(root().join(path)).expect("a text");
        // The newest entry of the changelog, not an older one.
        let newest = text.split("\n## ").take(2).collect::<String>();
        let part = if path == "CHANGELOG.md" { &newest } else { &text };
        assert!(part.contains("`pulsar update --back`"), "{path} does not name `pulsar update --back`");
    }
}

/// A prompt and the texts of a session send it to a part of the protocol by its name, in quotes. Each such part is there.
#[test]
fn each_part_of_the_protocol_that_is_named_is_there() {
    let read = |path: &str| fs::read_to_string(root().join(path)).expect("a text");
    let protocol = read("templates/pulsar/PROTOCOL.md");
    let parts: BTreeSet<&str> = protocol
        .lines()
        .filter_map(|line| line.strip_prefix("## ").or_else(|| Some(line.strip_prefix("**")?.split_once(".**")?.0)))
        .collect();
    let mut texts = vec![("the prompt of a run with a list `prefer`".to_string(), Preference::of(&["Speed".to_string()]).words)];
    for folder in ["templates/pulsar", "templates/pulsar/agents", "templates/pulsar/methods"] {
        for entry in fs::read_dir(root().join(folder)).expect("the folder") {
            let name = entry.expect("an entry").file_name().into_string().expect("a plain name");
            if name.ends_with(".md") {
                texts.push((format!("{folder}/{name}"), read(&format!("{folder}/{name}"))));
            }
        }
    }
    let naming = regex::Regex::new(r#"(?:\b(?:see|follow) "([^"]+)")|(?:"([^"]+)" in the protocol)"#).expect("a pattern");
    let mut seen = BTreeSet::new();
    for (path, text) in &texts {
        for found in naming.captures_iter(text) {
            let part = found.get(1).or_else(|| found.get(2)).expect("a name").as_str();
            assert!(parts.contains(part), "{path} names the part \"{part}\", which PROTOCOL.md lacks: {parts:?}");
            seen.insert(part.to_string());
        }
    }
    // The pattern finds the names, so that the case cannot pass on nothing.
    assert!(seen.contains("Preferences") && seen.contains("Stuck"), "{seen:?}");
}

/// A session's sandbox holds `.git/worktrees` read-only. The command that the protocol names for the "before" copy works there.
#[test]
fn the_command_for_the_before_copy_works_where_worktrees_cannot_be_written() {
    let protocol = fs::read_to_string(root().join("templates/pulsar/PROTOCOL.md")).expect("a text");
    let line = protocol.lines().find(|line| line.starts_with("\"Before\" is")).expect("the line about the before copy");
    let command = line.split('`').nth(1).expect("a command");
    let folder = tempfile::tempdir().expect("a folder");
    let work = folder.path();
    let run = |command: &str| {
        let who = [("GIT_AUTHOR_NAME", "x"), ("GIT_AUTHOR_EMAIL", "x@example.com")];
        let as_committer = [("GIT_COMMITTER_NAME", "x"), ("GIT_COMMITTER_EMAIL", "x@example.com")];
        let ran = Command::new("sh").args(["-c", command]).current_dir(work).envs(who).envs(as_committer).output().expect("a shell");
        assert!(ran.status.success(), "{command}: {}", String::from_utf8_lossy(&ran.stderr));
        String::from_utf8_lossy(&ran.stdout).trim().to_string()
    };
    run("git init -q && echo old > file && git add file && git commit -qm old");
    let before = run("git rev-parse HEAD");
    run("echo new > file && git commit -qam new && mkdir -p .git/worktrees .pulsar-run");
    let worktrees = work.join(".git/worktrees");
    let mode = |mode| fs::set_permissions(&worktrees, fs::Permissions::from_mode(mode)).expect("the rights");
    mode(0o555);
    run(&command.replace("<commit>", &before));
    mode(0o755);
    assert_eq!(fs::read_to_string(work.join(".pulsar-run/before/file")).expect("the file"), "old\n");
}

/// The commands that `pulsar --help` lists and that have no row in the table of `page`.
fn without_a_row(known: &mut BTreeMap<Vec<String>, Option<String>>, page: &str) -> Vec<String> {
    let listed = help(known, &[]).and_then(|text| text.split_once("\nCommands:\n")).map_or("", |(_, rest)| rest);
    let names = listed.lines().take_while(|line| !line.is_empty()).filter_map(|line| line.strip_prefix("  ")?.split_whitespace().next());
    let guards = |name: &str| name.ends_with("-guard") || name == "help";
    let without = names.filter(|name| !guards(name) && !page.lines().any(|line| line.starts_with(&format!("| `pulsar {name}` |"))));
    without.map(str::to_string).collect()
}

#[test]
fn each_command_for_a_person_is_in_the_page_of_the_app() {
    let mut known = BTreeMap::new();
    let page = fs::read_to_string(root().join("docs/app.md")).expect("the page");
    assert_eq!(without_a_row(&mut known, &page), Vec::<String>::new(), "docs/app.md has no row for these commands");
    let less: String = page.lines().filter(|line| !line.starts_with("| `pulsar open` |")).map(|line| format!("{line}\n")).collect();
    assert_eq!(without_a_row(&mut known, &less), ["open"]);
}

/// A command that waits for its place in the app says why, and not only that it waits.
#[test]
fn no_row_of_the_page_of_the_app_says_so_far_or_for_now() {
    let page = fs::read_to_string(root().join("docs/app.md")).expect("the page");
    let waits =
        |line: &&str| line.starts_with("| `pulsar ") && ["so far", "for now"].iter().any(|words| line.to_lowercase().contains(words));
    assert_eq!(page.lines().filter(waits).collect::<Vec<_>>(), Vec::<&str>::new());
}
