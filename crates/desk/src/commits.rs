//! What a branch brings, read in a folder of the runner's own. The session makes the commits and can give any bytes, so git
//! checks each object, and no git of the runner opens the session's repository.
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use base::programs::Said;
use base::repository::Clone as Cached;
use base::text::last_line;
use base::{Fault, Result, fail};
use github::asking::runner;
use guard::role::touches;

use crate::hands::Tray;

/// The most that a request brings.
const BUNDLE_BYTES: u64 = 300_000_000;
/// The first line of a bundle with all of its objects. The newer form can leave some out.
const BUNDLE: &[u8] = b"# v2 git bundle\n";
/// The list of commits stands before the objects.
const HEAD_BYTES: u64 = 10_000_000;

/// The commit of a branch on GitHub, as the clone or a folder with its branches knows it, "" when it is not there.
pub(crate) fn tip(git: impl Fn(&[&str]) -> Said, branch: &str) -> String {
    let said = git(&["rev-parse", "-q", "--verify", &format!("refs/remotes/origin/{branch}^{{commit}}")]);
    if said.ok && !branch.is_empty() { said.text() } else { String::new() }
}

/// Whether this is the whole id of a commit.
pub(crate) fn is_whole(sha: &str) -> bool {
    sha.len() == 40 && sha.bytes().all(|sign| matches!(sign, b'0'..=b'9' | b'a'..=b'f'))
}

/// The commits that GitHub has, and what a request brings.
pub(crate) struct Commits<'a> {
    pub tray: Tray<'a>,
    default: String,
}

impl<'a> Commits<'a> {
    pub fn with(tray: Tray<'a>, clone: &Cached) -> Result<Commits<'a>> {
        tray.borrow(clone)?;
        Ok(Commits { tray, default: clone.default.clone() })
    }

    pub fn tip(&self, branch: &str) -> String {
        tip(|args| self.tray.said(args), branch)
    }

    pub fn has(&self, sha: &str) -> bool {
        self.tray.said(&["cat-file", "-t", sha]).text() == "commit"
    }

    /// Whether all of `old` is in `new` too.
    pub fn contains(&self, new: &str, old: &str) -> bool {
        self.tray.said(&["merge-base", "--is-ancestor", old, new]).ok
    }

    /// Take the commits that came with the request `name`. They must be those of `sha`, and whole.
    pub fn take(&self, work: &Path, name: &str, sha: &str) -> Result<()> {
        let path = self.tray.folder().join("in.bundle");
        let lost = |error: std::io::Error| Fault::at(&path, error);
        let mut file = File::options().read(true).write(true).create_new(true).open(&path).map_err(lost)?;
        if !runner::commits(work, name, BUNDLE_BYTES, &mut file)? {
            return fail(format!(
                "the commits did not arrive, or they are larger than {} MB. Take large files out of them",
                BUNDLE_BYTES / 1_000_000
            ));
        }
        let cannot = |why: &str| fail(format!("the commits cannot be taken: {why}. Run `git fetch origin`, then try again"));
        let mut head = Vec::new();
        file.rewind().map_err(lost)?;
        (&mut file).take(HEAD_BYTES).read_to_end(&mut head).map_err(lost)?;
        let Some(end) = head.windows(2).position(|two| two == b"\n\n").filter(|_| head.starts_with(BUNDLE)) else {
            return cannot("they are no bundle of git");
        };
        file.seek(SeekFrom::Start(end as u64 + 2)).map_err(lost)?;
        // Git before 2.46 does not check the objects of a bundle that it fetches, so they are checked here.
        let checked = self.tray.said_to(&["index-pack", "--stdin", "--fix-thin", "--fsck-objects"], file);
        if !checked.ok {
            return cannot(&last_line(&checked.err));
        }
        // And this looks whether each commit has all that it names.
        let from = path.display().to_string();
        let got = self.tray.said(&["fetch", "-q", "--no-tags", &from, "refs/pulsar/push:refs/pulsar/new"]);
        if !got.ok {
            return cannot(&last_line(&got.err));
        }
        if self.tray.git(&["rev-parse", "refs/pulsar/new"])? != sha {
            return fail("the commits that arrived are not the one that was named");
        }
        Ok(())
    }

    /// Refuse a new commit that names another address than the agents' app. A commit of somebody else that a rebase or a
    /// cherry-pick made again keeps its author and the time, so it is on GitHub too.
    pub fn are_ours(&self, sha: &str, email: &str) -> Result<()> {
        let named = |which: &[&str]| -> Result<Vec<Vec<String>>> {
            let said = self.tray.git(&[&["rev-list", "--format=%h%x00%ce%x00%ae%x00%at"], which].concat())?;
            let lines = said.lines().filter(|line| line.contains('\0'));
            Ok(lines.map(|line| line.split('\0').map(str::to_string).collect()).collect())
        };
        let mut odd = named(&[sha, "--not", "--remotes=origin"])?;
        odd.retain(|commit| commit[1] != email || commit[2] != email);
        if odd.is_empty() {
            return Ok(());
        }
        let there: BTreeSet<Vec<String>> = named(&["--remotes=origin"])?.into_iter().map(|commit| commit[2..].to_vec()).collect();
        match odd.iter().find(|commit| commit[1] != email || !there.contains(&commit[2..])) {
            None => Ok(()),
            Some(commit) => fail(format!(
                "commit {} names somebody else as who made it. Commit with the name and the address that the session has: \
                 `git rebase --exec 'git commit --amend --no-edit --reset-author' <the commit before it>`",
                commit[0]
            )),
        }
    }

    /// The files that a commit changes. One that is as it is on the default branch or on `target` is no change.
    pub fn changed(&self, sha: &str, target: &str) -> Result<BTreeSet<String>> {
        let main = self.tip(&self.default);
        let mut changed = self.since(&main, sha, "the default branch")?;
        for start in [main, self.tip(target)].iter().filter(|start| !start.is_empty()) {
            let still = self.differs(start, sha)?;
            changed.retain(|name| still.contains(name));
        }
        Ok(changed)
    }

    /// The files that a merge of `sha` into `target` brings there: each change since they parted, as GitHub lists them for a
    /// pull request. A file that is put back to its text on the default branch counts, because the target loses its own.
    pub fn brings(&self, sha: &str, target: &str) -> Result<BTreeSet<String>> {
        self.since(&self.tip(target), sha, "its target branch")
    }

    /// The files that changed between the commits that `sha` has in common with `other`, and `sha`.
    fn since(&self, other: &str, sha: &str, name: &str) -> Result<BTreeSet<String>> {
        let fork = self.tray.said(&["merge-base", "--all", other, sha]);
        if !fork.ok || other.is_empty() {
            return fail(format!("this branch has no commit in common with {name}. Start it from your target branch"));
        }
        // Two branches that were merged crosswise have several commits in common: a change since any of them counts.
        let mut changed = BTreeSet::new();
        for start in fork.text().lines() {
            changed.extend(self.differs(start, sha)?);
        }
        Ok(changed)
    }

    fn differs(&self, start: &str, sha: &str) -> Result<BTreeSet<String>> {
        let said = self.tray.said(&["diff-tree", "-r", "-z", "--name-only", "--no-renames", "--ignore-submodules=none", start, sha]);
        if !said.ok {
            return fail(format!("git cannot compare the commits: {}", last_line(&said.err)));
        }
        let names = said.out.split(|sign| *sign == 0).filter(|name| !name.is_empty());
        Ok(names.map(|name| String::from_utf8_lossy(name).into_owned()).collect())
    }
}

/// Those of the changed files that only a person changes.
pub(crate) fn protected<'n>(changed: &'n BTreeSet<String>, rules: &[String]) -> Vec<&'n str> {
    changed.iter().filter(|name| rules.iter().any(|rule| touches(name, rule))).map(String::as_str).collect()
}
