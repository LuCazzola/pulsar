//! What binds a session in its working copy, so that a setup command may not change it: the protected files, the instructions
//! that git has, and all in git's own folder that names a program.
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use base::{Result, fail};
use ring::digest::{Context, SHA256};

use crate::WorkingCopy;
use crate::agent;

/// Where git takes programs and settings from.
const GIT: [&str; 4] = [".git/config", ".git/hooks", ".git/info/attributes", ".git/commondir"];
/// What a clone and a commit write in git's folder. None of it names a program.
const GIT_WORK: [&str; 14] = [
    "HEAD",
    "ORIG_HEAD",
    "FETCH_HEAD",
    "MERGE_HEAD",
    "MERGE_MODE",
    "MERGE_MSG",
    "index",
    "objects",
    "refs",
    "packed-refs",
    "logs",
    "shallow",
    "rebase-merge",
    "rebase-apply",
];
/// A setup may add notes and names of files to ignore.
const GIT_FREE: [&str; 4] = [".git/info/exclude", ".git/info/refs", ".git/COMMIT_EDITMSG", ".git/gc.log"];

/// Whether a path has this form. The pattern has one `*` at most, which stands for any text.
pub fn fits(path: &str, pattern: &str) -> bool {
    match pattern.split_once('*') {
        None => path == pattern,
        Some((start, end)) => path.len() >= start.len() + end.len() && path.starts_with(start) && path.ends_with(end),
    }
}

/// Whether a pattern of `[protect] paths` names this path. A name with no `/` is that file at any depth, a single name that
/// ends in `/` is that folder at any depth, and anything else is a path from the top. Without the case, as some disks.
fn protects(pattern: &str, path: &str) -> bool {
    let (pattern, path) = (pattern.to_lowercase(), path.to_lowercase());
    let name = pattern.trim_end_matches('/');
    match (name.contains('/'), pattern.ends_with('/')) {
        (false, false) => path.rsplit('/').next() == Some(name),
        (false, true) => path.split('/').any(|part| part == name),
        (true, _) => path == name || path.strip_prefix(name).is_some_and(|rest| rest.starts_with('/')),
    }
}

/// The paths in the copy that the setup may not change. `protected` are the patterns of the files that only a person changes.
pub fn names(work: &WorkingCopy, protected: &[String]) -> Result<Vec<String>> {
    let listed = work.git(&["ls-files", "-z"]);
    if !listed.ok {
        return fail(format!("git cannot list the files of {}: {}", work.folder().display(), listed.err));
    }
    let agents = agent::all();
    let texts: Vec<&str> = agents.iter().flat_map(|agent| [agent.instruction_files(), agent.skill_files()].concat()).collect();
    let binds = |path: &str| {
        let name = path.rsplit('/').next().unwrap_or(path);
        texts.iter().any(|text| fits(path, text) || name == *text) || protected.iter().any(|pattern| protects(pattern, path))
    };
    // Also where nothing stands yet: a setup may not make one.
    let from_top = protected.iter().filter(|name| !name.starts_with(['/', '~']) && !name.split('/').any(|part| part == ".."));
    let mut out: Vec<String> = from_top.map(|name| name.trim_end_matches('/').to_string()).filter(|name| !name.is_empty()).collect();
    out.extend(String::from_utf8_lossy(&listed.out).split('\0').filter(|path| !path.is_empty() && binds(path)).map(str::to_string));
    out.extend(GIT.map(str::to_string));
    out.sort();
    out.dedup();
    Ok(out)
}

/// What stands at these paths now, and in git's own folder: a mark for each file, and what is no plain file by its kind.
#[derive(Debug, PartialEq, Eq)]
pub struct Held(BTreeMap<String, String>);

impl Held {
    pub fn now(work: &WorkingCopy, names: &[String]) -> Held {
        let mut found = BTreeMap::new();
        let git = work.folder().join(".git");
        if fs::symlink_metadata(&git).is_ok_and(|about| about.is_dir()) {
            let there = fs::read_dir(&git).into_iter().flatten().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned());
            for name in there.filter(|name| !GIT_WORK.contains(&name.as_str())) {
                look(work, Path::new(&format!(".git/{name}")), &mut found);
            }
            found.insert("the commit".into(), work.git(&["rev-parse", "HEAD"]).text());
        } else {
            found.insert(".git".into(), kind(&git));
        }
        for name in names {
            let name = Path::new(name);
            // A link in place of a folder above counts as what it is. Such a folder that was moved away shows too.
            let mut above: Vec<&Path> = name.ancestors().skip(1).filter(|at| !at.as_os_str().is_empty()).collect();
            above.reverse();
            let link = above.into_iter().find(|at| work.folder().join(at).is_symlink());
            look(work, link.unwrap_or(name), &mut found);
        }
        found.retain(|name, _| !GIT_FREE.contains(&name.as_str()));
        Held(found)
    }

    /// The paths where the two are not the same.
    pub fn changed<'a>(&'a self, after: &'a Held) -> Vec<&'a str> {
        let mut names: Vec<&str> =
            self.0.keys().chain(after.0.keys()).filter(|name| self.0.get(*name) != after.0.get(*name)).map(String::as_str).collect();
        names.sort_unstable();
        names.dedup();
        names
    }
}

/// What stands at a path that is no plain file and no folder.
fn kind(path: &Path) -> String {
    fs::read_link(path).map_or_else(|_| "no plain file".into(), |to| format!("link to {}", to.display()))
}

fn look(work: &WorkingCopy, name: &Path, found: &mut BTreeMap<String, String>) {
    let full = work.folder().join(name);
    let Ok(about) = fs::symlink_metadata(&full) else { return };
    let mark = if about.is_dir() {
        let mut inside: Vec<PathBuf> =
            fs::read_dir(&full).into_iter().flatten().flatten().map(|entry| name.join(entry.file_name())).collect();
        inside.retain(|path| !path.ends_with("__pycache__")); // a check that runs from there makes them
        inside.sort();
        return inside.iter().for_each(|path| look(work, path, found));
    } else if about.is_file() {
        if about.len() == 0 {
            return; // a sandbox can leave an empty file for one that is not there
        }
        hash(work, name).unwrap_or_else(|error| format!("cannot be read: {error}"))
    } else {
        kind(&full)
    };
    found.insert(name.to_string_lossy().into_owned(), mark);
}

fn hash(work: &WorkingCopy, name: &Path) -> io::Result<String> {
    struct Hasher(Context);
    impl io::Write for Hasher {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut to = Hasher(Context::new(&SHA256));
    io::copy(&mut work.open(name)?, &mut to)?;
    Ok(to.0.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_names_what_the_settings_say() {
        for (pattern, path) in [
            ("AGENTS.md", "docs/agents.md"),
            ("keys/", "a/keys/b"),
            ("src/lib/", "src/lib/x"),
            ("src/lib.rs", "src/lib.rs"),
            (".claude/", ".claude/x"),
        ] {
            assert!(protects(pattern, path), "{pattern} {path}");
        }
        for (pattern, path) in
            [("AGENTS.md", "AGENTS.md.bak"), ("src/lib", "src/library"), ("src/lib.rs", "x/src/lib.rs"), ("keys/", "monkeys/x")]
        {
            assert!(!protects(pattern, path), "{pattern} {path}");
        }
        assert!(fits(".claude/rules/a.md", ".claude/rules/*.md") && !fits(".claude/rules/.m", ".claude/rules/*.md"));
    }
}
