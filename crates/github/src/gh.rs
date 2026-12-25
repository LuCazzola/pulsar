//! GitHub through the `gh` of whoever typed the command: a session has its own login there, and a person theirs.
use std::path::PathBuf;

use base::programs::{ASK, answer_to, command};
use base::{Fault, Result, fail, github};
use guard::trust::Account;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::data;

/// `gh` puts the repository of its folder here.
const REPOSITORY: &str = "repos/{owner}/{repo}";

/// Each path is one below the repository, such as `/issues/5`.
pub struct Gh {
    folder: PathBuf,
}

impl Gh {
    /// For the repository of this folder.
    pub fn at(folder: impl Into<PathBuf>) -> Gh {
        Gh { folder: folder.into() }
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        data::read(github::ask(&self.folder, &format!("{REPOSITORY}{path}"))?, path)
    }

    /// Every page of a list.
    pub fn all<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
        data::read(github::all(&self.folder, &format!("{REPOSITORY}{path}"))?.into(), path)
    }

    /// Every page of a list that lies under `key` of the answer.
    pub fn all_under<T: DeserializeOwned>(&self, path: &str, key: &str) -> Result<Vec<T>> {
        data::read(github::all_under(&self.folder, &format!("{REPOSITORY}{path}"), key)?.into(), path)
    }

    /// The account that this login is.
    pub fn me(&self) -> Result<Account> {
        data::read(github::ask(&self.folder, "user")?, "/user")
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value> {
        self.send("POST", &format!("{REPOSITORY}{path}"), body)
    }

    pub fn patch(&self, path: &str, body: &Value) -> Result<Value> {
        self.send("PATCH", &format!("{REPOSITORY}{path}"), body)
    }

    pub fn put(&self, path: &str, body: &Value) -> Result<Value> {
        self.send("PUT", &format!("{REPOSITORY}{path}"), body)
    }

    pub fn delete(&self, path: &str) -> Result<Value> {
        self.send("DELETE", &format!("{REPOSITORY}{path}"), &Value::Null)
    }

    /// What GraphQL says of the things with these ids. One that it does not know is left out.
    pub fn nodes<T: DeserializeOwned>(&self, query: &str, ids: &[&str]) -> Result<Vec<T>> {
        let mut answer = self.about_nodes(query, ids)?;
        let nodes = answer.pointer_mut("/data/nodes").map(Value::take).unwrap_or_default();
        Ok(data::read::<Vec<Option<T>>>(nodes, "graphql")?.into_iter().flatten().collect())
    }

    fn about_nodes(&self, query: &str, ids: &[&str]) -> Result<Value> {
        self.send("POST", "graphql", &json!({"query": query, "variables": {"ids": ids}}))
    }

    fn send(&self, method: &str, path: &str, body: &Value) -> Result<Value> {
        let (from, body) = if body.is_null() { (&[][..], String::new()) } else { (&["--input", "-"][..], body.to_string()) };
        let gh = command("gh", &[&["api", "-X", method, path], from].concat(), Some(&self.folder));
        let said = answer_to(gh, &body, Some(ASK));
        if !said.ok {
            return fail(if said.err.is_empty() { said.text() } else { said.err });
        }
        if said.text().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&said.out).map_err(|_| Fault::new(format!("GitHub's answer to {method} {path} is no JSON")))
    }
}

/// Who can ask GitHub about the repository. Each path is one below it.
pub trait Asks {
    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T>;
    fn all<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>>;
    fn all_under<T: DeserializeOwned>(&self, path: &str, key: &str) -> Result<Vec<T>>;
}

impl Asks for Gh {
    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        Gh::get(self, path)
    }

    fn all<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
        Gh::all(self, path)
    }

    fn all_under<T: DeserializeOwned>(&self, path: &str, key: &str) -> Result<Vec<T>> {
        Gh::all_under(self, path, key)
    }
}

/// What `guard` asks, to say who wrote something.
impl guard::GitHub for Gh {
    fn get(&self, path: &str) -> Result<Value, String> {
        github::ask(&self.folder, path).map_err(|fault| fault.to_string())
    }

    fn about(&self, query: &str, ids: &[&str]) -> Result<Value, String> {
        self.about_nodes(query, ids).map_err(|fault| fault.to_string())
    }
}

/// A name as one part of an address.
pub fn quoted(name: &str) -> String {
    let sign = |byte: u8| match byte {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
        _ => format!("%{byte:02X}"),
    };
    name.bytes().map(sign).collect()
}
