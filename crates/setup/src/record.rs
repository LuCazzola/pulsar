//! What this computer keeps of the setup of a repository: the answers that its person said yes to, and what later gates
//! need of that moment. It has the form that Python writes, so a setup that began there goes on here.
use std::path::PathBuf;

use base::ordered::{Json, Ordered};
use base::text::json;
use base::{Computer, Fault, Result, files};
use serde::Serialize;
use serde_json::Value;

use crate::project::record_file;

pub struct Record {
    file: PathBuf,
    /// In the order of the file: the order of the answers is that of the lines which the setup writes.
    kept: Ordered<Json>,
}

/// A value as the record keeps it.
pub fn kept(value: &impl Serialize) -> Json {
    // Through its text, so that names keep their order.
    let text = serde_json::to_string(value).ok();
    text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or(Json::Null(())) // each value is JSON
}

impl Record {
    pub fn of(computer: &Computer, repo: &str) -> Result<Record> {
        let file = record_file(computer, repo);
        let kept = match files::text(&file)? {
            Some(text) => serde_json::from_str(&text).map_err(|error| Fault::at(&file, format!("is damaged: {error}")))?,
            None => Ordered::default(),
        };
        Ok(Record { file, kept })
    }

    /// Null when it is not there.
    pub fn get(&self, key: &str) -> Value {
        self.kept.get(key).map_or(Value::Null, |value| serde_json::json!(value))
    }

    /// The text of a value, with its names in their order.
    pub fn text(&self, key: &str) -> String {
        json(&self.kept.get(key))
    }

    /// Whether there is something under this name: an empty text is nothing.
    pub fn says(&self, key: &str) -> bool {
        base::tables::says(Some(&self.get(key)))
    }

    pub fn save<const N: usize>(&mut self, changes: [(&str, Json); N]) -> Result<()> {
        changes.into_iter().for_each(|(key, value)| self.kept.put(key, value));
        files::write_whole(&self.file, &format!("{}\n", json(&self.kept)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_keep_their_order_in_the_file() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("record.json");
        let mut record = Record { file: file.clone(), kept: Ordered::default() };
        let checks = serde_json::from_str(r#"{"checks": {"test": "make test", "lint": "make lint"}}"#).expect("JSON");
        record.save([("answers", checks)]).expect("it is saved");
        let text = files::text(&file).expect("it is read").unwrap_or_default();
        assert!(text.find("\"test\"") < text.find("\"lint\""), "{text}");
        assert!(record.text("answers").find("test") < record.text("answers").find("lint"));
        assert!(record.says("answers") && !record.says("ready") && record.get("ready").is_null());
    }
}
