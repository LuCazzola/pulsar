//! Why something does not run, for the control page: a stop is never silent. A note goes when the same step works again.
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use crate::text::{self, first_written, plain_line};
use crate::{Computer, Result, files, tables};

/// GitHub's form of a time, which the page reads.
pub fn time(moment: Timestamp) -> String {
    moment.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// A trouble's text in the form in which [`note`] keeps it: the first line, as written, so that a command or a setting in
/// it shows as it runs. Ask here whether a text is noted: the note cuts a long one.
pub fn as_kept(said: &str) -> String {
    first_written(said, 400)
}

/// Keep a trouble under its key, or take it away with no text. Its time is that of its first sign. One that nothing here can
/// take away goes after some days.
pub fn note(computer: &Computer, repo: &str, key: &str, said: &str, days: Option<i64>) -> Result<()> {
    let file = computer.state.join("page").join(repo).join("trouble.json");
    let now = Timestamp::now();
    let before = files::note(&file);
    let mut kept = before.clone();
    kept.retain(|_, one| one["until"].as_str().unwrap_or("9") > time(now).as_str());
    let since = kept.remove(key).and_then(|one| one["since"].as_str().map(str::to_string));
    if !said.is_empty() {
        let mut one = json!({"text": as_kept(said), "since": since.unwrap_or_else(|| time(now))});
        if let Some(days) = days {
            one["until"] = Value::from(time(now + SignedDuration::from_hours(24 * days)));
        }
        kept.insert(key.into(), one);
    }
    if kept == before { Ok(()) } else { files::write_whole(&file, &text::json(&kept)) }
}

/// The text that is noted under one key, "" for none.
pub fn under(computer: &Computer, repo: &str, key: &str) -> String {
    let all = files::note(&computer.state.join("page").join(repo).join("trouble.json"));
    all.get(key).and_then(|one| one["text"].as_str()).map(plain_line).unwrap_or_default()
}

/// Each trouble that is noted now, with the time of its first sign.
pub fn noted(computer: &Computer, repo: &str) -> Vec<(String, String)> {
    let now = time(Timestamp::now());
    let all = files::note(&computer.state.join("page").join(repo).join("trouble.json"));
    let holds = |one: &&Value| one["until"].as_str().unwrap_or("9") > now.as_str();
    let text = |one: &Value, key: &str| one[key].as_str().unwrap_or("").to_string();
    all.values().filter(holds).map(|one| (text(one, "text"), text(one, "since"))).collect()
}

/// What the page's loop said last of the live page, and the last requests from the page. Both are for a terminal, and a line
/// of an older version or of the Python program may hold what a terminal obeys.
pub fn from_the_page(computer: &Computer, repo: &str) -> (String, Vec<String>) {
    let page = computer.state.join("page");
    let said = tables::text(&files::note(&page.join("live.json")), "said").to_string();
    let log = files::text(&page.join(repo).join("requests.log")).ok().flatten().unwrap_or_default();
    let lines: Vec<&str> = log.lines().collect();
    (plain_line(&said), lines[lines.len().saturating_sub(10)..].iter().map(|line| plain_line(line)).collect())
}
