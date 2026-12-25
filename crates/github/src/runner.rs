//! What the runner reads and changes on GitHub over the API, with its own token.
use base::{Computer, Fault, Result, routines};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use ureq::http::Method;

use crate::api::Api;
use crate::app::{App, RunnerToken};
use crate::data::Label;
use crate::labels::Labels;

/// One repository on GitHub, as the runner acts in it. Its token ends with this value.
pub struct Runner {
    token: RunnerToken,
    /// `/repos/<owner>/<name>`.
    at: String,
}

impl Runner {
    pub fn open(computer: &Computer, repo: &str, url: &str) -> Result<Runner> {
        Runner::with(computer, repo, url, Api::here())
    }

    /// The same with another GitHub.
    pub fn with(computer: &Computer, repo: &str, url: &str, api: Api) -> Result<Runner> {
        let (owner, name) = routines::github_name(url)
            .ok_or_else(|| Fault::new(format!("the runner works on GitHub only, and this repository is at {url}")))?;
        let token = App::of(computer, repo)?.runner_token(api, url)?;
        Ok(Runner { token, at: format!("/repos/{owner}/{name}") })
    }

    fn call<T: DeserializeOwned>(&self, method: Method, path: &str, body: Option<&Value>) -> Result<T> {
        self.token.call(method, &format!("{}{path}", self.at), body)
    }

    /// Whether GitHub shows the repository to nobody but its people. An answer that does not say so is a no.
    pub fn is_private(&self) -> Result<bool> {
        #[derive(Deserialize)]
        struct About {
            #[serde(default)]
            private: Option<bool>,
        }
        Ok(self.call::<About>(Method::GET, "", None)?.private == Some(true))
    }

    /// The labels of an issue.
    pub fn labels(&self, issue: u64) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Labelled {
            labels: Vec<Label>,
        }
        let found: Labelled = self.call(Method::GET, &format!("/issues/{issue}"), None)?;
        Ok(found.labels.into_iter().map(|label| label.name).collect())
    }

    /// Give an issue that has the labels `now` this one work state.
    pub fn move_issue(&self, issue: u64, labels: &Labels, now: &[String], state: &str) -> Result<()> {
        let now: Vec<&str> = now.iter().map(String::as_str).collect();
        let body = json!({"labels": labels.moved(&now, state)});
        self.call::<Value>(Method::PATCH, &format!("/issues/{issue}"), Some(&body)).map(drop)
    }

    pub fn comment(&self, issue: u64, text: &str) -> Result<()> {
        self.call::<Value>(Method::POST, &format!("/issues/{issue}/comments"), Some(&json!({"body": text}))).map(drop)
    }
}
