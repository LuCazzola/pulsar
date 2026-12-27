//! The working copy of a loop: what a try changed, whether what measures is as it was, and the way back.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use base::programs::{self, answer_to, command, must};
use base::{Fault, Result, fail};

use crate::loop_form::{Form, covers};

/// A path that differs from the index or from `HEAD`.
pub struct Change {
    pub path: String,
    /// Git does not have it yet.
    new: bool,
}

pub struct Tree<'a>(pub &'a Path);

fn link(name: &str) -> Fault {
    Fault::new(format!(
        "a try makes no link and takes none back, and `May change` has one at or above `{name}`: put a file or a folder there"
    ))
}

/// For each file and link of what measures: its inode and its change time, of the link and of the file that it leads to.
/// The system moves that time at each write, rename and new time, and no program can set it back.
pub type Stamps = BTreeMap<String, Vec<(u64, i64, i64)>>;

/// The first names of a list, for a refusal.
fn listed<'a>(all: impl IntoIterator<Item = &'a str>) -> String {
    all.into_iter().take(5).map(|one| format!("`{one}`")).collect::<Vec<_>>().join(", ")
}

impl Tree<'_> {
    fn git(&self, args: &[&str]) -> Result<Vec<u8>> {
        // A changed mode and a link count, whatever the settings of this copy say.
        let all = [&["-c", "core.fileMode=true", "-c", "core.symlinks=true", "-c", "core.quotePath=false"][..], args].concat();
        let said = programs::git(self.0, &all);
        if !said.ok {
            return fail(format!("`git {}` failed: {}", args.join(" "), said.err));
        }
        Ok(said.out)
    }

    /// The names of an answer whose lines end with a null byte.
    fn names(&self, args: &[&str]) -> Result<Vec<String>> {
        let out = self.git(args)?;
        let text = |one: &[u8]| String::from_utf8(one.to_vec()).map_err(|_| Fault::new("a file has a name that is no text"));
        out.split(|byte| *byte == 0).filter(|one| !one.is_empty()).map(text).collect()
    }

    fn one(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.git(args)?).trim().to_string())
    }

    pub fn head(&self) -> Result<String> {
        self.one(&["rev-parse", "HEAD"])
    }

    pub fn subject(&self) -> Result<String> {
        self.one(&["log", "-1", "--format=%s"])
    }

    pub fn parent(&self) -> Result<String> {
        self.one(&["rev-parse", "HEAD^"])
    }

    /// The sandbox of a session puts empty, locked files where a program could look for its settings. They are nobody's change.
    fn is_placeholder(&self, path: &str) -> bool {
        let Ok(about) = fs::symlink_metadata(self.0.join(path)) else { return false };
        let locked = about.is_file() && about.len() == 0 && about.permissions().mode() & 0o222 == 0;
        path.starts_with(".claude/") || about.file_type().is_char_device() || locked
    }

    /// All that is not as `HEAD` has it. `form` says which paths the loop looks at in any case.
    pub fn changes(&self, form: &Form) -> Result<Vec<Change>> {
        // Such a mark would hide a change from git.
        let hidden = self
            .names(&["ls-files", "-v", "-z"])?
            .into_iter()
            .find(|line| line.starts_with(|sign: char| sign.is_lowercase() || sign == 'S'));
        if let Some(line) = hidden {
            return fail(format!("`{}` is marked so that git does not look at it: `git update-index` takes the mark away", &line[2..]));
        }
        let named = |path: &str| form.change.iter().chain(&form.measures).any(|place| covers(place, path));
        let status = self.names(&["status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames"])?;
        let all = status.iter().filter_map(|line| Some(Change { new: line.starts_with("??"), path: line.get(3..)?.to_string() }));
        Ok(all.filter(|change| !change.new || named(&change.path) || !self.is_placeholder(&change.path)).collect())
    }

    /// The files that git ignores in these places.
    fn ignored(&self, places: &[String]) -> Result<Vec<String>> {
        let all = ["--literal-pathspecs", "ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--"];
        self.names(&all.into_iter().chain(places.iter().map(String::as_str)).collect::<Vec<_>>())
    }

    /// What counts for the number in `May change` has to be kept or taken back with its try. A link, a repository of its own
    /// and a file that git ignores would be neither.
    pub fn takeable(&self, form: &Form) -> Result<()> {
        for place in &form.change {
            let above = Path::new(place).ancestors().skip(1).filter(|above| !above.as_os_str().is_empty());
            for name in above.filter_map(Path::to_str) {
                if self.0.join(name).is_symlink() {
                    return Err(link(name));
                }
            }
            self.plain(place)?;
        }
        let found = self.ignored(&form.change)?;
        if !found.is_empty() {
            return fail(format!(
                "git ignores files of `May change`, so no try can keep them or take them back: {}. Delete them, or take their place \
                 out of `May change`",
                listed(found.iter().map(String::as_str))
            ));
        }
        Ok(())
    }

    /// A job gets the files that git tracks, and no more. So none of what measures may be one that git ignores.
    pub fn tracked(&self, form: &Form) -> Result<()> {
        let found = self.ignored(&form.measures)?;
        if found.is_empty() {
            return Ok(());
        }
        fail(format!(
            "a job gets no file that git ignores, and `Measured by` has some: {}. Commit them, or give them as `data` of the job",
            listed(found.iter().map(String::as_str))
        ))
    }

    /// No link, no other repository and no empty folder is at `name` or below it.
    fn plain(&self, name: &str) -> Result<()> {
        let path = self.0.join(name);
        let Ok(about) = fs::symlink_metadata(&path) else { return Ok(()) };
        if about.is_symlink() {
            return Err(link(name));
        }
        if !about.is_dir() {
            return Ok(());
        }
        if fs::symlink_metadata(path.join(".git")).is_ok() {
            return fail(format!(
                "`{name}` is a repository of its own, so no commit of a try would have its files. Delete it, or take away its `.git`"
            ));
        }
        let mut empty = true;
        for entry in fs::read_dir(&path).map_err(|error| Fault::at(&path, error))? {
            let entry = entry.map_err(|error| Fault::at(&path, error))?;
            let below = entry.file_name().into_string().map_err(|_| Fault::at(&path, "holds a name that is no text"))?;
            self.plain(&format!("{name}/{below}"))?;
            empty = false;
        }
        if empty {
            return fail(format!(
                "`{name}` is an empty folder, which no commit holds, so no try can keep it or take it back. Delete it, or put a file \
                 into it"
            ));
        }
        Ok(())
    }

    /// Why these changes are no try, or nothing.
    pub fn refuse(&self, form: &Form, changes: &[Change], measured: &str) -> Result<()> {
        let measuring: Vec<&Change> = changes.iter().filter(|one| form.measures.iter().any(|place| covers(place, &one.path))).collect();
        if !measuring.is_empty() || self.measured(&form.measures)? != measured {
            let ignored = self.ignored(&form.measures)?;
            let what = match (measuring.is_empty(), ignored.is_empty()) {
                (false, _) => listed(measuring.iter().map(|one| one.path.as_str())),
                (true, true) => "their data".to_string(),
                (true, false) => format!("their data, where git ignores {}", listed(ignored.iter().map(String::as_str))),
            };
            return fail(format!(
                "this try changes what measures it, as compared with the plan: {what}. Take that change back. Another way to measure is a \
                 new plan, with a new start"
            ));
        }
        self.takeable(form)?;
        let unnamed: Vec<&Change> = changes.iter().filter(|one| !form.change.iter().any(|place| covers(place, &one.path))).collect();
        if !unnamed.is_empty() {
            return fail(format!(
                "this try changes files that the plan does not name: {}. Take them back",
                listed(unnamed.iter().map(|one| one.path.as_str()))
            ));
        }
        if changes.is_empty() {
            return fail("nothing changed, so there is nothing to try");
        }
        Ok(())
    }

    /// One id for the names, contents, modes and links of what measures. A file that git ignores counts too, and a link
    /// counts with what it leads to.
    pub fn measured(&self, places: &[String]) -> Result<String> {
        let mut lines = Vec::new();
        for place in places {
            for above in Path::new(place).ancestors().skip(1).filter(|above| !above.as_os_str().is_empty()) {
                if self.0.join(above).is_symlink() {
                    lines.push(format!("link above {place}"));
                }
            }
        }
        let all = self.files(places)?;
        let mut files = Vec::new();
        for name in &all {
            if name.contains('\n') {
                return fail("a file of what measures has a line break in its name");
            }
            let path = self.0.join(name);
            if let Ok(to) = fs::read_link(&path) {
                lines.push(format!("link {name} {}", to.display()));
            }
            match fs::metadata(&path) {
                Ok(about) if about.is_file() => files.push((name, about.permissions().mode() & 0o111 != 0)),
                Ok(about) if about.is_dir() => {} // a link to a folder: its files are in the list
                Ok(_) => lines.push(format!("other {name}")),
                Err(_) => lines.push(format!("gone {name}")),
            }
        }
        if !files.is_empty() {
            let input: String = files.iter().map(|(name, _)| format!("{name}\n")).collect();
            let ids = self.hash(&["hash-object", "--no-filters", "--stdin-paths"], &input)?;
            lines.extend(files.iter().zip(ids.lines()).map(|((name, runs), id)| format!("file {name} {runs} {id}")));
        }
        self.hash(&["hash-object", "--stdin"], &lines.join("\n"))
    }

    /// All files and links of these places, also behind a link.
    pub fn files(&self, places: &[String]) -> Result<BTreeSet<String>> {
        let mut all = BTreeSet::new();
        for place in places {
            self.walk(place, &mut Vec::new(), &mut all)?;
        }
        Ok(all)
    }

    /// `above` has the true paths of the folders around `name`, so that a link back up ends.
    fn walk(&self, name: &str, above: &mut Vec<PathBuf>, all: &mut BTreeSet<String>) -> Result<()> {
        let path = self.0.join(name);
        let Some(real) = fs::canonicalize(&path).ok().filter(|real| real.is_dir()) else {
            all.insert(name.to_string());
            return Ok(());
        };
        if path.is_symlink() {
            all.insert(name.to_string());
        }
        if above.contains(&real) {
            return Ok(());
        }
        above.push(real);
        for entry in fs::read_dir(&path).map_err(|error| Fault::at(&path, error))? {
            let entry = entry.map_err(|error| Fault::at(&path, error))?;
            let below = entry.file_name().into_string().map_err(|_| Fault::at(&path, "holds a name that is no text"))?;
            self.walk(&format!("{name}/{below}"), above, all)?;
        }
        above.pop();
        Ok(())
    }

    /// The stamps of these files. A folder has none: a cache that a run adds moves its change time.
    pub fn stamps(&self, files: &BTreeSet<String>) -> Stamps {
        let stamp = |name: &String| {
            let path = self.0.join(name);
            let both = [fs::symlink_metadata(&path), fs::metadata(&path)];
            let kept = both.into_iter().flatten().filter(|about| !about.is_dir());
            (name.clone(), kept.map(|about| (about.ino(), about.ctime(), about.ctime_nsec())).collect())
        };
        files.iter().map(stamp).collect()
    }

    /// Take away what a run made where git may not see it: new files of what measures, which had `before`, and ignored files
    /// of `May change`, which had none. Nothing behind a link is deleted.
    pub fn clear(&self, form: &Form, before: &BTreeSet<String>) -> Result<()> {
        let through_link = |name: &str| Path::new(name).ancestors().skip(1).any(|above| self.0.join(above).is_symlink());
        let new = self.files(&form.measures)?.into_iter().filter(|name| !before.contains(name) && !through_link(name));
        for name in new.chain(self.ignored(&form.change)?) {
            self.delete(&name)?;
        }
        Ok(())
    }

    /// Delete what git does not have, when it is there. Git names a repository of its own as one folder.
    fn delete(&self, name: &str) -> Result<()> {
        let path = self.0.join(name.trim_end_matches('/'));
        let Ok(about) = fs::symlink_metadata(&path) else { return Ok(()) };
        let gone = if about.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        gone.map_err(|error| Fault::at(&path, error))
    }

    /// All folders of the working copy, also those that git does not see: an empty one, and one that it ignores. Git's own and
    /// pulsar's are left out. Nothing behind a link is looked at, and a folder that the sandbox closes has none.
    pub fn folders(&self) -> Result<BTreeSet<PathBuf>> {
        let mut all = BTreeSet::new();
        let mut open = vec![self.0.to_path_buf()];
        while let Some(folder) = open.pop() {
            let entries = match fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) if matches!(error.kind(), ErrorKind::PermissionDenied | ErrorKind::NotFound) => continue,
                Err(error) => return Err(Fault::at(&folder, error)),
            };
            for entry in entries {
                let entry = entry.map_err(|error| Fault::at(&folder, error))?;
                let name = entry.file_name();
                let own = name == ".git" || (name == ".pulsar-run" && folder == self.0);
                if !own && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    open.push(entry.path());
                    all.insert(entry.path());
                }
            }
        }
        Ok(all)
    }

    /// Take away each empty folder that is not one of `before`. A new folder with files in it, such as a cache, stays.
    pub fn remove_new(&self, before: &BTreeSet<PathBuf>) -> Result<()> {
        // From the last to the first, so that a folder comes after all that it holds.
        let after = self.folders()?;
        let new: Vec<&PathBuf> = after.difference(before).collect();
        for folder in new.into_iter().rev() {
            match fs::remove_dir(folder) {
                Err(error) if !matches!(error.kind(), ErrorKind::DirectoryNotEmpty | ErrorKind::NotFound) => {
                    return Err(Fault::at(folder, error));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The tree that the index holds.
    pub fn staged(&self) -> Result<String> {
        self.one(&["write-tree"])
    }

    fn hash(&self, args: &[&str], input: &str) -> Result<String> {
        let said = answer_to(command("git", args, Some(self.0)), input, None);
        must(said, "git hash-object")
    }

    /// Put these changes into the index, and name the tree that it then holds: the content of the try.
    pub fn candidate(&self, changes: &[Change]) -> Result<String> {
        let paths: Vec<&str> = changes.iter().map(|one| one.path.as_str()).collect();
        self.git(&[&["--literal-pathspecs", "add", "-A", "-f", "--"][..], &paths].concat())?;
        self.staged()
    }

    /// Make the files those of this tree or commit. What git ignores stays.
    pub fn restore(&self, tree: &str, form: &Form) -> Result<()> {
        self.git(&["read-tree", tree])?;
        let _ = programs::git(self.0, &["update-index", "-q", "--refresh"]); // its exit code says that files differ
        for path in self.names(&["diff-files", "--name-only", "-z"])? {
            self.git(&["checkout-index", "-f", "--", &path])?;
        }
        for path in self.names(&["ls-files", "-z", "--others", "--exclude-standard"])? {
            let named = form.change.iter().any(|place| covers(place, &path));
            if named || !self.is_placeholder(&path) {
                self.delete(&path)?;
            }
        }
        // Git takes a file away and leaves its folder.
        for place in &form.change {
            self.prune(&self.0.join(place))?;
        }
        Ok(())
    }

    /// Delete each empty folder at `path` and below it. Nothing behind a link is looked at.
    fn prune(&self, path: &Path) -> Result<()> {
        if !fs::symlink_metadata(path).is_ok_and(|about| about.is_dir()) {
            return Ok(());
        }
        let mut empty = true;
        for entry in fs::read_dir(path).map_err(|error| Fault::at(path, error))? {
            let below = entry.map_err(|error| Fault::at(path, error))?.path();
            self.prune(&below)?;
            empty &= fs::symlink_metadata(&below).is_err();
        }
        if empty {
            fs::remove_dir(path).map_err(|error| Fault::at(path, error))?;
        }
        Ok(())
    }

    /// Move the branch back to `commit`. The files and the index stay as they are.
    pub fn back_to(&self, commit: &str) -> Result<()> {
        self.git(&["update-ref", "-m", "pulsar loop", "HEAD", commit])?;
        Ok(())
    }

    /// Commit this tree on the branch, with no hook of the copy, which could change what was measured.
    pub fn commit(&self, tree: &str, message: &str) -> Result<String> {
        let commit = self.one(&["commit-tree", tree, "-p", "HEAD", "-m", message])?;
        self.git(&["update-ref", "-m", "pulsar loop", "HEAD", &commit])?;
        Ok(commit)
    }
}
