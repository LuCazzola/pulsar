//! GitHub with the runner's own token, for one act. A session has no way to it.
use base::{Fault, Result, fail, routines};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use ureq::http::Method;

use crate::api::{Api, Missed};
use crate::app::{App, RunnerToken};
use crate::{Asks, data};

/// Each path is one below the repository, such as `/issues/5`.
pub struct Runner {
    token: RunnerToken,
    /// `owner/name`.
    repository: String,
}

impl Runner {
    pub fn new(app: &App, api: Api, url: &str) -> Result<Runner> {
        let Some((owner, name)) = routines::github_name(url) else {
            return fail(format!("the runner works on GitHub only, and this repository is at {url}"));
        };
        Ok(Runner { token: app.runner_token(api, url)?, repository: format!("{owner}/{name}") })
    }

    pub fn repository(&self) -> &str {
        &self.repository
    }

    /// The token itself, for the one file from which the runner's git reads it.
    pub fn secret(&self) -> &str {
        self.token.secret()
    }

    fn at(&self, path: &str) -> String {
        format!("/repos/{}{path}", self.repository)
    }

    fn pages(&self, path: &str, list: impl Fn(Value) -> Value) -> Result<Value> {
        let (mut out, and) = (Vec::new(), if path.contains('?') { '&' } else { '?' });
        for page in 1.. {
            let Value::Array(found) = list(Asks::get(self, &format!("{path}{and}per_page=100&page={page}"))?) else {
                return fail(format!("GitHub's answer to {path} is no list"));
            };
            let last = found.len() < 100;
            out.extend(found);
            if last {
                break;
            }
        }
        Ok(out.into())
    }

    /// The text of the log of one job.
    pub fn log(&self, job: u64) -> Result<String> {
        self.token.api().log(&self.at(&format!("/actions/jobs/{job}/logs")), self.secret())
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value> {
        self.write(Method::POST, path, body)
    }

    pub fn patch(&self, path: &str, body: &Value) -> Result<Value> {
        self.write(Method::PATCH, path, body)
    }

    pub fn put(&self, path: &str, body: &Value) -> Result<Value> {
        self.write(Method::PUT, path, body)
    }

    /// Without a clear answer, the fault says that the change may be done.
    fn write(&self, method: Method, path: &str, body: &Value) -> Result<Value> {
        self.token.api().send(method, &self.at(path), self.secret(), Some(body)).map_err(|missed| match missed {
            Missed::Refused(fault) => fault,
            Missed::Unknown(fault) => {
                Fault::new(format!("it may be done, because GitHub gave no clear answer. Look at GitHub, then try again. {fault}"))
            }
        })
    }
}

impl Asks for Runner {
    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.token.api().call(Method::GET, &self.at(path), self.secret(), None)
    }

    fn all<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
        data::read(self.pages(path, |answer| answer)?, path)
    }

    fn all_under<T: DeserializeOwned>(&self, path: &str, key: &str) -> Result<Vec<T>> {
        data::read(self.pages(path, |mut answer| answer.get_mut(key).map(Value::take).unwrap_or_default())?, path)
    }
}

/// What `guard` asks, to say who wrote something.
impl guard::GitHub for Runner {
    fn get(&self, path: &str) -> Result<Value, String> {
        let path = format!("/{}", path.replace("{owner}/{repo}", &self.repository));
        self.token.api().call(Method::GET, &path, self.secret(), None).map_err(|fault| fault.to_string())
    }

    fn about(&self, query: &str, ids: &[&str]) -> Result<Value, String> {
        let asked = json!({"query": query, "variables": {"ids": ids}});
        self.token.api().call(Method::POST, "/graphql", self.secret(), Some(&asked)).map_err(|fault| fault.to_string())
    }
}
