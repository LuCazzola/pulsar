//! Questions to GitHub with the person's own `gh` login, for which the status is a part of the answer.
use std::sync::LazyLock;

use base::programs::{ASK, answer_to, command, end_of};
use base::text::{last_line, pattern};
use base::{Fault, Result, github};
use regex::Regex;
use serde_json::Value;

pub struct Answer {
    pub status: u16,
    /// Null when it is no JSON.
    pub body: Value,
    /// The path of the next page of a list.
    pub next: Option<String>,
    /// GitHub's mark of this answer, "" for none.
    pub etag: String,
}

/// One GET. Only a call without any answer is a fault.
pub fn ask(path: &str) -> Result<Answer> {
    ask_since(path, "")
}

/// The same, or status 304 when the answer is still the one with this mark. That does not count against GitHub's limit.
pub fn ask_since(path: &str, etag: &str) -> Result<Answer> {
    let header = format!("If-None-Match: {etag}");
    let mut args = vec!["api", "-i", path];
    if !etag.is_empty() {
        args.extend(["-H", &header]);
    }
    let said = end_of(command("gh", &args, None), Some(ASK));
    read(&String::from_utf8_lossy(&said.out)).ok_or_else(|| Fault::new(format!("GitHub gave no answer: {}", last_line(&said.err))))
}

/// Make something on GitHub, with this JSON.
pub fn make(path: &str, what: &Value) -> Result<Value> {
    github::read(answer_to(command("gh", &["api", "--method", "POST", path, "--input", "-"], None), what.to_string(), Some(ASK)), path)
}

fn read(said: &str) -> Option<Answer> {
    static STATUS: LazyLock<Regex> = LazyLock::new(|| pattern(r"^HTTP/\S+ (\d{3})"));
    static NEXT: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?mi)^link:.*?<https?://[^/>]+/([^>]+)>; *rel="next""#));
    static ETAG: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?mi)^etag: *(.+)$"));
    let said = said.replace("\r\n", "\n");
    let (head, body) = said.split_once("\n\n").unwrap_or((&said, ""));
    Some(Answer {
        status: STATUS.captures(head)?[1].parse().ok()?,
        body: serde_json::from_str(body).unwrap_or_default(),
        next: NEXT.captures(head).map(|found| found[1].to_string()),
        etag: ETAG.captures(head).map_or_else(String::new, |found| found[1].trim().to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_the_body_and_the_next_page_are_read() {
        // The first address of the line is the page before: only the one with `next` counts.
        let link = "Link: <https://github.example/a?page=1>; rel=\"prev\", <https://github.example/a?page=3>; rel=\"next\"";
        let found = read(&format!("HTTP/2.0 200 OK\r\n{link}\r\n\r\n[1]")).expect("an answer");
        assert_eq!((found.status, found.body, found.next.as_deref()), (200, serde_json::json!([1]), Some("a?page=3")));
        let gone = read("HTTP/1.1 404 Not Found\n\nno JSON").expect("an answer");
        assert_eq!((gone.status, gone.body, gone.next), (404, Value::Null, None));
        assert!(read("").is_none() && read("gh: no login").is_none());
    }
}
