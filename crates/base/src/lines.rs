//! The lines of a constellation, `[branches]` in its file: after the `first` agents, only a line with a ready task runs.
//!
//! A line has agents of its own and a mark, a label on the issue. The one with no mark takes every other task.
use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::routines::agent_in;
use crate::text::pattern;
use crate::{Table, tables};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub name: String,
    pub mark: String,
    pub agents: Vec<String>,
}

/// The states of a task, which are labels on its issue.
pub const WORK_STATES: [&str; 6] = ["ready-for-agent", "in-progress", "in-review", "changes-requested", "blocked", "ready-for-human"];
/// The label that azimuth gives a state when its `[labels]` does not name one.
pub const AZIMUTH: (&str, &str) = ("ready-for-human", "needs-human");

/// The labels that a repository uses for the states of a task, from its `azimuth.toml`: none of them is a mark.
pub fn state_labels(azimuth: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = WORK_STATES.iter().chain([&AZIMUTH.1, &"ci"]).map(ToString::to_string).collect();
    let named = azimuth.and_then(|text| tables::parse(text).ok()).unwrap_or_default();
    out.extend(tables::table(&named, "labels").values().filter_map(Value::as_str).map(str::to_string));
    out
}

/// The label of each state of a task, from the text of `azimuth.toml`. Without that file it is the name of the state.
pub fn labels(azimuth: Option<&str>) -> BTreeMap<String, String> {
    let named = azimuth.map(|text| tables::parse(text).unwrap_or_default());
    let label = |state: &str| {
        let Some(named) = &named else { return state.to_string() };
        let usual = if state == AZIMUTH.0 { AZIMUTH.1 } else { state };
        Some(tables::text(tables::table(named, "labels"), state)).filter(|label| !label.is_empty()).unwrap_or(usual).to_string()
    };
    WORK_STATES.iter().map(|state| (state.to_string(), label(state))).collect()
}

/// The `first` agents and the lines of a constellation's table. `order` has the names of the lines as the file has them,
/// and `taken` the labels that are no mark. Without `[branches]` all agents are `first`.
pub fn read(spec: &Table, order: &[String], taken: &[String]) -> Result<(Vec<String>, Vec<Line>), String> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| pattern("^[a-z0-9][a-z0-9-]{0,39}$"));
    let agents = |table: &Table, key: &str| -> Result<Vec<String>, String> {
        let found = table.get(key).cloned().unwrap_or_else(|| Value::Array(Vec::new()));
        serde_json::from_value(found).map_err(|_| format!("`{key}` is a list of agents"))
    };
    let Some(branches) = spec.get("branches") else {
        if spec.contains_key("first") {
            return Err("`first` needs `[branches.<name>]`".into());
        }
        return Ok((agents(spec, "agents")?, Vec::new()));
    };
    let tables: BTreeMap<&String, &Table> =
        branches.as_object().into_iter().flatten().filter_map(|(name, line)| Some((name, line.as_object()?))).collect();
    if tables.is_empty() || Some(tables.len()) != branches.as_object().map(Table::len) || !tables.keys().all(|name| NAME.is_match(name)) {
        return Err("`branches` holds one table for each line, [branches.<name>], with a name of small letters, digits and `-`".into());
    }
    if spec.contains_key("agents") || spec.contains_key("loop") {
        return Err(
            "with `[branches]`, `agents` and `loop` go away: `first` names the agents before the lines, and each line repeats its own"
                .into(),
        );
    }
    let mut lines: Vec<Line> = Vec::new();
    for name in order {
        let Some(table) = tables.get(name) else { continue };
        let own = agents(table, "agents").unwrap_or_default();
        if own.is_empty() || table.keys().any(|key| key != "agents" && key != "mark") {
            return Err(format!("[branches.{name}] holds `agents`, and a `mark` for all lines but one"));
        }
        let mark = table.get("mark").map_or(Some(""), Value::as_str);
        let Some(mark) = mark.filter(|mark| mark.is_empty() || NAME.is_match(mark) && !taken.iter().any(|label| label == mark)) else {
            return Err(format!("[branches.{name}]: `mark` is a label of its own, with small letters, digits and `-`"));
        };
        if lines.iter().any(|line| line.mark == mark) {
            return Err("two lines have the same mark, or none: each task belongs to one line".into());
        }
        lines.push(Line { name: name.clone(), mark: mark.into(), agents: own });
    }
    Ok((agents(spec, "first")?, lines))
}

/// Another order for agents, each with the method that the constellation's file picks for it.
pub fn with_methods(order: &[String], before: &[String]) -> Vec<String> {
    order.iter().map(|name| before.iter().rfind(|member| agent_in(member) == name).unwrap_or(name).clone()).collect()
}

/// The agents that go round in another order: the `again` of the file while they still stand together. Else an author and the
/// one who checks it, right after it: they answer each other in the same run. `can` tells the role of an agent.
pub fn loop_of(again: &[String], order: &[String], can: impl Fn(&str) -> String) -> Vec<String> {
    if !again.is_empty() && order.windows(again.len()).any(|part| part == again) {
        return again.to_vec();
    }
    let pair = |two: &&[String]| matches!((can(&two[0]).as_str(), can(&two[1]).as_str()), ("code", "review") | ("research", "challenge"));
    order.windows(2).find(pair).unwrap_or_default().to_vec()
}

/// Each agent once, in order.
pub fn everyone(first: &[String], lines: &[Line]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for agent in first.iter().chain(lines.iter().flat_map(|line| &line.agents)) {
        if !out.contains(agent) {
            out.push(agent.clone());
        }
    }
    out
}

/// The same constellation with the agents of `order`. One that is new to it goes where the agent before it is.
pub fn reorder(first: &[String], lines: &[Line], order: &[String]) -> (Vec<String>, Vec<Line>) {
    let parts: Vec<&[String]> = std::iter::once(first).chain(lines.iter().map(|line| &line.agents[..])).collect();
    let (mut out, mut now) = (vec![Vec::new(); parts.len()], 0);
    for agent in order {
        now = parts.iter().position(|part| part.iter().any(|member| agent_in(member) == agent)).unwrap_or(now);
        // With the method that the constellation's file picks.
        out[now].push(parts[now].iter().rfind(|member| agent_in(member) == agent).unwrap_or(agent).clone());
    }
    let mut out = out.into_iter();
    let first = out.next().unwrap_or_default();
    (first, lines.iter().zip(out).filter(|(_, agents)| !agents.is_empty()).map(|(line, agents)| Line { agents, ..line.clone() }).collect())
}
