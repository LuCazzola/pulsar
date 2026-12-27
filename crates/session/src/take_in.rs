//! What a session does when its sandbox holds a file that git would replace: it takes a branch in, or goes to another one.
//!
//! The sandbox holds each protected file with a mount, so git stops half way with `unable to unlink old`. Here git moves all
//! other files. A held file stays as it is in the working copy. The list of files gets the version of the other side, and the
//! mark `skip-worktree`, so that `git commit -a` does not bring the old one back.
//!
//! This runs inside the session, with its rights only: it opens nothing. What may change a protected file is still the push's
//! to decide.
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use base::programs::{Said, answer_to, command};
use base::{Fault, Result, fail};
use rustix::fs::Access;

/// What a session is told in a merge that is not finished. `git merge --abort` stops at a held file that the merge changed.
const UNFINISHED: &str = "Settle it and `git commit`, or take it back with `pulsar take-in --abort`";

/// Bring `other` into what is checked out, as `git merge` does.
pub fn take_in(folder: &Path, other: &str) -> Result<String> {
    let copy = Copy::of(folder)?;
    let (head, theirs) = (copy.commit("HEAD")?, copy.commit(other)?);
    if copy.merging() {
        return fail(format!("a merge is not finished. {UNFINISHED}"));
    }
    if !copy.said(&["diff", "--cached", "--quiet", &head]).ok {
        return fail("something is staged. Commit it first, or take it back with `git reset`");
    }
    let ancestor = |one: &str, of: &str| copy.said(&["merge-base", "--is-ancestor", one, of]).ok;
    if ancestor(&theirs, &head) {
        return Ok(format!("{other} is in already"));
    }
    if ancestor(&head, &theirs) {
        let held = copy.move_to(&head, &theirs)?;
        copy.git(&["update-ref", "-m", "pulsar take-in", "HEAD", &theirs, &head])?;
        return Ok(format!("took in {other}{}", left(&held)));
    }

    let merged = Merged::of(&copy, &head, &theirs)?;
    // A held file that both sides changed is the other side's: the session cannot settle it, and may not decide it.
    let (held, open): (Vec<Entry>, Vec<Entry>) = merged.conflicts.into_iter().partition(|entry| copy.holds(&entry.path));
    let tree = if held.is_empty() {
        merged.tree
    } else {
        let paths: BTreeSet<&Path> = held.iter().map(|entry| entry.path.as_path()).collect();
        copy.tree_with(&merged.tree, &theirs, &paths.into_iter().collect::<Vec<_>>())?
    };
    let held = copy.move_to(&head, &tree)?;
    let branch = copy.said(&["symbolic-ref", "-q", "--short", "HEAD"]).text();
    let message = format!("Merge {other} into {}", if branch.is_empty() { &head } else { &branch });
    if open.is_empty() {
        let commit = copy.git(&["commit-tree", &tree, "-p", &head, "-p", &theirs, "-m", &message])?;
        copy.git(&["update-ref", "-m", "pulsar take-in", "HEAD", &commit, &head])?;
        return Ok(format!("took in {other}{}", left(&held)));
    }
    copy.leave_open(&theirs, &message, &open)?;
    let names: BTreeSet<_> = open.iter().map(|entry| entry.path.display().to_string()).collect();
    fail(format!(
        "{other} is in but for the conflicts in {}. Settle each, `git add` it, then `git commit`. `pulsar take-in --abort` takes the merge back{}",
        names.into_iter().collect::<Vec<_>>().join(", "),
        left(&held)
    ))
}

/// Check out a branch of this copy or of GitHub, or one commit, as `git switch` does.
pub fn switch(folder: &Path, to: &str) -> Result<String> {
    let copy = Copy::of(folder)?;
    let head = copy.commit("HEAD")?;
    if copy.merging() {
        return fail(format!("a merge is not finished. {UNFINISHED}"));
    }
    let name = format!("refs/heads/{to}");
    let here = |name: &str| copy.said(&["show-ref", "-q", "--verify", name]).ok;
    let new = !here(&name) && here(&format!("refs/remotes/origin/{to}"));
    let branch = new || here(&name);
    let sha = copy.commit(&if new { format!("origin/{to}") } else { to.to_string() })?;
    let held = copy.move_to(&head, &sha)?;
    if new {
        copy.git(&["branch", "--no-track", to, &sha])?;
    }
    if branch {
        copy.git(&["symbolic-ref", "-m", "pulsar switch", "HEAD", &name])?;
    } else {
        copy.git(&["update-ref", "--no-deref", "-m", "pulsar switch", "HEAD", &sha])?;
    }
    Ok(format!("{to} is checked out{}", left(&held)))
}

/// Take back a merge that is not finished, as `git merge --abort` does.
pub fn abort(folder: &Path) -> Result<String> {
    let copy = Copy::of(folder)?;
    if !copy.merging() {
        return fail("there is no merge to take back");
    }
    let (head, theirs) = (copy.commit("HEAD")?, copy.commit("MERGE_HEAD")?);
    let said = copy.said(&["diff-index", "--cached", "-z", "--no-renames", "--name-only", &head]);
    if !said.ok {
        return fail(format!("git cannot read the list of files: {}", said.err));
    }
    let held = copy.held_of(&said.out);
    let paths: Vec<&Path> = held.iter().map(PathBuf::as_path).collect();
    // Git refuses the whole abort for a held file that the merge gave another version. So the list gets HEAD's first.
    let held = copy.list(&head, &paths)?;
    if let Err(fault) = copy.git(&["merge", "--abort"]) {
        copy.list(&theirs, &paths)?;
        return Err(fault);
    }
    Ok(format!("the merge is taken back{}", left(&held)))
}

/// What to say about the files that stayed as they were.
fn left(held: &[PathBuf]) -> String {
    if held.is_empty() {
        return String::new();
    }
    let shown: Vec<_> = held.iter().take(5).map(|path| path.display().to_string()).collect();
    let more = if held.len() > shown.len() { format!(" and {} more", held.len() - shown.len()) } else { String::new() };
    format!(". Held by the sandbox, so the file here stays as it was, and git has another version: {}{more}", shown.join(", "))
}

/// One line of git's list of files: a mode, git's name for the content, and a stage. A mode `0` takes the path out.
struct Entry {
    mode: String,
    sha: String,
    stage: String,
    path: PathBuf,
}

impl Entry {
    /// `<mode> <sha> <stage>\t<path>`, which `git update-index --index-info` reads.
    fn line(&self) -> Vec<u8> {
        let mut line = format!("{} {} {}\t", self.mode, self.sha, self.stage).into_bytes();
        line.extend_from_slice(self.path.as_os_str().as_bytes());
        line.push(0);
        line
    }

    fn gone(path: &Path, sha_length: usize) -> Entry {
        Entry { mode: "0".into(), sha: "0".repeat(sha_length), stage: "0".into(), path: path.into() }
    }
}

/// What a merge of two commits gives, before anything is written.
struct Merged {
    tree: String,
    /// The stages of each file that has a conflict.
    conflicts: Vec<Entry>,
}

impl Merged {
    fn of(copy: &Copy, head: &str, theirs: &str) -> Result<Merged> {
        // It ends with 1 for conflicts, and prints the tree all the same.
        let said = copy.said(&["merge-tree", "--write-tree", "-z", head, theirs]);
        let mut parts = said.out.split(|byte| *byte == 0);
        let tree = String::from_utf8_lossy(parts.next().unwrap_or_default()).into_owned();
        if tree.len() < 40 || !tree.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return fail(format!("git cannot merge the two: {}", said.err));
        }
        let conflicts = if said.ok { Vec::new() } else { parts.take_while(|part| !part.is_empty()).filter_map(entry).collect() };
        Ok(Merged { tree, conflicts })
    }
}

/// `<mode> <sha> <stage>\t<path>`.
fn entry(line: &[u8]) -> Option<Entry> {
    let tab = line.iter().position(|byte| *byte == b'\t')?;
    let about = String::from_utf8_lossy(&line[..tab]).into_owned();
    let mut words = about.split(' ');
    let (mode, sha, stage) = (words.next()?.to_string(), words.next()?.to_string(), words.next()?.to_string());
    Some(Entry { mode, sha, stage, path: OsStr::from_bytes(&line[tab + 1..]).into() })
}

/// The working copy of the session, at its top.
struct Copy(PathBuf);

impl Copy {
    fn of(folder: &Path) -> Result<Copy> {
        let said = answer_to(command("git", &["rev-parse", "--show-toplevel"], Some(folder)), "", None);
        if said.ok { Ok(Copy(said.text().into())) } else { fail(format!("there is no git repository here: {}", said.err)) }
    }

    fn command(&self, args: &[&str]) -> Command {
        command("git", args, Some(&self.0))
    }

    fn said(&self, args: &[&str]) -> Said {
        answer_to(self.command(args), "", None)
    }

    fn git(&self, args: &[&str]) -> Result<String> {
        self.fed(self.command(args), "")
    }

    fn fed(&self, git: Command, input: impl AsRef<[u8]>) -> Result<String> {
        let what = git.get_args().map(OsStr::to_string_lossy).collect::<Vec<_>>().join(" ");
        let said = answer_to(git, input, None);
        if said.ok { Ok(said.text()) } else { fail(format!("`git {what}` failed: {}", said.err)) }
    }

    fn merging(&self) -> bool {
        self.said(&["rev-parse", "-q", "--verify", "MERGE_HEAD"]).ok
    }

    /// The held ones of git's list of names, each ending in a zero byte.
    fn held_of(&self, names: &[u8]) -> Vec<PathBuf> {
        let names = names.split(|byte| *byte == 0).filter(|name| !name.is_empty());
        names.map(|name| PathBuf::from(OsStr::from_bytes(name))).filter(|path| self.holds(path)).collect()
    }

    fn commit(&self, name: &str) -> Result<String> {
        let said = self.said(&["rev-parse", "-q", "--verify", "--end-of-options", &format!("{name}^{{commit}}")]);
        if said.ok { Ok(said.text()) } else { fail(format!("there is no commit `{name}` here: `git fetch origin` first")) }
    }

    /// Whether the sandbox keeps git from replacing this path: it, or a folder on the way to it, cannot be written, or it
    /// is a device. Where a protected file is missing, the sandbox puts `/dev/null`, which says that it can be written.
    fn holds(&self, path: &Path) -> bool {
        let mut at = self.0.clone();
        for part in path {
            at.push(part);
            match fs::symlink_metadata(&at) {
                Ok(about) if about.is_symlink() => return false,
                Ok(about) if about.file_type().is_char_device() => return true,
                Ok(_) if rustix::fs::access(&at, Access::WRITE_OK).is_err() => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        false
    }

    /// The entries that a tree has at these paths. A path that it does not have is taken out.
    fn entries(&self, tree: &str, paths: &[&Path]) -> Result<Vec<Entry>> {
        let mut git = self.command(&["--literal-pathspecs", "ls-tree", "-z", "--full-tree", tree, "--"]);
        git.args(paths);
        let said = answer_to(git, "", None);
        if !said.ok {
            return fail(format!("git cannot read the tree {tree}: {}", said.err));
        }
        // `<mode> blob <sha>\t<path>`
        let found: Vec<Entry> = said
            .out
            .split(|byte| *byte == 0)
            .filter_map(|line| {
                let mut found = entry(line)?;
                found.sha = std::mem::replace(&mut found.stage, "0".into());
                Some(found)
            })
            .collect();
        let gone = paths.iter().filter(|path| !found.iter().any(|entry| entry.path == **path));
        let gone: Vec<Entry> = gone.map(|path| Entry::gone(path, tree.len())).collect();
        Ok(found.into_iter().chain(gone).collect())
    }

    /// `tree` with what `from` has at these paths.
    fn tree_with(&self, tree: &str, from: &str, paths: &[&Path]) -> Result<String> {
        let folder = tempfile::tempdir().map_err(|error| Fault::new(format!("no temporary folder could be made: {error}")))?;
        let aside = |args: &[&str]| {
            let mut git = self.command(args);
            git.env("GIT_INDEX_FILE", folder.path().join("index"));
            git
        };
        self.fed(aside(&["read-tree", tree]), "")?;
        let lines: Vec<u8> = self.entries(from, paths)?.iter().flat_map(Entry::line).collect();
        self.fed(aside(&["update-index", "-z", "--index-info"]), lines)?;
        self.fed(aside(&["write-tree"]), "")
    }

    /// Move the files and the list of files from the commit that is checked out to `to`. The held paths that differ stay as
    /// they are in the working copy, and come back as the answer. Git refuses before it writes anything when a change that is
    /// not committed would be lost.
    fn move_to(&self, from: &str, to: &str) -> Result<Vec<PathBuf>> {
        let said = self.said(&["diff-tree", "-r", "-z", "--no-renames", "--name-only", from, to]);
        if !said.ok {
            return fail(format!("git cannot compare the two: {}", said.err));
        }
        let held = self.held_of(&said.out);
        let paths: Vec<&Path> = held.iter().map(PathBuf::as_path).collect();
        self.said(&["update-index", "-q", "--refresh"]);
        // Git gets a tree that leaves the held paths alone, so it never tries to replace one.
        let near = if held.is_empty() { to.to_string() } else { self.tree_with(to, from, &paths)? };
        self.git(&["read-tree", "-m", "-u", from, &near])?;
        if held.is_empty() {
            return Ok(held);
        }
        self.list(to, &paths)
    }

    /// Give the list of files what `tree` has at these held paths. Each one whose file here is another gets the mark
    /// `skip-worktree`, so that `git commit -a` leaves it, and those are the answer.
    fn list(&self, tree: &str, paths: &[&Path]) -> Result<Vec<PathBuf>> {
        // With no path, git would name the whole tree.
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let entries = self.entries(tree, paths)?;
        let lines: Vec<u8> = entries.iter().flat_map(Entry::line).collect();
        self.fed(self.command(&["update-index", "-z", "--index-info"]), lines)?;
        self.said(&["update-index", "-q", "--refresh"]);
        let mut git = self.command(&["--literal-pathspecs", "diff-files", "-z", "--name-only", "--"]);
        git.args(paths);
        let said = answer_to(git, "", None);
        if !said.ok {
            return fail(format!("git cannot compare the files with the list: {}", said.err));
        }
        let mut other: Vec<PathBuf> =
            said.out.split(|byte| *byte == 0).filter(|name| !name.is_empty()).map(|name| OsStr::from_bytes(name).into()).collect();
        let marked: Vec<u8> = other.iter().flat_map(|path| [path.as_os_str().as_bytes(), b"\0"].concat()).collect();
        self.fed(self.command(&["update-index", "-z", "--skip-worktree", "--stdin"]), marked)?;
        // What the tree does not have stays as a file that git does not know. `git add -A` leaves it so.
        let gone = entries.iter().filter(|entry| entry.mode == "0" && self.0.join(&entry.path).exists());
        let gone: Vec<PathBuf> = gone.map(|entry| entry.path.clone()).collect();
        self.ignore(gone.iter().map(PathBuf::as_path))?;
        // A placeholder is no version of the file.
        other.extend(gone.into_iter().filter(|path| !self.placeholder(path)));
        Ok(other)
    }

    /// Whether what is here is only what the sandbox puts where a protected file is missing: `/dev/null`, or an empty file
    /// that cannot be written.
    fn placeholder(&self, path: &Path) -> bool {
        let at = self.0.join(path);
        fs::symlink_metadata(&at).is_ok_and(|about| {
            let empty = about.is_file() && about.len() == 0 && rustix::fs::access(&at, Access::WRITE_OK).is_err();
            about.file_type().is_char_device() || empty
        })
    }

    /// Add each path to the list of what git ignores, unless its line is there.
    fn ignore<'a>(&self, paths: impl Iterator<Item = &'a Path>) -> Result<()> {
        let wanted: Vec<Vec<u8>> = paths
            .map(|path| {
                let mut line = vec![b'/'];
                for byte in path.as_os_str().as_bytes() {
                    if b"*?[\\ ".contains(byte) {
                        line.push(b'\\');
                    }
                    line.push(*byte);
                }
                line
            })
            .collect();
        if wanted.is_empty() {
            return Ok(());
        }
        let file = self.0.join(self.git(&["rev-parse", "--git-path", "info/exclude"])?);
        let there = match fs::read(&file) {
            Ok(there) => there,
            Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(Fault::at(&file, error)),
        };
        let new = wanted.iter().filter(|line| !there.split(|byte| *byte == b'\n').any(|old| old == line.as_slice()));
        let mut lines: Vec<u8> = new.flat_map(|line| [b"\n", line.as_slice()].concat()).collect();
        if lines.is_empty() {
            return Ok(());
        }
        lines.push(b'\n');
        let put = || fs::File::options().append(true).create(true).open(&file)?.write_all(&lines);
        put().map_err(|error| Fault::at(&file, error))
    }

    /// Leave the merge for the session to finish: git's own note of it, and the stages of each file with a conflict.
    fn leave_open(&self, theirs: &str, message: &str, conflicts: &[Entry]) -> Result<()> {
        let mut lines = Vec::new();
        let paths: BTreeSet<&Path> = conflicts.iter().map(|entry| entry.path.as_path()).collect();
        lines.extend(paths.into_iter().flat_map(|path| Entry::gone(path, theirs.len()).line()));
        lines.extend(conflicts.iter().flat_map(Entry::line));
        self.fed(self.command(&["update-index", "-z", "--index-info"]), lines)?;
        for (name, text) in [("MERGE_HEAD", format!("{theirs}\n")), ("MERGE_MSG", format!("{message}\n")), ("MERGE_MODE", String::new())] {
            let file = self.0.join(self.git(&["rev-parse", "--git-path", name])?);
            fs::write(&file, text).map_err(|error| Fault::at(&file, error))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// The sandbox of Claude Code puts `/dev/null` where a protected file is missing. A test makes no mount, so the device
    /// itself stands for it.
    #[test]
    fn a_device_is_held_though_it_says_it_can_be_written() {
        assert!(Copy("/dev".into()).holds(Path::new("null")));
    }

    /// A repository whose branch `with` has `.mcp.json` with this text, checked out, and whose branch `without` lacks it.
    fn repository(text: &str) -> (tempfile::TempDir, Copy) {
        let folder = tempfile::tempdir().expect("a folder");
        let copy = Copy(folder.path().into());
        let git = |args: &[&str]| {
            let all = ["-c", "user.name=x", "-c", "user.email=x@example.com", "-c", "core.hooksPath=/dev/null"];
            copy.git(&[&all, args].concat()).expect("git")
        };
        git(&["init", "-q", "-b", "without"]);
        git(&["commit", "-q", "--allow-empty", "-m", "first"]);
        git(&["switch", "-q", "-c", "with"]);
        fs::write(folder.path().join(".mcp.json"), text).expect("a file");
        git(&["add", "-f", ".mcp.json"]);
        git(&["commit", "-q", "-m", "second"]);
        (folder, copy)
    }

    /// The sandbox also puts an empty file that cannot be written where a protected file is missing.
    fn holds_empty(folder: &Path) {
        let file = folder.join(".mcp.json");
        fs::remove_file(&file).ok();
        fs::write(&file, "").expect("a file");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).expect("its mode");
    }

    #[test]
    fn an_empty_file_that_cannot_be_written_is_no_version_of_git() {
        for switches in [false, true] {
            let (folder, copy) = repository("{}\n");
            copy.git(&["symbolic-ref", "HEAD", "refs/heads/without"]).expect("git");
            copy.git(&["read-tree", "without"]).expect("git");
            holds_empty(folder.path());
            let said = if switches { switch(folder.path(), "with") } else { take_in(folder.path(), "with") };
            let said = said.expect("done");
            assert!(said.contains(".mcp.json"), "git has a version with content: {said}");
            let said = switch(folder.path(), "without").expect("done");
            assert!(!said.contains("another version"), "{said}");
        }
    }

    #[test]
    fn a_line_is_ignored_once() {
        let (folder, copy) = repository("{}\n");
        let exclude = folder.path().join(".git/info/exclude");
        fs::create_dir_all(folder.path().join(".git/info")).expect("a folder");
        fs::write(&exclude, "/mine\n").expect("a file");
        holds_empty(folder.path());
        for _ in 0..2 {
            copy.git(&["symbolic-ref", "HEAD", "refs/heads/with"]).expect("git");
            copy.git(&["read-tree", "with"]).expect("git");
            switch(folder.path(), "without").expect("done");
        }
        let lines = fs::read_to_string(&exclude).expect("a file");
        let lines: Vec<&str> = lines.lines().filter(|line| !line.is_empty()).collect();
        assert_eq!(lines, ["/mine", "/.mcp.json"]);
    }
}
