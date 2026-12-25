//! What GitHub answers, through the `gh` of the person.
use std::path::Path;

use serde_json::Value;

use crate::programs::{ASK, Said, command, end_of};
use crate::{Fault, Result, fail};

/// The answer to one question. In `path`, `{owner}/{repo}` is the repository of the folder.
pub fn ask(folder: &Path, path: &str) -> Result<Value> {
    read(end_of(command("gh", &["api", "-X", "GET", path], Some(folder)), Some(ASK)), path)
}

/// Make something there from these fields, and give GitHub's answer.
pub fn make(folder: &Path, path: &str, fields: &[(&str, &str)]) -> Result<Value> {
    let mut gh = command("gh", &["api", "-X", "POST", path], Some(folder));
    for (name, value) in fields {
        gh.args(["-f", &format!("{name}={value}")]);
    }
    read(end_of(gh, Some(ASK)), path)
}

/// What `gh api` said, as a value.
pub fn read(said: Said, path: &str) -> Result<Value> {
    if !said.ok {
        return fail(if said.err.is_empty() { said.text() } else { said.err });
    }
    serde_json::from_slice(&said.out).map_err(|_| Fault::new(format!("GitHub's answer to {path} is no JSON")))
}

/// Every page of a list.
pub fn all(folder: &Path, path: &str) -> Result<Vec<Value>> {
    pages(folder, path, |answer| answer)
}

/// Every page of a list that lies under `key` of the answer. Without the key nothing is known, so that is no empty list.
pub fn all_under(folder: &Path, path: &str, key: &str) -> Result<Vec<Value>> {
    pages(folder, path, |mut answer| answer.get_mut(key).map(Value::take).unwrap_or_default())
}

fn pages(folder: &Path, path: &str, list: impl Fn(Value) -> Value) -> Result<Vec<Value>> {
    let (mut out, and) = (Vec::new(), if path.contains('?') { '&' } else { '?' });
    for page in 1.. {
        let Value::Array(found) = list(ask(folder, &format!("{path}{and}per_page=100&page={page}"))?) else {
            return fail(format!("GitHub's answer to {path} is no list"));
        };
        let last = found.len() < 100;
        out.extend(found);
        if last {
            break;
        }
    }
    Ok(out)
}
