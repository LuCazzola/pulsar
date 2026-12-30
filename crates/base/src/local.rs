//! What `~/.config/pulsar/<repo>.toml` may change for one project on this computer, and how a line of it is written.
//!
//! Every rule that keeps the agents safe is the repository's: it changes through a pull request that people can see. What an
//! agent is and may do stands in its own file.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::messages::{Messages, Quiet};
use crate::text::{json, pattern, slug};
use crate::{Computer, Fault, Result, Table, claude_code, fail, files, tables};

/// `[agents.<name>]` holds everywhere. `[constellations.<name>.agents.<name>]` holds in that constellation only, and wins.
pub const AGENT_KEYS: [&str; 7] = ["harness", "model", "effort", "method", "max_minutes", "max_tasks", "max_tries"];
pub const CONSTELLATION_KEYS: [&str; 8] = ["schedule", "enabled", "max_rounds", "runs", "prefer", "finish_line", "task_size", "security"];
/// How strict the work is: each key with its values, the first one the usual one. `guard::strict` reads the same from a
/// milestone, and imports no crate of ours, so a test of `run` keeps the two equal.
pub const STRICT: [(&str, [&str; 2]); 3] =
    [("finish_line", ["closed", "open"]), ("task_size", ["large", "small"]), ("security", ["listed", "open"])];
/// What `pulsar constellation` writes there, never `pulsar set`: `order`, the agents of a constellation that this computer
/// alone has or runs with other agents than its file says, and `removed`, for one that this project leaves out.
pub const MADE_KEYS: [&str; 3] = ["order", "description", "removed"];

pub fn path(computer: &Computer, repo: &str) -> PathBuf {
    computer.config.join(format!("{repo}.toml"))
}

/// What the person has for this project alone. A repository with the name of a folder that is for all projects gets another one.
pub fn own_folder(computer: &Computer, repo: &str) -> PathBuf {
    let shared = ["agents", "constellations", "methods"].contains(&repo);
    computer.config.join(if shared { format!("{repo}.project") } else { repo.to_string() })
}

#[derive(Debug, Default)]
pub struct Local {
    pub agents: BTreeMap<String, Table>,
    pub constellations: BTreeMap<String, OfConstellation>,
    /// How many of one constellation run at once at most.
    pub copies: Option<u64>,
    /// How many teams of the supervisor run at once at most.
    pub supervisor_teams: Option<u64>,
    pub messages: Messages,
}

#[derive(Debug, Default)]
pub struct OfConstellation {
    /// Its own settings, without `agents`.
    pub table: Table,
    pub agents: BTreeMap<String, Table>,
}

impl OfConstellation {
    pub fn removed(&self) -> bool {
        self.table.get("removed") == Some(&Value::Bool(true))
    }

    /// The agents that this computer gives it.
    pub fn order(&self) -> Option<Vec<String>> {
        self.table.contains_key("order").then(|| tables::get(&self.table, "order"))
    }
}

/// This computer's settings of a project. A key that the file may not hold, or a wrong value, is a fault: a setting that is
/// silently left out misleads.
pub fn read(computer: &Computer, repo: &str) -> Result<Local> {
    let path = path(computer, repo);
    let Some(text) = files::text(&path)? else { return Ok(Local::default()) };
    let given = tables::parse(&text).map_err(|error| Fault::new(format!("{} is not valid TOML: {error}", path.display())))?;
    let named = |place: &str, found: Option<&Value>| -> Result<BTreeMap<String, Table>> {
        let wrong = || Fault::at(&path, format!("`{place}` holds one table for each name, such as [{place}.<name>]"));
        let Some(found) = found else { return Ok(BTreeMap::new()) };
        let all = found.as_object().ok_or_else(wrong)?.iter();
        all.map(|(name, table)| Ok((slug(name), table.as_object().ok_or_else(wrong)?.clone()))).collect()
    };
    let check = |place: &str, keys: &[&str], table: &Table| {
        let fault = table.iter().find_map(|(key, value)| problem(keys, key, value));
        fault.map_or(Ok(()), |fault| Err(Fault::at(&path, format!("[{place}] {fault}"))))
    };
    if let Some(kind) =
        given.keys().find(|kind| !["agents", "constellations", "copies", "messages", "supervisor_teams"].contains(&kind.as_str()))
    {
        return Err(Fault::at(
            &path,
            format!(
                "`{kind}` cannot be set on one machine. It holds `copies`, `supervisor_teams`, [messages], [agents.<name>] and [constellations.<name>] only; \
                 any other setting is the repository's, in .skills/pulsar/config.toml"
            ),
        ));
    }
    let mut out = Local { agents: named("agents", given.get("agents"))?, ..Local::default() };
    if let Some(value) = given.get("copies") {
        let number = value.as_u64().filter(|number| *number >= 1);
        out.copies = Some(number.ok_or_else(|| Fault::at(&path, format!("`copies` is a whole number, 1 or more, not {value}")))?);
    }
    if let Some(value) = given.get("supervisor_teams") {
        let wrong = || Fault::at(&path, format!("`supervisor_teams` is a whole number, 0 or more, not {value}"));
        out.supervisor_teams = Some(value.as_u64().ok_or_else(wrong)?);
    }
    if let Some(value) = given.get("messages") {
        let wrong = || Fault::at(&path, "[messages] holds `on = true` or `on = false`, and `quiet = \"22:00-07:00\"`, and nothing else");
        for (key, value) in value.as_object().ok_or_else(wrong)? {
            match key.as_str() {
                "on" => out.messages.on = value.as_bool().ok_or_else(wrong)?,
                "quiet" => out.messages.quiet = Some(value.as_str().and_then(Quiet::read).ok_or_else(wrong)?),
                _ => return Err(wrong()),
            }
        }
    }
    for (name, table) in &out.agents {
        check(&format!("agents.{name}"), &AGENT_KEYS, table)?;
    }
    let constellations = named("constellations", given.get("constellations"))?;
    for (name, mut table) in constellations {
        let agents = named(&format!("constellations.{name}.agents"), table.remove("agents").as_ref())?;
        check(&format!("constellations.{name}"), &[&CONSTELLATION_KEYS[..], &MADE_KEYS].concat(), &table)?;
        for (agent, own) in &agents {
            check(&format!("constellations.{name}.agents.{agent}"), &AGENT_KEYS, own)?;
        }
        out.constellations.insert(name, OfConstellation { table, agents });
    }
    Ok(out)
}

/// What is wrong with this value of `key`, when only `keys` can be set.
pub fn problem(keys: &[&str], key: &str, value: &Value) -> Option<String> {
    static METHOD: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9][\w-]*$"));
    static MODEL: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9][\w.:/\[\]-]*$"));
    if !keys.contains(&key) {
        return Some(format!("`{key}` cannot be set on one machine, only {}", keys.join(", ")));
    }
    let texts = |value: &Value| value.as_array().filter(|all| all.iter().all(Value::is_string)).cloned();
    if let Some((_, values)) = STRICT.iter().find(|(strict, _)| *strict == key) {
        let good = value.as_str().is_some_and(|one| values.contains(&one));
        return (!good).then(|| format!("`{key}` is `{}` or `{}`, not {}", values[0], values[1], json(value)));
    }
    let (good, what) = match key {
        "max_minutes" | "max_tasks" | "max_tries" | "max_rounds" | "runs" => {
            (value.as_i64().is_some_and(|number| number >= 1), "a whole number, 1 or more".to_string())
        }
        "enabled" | "removed" => (value.is_boolean(), "true or false".into()),
        "order" => {
            let once = |all: &Vec<Value>| !all.is_empty() && all.iter().enumerate().all(|(at, one)| !all[..at].contains(one));
            (texts(value).as_ref().is_some_and(once), "a list of agents, each one once".into())
        }
        "prefer" => (texts(value).is_some(), "a list of milestone titles".into()),
        "effort" => {
            (value.as_str().is_some_and(|one| claude_code::EFFORTS.contains(&one)), format!("one of {}", claude_code::EFFORTS.join(", ")))
        }
        "harness" => (value.as_str() == Some(claude_code::ID), format!("one of {}", claude_code::ID)),
        "method" => (value.as_str().is_some_and(|one| METHOD.is_match(one)), "the name of a method, such as lion".into()),
        "model" => (value.as_str().is_some_and(|one| MODEL.is_match(one)), "a model's name, such as opus".into()),
        _ => (value.is_string(), "text, such as \"Mon..Fri 01:00\", or \"\" to start it by hand only".into()),
    };
    (!good).then(|| format!("`{key}` is {what}, not {}", json(value)))
}

/// `text` with `key` of `[table]` set to `value`, or taken out for None. Other lines stay.
pub fn edited(text: &str, table: &str, key: &str, value: Option<&Value>) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let head = format!("[{table}]");
    let opens = |line: &String| {
        line.trim_start().strip_prefix(&head).is_some_and(|rest| rest.trim().is_empty() || rest.trim_start().starts_with('#'))
    };
    let new = value.map(|value| format!("{key} = {}", json(value)));
    let Some(start) = lines.iter().rposition(opens) else {
        let Some(new) = new else { return text.to_string() };
        if lines.last().is_some_and(|line| !line.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.extend([head, new]);
        return lines.join("\n") + "\n";
    };
    let end = lines[start + 1..].iter().position(|line| line.trim_start().starts_with('[')).map_or(lines.len(), |at| start + 1 + at);
    let sets = |line: &String| line.trim_start().strip_prefix(key).is_some_and(|rest| rest.trim_start().starts_with('='));
    match lines[start + 1..end].iter().position(sets) {
        Some(at) => drop(lines.splice(start + 1 + at..start + 2 + at, new)),
        None => drop(lines.splice(start + 1..start + 1, new)),
    }
    lines.join("\n") + "\n"
}

/// Change one line of this computer's file.
pub fn change(computer: &Computer, repo: &str, table: &str, key: &str, value: Option<&Value>) -> Result<()> {
    let path = path(computer, repo);
    let before = files::text(&path)?.filter(|text| !text.is_empty());
    let before = before
        .unwrap_or_else(|| "# Settings of pulsar for this machine only. `pulsar set` writes them; by hand is fine too.\n".to_string());
    files::write_whole(&path, &edited(&before, table, key, value))
}

/// `text` without `[table]` and the tables under it.
pub fn without_table(text: &str, table: &str) -> String {
    let (mut inside, mut out) = (false, Vec::new());
    for line in text.lines() {
        if let Some((head, _)) = line.trim_start().strip_prefix('[').and_then(|rest| rest.split_once(']'))
            && !head.starts_with('[')
        {
            inside = head == table || head.strip_prefix(table).is_some_and(|rest| rest.starts_with('.'));
        }
        if !inside {
            out.push(line);
        }
    }
    out.join("\n").trim_end().to_string() + "\n"
}

/// Run a change of this computer's file, and give the file back as it was when it fails. `write` gets the old text, and `same`
/// ends the words "nothing changed".
pub fn or_restore(computer: &Computer, repo: &str, same: &str, write: impl FnOnce(Option<&str>) -> Result<()>) -> Result<()> {
    let path = path(computer, repo);
    let before = files::text(&path)?;
    write(before.as_deref()).or_else(|fault| {
        before.as_deref().map_or_else(|| files::remove(&path), |text| files::write_whole(&path, text))?;
        fail(format!("nothing changed{same}: {fault}"))
    })
}

/// A setting out of an agent's file as this file has it: a limit is a number.
pub fn typed(key: &str, text: &str) -> Value {
    if key.starts_with("max_") { text.parse::<i64>().map_or_else(|_| text.into(), Value::from) } else { text.into() }
}

/// A fault when there is no such method.
pub fn check_method(table: &Table, methods: &[String]) -> Result<()> {
    match table.get("method").and_then(Value::as_str) {
        Some(method) if !methods.iter().any(|known| known == method) => {
            fail(format!("there is no method '{method}', only {}", if methods.is_empty() { "none".into() } else { methods.join(", ") }))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_of_one_line_keeps_the_others() {
        let text = "# mine\n[agents.a] # why\nmodel = \"opus\"\neffort = \"low\"\n\n[agents.ab]\nmodel = \"haiku\"\n";
        let set = edited(text, "agents.a", "model", Some(&"sonnet".into()));
        assert_eq!(set, text.replace("\"opus\"", "\"sonnet\""));
        assert_eq!(edited(&set, "agents.a", "model", None), text.replace("model = \"opus\"\n", ""));
        assert_eq!(edited(text, "agents.a", "max_tasks", Some(&3.into())), text.replace("# why\n", "# why\nmax_tasks = 3\n"));
        assert!(edited(text, "agents.b", "model", Some(&"opus".into())).ends_with("haiku\"\n\n[agents.b]\nmodel = \"opus\"\n"));
        assert_eq!(edited(text, "agents.b", "model", None), text);
        assert_eq!(without_table("[c.a]\nx = 1\n[c.a.agents.b]\ny = 1\n[c.ab]\nz = 1\n", "c.a"), "[c.ab]\nz = 1\n");
    }

    #[test]
    fn a_value_of_a_wrong_form_is_named() {
        for (key, good, wrong) in [("max_tasks", "2", "0"), ("effort", "\"low\"", "\"huge\""), ("model", "\"opus[1m]\"", "\"a b\"")] {
            let value = |text: &str| serde_json::from_str::<Value>(text).expect("JSON");
            assert_eq!(problem(&AGENT_KEYS, key, &value(good)), None);
            assert!(problem(&AGENT_KEYS, key, &value(wrong)).is_some_and(|said| said.contains(wrong)));
        }
        assert!(problem(&AGENT_KEYS, "can", &"review".into()).is_some());
        assert!(problem(&MADE_KEYS, "order", &serde_json::json!(["a", "a"])).is_some());
    }
}
