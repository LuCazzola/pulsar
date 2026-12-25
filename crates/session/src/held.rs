//! What binds a session in its working copy, so that a setup command may not change it: the protected files, the instructions
//! that git has, and all in git's own folder that names a program.
use std::cell::Cell;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt::Display;
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use base::{Fault, Result, fail};
use ring::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY, SHA256};

use crate::WorkingCopy;
use crate::agent;
use crate::folder::{Folder, Stands};

/// Where git takes programs, settings and the objects of other folders from.
const GIT: [&str; 6] = [
    ".git/config",
    ".git/hooks",
    ".git/info/attributes",
    ".git/commondir",
    ".git/objects/info/alternates",
    ".git/objects/info/http-alternates",
];
/// What a clone and a commit write in git's folder. None of it names a program.
pub const GIT_WORK: [&str; 14] = [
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

/// The mark of what is no file, no folder and no link.
const NO_FILE: &str = "no plain file";
/// So many folders in each other are no repository, and a session could make more than the memory of this program holds.
const DEEPEST: usize = 200;
/// The most bytes that one check reads, far beyond any code. A file can claim any size and take no room on the disk, and to
/// read it would hold the runner for days.
const MOST_READ: u64 = 4 << 30;
const TOO_LARGE: &str = "with it there are more than 4 GB to read";

/// What one check may still read. Each look and each file takes from it, so the session does not choose how long the runner
/// reads by how it splits its files. None after one file did not fit.
pub struct Budget(Cell<Option<u64>>);

impl Budget {
    pub fn new() -> Budget {
        Budget(Cell::new(Some(MOST_READ)))
    }

    /// Whether the check had more to read than it may, so that what it saw is not all.
    pub fn spent(&self) -> bool {
        self.0.get().is_none()
    }

    fn take(&self, size: u64) -> io::Result<()> {
        self.0.set(self.0.get().and_then(|left| left.checked_sub(size)));
        if self.spent() { Err(io::Error::other(TOO_LARGE)) } else { Ok(()) }
    }
}

/// Whether a path has this form. The pattern has one `*` at most, which stands for any text.
pub fn fits(path: &str, pattern: &str) -> bool {
    match pattern.split_once('*') {
        None => path == pattern,
        Some((start, end)) => path.len() >= start.len() + end.len() && path.starts_with(start) && path.ends_with(end),
    }
}

/// Whether a pattern of `[protect] paths` names this path. A name with no `/` is that file at any depth, a single name that
/// ends in `/` is that folder at any depth, and anything else is a path from the top. Without the case, as some disks.
pub fn protects(pattern: &str, path: &str) -> bool {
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
    /// A path that cannot be looked at is a fault: what stands there would bind the session, and nobody would see it.
    pub fn now(work: &WorkingCopy, names: &[String]) -> Result<Held> {
        let top = work.top().map_err(|error| Fault::at(work.folder(), error))?;
        let budget = Budget::new();
        let mut look = Look::new(work.folder(), &budget);
        let own = Path::new(".git");
        if top.stands(own.as_os_str()).map_err(|error| look.unseen(own, error))? == Stands::Folder {
            let git = top.inner(own.as_os_str()).map_err(|error| look.unseen(own, error))?;
            for name in git.names().map_err(|error| look.unseen(own, error))? {
                if !GIT_WORK.iter().any(|work| name == *work) {
                    look.at(&git, &name, &own.join(&name))?;
                }
            }
            look.found.insert("the commit".into(), work.git(&["rev-parse", "HEAD"]).text());
        } else {
            look.at(&top, own.as_os_str(), own)?;
            look.found.entry(own.display().to_string()).or_insert_with(|| NO_FILE.into());
        }
        for name in names {
            look.follow(&top, name)?;
        }
        let mut found = look.found;
        found.retain(|name, _| !GIT_FREE.contains(&name.as_str()));
        Ok(Held(found))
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

/// A look at paths below one folder. It notes a mark for each file, and for what is no plain file its kind.
pub struct Look<'a> {
    /// The folder, for a message.
    top: &'a Path,
    pub found: BTreeMap<String, String>,
    /// Whether the caches of Python count. A check that runs from a protected folder makes them there.
    pub caches: bool,
    /// That of the whole check.
    budget: &'a Budget,
}

impl<'a> Look<'a> {
    pub fn new(top: &'a Path, budget: &'a Budget) -> Look<'a> {
        Look { top, found: BTreeMap::new(), caches: false, budget }
    }

    fn unseen(&self, name: &Path, error: impl Display) -> Fault {
        let why = format!("cannot be looked at ({error}), so nobody knows what binds the session, and none starts");
        Fault::at(&self.top.join(name), why)
    }

    /// Look at a path from the top. A link in place of a folder above counts as what it is. Such a folder that was moved away
    /// shows too.
    pub fn follow(&mut self, top: &Folder, path: &str) -> Result<()> {
        let path = Path::new(path);
        let (mut at, mut here) = (top.inner(OsStr::new(".")).map_err(|error| self.unseen(path, error))?, PathBuf::new());
        let mut parts = path.iter().peekable();
        while let Some(part) = parts.next() {
            here.push(part);
            let stands = at.stands(part).map_err(|error| self.unseen(&here, error))?;
            if parts.peek().is_none() || matches!(stands, Stands::Link(_)) {
                return self.at(&at, part, &here);
            }
            if stands != Stands::Folder {
                return Ok(());
            }
            at = at.inner(part).map_err(|error| self.unseen(&here, error))?;
        }
        Ok(())
    }

    /// Look at a name in an open folder, whose path from the top is `path`.
    pub fn at(&mut self, folder: &Folder, name: &OsStr, path: &Path) -> Result<()> {
        if path.components().count() > DEEPEST {
            return Err(self.unseen(path, "too many folders in each other"));
        }
        let mark = match folder.stands(name).map_err(|error| self.unseen(path, error))? {
            // A sandbox can leave an empty file for one that is not there.
            Stands::Nothing | Stands::File(0, _) => return Ok(()),
            Stands::Folder => {
                let inner = folder.inner(name).map_err(|error| self.unseen(path, error))?;
                for name in inner.names().map_err(|error| self.unseen(path, error))? {
                    if self.caches || name != "__pycache__" {
                        self.at(&inner, &name, &path.join(&name))?;
                    }
                }
                return Ok(());
            }
            Stands::File(size, _) => hash(folder, name, size, self.budget).map_err(|error| self.unseen(path, error))?,
            Stands::Link(to) => format!("link to {}", exact(&to)),
            Stands::Other => NO_FILE.into(),
        };
        self.found.insert(exact(path.as_os_str()), mark);
        Ok(())
    }
}

/// A name as a text. Two names that are no UTF-8 stay two.
fn exact(name: &OsStr) -> String {
    name.to_str().map_or_else(|| format!("{name:?}"), str::to_string)
}

fn hash(folder: &Folder, name: &OsStr, size: u64, budget: &Budget) -> io::Result<String> {
    digest(folder, name, size, budget, Context::new(&SHA256))
}

/// The name that git gives to a file with this content, as long as `like`: SHA-1 or SHA-256.
pub fn blob(folder: &Folder, name: &OsStr, like: &str, budget: &Budget) -> io::Result<String> {
    let mut context = Context::new(if like.len() == 64 { &SHA256 } else { &SHA1_FOR_LEGACY_USE_ONLY });
    match folder.stands(name)? {
        Stands::File(size, _) => {
            context.update(format!("blob {size}\0").as_bytes());
            digest(folder, name, size, budget, context)
        }
        Stands::Link(to) => {
            context.update(format!("blob {}\0", to.len()).as_bytes());
            context.update(to.as_bytes());
            Ok(hex(context))
        }
        _ => Err(io::Error::from(io::ErrorKind::InvalidInput)),
    }
}

/// The hash of a file that was seen with `size` bytes, which it takes from the budget first.
fn digest(folder: &Folder, name: &OsStr, size: u64, budget: &Budget, context: Context) -> io::Result<String> {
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
    budget.take(size)?;
    let file = folder.open(name)?;
    let about = file.metadata()?;
    if !about.is_file() || about.len() > size {
        return Err(io::Error::from(io::ErrorKind::InvalidInput)); // it changed since the look
    }
    let mut to = Hasher(context);
    io::copy(&mut file.take(size), &mut to)?; // no more: a program that is left over can write on without an end
    Ok(hex(to.0))
}

fn hex(context: Context) -> String {
    context.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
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
