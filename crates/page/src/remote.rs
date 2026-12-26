//! A repository of the person on GitHub that pulsar alone writes: its branch `main` is one commit, which is replaced.
use std::collections::BTreeMap;
use std::path::PathBuf;

use base::programs::{Said, answer_to, command};
use base::text::{last_line, plain_line};
use base::{Fault, Result, fail};

pub(crate) const BRANCH: &str = "refs/heads/main";
const HERE: &str = "refs/state/main";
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

/// Git with the person's own `gh` login, for this one repository.
pub struct Remote {
    /// `<owner>/<name>`
    pub full: String,
    /// The bare clone on this computer.
    pub folder: PathBuf,
}

impl Remote {
    fn address(&self) -> String {
        format!("https://github.com/{}.git", self.full)
    }

    pub fn run(&self, args: &[&str], input: &[u8], env: &[(&str, &str)]) -> Said {
        let mut git = command("git", &[], None);
        git.arg("-C").arg(&self.folder);
        git.args(["-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential"]).args(args);
        git.envs([("GIT_TERMINAL_PROMPT", "0"), ("LC_ALL", "C")]).envs(env.iter().copied());
        answer_to(git, input, Some(SECONDS))
    }

    pub fn git(&self, args: &[&str]) -> Result<Vec<u8>> {
        self.git_with(args, &[], &[])
    }

    fn git_with(&self, args: &[&str], input: &[u8], env: &[(&str, &str)]) -> Result<Vec<u8>> {
        let said = self.run(args, input, env);
        if said.ok { Ok(said.out) } else { fail(format!("git {}: {}", args[0], plain_line(&last_line(&said.err)))) }
    }

    fn word(&self, args: &[&str]) -> Result<String> {
        self.git(args).map(|out| String::from_utf8_lossy(&out).trim().to_string())
    }

    /// The commit that is there now, which this fetches. None when the repository is empty.
    pub fn fetch(&self) -> Result<Option<String>> {
        if !self.folder.join("HEAD").exists() {
            std::fs::create_dir_all(&self.folder).map_err(|error| Fault::at(&self.folder, error))?;
            self.git(&["init", "-q", "--bare"])?;
        }
        if self.word(&["ls-remote", &self.address(), BRANCH])?.is_empty() {
            return Ok(None);
        }
        self.git(&["fetch", "-q", "--no-tags", &self.address(), &format!("+{BRANCH}:{HERE}")])?;
        self.word(&["rev-parse", HERE]).map(Some)
    }

    /// Keep this content here. The answer is its blob.
    pub fn store(&self, data: &[u8]) -> Result<String> {
        let blob = self.git_with(&["hash-object", "-w", "--stdin"], data, &[])?;
        Ok(String::from_utf8_lossy(&blob).trim().into())
    }

    /// `commit` in the place of `head`, which is "" for a repository that is empty.
    pub fn push(&self, head: &str, commit: &str) -> Result<(), NotWritten> {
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
    pub fn commit(&self, blobs: &BTreeMap<String, String>, message: &str, parent: Option<&String>) -> Result<String> {
        let folder = tempfile::tempdir().map_err(|error| Fault::new(format!("no temporary folder could be made: {error}")))?;
        let index = folder.path().join("index").display().to_string();
        let env = [("GIT_INDEX_FILE", index.as_str())];
        let lines: String =
            blobs.iter().filter(|(_, blob)| !blob.is_empty()).map(|(path, blob)| format!("100644 {blob}\t{path}\0")).collect();
        self.git_with(&["read-tree", "--empty"], &[], &env)?;
        self.git_with(&["update-index", "-z", "--index-info"], lines.as_bytes(), &env)?;
        let tree = String::from_utf8_lossy(&self.git_with(&["write-tree"], &[], &env)?).trim().to_string();
        let mut args = vec!["-c", "user.name=pulsar", "-c", "user.email=pulsar@localhost", "commit-tree", &tree, "-m", message];
        args.extend(parent.into_iter().flat_map(|parent| ["-p", parent.as_str()]));
        self.word(&args)
    }
}
