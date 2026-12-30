//! What the person can pick to link: the git projects in their home folder, and the repositories that they may
//! administer on GitHub, which [`clone`] brings into that folder.
//!
//! The search reads folder names. In a folder with `.git` it asks git for one address, which runs no program that the
//! folder's settings name. It writes nothing.
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use base::computer::{PersonsUmask, in_session_of_an_agent};
use base::programs::{ASK, CLONE, command, command_with_umask, end_of};
use base::{Computer, Fault, Result, fail, files, github, routines};
use regex::Regex;

use crate::link::refuse_pulsars_own;

/// How many folders deep the search looks below the home folder, and how long it looks.
const DEPTH: usize = 6;
const TIME: Duration = Duration::from_secs(5);
/// In the home folder, where a clone is made before it gets its name. What a cut clone left there goes with the next.
const PARTS: &str = ".pulsar-clone";

/// A git project on this computer whose `origin` is on GitHub.
#[derive(Debug, PartialEq)]
pub struct Found {
    /// `owner/name` on GitHub.
    pub repo: String,
    pub folder: PathBuf,
}

/// What the search of the home folder found.
pub struct Search {
    pub projects: Vec<Found>,
    /// Whether some folder was not looked at, for [`DEPTH`] or [`TIME`].
    pub stopped: bool,
}

/// The repositories that are linked here, in lower case: GitHub takes no notice of it.
fn linked(computer: &Computer) -> HashSet<String> {
    routines::all(computer).iter().map(|one| routines::full_name(one.text("url")).to_lowercase()).collect()
}

/// The repository that the folder itself is a checkout of, "" for none.
fn checkout_of(folder: &Path) -> String {
    if !fs::symlink_metadata(folder.join(".git")).is_ok_and(|about| about.is_dir() || about.is_file()) {
        return String::new();
    }
    let said = end_of(command("git", &["remote", "get-url", "origin"], Some(folder)), Some(2));
    if said.ok { routines::full_name(&said.text()) } else { String::new() }
}

/// The git projects in the home folder that have a GitHub remote and are not linked. It goes level by level, so the
/// near ones are found when the time ends. It follows no link, and leaves out hidden folders and pulsar's own.
pub fn search(computer: &Computer) -> Result<Search> {
    if in_session_of_an_agent() {
        return fail(crate::OWNERS);
    }
    search_for(computer, TIME)
}

fn search_for(computer: &Computer, time: Duration) -> Result<Search> {
    let end = Instant::now() + time;
    let linked = linked(computer);
    let home = computer.home.canonicalize().map_err(|error| Fault::at(&computer.home, error))?;
    let mut found = Search { projects: Vec::new(), stopped: false };
    let mut waiting = VecDeque::from([(home, 0)]);
    while let Some((folder, depth)) = waiting.pop_front() {
        if Instant::now() >= end {
            found.stopped = true;
            break;
        }
        if depth > 0 {
            let repo = checkout_of(&folder);
            if !repo.is_empty() {
                // A project is not looked into: what it holds are its own parts.
                if !linked.contains(&repo.to_lowercase()) {
                    found.projects.push(Found { repo, folder });
                }
                continue;
            }
        }
        // A folder that cannot be read holds nothing that the person could link.
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let hidden = entry.file_name().to_str().is_none_or(|name| name.starts_with('.'));
            // The type of the entry itself: a link to a folder is none.
            if hidden || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let path = entry.path();
            if refuse_pulsars_own(computer, &path).is_err() {
                continue;
            }
            if depth == DEPTH {
                found.stopped = true;
                break;
            }
            waiting.push_back((path, depth + 1));
        }
    }
    found.projects.sort_by(|a, b| (a.repo.to_lowercase(), &a.folder).cmp(&(b.repo.to_lowercase(), &b.folder)));
    Ok(found)
}

/// `owner/name` with nothing else in it: no path, option or address. A name with a dot first would be a hidden folder.
fn folder_name(repo: &str) -> Result<&str> {
    static FULL: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9-]*/([A-Za-z0-9_-][A-Za-z0-9._-]*)$").ok());
    let name = FULL.as_ref().and_then(|full| full.captures(repo)).and_then(|found| found.get(1));
    name.map(|name| name.as_str())
        .ok_or_else(|| Fault::new("that is no repository that can be cloned here: type the folder of your own clone"))
}

/// The repositories that the person's own `gh` may administer and that are not linked, the last changed first.
pub fn on_github(computer: &Computer) -> Result<Vec<String>> {
    if in_session_of_an_agent() {
        return fail(crate::OWNERS);
    }
    const LIST: &str = "user/repos?per_page=100&sort=pushed";
    let words = ["-X", "GET", "--paginate", LIST, "--jq", ".[] | select(.permissions.admin) | .full_name"];
    let said = github::answered(end_of(github::gh(None, &words), Some(ASK)))?;
    let linked = linked(computer);
    let names = said.text().lines().filter(|one| folder_name(one).is_ok()).map(str::to_string).collect::<Vec<_>>();
    Ok(names.into_iter().filter(|one| !linked.contains(&one.to_lowercase())).collect())
}

/// What is at the folder that a clone would make.
#[derive(Debug, PartialEq)]
pub enum At {
    Nothing,
    /// A checkout of the same repository: it can be linked as it is.
    Same,
    /// Anything else. It is never written to.
    Other,
}

/// The folder in the home folder that a clone of `repo` would make, and what is there now.
pub fn target(computer: &Computer, repo: &str) -> Result<(PathBuf, At)> {
    let folder = computer.home.join(folder_name(repo)?);
    refuse_pulsars_own(computer, &folder)?;
    let at = match fs::symlink_metadata(&folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => At::Nothing,
        Err(error) => return Err(Fault::at(&folder, error)),
        Ok(about) if about.is_dir() && checkout_of(&folder).eq_ignore_ascii_case(repo) => At::Same,
        Ok(_) => At::Other,
    };
    Ok((folder, at))
}

fn taken(folder: &Path) -> Fault {
    Fault::new(format!("{} is there already, so nothing was cloned. Nothing in it was changed", folder.display()))
}

/// Make the clone in `parts`, then give it the name `folder`. Only `gh` gets the person's umask: the app answers its
/// other screens meanwhile, so its own stays closed.
fn bring(repo: &str, parts: &Path, part: &Path, folder: &Path, umask: PersonsUmask) -> Result<()> {
    fs::create_dir(parts).map_err(|error| Fault::at(parts, error))?;
    let into = part.to_str().ok_or_else(|| Fault::at(part, "is no text"))?;
    let gh = command_with_umask(umask, "gh", &["repo", "clone", repo, into], Some(parts));
    github::answered(end_of(gh, Some(CLONE)))?;
    // The name is taken first, which fails for anything that is there. Only an empty folder can be replaced.
    fs::create_dir(folder).map_err(|_| taken(folder))?;
    fs::rename(part, folder).map_err(|error| Fault::at(folder, error))
}

/// Clone `repo` into its folder in the home folder, with the rights of the person's own programs. The folder appears
/// only whole.
pub fn clone(computer: &Computer, repo: &str, umask: PersonsUmask) -> Result<PathBuf> {
    if in_session_of_an_agent() {
        return fail(crate::OWNERS);
    }
    let (folder, at) = target(computer, repo)?;
    if at != At::Nothing {
        return Err(taken(&folder));
    }
    let Some(_alone) = files::lock(computer, "clone", false)? else { return fail("another clone runs: wait for its end") };
    let parts = computer.home.join(PARTS);
    let clear = || match fs::symlink_metadata(&parts) {
        Ok(_) => fs::remove_dir_all(&parts).map_err(|error| Fault::at(&parts, error)),
        Err(_) => Ok(()),
    };
    clear()?;
    let part = parts.join(folder_name(repo)?);
    let made = bring(repo, &parts, &part, &folder, umask);
    let cleared = clear();
    made.map_err(|fault| Fault::new(format!("the clone of {repo} failed: {fault}")))?;
    cleared?;
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;

    use super::*;

    fn computer(at: &Path) -> Computer {
        let units = Systemd { units: at.join("units"), live: false };
        Computer::at(&at.join("home"), at.join("home/own/state"), at.join("home/own/config"), units, Vec::new())
    }

    #[test]
    fn a_search_at_a_limit_says_so_and_leaves_out_pulsars_own() {
        let made = tempfile::tempdir().expect("a folder");
        let computer = computer(made.path());
        let repo = |folder: &str| {
            let folder = computer.home.join(folder);
            fs::create_dir_all(&folder).expect("a folder");
            let git = |args: &[&str]| assert!(end_of(command("git", args, Some(&folder)), None).ok, "{args:?}");
            git(&["init", "-q"]);
            git(&["remote", "add", "origin", "https://github.com/ada/tool.git"]);
        };
        repo("a/b/c/d/e/near");
        repo("own/state/repos/demo");
        let all = search_for(&computer, TIME).expect("a search");
        assert_eq!(
            all.projects,
            [Found { repo: "ada/tool".into(), folder: computer.home.canonicalize().expect("home").join("a/b/c/d/e/near") }]
        );
        assert!(!all.stopped);
        fs::create_dir_all(computer.home.join("a/b/c/d/e/f/g")).expect("a folder");
        assert!(search_for(&computer, TIME).expect("a search").stopped, "one level too deep");
        let none = search_for(&computer, Duration::ZERO).expect("a search");
        assert!(none.stopped && none.projects.is_empty(), "no time");
    }

    #[test]
    fn only_a_plain_name_of_a_repository_is_cloned() {
        assert_eq!(folder_name("ada/my.tool_2").expect("a name"), "my.tool_2");
        for name in
            ["ada", "ada/..", "ada/.ssh", "../x", "ada/x/y", "-u/x", "ada/x y", "https://github.com/ada/x", "ada/x\n", "git@h:ada/x"]
        {
            assert!(folder_name(name).is_err(), "{name:?}");
        }
    }
}
