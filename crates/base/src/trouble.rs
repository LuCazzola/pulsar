//! Why something does not run, for the control page: a stop is never silent. A note goes when the same step works again.
//!
//! A note is a stop, which holds until it works again, or news: it happened, it is over, and a person can close it.
use std::collections::BTreeMap;
use std::path::PathBuf;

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

fn file(computer: &Computer, repo: &str) -> PathBuf {
    computer.state.join("page").join(repo).join("trouble.json")
}

/// Keep a stop under its key, or take the note away with no text. Its time is that of its first sign, also when its words
/// change. One that nothing here can take away goes after some days.
pub fn note(computer: &Computer, repo: &str, key: &str, said: &str, days: Option<i64>) -> Result<()> {
    keep(computer, repo, key, said, days, false)
}

/// Keep news under its key, for some days or until a person closes it. Other words are other news, with a time of their own.
pub fn news(computer: &Computer, repo: &str, key: &str, said: &str, days: i64) -> Result<()> {
    keep(computer, repo, key, said, Some(days), true)
}

fn keep(computer: &Computer, repo: &str, key: &str, said: &str, days: Option<i64>, news: bool) -> Result<()> {
    let file = file(computer, repo);
    let now = Timestamp::now();
    let before = files::note(&file);
    let mut kept = before.clone();
    kept.retain(|_, one| one["until"].as_str().unwrap_or("9") > time(now).as_str());
    let was = kept.remove(key);
    if !said.is_empty() {
        let said = as_kept(said);
        let since = was.filter(|one| !news || one["text"] == said.as_str()).and_then(|one| one["since"].as_str().map(str::to_string));
        let mut one = json!({"text": said, "since": since.unwrap_or_else(|| time(now))});
        if let Some(days) = days {
            one["until"] = Value::from(time(now + SignedDuration::from_hours(24 * days)));
        }
        if news {
            one["news"] = Value::from(true);
        }
        kept.insert(key.into(), one);
    }
    if kept == before { Ok(()) } else { files::write_whole(&file, &text::json(&kept)) }
}

/// What came of closing a note.
#[derive(Debug, PartialEq, Eq)]
pub enum Closed {
    Done,
    /// There is no such note now.
    Gone,
    /// Other news stands under that key than the person saw.
    Newer,
    /// A stop: it goes when it works again.
    Stop,
}

/// Close the news under a key, as it was seen: `since` is the time that it had then.
pub fn close(computer: &Computer, repo: &str, key: &str, since: &str) -> Result<Closed> {
    let file = file(computer, repo);
    let mut kept = files::note(&file);
    let Some(one) = kept.get(key) else { return Ok(Closed::Gone) };
    if one["news"] != true {
        return Ok(Closed::Stop);
    }
    if one["since"] != since {
        return Ok(Closed::Newer);
    }
    kept.remove(key);
    files::write_whole(&file, &text::json(&kept))?;
    Ok(Closed::Done)
}

/// The key of each note that is news, by its text, as [`noted`] gives it.
pub fn news_of(computer: &Computer, repo: &str) -> BTreeMap<String, String> {
    let all = files::note(&file(computer, repo));
    let news = all.into_iter().filter(|(_, one)| one["news"] == true);
    news.filter_map(|(key, one)| Some((one["text"].as_str()?.to_string(), key))).collect()
}

/// Whether the notes of a repository can be read. The other functions here take damaged ones as none, so whoever would
/// say that nothing is wrong asks this too.
pub fn readable(computer: &Computer, repo: &str) -> Result<()> {
    files::object(&file(computer, repo)).map(drop)
}

/// The text that is noted under one key, "" for none.
pub fn under(computer: &Computer, repo: &str, key: &str) -> String {
    let all = files::note(&file(computer, repo));
    all.get(key).and_then(|one| one["text"].as_str()).map(plain_line).unwrap_or_default()
}

/// Each trouble that is noted now, with the time of its first sign.
pub fn noted(computer: &Computer, repo: &str) -> Vec<(String, String)> {
    let now = time(Timestamp::now());
    let all = files::note(&file(computer, repo));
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    use crate::systemd::Systemd;

    fn here() -> (tempfile::TempDir, Computer) {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let computer = Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, vec![]);
        (folder, computer)
    }

    /// Put the time of the first sign of each note back, as if it were old.
    fn aged(computer: &Computer) {
        let file = file(computer, "demo");
        let mut all = files::note(&file);
        all.values_mut().for_each(|one| one["since"] = json!("2026-01-01T00:00:00Z"));
        files::write_whole(&file, &text::json(&all)).expect("written");
    }

    fn since(computer: &Computer) -> String {
        noted(computer, "demo").remove(0).1
    }

    #[test]
    fn news_with_another_text_gets_a_new_time_and_a_stop_keeps_its_first() {
        let (_folder, computer) = here();
        news(&computer, "demo", "taken", "one change", 3).expect("noted");
        aged(&computer);
        news(&computer, "demo", "taken", "one change", 3).expect("noted");
        assert_eq!(since(&computer), "2026-01-01T00:00:00Z", "the same news is as old as it was");
        news(&computer, "demo", "taken", "another change", 3).expect("noted");
        assert_ne!(since(&computer), "2026-01-01T00:00:00Z");

        let (_folder, computer) = here();
        note(&computer, "demo", "place-attic", "it waits 1 hour", Some(1)).expect("noted");
        aged(&computer);
        note(&computer, "demo", "place-attic", "it waits 2 hours", Some(1)).expect("noted");
        assert_eq!(since(&computer), "2026-01-01T00:00:00Z");
    }

    #[test]
    fn news_is_closed_as_it_was_seen_and_a_stop_is_not() {
        let (_folder, computer) = here();
        news(&computer, "demo", "taken", "one change", 3).expect("noted");
        note(&computer, "demo", "build", "no state", None).expect("noted");
        let seen = news_of(&computer, "demo")["one change"].clone();
        assert_eq!(seen, "taken");
        assert_eq!(close(&computer, "demo", "build", "2026-01-01T00:00:00Z"), Ok(Closed::Stop));
        assert_eq!(close(&computer, "demo", "taken", "2026-01-01T00:00:00Z"), Ok(Closed::Newer));
        assert_eq!(noted(&computer, "demo").len(), 2);
        let then = noted(&computer, "demo").into_iter().find(|(text, _)| text == "one change").expect("the news").1;
        assert_eq!(close(&computer, "demo", "taken", &then), Ok(Closed::Done));
        assert_eq!(close(&computer, "demo", "taken", &then), Ok(Closed::Gone));
        assert_eq!(noted(&computer, "demo").into_iter().map(|(text, _)| text).collect::<Vec<_>>(), ["no state"]);
    }
}
