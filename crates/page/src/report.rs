//! What each constellation did in the last 24 hours, from data alone: GitHub's issues and pull requests, this computer's runs,
//! and what the agents showed. No model takes part.
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use base::routines::members;
use base::text::{line_of, pattern, slug};
use base::{Computer, Result, Routine, Table, copies, runs, tables};
use github::Policy;
use github::blocks::Said;
use github::data::{Comment, Issue, Pull};
use github::trust::Whose;
use jiff::{SignedDuration, Zoned};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::plain::{LINE, person_line, title_of};
use crate::store::Kept;
use crate::times::{is_recent, iso_or_empty, moment};

const ITEMS_MOST: usize = 40;

/// What came of one task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum End {
    Merged,
    Waits,
    InReview,
    InProgress,
    Stopped,
}

impl End {
    /// That of an open issue in this state of the work. None when nothing began.
    fn of(state: &str) -> Option<End> {
        match state {
            "ready-for-human" => Some(End::Waits),
            "in-review" => Some(End::InReview),
            "in-progress" | "changes-requested" => Some(End::InProgress),
            "blocked" => Some(End::Stopped),
            _ => None,
        }
    }
}

/// One line of the report, as GitHub knows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    id: String,
    pub number: u64,
    pub issue: Option<u64>,
    title: String,
    text: String,
    state: End,
    when: String,
    url: String,
    /// The agent whose branch it is, or "".
    agent: String,
    /// The constellation that asked the person, or "".
    by: String,
    /// The questions of the person about it, and the replies.
    say: Vec<Value>,
}

impl Item {
    fn of_pull(pull: &Pull) -> Item {
        static AGENT: LazyLock<Regex> = LazyLock::new(|| pattern(r"^agents/pulsar/([\w-]+)/"));
        let state = match (&pull.merged_at, pull.state.as_str()) {
            (Some(_), _) => End::Merged,
            (None, "closed") => End::Stopped,
            _ => End::InReview,
        };
        Item {
            id: format!("pull-{}", pull.number),
            number: pull.number,
            issue: issue_of(pull),
            title: title_of(&pull.title),
            text: person_line(pull.body.as_deref().unwrap_or("")),
            state,
            when: pull.merged_at.as_ref().or(pull.updated_at.as_ref()).cloned().unwrap_or_default(),
            url: pull.html_url.clone(),
            agent: AGENT.captures(&pull.head.branch).map_or_else(String::new, |found| found[1].into()),
            by: String::new(),
            say: Vec::new(),
        }
    }

    fn of_issue(issue: &Moved, state: End) -> Item {
        Item {
            id: format!("issue-{}", issue.number),
            number: issue.number,
            issue: Some(issue.number),
            title: title_of(&issue.title),
            text: String::new(),
            state,
            when: issue.when.clone(),
            url: issue.url.clone(),
            agent: String::new(),
            by: issue.by.clone(),
            say: Vec::new(),
        }
    }

    /// Add what was said about it.
    pub fn hears(&mut self, said: &[Said]) {
        let word = |one: &Said| {
            let who = if one.of_a_person { "person" } else { "agent" };
            json!({"who": who, "text": one.text, "when": iso_or_empty(&one.when)})
        };
        self.say.extend(said.iter().map(word));
        let when = |one: &Value| one["when"].as_str().unwrap_or("").to_string();
        self.say.sort_by_key(when);
        if let Some(last) = self.say.last().map(when).filter(|last| moment(last) > moment(&self.when)) {
            self.when = last;
        }
    }
}

/// The issue that a pull request is about.
pub(crate) fn issue_of(pull: &Pull) -> Option<u64> {
    static FIXES: LazyLock<Regex> = LazyLock::new(|| pattern(r"\bFixes #(\d+)"));
    static BRANCH: LazyLock<Regex> = LazyLock::new(|| pattern(r"/issue-(\d+)"));
    let found = FIXES.captures(pull.body.as_deref().unwrap_or("")).or_else(|| BRANCH.captures(&pull.head.branch));
    found?[1].parse().ok()
}

/// The constellation that wrote the last record among these comments, which stand oldest first.
pub fn by_whom(comments: &[Comment], policy: &Policy) -> String {
    static HEADER: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\*\*[\w .-]+\*\* · ([a-z0-9][a-z0-9-]*) \d{4}-\d\d-\d\d"));
    let named = |comment: &Comment| {
        let found = HEADER.captures(comment.text()).filter(|_| policy.is_record(comment))?;
        Some(found[1].to_string())
    };
    comments.iter().rev().find_map(named).unwrap_or_default()
}

/// An open issue of somebody who is trusted.
pub struct Moved {
    number: u64,
    title: String,
    url: String,
    when: String,
    /// The state of the work. "" for a question that was answered: it waits for the planner, and not for the person.
    state: String,
    by: String,
}

impl Moved {
    pub fn new(issue: &Issue, state: &str, by: String) -> Moved {
        let (title, url) = (issue.title.clone(), issue.html_url.clone());
        Moved { number: issue.number, title, url, when: issue.updated_at.clone().unwrap_or_default(), state: state.into(), by }
    }
}

/// One item for each task that changed on GitHub, the newest first. A task that waits for the person comes before its open pull
/// request, that one before a merged one, and all of them before one that was closed. What the person asked about, `asked`,
/// stays longer.
pub fn items(issues: &[Moved], pulls: &[Pull], policy: &Policy, asked: &[u64]) -> Vec<Item> {
    let mut found: Vec<Item> = Vec::new();
    let mut put = |item: Item| match found.iter_mut().find(|one| one.issue.is_some() && one.issue == item.issue) {
        None => found.push(item),
        Some(before) if item.state == End::Waits => (before.state, before.by) = (item.state, item.by),
        Some(before) if before.state == End::Stopped => *before = item,
        Some(_) => {}
    };
    for item in pulls.iter().filter(|pull| policy.whose(pull) == Whose::Agent).map(Item::of_pull) {
        if is_recent(&item.when) || asked.contains(&item.number) {
            put(item);
        }
    }
    for issue in issues {
        let Some(state) = End::of(&issue.state) else { continue };
        if is_recent(&issue.when) || asked.contains(&issue.number) {
            put(Item::of_issue(issue, state));
        }
    }
    found.sort_by_key(|item| Reverse(moment(&item.when)));
    found
}

// --- this computer's part ------------------------------------------------------

/// The runs of the last 24 hours.
#[derive(Default)]
struct Ran {
    /// The last one of each constellation, the newest first. None for a first run that is not over.
    last: Vec<(String, Option<Table>)>,
    /// The constellation that took each issue.
    took: BTreeMap<u64, String>,
    /// The team that ran for each task.
    of_team: BTreeMap<u64, String>,
}

fn ran(computer: &Computer, routines: &[Routine]) -> Result<Ran> {
    let since = Zoned::now().saturating_sub(SignedDuration::from_hours(72)).strftime("%Y%m%d").to_string();
    let is_new = |folder: &Path| folder.file_name().is_some_and(|start| start.to_string_lossy().as_ref() >= since.as_str());
    let names: BTreeMap<&str, String> = routines.iter().filter_map(|one| Some((one.id(), slug(one.constellation()?)))).collect();
    let mut ran = Ran::default();
    for routine in routines {
        let mut last = None;
        for folder in runs::of(computer, routine.id()).iter().filter(|folder| is_new(folder)) {
            let Ok(Some(record)) = runs::record(folder) else { continue }; // a damaged one does not take the others away
            // A team takes no other task, so each change of its task is the team's. Its agents are gone with it.
            if copies::is_team(routine)
                && let Some(task) = record.table().get("task").and_then(Value::as_u64)
            {
                ran.of_team.insert(task, slug(routine.constellation().unwrap_or_default()));
            }
            let ended = record.text("ended");
            if !is_recent(if ended.is_empty() { record.text("started") } else { ended }) {
                continue;
            }
            if names.contains_key(routine.id()) {
                last = Some(record.table().clone());
            } else if let Some(by) = names.get(record.text("by")) {
                ran.took.extend(tables::get::<Vec<u64>>(record.table(), "tasks").into_iter().map(|task| (task, by.clone())));
            }
        }
        if let Some(name) = names.get(routine.id())
            && (last.is_some() || runs::active(computer, routine)?.is_some())
        {
            ran.last.push((name.clone(), last));
        }
    }
    ran.last.sort_by_key(|(_, run)| Reverse(run.as_ref().map_or("9".to_string(), |run| tables::text(run, "ended").into())));
    Ok(ran)
}

/// What the report says of one constellation.
struct Part {
    name: String,
    agents: Vec<String>,
    /// None when it did not run.
    run: Option<Option<Table>>,
    /// A team's line is the last record of its run: its name, its task, its end and its cost.
    team: bool,
    states: Vec<End>,
    items: Vec<Value>,
}

/// `report` of the state. A task that no constellation of this computer did is left out.
pub fn build(computer: &Computer, routines: &[Routine], work: &[Item], media: &[(String, Kept)]) -> Result<Vec<Value>> {
    let ran = ran(computer, routines)?;
    let mut parts = Vec::new();
    for routine in routines {
        let Some(name) = routine.constellation().map(slug) else { continue };
        // A copy that is gone has the members of its original, under its own letter.
        let letter = routine.copy().filter(|letter| !name.is_empty() && name.ends_with(&format!("-{letter}")));
        let members = members(computer, routine)?;
        let agents = members.iter().filter_map(|step| step.agent()).map(|agent| match letter {
            Some(letter) if !agent.ends_with(&format!("-{letter}")) => format!("{agent}-{letter}"),
            _ => agent.into(),
        });
        let agents = agents.collect();
        let run = ran.last.iter().find(|(one, _)| *one == name).map(|(_, run)| run.clone());
        parts.push(Part { name, agents, run, team: copies::is_team(routine), states: Vec::new(), items: Vec::new() });
    }
    parts.sort_by_key(|part| ran.last.iter().position(|(name, _)| *name == part.name).unwrap_or(usize::MAX));
    let of_task = |task: u64| media.iter().rev().map(|(_, kept)| kept).find(|kept| kept.item.task() == task);
    for item in work.iter().filter(|item| is_recent(&item.when)) {
        let shown = of_task(item.number).or_else(|| of_task(item.issue?));
        let took = item.issue.and_then(|issue| ran.took.get(&issue));
        let team = item.issue.and_then(|issue| ran.of_team.get(&issue));
        let named = [took.map(String::as_str), team.map(String::as_str), Some(item.by.as_str()), shown.map(|kept| kept.by.as_str())];
        let at = named.into_iter().flatten().find_map(|name| parts.iter().position(|part| part.name == name));
        let at = at.or_else(|| parts.iter().position(|part| part.agents.contains(&item.agent)));
        let Some(part) = at.map(|at| &mut parts[at]).filter(|part| part.items.len() < ITEMS_MOST) else { continue };
        // What the agent said with a picture is plainer than the title of an issue.
        let words = shown.filter(|_| item.text.is_empty()).map(|kept| (kept.item.title(), kept.item.text()));
        let (title, text) = words.unwrap_or((&item.title, &item.text));
        part.states.push(item.state);
        part.items.push(json!({
            "id": item.id, "title": title, "text": text, "state": item.state, "number": item.number, "url": item.url,
            "media": shown.map(Kept::for_the_page), "say": item.say,
        }));
    }
    let shown = parts.into_iter().filter(|part| part.run.is_some() || !part.items.is_empty());
    let told = |part: Part| {
        let line = match part.run {
            Some(Some(run)) if part.team => line_of(tables::text(&run, "summary"), LINE),
            _ if !part.items.is_empty() => in_words(&part.states),
            Some(Some(run)) => run_line(&run, LINE),
            _ => "It runs now.".into(),
        };
        json!({"constellation": part.name, "line": line, "items": part.items})
    };
    Ok(shown.map(told).collect())
}

/// One short sentence for each state of these items.
fn in_words(states: &[End]) -> String {
    const NUMBERS: [&str; 11] = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten"];
    let line = |state: End, one: &str, more: &str| {
        let count = states.iter().filter(|other| **other == state).count();
        let number = NUMBERS.get(count).map_or_else(|| count.to_string(), ToString::to_string);
        (count > 0).then(|| format!("{number} {}.", if count == 1 { one } else { more }))
    };
    let lines = [
        line(End::Merged, "change merged", "changes merged"),
        line(End::Waits, "task waits for you", "tasks wait for you"),
        line(End::InReview, "change in review", "changes in review"),
        line(End::InProgress, "task in progress", "tasks in progress"),
        line(End::Stopped, "task stopped", "tasks stopped"),
    ];
    lines.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// One sentence on a run: what stopped it, else what its last agent with work did.
pub fn run_line(run: &Table, most: usize) -> String {
    let sessions: Vec<Table> = tables::get(run, "sessions");
    if tables::text(run, "outcome") != "success" {
        let summary = tables::text(run, "summary");
        if let Some(bad) = sessions.iter().find(|one| !["success", "busy"].contains(&tables::text(one, "outcome"))) {
            let said = Some(tables::text(bad, "line")).filter(|line| !line.is_empty()).unwrap_or(tables::text(bad, "outcome"));
            return line_of(&format!("{}: {said}", tables::text(bad, "agent")), most);
        }
        return line_of(summary.lines().find_map(|line| line.strip_prefix("budget: ")).unwrap_or(summary), most);
    }
    // A record with no pass, such as the last line of a run for one task, says what it has to say itself.
    let summary = tables::text(run, "summary");
    if sessions.is_empty() && !run.contains_key("run") && !summary.is_empty() {
        return line_of(summary, most);
    }
    let worked = |line: &&str| !line.is_empty() && !line.to_lowercase().starts_with("nothing to do");
    let last = sessions.iter().rev().map(|one| tables::text(one, "line")).find(worked);
    last.map_or_else(|| "Nothing to do.".into(), |line| line_of(line, LINE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_and_its_items_are_told_in_one_line() {
        let line = |run: Value| run_line(run.as_object().expect("a table"), 200);
        let session = |agent: &str, outcome: &str, line: &str| json!({"agent": agent, "outcome": outcome, "line": line});
        let worked = json!([session("max", "success", "Did **it**"), session("ada", "success", "Nothing to do now")]);
        assert_eq!(line(json!({"outcome": "success", "sessions": worked})), "Did it");
        assert_eq!(line(json!({"outcome": "success", "sessions": []})), "Nothing to do.");
        assert_eq!(line(json!({"outcome": "success", "summary": "It cost $1", "sessions": []})), "It cost $1");
        let bad = json!([session("max", "busy", ""), session("ada", "timeout", "")]);
        assert_eq!(line(json!({"outcome": "error", "summary": "x", "sessions": bad})), "ada: timeout");
        assert_eq!(line(json!({"outcome": "budget", "summary": "a\nbudget: 5 dollars are spent", "sessions": []})), "5 dollars are spent");
        assert_eq!(in_words(&[End::Waits, End::Merged, End::Merged]), "Two changes merged. One task waits for you.");
        assert_eq!(in_words(&[End::Waits; 11]), "11 tasks wait for you.");
    }
}
