//! One thing that an agent shows a person, with the task that it belongs to.
use base::text::json;
use base::text::sha256;
use base::{Fault, Result, Table, fail};
use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::Value;

use crate::chart::{Chart, has_only};
use crate::medium::FileName;
use crate::words::{check_sentence, one_line};

const TITLE_WORDS: usize = 10;
const TITLE_CHARS: usize = 80;
const TASKS: std::ops::Range<u64> = 1..1_000_000_000;

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// A picture or a video.
    File(FileName),
    /// The same picture before a change and after it.
    Compare {
        before: FileName,
        after: FileName,
    },
    Chart(Chart),
}

impl What {
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            What::File(file) if file.is_video() => "video",
            What::File(_) => "image",
            What::Compare { .. } => "compare",
            What::Chart(_) => "chart",
        }
    }

    pub fn files(&self) -> Vec<&FileName> {
        match self {
            What::File(file) => vec![file],
            What::Compare { before, after } => vec![before, after],
            What::Chart(_) => Vec::new(),
        }
    }

    /// What it takes of the files that one session may show.
    pub(crate) fn counts(&self) -> usize {
        self.files().len().max(1)
    }
}

/// It has the words that the page takes. Its files are only named here: whoever takes them looks at them.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    task: u64,
    title: String,
    text: String,
    what: What,
}

impl Item {
    pub fn new(task: u64, title: String, text: String, what: What) -> Result<Item> {
        if !TASKS.contains(&task) {
            return fail("`--task` is the number of an issue or a pull request");
        }
        if !one_line(&title, 1, TITLE_CHARS) || title.split_whitespace().count() > TITLE_WORDS {
            return fail(format!("the title is one line of {TITLE_WORDS} words and {TITLE_CHARS} characters at most"));
        }
        check_sentence(&text)?;
        if matches!(what, What::Compare { .. }) && what.files().iter().any(|file| file.is_video()) {
            return fail("`--before` compares two pictures: a video goes alone");
        }
        Ok(Item { task, title, text, what })
    }

    /// The item in a note, which has the keys of its kind and no other one.
    pub fn read(note: &Table) -> Result<Item> {
        let kind = note.get("kind").and_then(Value::as_str).unwrap_or("");
        let own: &[&str] = match kind {
            "image" | "video" => &["file"],
            "compare" => &["before", "after"],
            "chart" => &["chart"],
            _ => &[],
        };
        if own.is_empty() || !has_only(note, &[&["task", "title", "text", "kind"], own].concat(), &[]) {
            return fail("it has the wrong keys");
        }
        let file = |key: &str| note[key].as_str().and_then(FileName::read).ok_or_else(|| Fault::new("a file has a wrong name"));
        let what = match kind {
            "compare" => What::Compare { before: file("before")?, after: file("after")? },
            "chart" => What::Chart(Chart::read(&note["chart"])?),
            _ => What::File(file("file")?),
        };
        if what.kind() != kind {
            return fail("a file has a wrong type");
        }
        let text = |key: &str| note[key].as_str().unwrap_or("").to_string(); // the check refuses an empty one
        Item::new(note["task"].as_u64().unwrap_or(0), text("title"), text("text"), what)
    }

    pub fn task(&self) -> u64 {
        self.task
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn what(&self) -> &What {
        &self.what
    }

    /// The same for the same content, in both programs: a hash of its JSON with the keys in order.
    pub fn id(&self) -> String {
        let sorted = serde_json::to_value(self).expect("an item is JSON");
        sha256(json(&sorted).as_bytes())[..16].into()
    }
}

/// With the keys in the order in which Python's `pulsar show` writes them.
impl Serialize for Item {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let mut map = to.serialize_map(None)?;
        map.serialize_entry("task", &self.task)?;
        map.serialize_entry("title", &self.title)?;
        map.serialize_entry("text", &self.text)?;
        let kind = self.what.kind();
        match &self.what {
            What::File(file) => {
                map.serialize_entry("file", file)?;
                map.serialize_entry("kind", kind)?;
            }
            What::Compare { before, after } => {
                map.serialize_entry("before", before)?;
                map.serialize_entry("kind", kind)?;
                map.serialize_entry("after", after)?;
            }
            What::Chart(chart) => {
                map.serialize_entry("kind", kind)?;
                map.serialize_entry("chart", chart)?;
            }
        }
        map.end()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(note: Value) -> Result<Item> {
        Item::read(note.as_object().expect("an object"))
    }

    fn with(note: &Value, key: &str, value: Value) -> Value {
        let mut note = note.clone();
        note[key] = value;
        note
    }

    #[test]
    fn a_note_with_a_fault_is_refused() {
        let name = |ending: &str| format!("{}.{ending}", "a".repeat(64));
        let good = json!({"task": 5, "title": "A list", "text": "It is new.", "kind": "image", "file": name("png")});
        assert_eq!(serde_json::to_value(read(good.clone()).expect("it is good")).expect("JSON"), good);
        for (key, value, why) in [
            ("task", json!("5"), "the number"),
            ("task", json!(0), "the number"),
            ("task", json!(1_000_000_000), "the number"),
            ("title", json!("a b c d e f g h i j k"), "the title"),
            ("title", json!("a\u{1b}[2J"), "the title"),
            ("title", json!(["a"]), "the title"),
            ("text", json!(""), "is missing"),
            ("text", json!("One. Two."), "one sentence"),
            ("text", json!("It is in src/main.rs."), "no code"),
            ("text", json!("word ".repeat(21)), "21 words"),
            ("kind", json!("html"), "wrong keys"),
            ("kind", json!("video"), "wrong type"),
            ("kind", json!("compare"), "wrong keys"),
            ("file", json!(name("mp4")), "wrong type"),
            ("file", json!("../session.json"), "wrong name"),
            ("extra", json!(1), "wrong keys"),
        ] {
            let said = read(with(&good, key, value.clone()));
            assert!(said.as_ref().is_err_and(|fault| fault.to_string().contains(why)), "{key} {value}: {said:?}");
        }
        let two = json!({"task": 5, "title": "A", "text": "It is new.", "kind": "compare", "before": name("png"), "after": name("webm")});
        assert!(read(two).is_err_and(|fault| fault.to_string().contains("a video goes alone")));
    }

    #[test]
    fn a_chart_has_numbers_that_can_be_drawn() {
        let line = json!({"type": "line", "unit": "s", "x": [1, "b"], "series": [{"name": "a", "values": [1, 2.123456789], "main": true}]});
        let read = |chart: &Value| Chart::of_agent(chart.to_string().as_bytes(), "c.json");
        assert_eq!(
            serde_json::to_value(read(&line).expect("it is good")).expect("JSON"),
            json!({"type": "line", "unit": "s", "x": ["1", "b"], "series": [{"name": "a", "values": [1.0, 2.12346], "main": true}]})
        );
        let series = |values: Value| json!([{"name": "a", "values": values}]);
        for (key, value) in [
            ("series", series(json!([1, 1e15]))),
            ("series", series(json!([1, -1e300]))),
            ("series", series(json!([1, u64::MAX]))),
            ("series", series(json!([1, true]))),
            ("series", series(json!([1, "2"]))),
            ("series", series(json!([1, null]))),
            ("series", series(json!([1]))),
            ("series", json!([])),
            ("series", json!([{"name": "a", "values": [1, 2]}, {"name": "a", "values": [1, 2]}])),
            ("series", json!([{"name": "a", "values": [1, 2], "main": 1}])),
            ("x", json!([1])),
            ("x", json!([1, 1e15])),
            ("x", json!(vec!["x"; 201])),
            ("type", json!("pie")),
            ("unit", json!("a very long unit")),
            ("more", json!(1)),
        ] {
            assert!(read(&with(&line, key, value.clone())).is_err(), "{key} {value}");
        }
        let text = line.to_string();
        for wrong in ["NaN", "Infinity", "1e999", "--1", ""] {
            assert!(Chart::of_agent(text.replace("2.123456789", wrong).as_bytes(), "c.json").is_err(), "{wrong}");
        }
        for broken in ["", "3", "[]", "null", "{", "\u{0}", &"[".repeat(100_000), "{\"x\": 3, \"series\": [3, {\"values\": 1}]}"] {
            assert!(Chart::of_agent(broken.as_bytes(), "c.json").is_err());
        }
        assert!(Chart::of_agent(&vec![b' '; 200_001], "c.json").is_err_and(|fault| fault.to_string().contains("too large")));
    }
}
