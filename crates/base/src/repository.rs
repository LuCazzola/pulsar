//! A repository on this computer: its cache clone, its default branch, and what pulsar's own files say there.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::programs::{ASK, CLONE, FETCH, Said, answer_to, command, end_of, git, git_far, must};
use crate::routines::{address_in, full_name, owner_of, short_name, take_name};
use crate::text::last_line;
use crate::{Computer, Fault, Result, Table, fail, files, pause, tables};

pub const CONFIG: &str = ".skills/pulsar/config.toml";
/// Every branch of pulsar is under it.
const PREFIX: &str = "agents/pulsar/";
/// Where the agents' pull requests merge, unless a constellation names another branch.
pub const COLLECT: &str = "agents/pulsar/main";

/// A collection branch, `agents/pulsar/<name>`: the agents' pull requests merge into it, and the owner merges it into the
/// default branch. A work branch is one level down.
pub fn collection(branch: &str) -> bool {
    branch.strip_prefix(PREFIX).is_some_and(|name| !name.contains('/'))
}

/// The cache clone of a repository, just fetched.
pub struct Clone {
    pub repo: String,
    pub folder: PathBuf,
    /// The default branch, as the clone knows it.
    pub default: String,
}

impl Clone {
    /// It has no tags, and each branch in it is asked for by its whole name: git takes a tag `origin/main` before the branch.
    /// Two fetches of one clone fail on a locked ref, so each takes the clone's lock. A call that failed is made again ([`far`]).
    pub fn open(computer: &Computer, repo: &str, url: &str) -> Result<Clone> {
        let around = computer.state.join("repos").join(repo);
        let folder = around.join("base");
        let _fetch = files::lock_at(&around.join("fetch.lock"), true)?;
        let (ours, asked) = (owner_of(computer, repo)?, full_name(url));
        if !ours.is_empty() && !asked.is_empty() && !ours.eq_ignore_ascii_case(&asked) {
            return fail(format!("`{repo}` is {ours} on this computer, not {asked}, so nothing was read or changed"));
        }
        take_name(computer, repo, url)?;
        if folder.exists() {
            fetch(computer, &folder)?;
        } else {
            let part = around.join("base.part"); // half a clone, after a stop, is no clone
            if part.exists() {
                fs::remove_dir_all(&part).map_err(|error| Fault::at(&part, error))?;
            }
            // git takes away what a clone that failed had made, so the next try finds no folder.
            let clone = || {
                let mut clone = command("git", &["clone", "--quiet", "--no-tags", "--", url], None);
                clone.arg(&part);
                end_of(clone, Some(CLONE))
            };
            must(far(&computer.fetch_retries, clone), &format!("git clone {url}"))?;
            fs::rename(&part, &folder).map_err(|error| Fault::at(&folder, error))?;
        }
        let default = default_branch(&folder)?;
        Ok(Clone { repo: repo.into(), folder, default })
    }

    /// The clone as the last fetch left it, without a look at GitHub.
    pub fn as_fetched(computer: &Computer, repo: &str) -> Result<Clone> {
        let folder = computer.state.join("repos").join(repo).join("base");
        Ok(Clone { default: default_branch(&folder)?, repo: repo.into(), folder })
    }

    /// The clone of the repository that a checkout belongs to, as the last fetch left it. The checkout itself where there is none.
    pub fn of_checkout(computer: &Computer, checkout: &Path) -> Result<Clone> {
        let url = address_in(checkout).ok_or_else(|| Fault::new("not inside a git repository with an origin"))?;
        let repo = short_name(computer, &url)?;
        let base = computer.state.join("repos").join(&repo).join("base");
        let folder = if base.is_dir() { base } else { checkout.to_path_buf() };
        Ok(Clone { default: default_branch(&folder)?, repo, folder })
    }

    pub fn git(&self, args: &[&str]) -> Said {
        git(&self.folder, args)
    }

    /// The default branch as git names it in the clone.
    pub fn main(&self) -> String {
        format!("refs/remotes/origin/{}", self.default)
    }

    /// Work with this default branch from now on.
    pub fn take_default(&mut self, now: String) -> Result<()> {
        must(self.git(&["remote", "set-head", "origin", &now]), "git remote set-head origin")?;
        self.default = now;
        Ok(())
    }

    /// The mode and the path of each file, link and repository in a commit.
    pub fn listed(&self, commit: &str) -> Result<Vec<(String, String)>> {
        let said = self.git(&["ls-tree", "-r", "-z", commit]);
        if !said.ok {
            return fail(format!("commit {} is not on this computer", commit.chars().take(10).collect::<String>()));
        }
        let text = String::from_utf8_lossy(&said.out);
        let line =
            |line: &str| line.split_once('\t').and_then(|(about, path)| Some((about.split(' ').next()?.to_string(), path.to_string())));
        Ok(text.split('\0').filter_map(line).collect())
    }

    /// The bytes of a file in a commit, None when it is not there.
    pub fn show(&self, commit: &str, path: &str) -> Option<Vec<u8>> {
        Some(self.git(&["show", &format!("{commit}:{path}")])).filter(|said| said.ok).map(|said| said.out)
    }

    /// The text of a file on the default branch.
    pub fn text(&self, path: &str) -> Result<Option<String>> {
        let bytes = self.show(&self.main(), path);
        bytes
            .map(|bytes| String::from_utf8(bytes).map_err(|_| Fault::new(format!("{path} on the default branch is no text in UTF-8"))))
            .transpose()
    }

    /// `config.toml` of the default branch, None without one.
    pub fn config(&self) -> Result<Option<Table>> {
        let parse = |text: String| {
            tables::parse(&text).map_err(|error| Fault::new(format!("{CONFIG} on the default branch is not valid TOML: {error}")))
        };
        self.text(CONFIG)?.map(parse).transpose()
    }

    /// The default branch on GitHub when it is not the one of this clone any more. A fetch does not tell.
    pub fn moved_default(&self) -> Option<String> {
        let said = git_far(&self.folder, &["ls-remote", "--symref", "origin", "HEAD"], ASK).text();
        let now = said.strip_prefix("ref: refs/heads/")?.split_once("\tHEAD")?.0;
        (now != self.default).then(|| now.to_string())
    }

    pub fn has(&self, name: &str) -> bool {
        self.git(&["rev-parse", "--verify", "--quiet", name]).ok
    }

    /// Bring a collection branch in step with the default branch, which the owner works on. It is made when it is not there,
    /// moved forward when it is only behind, and given a merge commit when both moved. A fault when the two changed the same
    /// lines: a person merges them.
    pub fn follow_default(&self, computer: &Computer, target: &str) -> Result<()> {
        self.follow(computer, target, &self.default)
    }

    /// The same for the branch where a collection branch goes next, such as that of a goal before `agents/pulsar/main`.
    pub fn follow(&self, computer: &Computer, target: &str, next: &str) -> Result<()> {
        if pause::on(computer, &self.repo) {
            return Ok(()); // nothing goes to GitHub in a pause
        }
        if !collection(target) || target == self.default {
            return fail(format!("`{target}` is no collection branch `agents/pulsar/<name>`, so pulsar writes nothing there"));
        }
        let (ours, theirs) = (format!("refs/remotes/origin/{target}"), format!("refs/remotes/origin/{next}"));
        let contains = |new: &str, old: &str| self.git(&["merge-base", "--is-ancestor", old, new]).ok;
        let there = self.has(&ours);
        if there && contains(&ours, &theirs) {
            return Ok(());
        }
        let commit = if !there || contains(&theirs, &ours) { theirs } else { self.merged(target, next, &ours, &theirs)? };
        self.send(computer, &commit, target)
    }

    /// Whether git cannot merge the two collection branches by itself: both changed the same lines.
    pub fn conflicts(&self, target: &str, next: &str) -> bool {
        let [ours, theirs] = [target, next].map(|name| format!("refs/remotes/origin/{name}"));
        self.has(&ours) && self.has(&theirs) && !self.git(&["merge-tree", "--write-tree", "--no-messages", &ours, &theirs]).ok
    }

    /// Put a finished goal's branch into the branch where it goes next, with a merge commit. `goal` is the whole name of
    /// the commit that was looked at, and it holds all of `next`, so the merged result is that very tree. A branch that
    /// moved in the meantime refuses the push.
    pub fn take_goal(&self, computer: &Computer, next: &str, branch: &str, goal: &str) -> Result<()> {
        if pause::on(computer, &self.repo) {
            return fail("pulsar is paused");
        }
        if !collection(next) || !collection(branch) || next == self.default || next == branch {
            return fail(format!("`{branch}` goes into no branch but a collection branch `agents/pulsar/<name>`"));
        }
        let ours = format!("refs/remotes/origin/{next}");
        if !self.git(&["merge-base", "--is-ancestor", &ours, goal]).ok {
            return fail(format!("`{branch}` does not hold all of `{next}` yet"));
        }
        let tip = self.git(&["rev-parse", "--verify", &ours]).text();
        let tree = self.git(&["rev-parse", "--verify", &format!("{goal}^{{tree}}")]).text();
        let commit = self.commit(&tree, &[&tip, goal], &format!("Merge {branch} into {next}"))?;
        self.send(computer, &commit, next)
    }

    /// A commit of pulsar's own, with these parents.
    fn commit(&self, tree: &str, parents: &[&str], message: &str) -> Result<String> {
        let mut args = Vec::new();
        if self.git(&["config", "user.email"]).text().is_empty() {
            args.extend(["-c", "user.name=pulsar", "-c", "user.email=pulsar@localhost"]);
        }
        args.extend(["commit-tree", tree]);
        args.extend(parents.iter().flat_map(|parent| ["-p", *parent]));
        args.extend(["-m", message]);
        let commit = self.git(&args);
        if commit.ok { Ok(commit.text()) } else { fail(format!("could not make the commit: {}", last_line(&commit.err))) }
    }

    /// Put a commit on a collection branch, and only forward.
    fn send(&self, computer: &Computer, commit: &str, target: &str) -> Result<()> {
        // A push only moves a branch forward, so one that did arrive does no harm when it is made again.
        let push = ["push", "--quiet", "origin", &format!("{commit}:refs/heads/{target}")];
        let pushed = far(&computer.fetch_retries, || git_far(&self.folder, &push, FETCH));
        if !pushed.ok {
            return fail(format!("could not push `{target}`: {}", last_line(&pushed.err)));
        }
        let spec = format!("+refs/heads/{target}:refs/remotes/origin/{target}");
        let fetch = ["fetch", "--quiet", "--no-tags", "origin", &spec];
        let fetched = far(&computer.fetch_retries, || git_far(&self.folder, &fetch, FETCH));
        if fetched.ok { Ok(()) } else { fail(format!("could not fetch `{target}`: {}", last_line(&fetched.err))) }
    }

    /// A commit that merges `next` into a collection branch.
    fn merged(&self, target: &str, next: &str, ours: &str, theirs: &str) -> Result<String> {
        let tree = self.git(&["merge-tree", "--write-tree", ours, theirs]);
        let said = tree.text();
        if !tree.ok {
            let mut files: Vec<&str> = said.lines().skip(1).filter_map(|line| Some(line.rsplit_once('\t')?.1)).collect();
            files.sort_unstable();
            files.dedup();
            files.truncate(5);
            let what = if files.is_empty() { "the same lines".to_string() } else { files.join(", ") };
            return fail(format!(
                "`{target}` cannot take `{next}`: both changed {what}. Merge `{next}` into `{target}` by hand and push it; \
                 the agents start again after that"
            ));
        }
        self.commit(said.lines().next().unwrap_or(""), &[ours, theirs], &format!("Merge {next} into {target}"))
    }
}

/// What says that no second try can help: a refusal of the login, of the repository, of the host or of a push. A clone that
/// had no end in its time is one too. Git leaves half a clone then, and a second one could hold a run for hours.
const NEVER: [&str; 14] = [
    "permission denied",
    "authentication fail",
    "could not read username",
    "could not read password",
    "repository not found",
    "' not found",
    "does not appear to be a git repository",
    "host key verification failed",
    "identification has changed",
    "returned error: 401",
    "returned error: 403",
    "returned error: 404",
    "rejected]",
    "no end after 180 minutes",
];

/// Make a call that asks GitHub, and make it again when it failed: three times at most, after these waits in seconds. A
/// connection is cut with more texts than a list can hold, so only what is in [`NEVER`] is not tried again.
pub fn far(waits: &[u64], mut call: impl FnMut() -> Said) -> Said {
    let mut said = call();
    for wait in waits.iter().take(3) {
        let err = said.err.to_lowercase();
        if said.ok || NEVER.iter().any(|words| err.contains(words)) {
            break;
        }
        std::thread::sleep(Duration::from_secs(*wait));
        said = call();
    }
    said
}

fn fetch(computer: &Computer, folder: &Path) -> Result<()> {
    drop_tags(folder)?;
    let args = ["fetch", "--quiet", "--no-tags", "--prune", "origin"];
    must(far(&computer.fetch_retries, || git_far(folder, &args, FETCH)), "git fetch origin").map(drop)
}

/// A clone from before 0.3.17 can hold tags, and a tag stands in for a branch of the same name.
fn drop_tags(folder: &Path) -> Result<()> {
    // One git writes the lines that another reads: no name is an argument, where it could pass for an option, and none is read
    // as text on the way. A symbolic ref goes itself, not the branch that it names.
    let tags = git(folder, &["for-each-ref", "--format=delete %(refname)", "refs/tags"]);
    if !tags.ok {
        return must(tags, "git for-each-ref refs/tags").map(drop);
    }
    let delete = command("git", &["update-ref", "--no-deref", "--stdin"], Some(folder));
    must(answer_to(delete, &tags.out, None), "git update-ref: delete the tags").map(drop)
}

fn default_branch(folder: &Path) -> Result<String> {
    // Git keeps it in one small file, and each look at a clone asks. Where the file says nothing clear, git answers.
    if let Some(name) = fs::read_to_string(folder.join(".git/refs/remotes/origin/HEAD")).ok().as_deref().and_then(named) {
        return Ok(name);
    }
    let ask = || git(folder, &["symbolic-ref", "refs/remotes/origin/HEAD"]);
    let mut said = ask();
    if !said.ok {
        // The clone is older than the remote's HEAD.
        must(git_far(folder, &["remote", "set-head", "origin", "--auto"], ASK), "git remote set-head origin --auto")?;
        said = ask();
    }
    let name = must(said, "git symbolic-ref refs/remotes/origin/HEAD")?;
    Ok(name.strip_prefix("refs/remotes/origin/").unwrap_or(&name).to_string())
}

/// The branch in a symbolic ref such as `ref: refs/remotes/origin/main`, when it is nothing but that one line.
fn named(file: &str) -> Option<String> {
    let name = file.strip_prefix("ref: refs/remotes/origin/")?.strip_suffix('\n')?;
    let plain = !name.is_empty() && !name.chars().any(|one| one.is_whitespace() || one.is_control());
    plain.then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// How often a call is made that says `err` each time, and whether it ends well when the call after `fails` does.
    fn calls(waits: &[u64], err: &str, fails: u32) -> (u32, bool) {
        let made = Cell::new(0);
        let said = far(waits, || {
            made.set(made.get() + 1);
            Said { ok: made.get() > fails, err: err.into(), ..Said::default() }
        });
        (made.get(), said.ok)
    }

    #[test]
    fn a_call_that_failed_is_made_again_three_times_at_most() {
        for err in [
            "ssh: Connection reset by 140.82.121.3 port 22\nfatal: Could not read from remote repository.",
            "kex_exchange_identification: read: Connection reset by peer",
            "Received disconnect from 140.82.121.4 port 22:11: Bye Bye",
            "Connection closed by 140.82.121.3 port 22\nfatal: Could not read from remote repository.",
            "fatal: the remote end hung up unexpectedly\nfatal: early EOF",
            "fatal: unable to access 'https://github.com/a/b/': Could not resolve host: github.com",
            "fatal: unable to access 'https://github.com/a/b/': The requested URL returned error: 502",
            "error: cannot lock ref 'refs/remotes/origin/main': Unable to create '/x/main.lock': File exists.",
            "fatal: unable to access 'https://github.com/a/b/': Operation too slow. Less than 1 bytes/sec transferred the last 300 seconds",
            "fatal: unable to access 'https://github.com/a/b/': transfer closed with 4970 bytes remaining to read",
            "fatal: unable to access 'https://github.com/a/b/': Failed to connect to github.com port 443: Couldn't connect to server",
            "ssh: connect to host 10.1.2.3 port 22: Network is unreachable",
            "fatal: unable to access 'https://github.com/a/authentication/': The requested URL returned error: 503",
            "no end after 30 minutes, so it was stopped",
            "a text that nobody has seen yet",
        ] {
            assert_eq!(calls(&[0, 0, 0, 0], err, 1), (2, true), "{err}");
            assert_eq!(calls(&[0, 0, 0, 0], err, 9), (4, false), "{err}");
        }
        assert_eq!(calls(&[], "Connection reset by peer", 1), (1, false), "with no wait there is no second try");
    }

    #[test]
    fn a_refused_login_a_missing_repository_and_a_wrong_host_key_are_not_tried_again() {
        for err in [
            "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.",
            "Received disconnect from 140.82.121.4 port 22:2: Too many authentication failures",
            "remote: Invalid username or password.\nfatal: Authentication failed for 'https://github.com/a/b/'",
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
            "ERROR: Repository not found.\nfatal: Could not read from remote repository.",
            "fatal: unable to access 'https://github.com/a/b/': The requested URL returned error: 403",
            "Host key verification failed.\nfatal: Could not read from remote repository.",
            "@@@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @@@\nConnection closed by 1.2.3.4 port 22",
            "fatal: '/x' does not appear to be a git repository",
            "! [rejected] main -> main (non-fast-forward)",
            "! [remote rejected] main -> main (protected branch hook declined)",
            "fatal: repository 'https://github.com/a/b/' not found",
        ] {
            assert_eq!(calls(&[0, 0, 0], err, 9), (1, false), "{err}");
        }
        // Git leaves half a clone when it is stopped, and a second one of that length holds a run for hours.
        let stopped = format!("no end after {} minutes, so it was stopped", CLONE / 60);
        assert_eq!(calls(&[0, 0, 0], &stopped, 9), (1, false), "{stopped}");
    }
}
