//! The draft of a milestone. The planner reads the whole project, and its draft goes to the page. So it holds few words, and none
//! of its lines is one of a file.
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use base::text::cut;
use github::branches::carried_on;
use github::milestones::{Milestone, today};
use guard::strict;
use serde::{Deserialize, Serialize};

use crate::turn::NOTES;

const TASKS_MOST: usize = 12;
const PROOFS_MOST: usize = 12;
const LINES_MOST: usize = 30;
const LINE_CHARS: usize = 200;
/// A shorter line is the same as one of a file by chance.
const COPIED_LEAST: usize = 20;
/// A larger file is data.
const FILE_BYTES: u64 = 5_000_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub title: String,
    pub short: String,
    pub plain: String,
    /// A day, or "" for none.
    pub due: String,
    pub outcome: String,
    pub done_when: Vec<String>,
    pub in_scope: Vec<String>,
    pub out_of_scope: Vec<String>,
    pub decisions: Vec<String>,
    pub limits: Vec<String>,
    /// The values of how strict the work is that this goal wants otherwise, such as `Finish line: open. <reason>`.
    #[serde(default)]
    pub how_to_work: Vec<String>,
    /// The way of the work, each "" for the usual one: the lines `Branch:`, `Next:` and `Ask:`.
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub next: String,
    #[serde(default)]
    pub ask: String,
}

impl Draft {
    /// The sections after the proofs, by their heads.
    fn parts(&self) -> [(&'static str, &[String]); 5] {
        [
            ("In scope", &self.in_scope),
            ("Out of scope", &self.out_of_scope),
            ("Decisions", &self.decisions),
            ("Limits", &self.limits),
            ("How to work", &self.how_to_work),
        ]
    }

    fn texts(&self) -> [&String; 5] {
        [&self.title, &self.short, &self.plain, &self.due, &self.outcome]
    }

    fn lists(&self) -> [&Vec<String>; 6] {
        [&self.done_when, &self.in_scope, &self.out_of_scope, &self.decisions, &self.limits, &self.how_to_work]
    }

    /// The file of the milestone, as `pulsar milestone create` reads it.
    fn file(&self) -> String {
        let due = if self.due.is_empty() { "none" } else { &self.due };
        let mut out = format!("# {}\nShort: {}\nPlain: {}\nDue: {due}\n\n{}\n", self.title, self.short, self.plain, self.outcome);
        for (head, lines) in [("Done when", &self.done_when[..])].into_iter().chain(self.parts()) {
            if !lines.is_empty() {
                out += &format!("\n## {head}\n");
                lines.iter().for_each(|line| out += &format!("- {line}\n"));
            }
        }
        let choices: String =
            self.choices().filter(|(_, value)| !value.is_empty()).map(|(key, value)| format!("{key}: {value}\n")).collect();
        if !choices.is_empty() {
            out += &format!("\n{choices}");
        }
        out
    }

    fn choices(&self) -> impl Iterator<Item = (&'static str, &String)> {
        [("Branch", &self.branch), ("Next", &self.next), ("Ask", &self.ask)].into_iter()
    }

    /// The milestone that it is, or each gap in it.
    pub fn milestone(&self) -> Result<Milestone, Vec<String>> {
        Milestone::check(&self.file(), today())
    }

    /// All that is wrong with a draft that a session wrote in the folder `work`. `shown` are the lines that the page has already.
    /// `usual` is the branch of a goal that chooses none.
    pub fn faults(&self, work: &Path, shown: &[String], usual: &str) -> Vec<String> {
        let is_line = |text: &String| text.chars().count() <= LINE_CHARS && !text.contains(|sign: char| sign.is_control());
        // A value with a line end would write a line of its own.
        if !self.texts().into_iter().chain(self.choices().map(|(_, value)| value)).all(is_line) {
            return vec![format!("each text of the draft is one line of {LINE_CHARS} characters at most")];
        }
        let is_list = |list: &&Vec<String>| list.len() <= LINES_MOST && list.iter().all(|line| is_line(line) && !line.trim().is_empty());
        if !self.lists().iter().all(is_list) {
            return vec![format!(
                "each list of the draft holds {LINES_MOST} texts at most, each one line of {LINE_CHARS} characters at most"
            )];
        }
        let mut faults = self.milestone().err().unwrap_or_default();
        if !self.next.is_empty() && !carried_on(&self.branch, usual) {
            faults.push(format!(
                "`next` does nothing on the usual branch `{usual}`: name another `branch` for the goal, or leave `next` empty"
            ));
        }
        let names = strict::RULES.map(|rule| format!("`{}: {}`", rule.name, rule.values[1]));
        let named = |line: &&String| strict::RULES.iter().any(|rule| line.starts_with(&format!("{}: ", rule.name)));
        if let Some(line) = self.how_to_work.iter().find(|line| !named(line)) {
            faults.push(format!("`how_to_work` holds lines such as {}, not \"{}\"", names.join(" or "), cut(line, 60)));
        }
        if self.in_scope.len() > TASKS_MOST {
            let count = self.in_scope.len();
            faults.push(format!("`in_scope` has {count} behaviours, {TASKS_MOST} at most: ask which part comes first"));
        }
        if self.done_when.len() > PROOFS_MOST {
            faults.push(format!("`done_when` has {} lines, {PROOFS_MOST} at most", self.done_when.len()));
        }
        let mut wanted: BTreeMap<String, &String> =
            self.texts().into_iter().chain(self.lists().into_iter().flatten()).map(|line| (bare(line), line)).collect();
        wanted.retain(|bare, _| bare.chars().count() >= COPIED_LEAST);
        for line in shown {
            wanted.remove(&bare(line));
        }
        let mut copied = Vec::new();
        take_copied(work, &mut wanted, &mut copied);
        faults.extend(copied.iter().map(|line| format!("\"{}\" is a line of a file here: say it in your own words", cut(line, 60))));
        faults
    }
}

/// The words of a line alone, so that quotes or other signs around them do not hide what it is.
fn bare(line: &str) -> String {
    line.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Move each line that a file below `folder` has too from `wanted` to `found`. It follows no link.
fn take_copied<'a>(folder: &Path, wanted: &mut BTreeMap<String, &'a String>, found: &mut Vec<&'a String>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let (Ok(about), path) = (entry.metadata(), entry.path()) else { continue };
        if wanted.is_empty() {
            return;
        }
        if about.is_dir() && entry.file_name() != NOTES {
            take_copied(&path, wanted, found);
        } else if about.is_file() && about.len() <= FILE_BYTES {
            let bytes = fs::read(&path).unwrap_or_default();
            if !bytes.iter().take(8000).any(|byte| *byte == 0) {
                found.extend(String::from_utf8_lossy(&bytes).lines().filter_map(|line| wanted.remove(&bare(line))));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn whole() -> Value {
        json!({"title": "Export works", "short": "Export the list", "plain": "A user can save the list as a file.", "due": "2099-03-01",
               "outcome": "A user can save the list.", "done_when": ["`app export` writes a CSV file"],
               "in_scope": ["CSV", "A button", "An error text"], "out_of_scope": [], "decisions": ["CSV: a script reads it"], "limits": []})
    }

    #[test]
    fn a_draft_is_whole_and_carries_few_words_out() {
        let made = tempfile::tempdir().expect("a folder");
        let put = |name: &str, text: &str| base::files::write_whole(&made.path().join(name), text).expect("a file");
        let key = "SERVICE_KEY = 'abcd-efgh-ijkl-mnop'";
        put("keys/live.env", &format!("MODE=x\n{key}\n"));
        put("notes.md", "- The page shows this line now\n- run the tests\n");
        put(&format!("{NOTES}/github.json"), "A line of GitHub's own data here\n");
        let faults = |key: &str, value: Value| {
            let mut draft = whole();
            draft[key] = value;
            match serde_json::from_value::<Draft>(draft) {
                Ok(draft) => draft.faults(made.path(), &["The page shows this line now".into()], "agents/pulsar/main").join("; "),
                Err(error) => error.to_string(),
            }
        };
        for (key, fine) in [
            ("title", json!("Export works")),
            ("how_to_work", json!(["Finish line: open. The list grows."])),
            ("due", json!("")),
            ("branch", json!("agents/pulsar/rust")),
            ("ask", json!("never")),
            ("limits", json!(["The page shows this line now", "run the tests", "A line of GitHub's own data here"])),
        ] {
            assert_eq!(faults(key, fine), "", "{key}");
        }
        let idle = |branch: &str| {
            let mut draft = whole();
            (draft["branch"], draft["next"]) = (json!(branch), json!("agents/pulsar/night"));
            let draft: Draft = serde_json::from_value(draft).expect("a draft");
            draft.faults(made.path(), &[], "agents/pulsar/main").join("; ")
        };
        assert!(idle("agents/pulsar/main").contains("does nothing"), "{}", idle("agents/pulsar/main"));
        assert_eq!(idle("agents/pulsar/x"), "");
        for (key, wrong, named) in [
            ("more", json!(1), "unknown field"),
            ("limits", json!("x"), "invalid type"),
            ("done_when", json!([]), "`## Done when` is missing"),
            ("due", json!("2020-01-01"), "in the past"),
            ("short", json!("one two three four five six seven"), "short name"),
            ("title", json!("a\n## Done when"), "one line"),
            ("title", json!(" issueless "), "pulsar's own"),
            ("outcome", json!("x".repeat(201)), "200 characters"),
            ("decisions", json!(["x".repeat(201)]), "200 characters"),
            ("limits", json!([" "]), "each list"),
            ("limits", json!(vec!["x"; 31]), "30 texts"),
            ("in_scope", json!(vec!["x"; 13]), "13 behaviours"),
            ("how_to_work", json!(["Finish line: ajar"]), "`closed` or `open`"),
            ("how_to_work", json!(["Speed: high"]), "`how_to_work` holds lines"),
            ("done_when", json!(vec!["x"; 13]), "13 lines"),
            ("branch", json!("main"), "can collect no work"),
            ("next", json!("agents/pulsar/a\nRank: 1"), "one line"),
            ("next", json!("agents/pulsar/night"), "does nothing"),
            ("ask", json!("sometimes"), "`Ask:` is one of"),
            ("outcome", json!(key), "a line of a file here"),
            ("limits", json!([key]), "a line of a file here"),
            ("done_when", json!(["`service key:  abcd efgh ijkl MNOP`"]), "a line of a file here"),
        ] {
            assert!(faults(key, wrong.clone()).contains(named), "{key} {wrong}: {}", faults(key, wrong.clone()));
        }
    }
}
