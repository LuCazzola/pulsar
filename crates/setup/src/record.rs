//! What this computer keeps of the setup of a repository: the answers that its person said yes to, and what later gates
//! need of that moment. It has the form that Python writes, so a setup that began there goes on here.
use std::path::PathBuf;

use base::text::json;
use base::{Computer, Fault, Result, files};
use serde_json::{Map, Value};

use crate::project::record_file;

pub struct Record {
    file: PathBuf,
    kept: Map<String, Value>,
}

impl Record {
    pub fn of(computer: &Computer, repo: &str) -> Result<Record> {
        let file = record_file(computer, repo);
        let kept = match files::text(&file)? {
            Some(text) => serde_json::from_str(&text).map_err(|error| Fault::at(&file, format!("is damaged: {error}")))?,
            None => Map::new(),
        };
        Ok(Record { file, kept })
    }

    /// Null when it is not there.
    pub fn get(&self, key: &str) -> &Value {
        self.kept.get(key).unwrap_or(&Value::Null)
    }

    /// Whether there is something under this name: an empty text is nothing.
    pub fn says(&self, key: &str) -> bool {
        base::tables::says(Some(self.get(key)))
    }

    pub fn save<const N: usize>(&mut self, changes: [(&str, Value); N]) -> Result<()> {
        self.kept.extend(changes.map(|(key, value)| (key.to_string(), value)));
        files::write_whole(&self.file, &format!("{}\n", json(&self.kept)))
    }
}
