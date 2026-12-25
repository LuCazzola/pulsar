//! The private state repository on GitHub: one commit that is replaced at each change.
//!
//! The runner writes it with the person's own `gh` login on this computer, so no new secret exists. No agent's session reaches
//! it: the sandbox hides the login, and a session's token opens the project alone, which [`crate::setup::readers`] measures.
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::LazyLock;

use base::programs::{Said, answer_to, command};
use base::text::{last_line, pattern, plain_line, slug};
use base::{Computer, Fault, Result, fail, files};
use regex::Regex;
use serde_json::Value;

use crate::github_api::ask;

const BRANCH: &str = "refs/heads/main";
const HERE: &str = "refs/state/main";
const README: &str = "# State of pulsar\n\nPulsar's runner writes this repository, and the control page reads it. Keep it private.\n\
                      Its history is replaced at each change: keep nothing of your own here.\n";
const MARK: &str = "# State of pulsar";
const SECONDS: u64 = 90;

/// Why nothing was written.
#[derive(Debug)]
pub enum NotWritten {
    /// Somebody pushed between the read and the write.
    Moved,
    Failed(Fault),
}

impl From<Fault> for NotWritten {
    fn from(fault: Fault) -> NotWritten {
        NotWritten::Failed(fault)
    }
}

/// What the repository holds now.
#[derive(Debug, Default)]
pub struct Tree {
    /// The commit, "" when the repository is empty.
    pub head: String,
    /// The blob of each file by its path, "" for what is no plain file.
    pub files: BTreeMap<String, String>,
}

impl Tree {
    /// The files that pulsar does not know. They stay, and they stop nothing: who has the page's token could stop the page with
    /// one of them.
    pub fn odd(&self) -> Vec<&str> {
        static OURS: LazyLock<Regex> = LazyLock::new(|| pattern(r"\A[\w.-]+/[\w.-]+/(state\.json|(requests|media)/[^/]+)\z"));
        self.files.keys().map(String::as_str).filter(|path| *path != "README.md" && !OURS.is_match(path)).collect()
    }
}

/// The new content of each path, None for one that goes.
pub type Changes = BTreeMap<String, Option<Vec<u8>>>;

pub struct StateBox {
    /// Its name on GitHub.
    pub full: String,
    /// The files of this computer about it.
    folder: PathBuf,
}

impl StateBox {
    pub fn of(computer: &Computer, full: &str) -> StateBox {
        StateBox { full: full.into(), folder: computer.state.join("page").join(slug(full)) }
    }

    /// What the loop of the page remembers of it.
    pub(crate) fn memory(&self) -> PathBuf {
        self.folder.join("look.json")
    }

    fn address(&self) -> String {
        format!("https://github.com/{}.git", self.full)
    }

    fn run(&self, args: &[&str], input: &[u8], env: &[(&str, &str)]) -> Said {
        let mut git = command("git", &[], None);
        git.arg("-C").arg(self.folder.join("state.git"));
        git.args(["-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential"]).args(args);
        git.envs([("GIT_TERMINAL_PROMPT", "0"), ("LC_ALL", "C")]).envs(env.iter().copied());
        answer_to(git, input, Some(SECONDS))
    }

    fn git(&self, args: &[&str]) -> Result<Vec<u8>> {
        self.git_with(args, &[], &[])
    }

    fn git_with(&self, args: &[&str], input: &[u8], env: &[(&str, &str)]) -> Result<Vec<u8>> {
        let said = self.run(args, input, env);
        if said.ok { Ok(said.out) } else { fail(format!("git {}: {}", args[0], plain_line(&last_line(&said.err)))) }
    }

    fn word(&self, args: &[&str]) -> Result<String> {
        self.git(args).map(|out| String::from_utf8_lossy(&out).trim().to_string())
    }

    /// GitHub's number of the repository. A fault unless GitHub says, now, that it is private and has this name.
    pub fn private(&self) -> Result<u64> {
        let answer = ask(&format!("repos/{}", self.full))?;
        let (full, about) = (&self.full, &answer.body);
        if answer.status != 200 {
            return fail(format!("{full} cannot be read (GitHub answered {}), so nothing is written", answer.status));
        }
        if about["private"] != true {
            return fail(format!("{full} is not private, so nothing is written: make it private on GitHub"));
        }
        let name = about["full_name"].as_str().unwrap_or("");
        if !name.eq_ignore_ascii_case(full) {
            return fail(format!("{full} is now {}: give it its name again on GitHub", plain_line(name)));
        }
        about["id"].as_u64().ok_or_else(|| Fault::new(format!("GitHub gave no number of {full}, so nothing is written")))
    }

    /// Whether this computer wrote into this very repository before, by its own note and GitHub's number of it. What lies in the
    /// repository now proves nothing: who has the page's token can replace it all.
    fn wrote_here(&self) -> bool {
        let noted = files::text(&self.folder.join("wrote")).ok().flatten().and_then(|text| text.trim().parse::<u64>().ok());
        noted.is_some() && ask(&format!("repos/{}", self.full)).is_ok_and(|now| now.status == 200 && now.body["id"].as_u64() == noted)
    }

    /// Fetch what is there. A repository without pulsar's README is somebody's work, and its history is never replaced. `ours`:
    /// blobs that this computer wrote there, which show that it is pulsar's also when its README was changed.
    pub fn fetch(&self, ours: &BTreeSet<String>) -> Result<Tree> {
        let folder = self.folder.join("state.git");
        if !folder.join("HEAD").exists() {
            std::fs::create_dir_all(&folder).map_err(|error| Fault::at(&folder, error))?;
            self.git(&["init", "-q", "--bare"])?;
        }
        if self.word(&["ls-remote", &self.address(), BRANCH])?.is_empty() {
            return Ok(Tree::default());
        }
        self.git(&["fetch", "-q", "--no-tags", &self.address(), &format!("+{BRANCH}:{HERE}")])?;
        let head = self.word(&["rev-parse", HERE])?;
        let listed = self.git(&["ls-tree", "-r", "-z", &head])?;
        let line = |line: &str| {
            let (about, path) = line.split_once('\t')?;
            let blob = match about.split(' ').collect::<Vec<_>>()[..] {
                ["100644" | "100755", "blob", blob] => blob,
                _ => "",
            };
            Some((path.to_string(), blob.to_string()))
        };
        let tree = Tree { files: String::from_utf8_lossy(&listed).split('\0').filter_map(line).collect(), head };
        let is_marked = || Ok::<_, Fault>(self.read(tree.files.get("README.md"))?.starts_with(MARK.as_bytes()));
        if !tree.files.is_empty() && !is_marked()? && !tree.files.values().any(|blob| ours.contains(blob)) && !self.wrote_here() {
            let named: String = plain_line(tree.odd().first().unwrap_or(&"README.md")).chars().take(80).collect();
            return fail(format!(
                "{} is not pulsar's own ({named}), so nothing is written: give pulsar a repository of its own",
                self.full
            ));
        }
        Ok(tree)
    }

    /// The content of a file of the [`Tree`], empty for none.
    pub fn read(&self, blob: Option<&String>) -> Result<Vec<u8>> {
        blob.filter(|blob| !blob.is_empty()).map_or(Ok(Vec::new()), |blob| self.git(&["cat-file", "blob", blob]))
    }

    /// The computers that one `state.json` names.
    pub fn computers_in(&self, tree: &Tree, path: &str) -> Vec<Value> {
        let state = self.read(tree.files.get(path)).ok().and_then(|text| serde_json::from_slice::<Value>(&text).ok());
        state.and_then(|state| state["computers"].as_array().cloned()).unwrap_or_default()
    }

    /// Keep this content here. The answer is its blob.
    pub fn store(&self, data: &[u8]) -> Result<String> {
        let blob = self.git_with(&["hash-object", "-w", "--stdin"], data, &[])?;
        Ok(String::from_utf8_lossy(&blob).trim().into())
    }

    /// Push the files with `changes` in the place of `tree`, only if the branch is still there: else nothing changed. While a
    /// request that was not handled is in it, the new commit keeps its history, which says who pushed that request.
    pub fn replace(&self, tree: &Tree, changes: &Changes) -> Result<String, NotWritten> {
        let number = self.private()?;
        let mut blobs = tree.files.clone();
        for (path, data) in changes {
            match data {
                Some(data) => blobs.insert(path.clone(), self.store(data)?),
                None => blobs.remove(path),
            };
        }
        blobs.insert("README.md".into(), self.store(README.as_bytes())?);
        let waits = blobs.keys().any(|path| path.contains("/requests/"));
        let commit = self.commit(&blobs, Some(&tree.head).filter(|head| waits && !head.is_empty()))?;
        self.push(&tree.head, &commit)?;
        files::write_whole(&self.folder.join("wrote"), &format!("{number}\n"))?;
        self.run(&["gc", "--auto", "-q"], &[], &[]); // without it the folder is only larger
        Ok(commit)
    }

    /// `commit` in the place of `head`, which is "" for a repository that is empty.
    fn push(&self, head: &str, commit: &str) -> Result<(), NotWritten> {
        const MOVED: [&str; 4] = ["stale info", "fetch first", "cannot lock ref", "reference already exists"];
        let lease = format!("--force-with-lease={BRANCH}:{head}");
        let said = self.run(&["push", "-q", &lease, &self.address(), &format!("{commit}:{BRANCH}")], &[], &[]);
        match said.ok {
            true => Ok(()),
            false if MOVED.iter().any(|sign| said.err.contains(sign)) => Err(NotWritten::Moved),
            false => Err(Fault::new(format!("the push to {} failed: {}", self.full, plain_line(&last_line(&said.err)))).into()),
        }
    }

    /// A new commit with exactly these files.
    fn commit(&self, blobs: &BTreeMap<String, String>, parent: Option<&String>) -> Result<String> {
        let folder = tempfile::tempdir().map_err(|error| Fault::new(format!("no temporary folder could be made: {error}")))?;
        let index = folder.path().join("index").display().to_string();
        let env = [("GIT_INDEX_FILE", index.as_str())];
        let lines: String =
            blobs.iter().filter(|(_, blob)| !blob.is_empty()).map(|(path, blob)| format!("100644 {blob}\t{path}\0")).collect();
        self.git_with(&["read-tree", "--empty"], &[], &env)?;
        self.git_with(&["update-index", "-z", "--index-info"], lines.as_bytes(), &env)?;
        let tree = String::from_utf8_lossy(&self.git_with(&["write-tree"], &[], &env)?).trim().to_string();
        let mut args = vec!["-c", "user.name=pulsar", "-c", "user.email=pulsar@localhost", "commit-tree", &tree, "-m", "pulsar state"];
        args.extend(parent.into_iter().flat_map(|parent| ["-p", parent.as_str()]));
        self.word(&args)
    }
}
