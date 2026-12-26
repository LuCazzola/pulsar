//! What this computer keeps of the requests, in the three files that Python writes too: which ones it knows, what came of the last
//! ones, for the page, and one line for each, for the person. Who has the page's token can change none of them.
use std::path::PathBuf;

use base::text::{self, line_of, plain_line};
use base::{Computer, Fault, Result, Table, fail, files, tables};
use jiff::{SignedDuration, Timestamp};
use serde::Serialize;
use serde_json::{Value, json};

use crate::shape::Id;

/// How many results the page gets, and how many lines the log has.
const RESULTS: Most = Most { requests: 50, refused: 10 };
const LINES: Most = Most { requests: 1000, refused: 100 };
/// An id is known for longer than a request is valid.
const KNOWN: SignedDuration = SignedDuration::from_hours(3 * 24);

/// Files that are no request push out none that is one.
struct Most {
    requests: usize,
    refused: usize,
}

impl Most {
    /// The last rows of both kinds, in their order.
    fn of<T>(&self, rows: Vec<T>, is_request: impl Fn(&T) -> bool) -> Vec<T> {
        let (mut requests, mut refused) = (self.requests, self.refused);
        let mut kept: Vec<T> = rows
            .into_iter()
            .rev()
            .filter(|row| {
                let left = if is_request(row) { &mut requests } else { &mut refused };
                let keeps = *left > 0;
                *left = left.saturating_sub(1);
                keeps
            })
            .collect();
        kept.reverse();
        kept
    }
}

/// What the page hears of one request.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Outcome {
    pub id: String,
    pub ok: bool,
    pub text: String,
    pub when: String,
    pub by: String,
    /// "" for a file that was refused unread.
    #[serde(rename = "do")]
    pub kind: String,
    pub sum: String,
}

/// How far a request came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Known {
    New,
    /// It was written down, and the program stopped before it wrote what came of it.
    Begun,
    Done,
}

pub(crate) struct Book {
    folder: PathBuf,
    seen: Table,
    results: Vec<Value>,
}

impl Book {
    pub fn open(computer: &Computer, repo: &str) -> Result<Book> {
        let folder = computer.state.join("page").join(repo);
        let path = folder.join("seen.json");
        let mut seen = files::object(&path).map_err(|fault| {
            Fault::new(format!(
                "{fault}. So no request of the page is done: one could run twice. Delete the file a day after the last request"
            ))
        })?;
        let old = (Timestamp::now() - KNOWN).as_second() as f64;
        if let Some(seen) = &mut seen {
            if seen.values().any(|one| !one["at"].is_number() || !one["done"].is_boolean()) {
                return fail(format!("{}: an entry has a wrong form, so no request of the page is done", path.display()));
            }
            seen.retain(|_, one| one["at"].as_f64().is_some_and(|at| at > old));
        }
        // The results are for a person to read: damaged ones stop nothing.
        let text = files::text(&folder.join("results.json")).ok().flatten().unwrap_or_default();
        let results = serde_json::from_str::<Vec<Value>>(&text).unwrap_or_default().into_iter().filter(Value::is_object).collect();
        Ok(Book { folder, seen: seen.unwrap_or_default(), results })
    }

    pub fn known(&self, id: &Id) -> Known {
        match self.seen.get(&**id) {
            None => Known::New,
            Some(one) if one["done"] == true => Known::Done,
            Some(_) => Known::Begun,
        }
    }

    /// Note these on the disk. Without it no request runs.
    pub fn note<'a>(&mut self, ids: impl IntoIterator<Item = &'a Id>, done: bool) -> Result<()> {
        let at = Timestamp::now().as_microsecond() as f64 / 1e6;
        self.seen.extend(ids.into_iter().map(|id| (id.to_string(), json!({"at": at, "done": done}))));
        files::write_whole(&self.folder.join("seen.json"), &text::json(&self.seen))
    }

    /// For the next [`Book::keep`].
    pub fn add(&mut self, outcome: &Outcome) {
        self.results.push(json!(outcome));
    }

    /// One line in the log, and the results on the disk. Both are tried.
    pub fn keep(&mut self, line: &Outcome) -> Result<()> {
        let by = if line.by.is_empty() { "nobody" } else { &line.by };
        let kind = if line.kind.is_empty() { UNKNOWN } else { &line.kind };
        let end = if line.ok { "done" } else { "refused" };
        let log = self.folder.join("requests.log");
        let logged = files::text(&log).and_then(|before| {
            let mut lines: Vec<String> = before.unwrap_or_default().lines().map(str::to_string).collect();
            // A refusal can name what the request held, and a person reads this file in a terminal.
            lines.push(plain_line(&[&line.when, by, kind, end, &line_of(&line.text, 200)].join("  ")));
            let lines = LINES.of(lines, |line| line.split("  ").nth(2) != Some(UNKNOWN));
            files::write_whole(&log, &format!("{}\n", lines.join("\n")))
        });
        // A row from before 0.3.17 has no `do`, and is of a request.
        let is_request = |row: &Value| row.as_object().is_none_or(|row| !row.contains_key("do") || !tables::text(row, "do").is_empty());
        self.results = RESULTS.of(std::mem::take(&mut self.results), is_request);
        files::write_whole(&self.folder.join("results.json"), &text::json(&self.results)).and(logged)
    }
}

const UNKNOWN: &str = "unknown";
