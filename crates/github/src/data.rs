//! What GitHub answers, as far as pulsar reads it. A key that a decision needs has no usual value: without it the answer is
//! a fault. An account without a login is nobody, and nobody is trusted.
use base::{Fault, Result};
use guard::trust::Account;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// The answer in the form that the program needs. The fault does not show it: it can hold a stranger's words.
pub fn read<T: DeserializeOwned>(answer: Value, path: &str) -> Result<T> {
    serde_json::from_value(answer).map_err(|_| Fault::new(format!("GitHub's answer to {path} has a form that pulsar does not know")))
}

#[derive(Debug, Clone, Deserialize)]
pub struct Label {
    pub name: String,
}

/// Only a person's own words are in it, and no decision about trust.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Milestone {
    pub id: Option<u64>,
    pub number: u64,
    pub title: String,
    pub description: Option<String>,
    pub due_on: Option<String>,
    pub state: Option<String>,
    pub html_url: String,
    pub open_issues: u64,
    pub closed_issues: u64,
    pub creator: Option<Account>,
}

/// An issue. A pull request is one too, and then has the key `pull_request`.
#[derive(Debug, Clone, Deserialize)]
pub struct Issue {
    pub number: u64,
    pub node_id: String,
    pub title: String,
    pub body: Option<String>,
    pub user: Option<Account>,
    pub state: String,
    pub labels: Vec<Label>,
    #[serde(default)]
    pub assignees: Vec<Account>,
    pub milestone: Option<Milestone>,
    pub pull_request: Option<Value>,
    #[serde(default)]
    pub html_url: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    /// How many there are.
    pub comments: Option<u64>,
}

impl Issue {
    pub fn label_names(&self) -> Vec<&str> {
        self.labels.iter().map(|label| label.name.as_str()).collect()
    }

    /// Whether it is assigned to a person: then it is that person's work.
    pub fn is_assigned(&self) -> bool {
        self.assignees.iter().any(|user| user.kind != "Bot")
    }
}

/// A comment on an issue, one on a line of a pull request, or a review.
#[derive(Debug, Clone, Deserialize)]
pub struct Comment {
    pub node_id: String,
    pub user: Option<Account>,
    pub body: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    /// Of a review only.
    pub submitted_at: Option<String>,
    /// The file, for a comment on a line.
    pub path: Option<String>,
    #[serde(default)]
    pub html_url: String,
}

impl Comment {
    pub fn text(&self) -> &str {
        self.body.as_deref().unwrap_or("")
    }

    pub fn when(&self) -> &str {
        self.created_at.as_deref().or(self.submitted_at.as_deref()).unwrap_or("")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Repository {
    pub id: u64,
}

/// One of the two branches of a pull request. A fork that was deleted leaves no repository.
#[derive(Debug, Clone, Deserialize)]
pub struct Side {
    #[serde(rename = "ref")]
    pub branch: String,
    pub repo: Option<Repository>,
    /// Not in each answer about a base.
    #[serde(default)]
    pub sha: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Pull {
    pub number: u64,
    pub node_id: String,
    pub title: String,
    pub user: Option<Account>,
    pub head: Side,
    pub base: Side,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub html_url: String,
    /// `open` or `closed`. "" is neither: nothing is done with such a one, and nothing is lost for it.
    #[serde(default)]
    pub state: String,
    pub body: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub merged_at: Option<String>,
    pub merge_commit_sha: Option<String>,
    // These four only for one that was asked for by its number.
    pub merged: Option<bool>,
    /// None while GitHub does not know it.
    pub mergeable: Option<bool>,
    pub commits: Option<u64>,
    pub changed_files: Option<usize>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Status {
    pub state: String,
    pub context: String,
    pub description: Option<String>,
    pub creator: Option<Account>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CheckRun {
    pub status: String,
    pub conclusion: Option<String>,
}

/// A run of the CI.
#[derive(Debug, Clone, Deserialize)]
pub struct Run {
    pub id: u64,
    pub event: String,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub path: String,
    pub head_branch: Option<String>,
    pub head_sha: String,
    pub created_at: String,
    pub actor: Option<Account>,
    pub repository: Repository,
    pub head_repository: Option<Repository>,
}
