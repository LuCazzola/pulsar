//! `pulsar set`: a setting changed for this computer alone.
use std::fs::File;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use crate::computer::in_session_of_an_agent;
use crate::local::{self, AGENT_KEYS, CONSTELLATION_KEYS, STRICT};
use crate::routines::{self, Routine, agent_in};
use crate::text::{json as shown, slug};
use crate::{Computer, Result, Table, claude_code, fail, files, messages, sync, tables};

/// A setting that `pulsar set` can change.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Setting {
    pub setting: String,
    pub value: Value,
    /// The usual value, of the team's file.
    pub repository: Value,
    /// Where the value is from: "repository", or on this computer "agent" or "constellation".
    pub from: &'static str,
}

impl Setting {
    pub fn is_usual(&self) -> bool {
        self.from == "repository"
    }

    /// The setting, its value, and the one that it would have.
    pub fn line(&self, between: &str, gap: &str) -> String {
        format!("{}{between}{}{gap}(else: {})", self.setting, shown(&self.value), shown(&self.repository))
    }
}

/// An agent's file without `harness` means the default one.
fn with_default(key: &str, value: Value) -> Value {
    if key == "harness" && !tables::says(Some(&value)) { claude_code::ID.into() } else { value }
}

/// Every setting that can be changed, with its value now.
pub fn all(computer: &Computer, repo: &str) -> Result<Vec<Setting>> {
    let (given, mut out) = (local::read(computer, repo)?, Vec::<Setting>::new());
    for routine in routines::of(computer, repo).into_iter().filter(|routine| routine.copy().is_none()) {
        let Some(constellation) = routine.constellation() else { continue };
        let (name, before) = (slug(constellation), routine.local());
        for key in CONSTELLATION_KEYS {
            let strict = STRICT.iter().find(|(strict, _)| *strict == key).map(|(_, values)| Value::from(values[0]));
            let usual = if key == "enabled" { true.into() } else { strict.unwrap_or_default() };
            let value = routine.0.get(key).cloned().unwrap_or(usual);
            let from = if before.contains_key(key) { "constellation" } else { "repository" };
            out.push(Setting { setting: format!("{name}.{key}"), repository: before.get(key).unwrap_or(&value).clone(), value, from });
        }
        for step in routines::members(computer, &routine)? {
            let agent = slug(step.agent().unwrap_or(""));
            let now = routines::in_constellation(computer, &step, constellation);
            let own = given.constellations.get(&name).and_then(|table| table.agents.get(&agent));
            for key in AGENT_KEYS {
                let has = |table: Option<&Table>| table.is_some_and(|table| table.contains_key(key));
                let from = match () {
                    () if has(own) => "constellation",
                    () if has(given.agents.get(&agent)) => "agent",
                    () => "repository",
                };
                let named = key == "method" && step.0.contains_key("named_method");
                let theirs = step.local().get(key).filter(|_| !named).or(step.0.get(key)).cloned().unwrap_or_default();
                let value = now.0.get(key).cloned().unwrap_or_default();
                let setting = format!("{name}.{agent}.{key}");
                let line = Setting { setting, value: with_default(key, value), repository: with_default(key, theirs), from };
                if !out.contains(&line) {
                    out.push(line);
                }
            }
        }
    }
    Ok(out)
}

pub struct Change<'a> {
    pub repo: &'a str,
    /// `<constellation>.<key>`, `<constellation>.<agent>.<key>`, `<agent>.<key>`, or `questions`. "" lists the settings.
    pub setting: &'a str,
    pub value: Option<&'a str>,
    pub unset: bool,
}

/// What `set` asks about a coding agent, by its id. This crate knows how one is named and starts none, so the program answers.
pub trait CodingAgents {
    /// A fault that says why no session of `repo` can run with it now.
    fn is_ready(&self, repo: &str, harness: &str) -> Result<()>;
    /// The models that the account of `repo` has.
    fn models(&self, repo: &str, harness: &str) -> Result<Vec<String>>;
}

/// The command. The answer is for a program that asked with `--json`.
pub fn set(computer: &Computer, change: &Change, agents: &dyn CodingAgents) -> Result<Value> {
    if in_session_of_an_agent() {
        return fail("settings are the owner's; an agent session changes none");
    }
    if change.setting == "questions" {
        return questions(computer, change);
    }
    let repo = &routines::named_or_here(computer, change.repo)?;
    if ["messages", "messages.quiet"].contains(&change.setting) {
        return messages(computer, repo, change);
    }
    let mut here = routines::by_id(computer, repo)?;
    here.retain(|_, routine| routine.copy().is_none());
    if change.setting.is_empty() {
        let found = all(computer, repo)?;
        let changed: Vec<String> = found.iter().filter(|one| !one.is_usual()).map(|one| one.line(" = ", "  ")).collect();
        let usual = format!("nothing is set on this machine; {repo} runs with your team as it is");
        computer.tell(if changed.is_empty() { usual } else { changed.join("\n") });
        return Ok(json!({"repo": repo, "settings": found}));
    }
    let parts: Vec<&str> = change.setting.split('.').collect();
    let (name, middle, key) = match parts[..] {
        [name, key] => (slug(name), None, key),
        [name, agent, key] => (slug(name), Some(slug(agent)), key),
        _ => (String::new(), None, ""),
    };
    let Some(routine) = here.get(&format!("{repo}-{name}")) else {
        let there = |kind: fn(&Routine) -> Option<&str>| here.values().filter_map(kind).map(slug).collect::<Vec<_>>().join(", ");
        return fail(format!(
            "'{}' is no setting. Write <constellation>.<key>, <constellation>.<agent>.<key> or <agent>.<key>. Constellations: {}. Agents: {}",
            change.setting,
            there(Routine::constellation),
            there(Routine::agent)
        ));
    };
    let is_agent = routine.agent().is_some();
    let (table, keys) = match &middle {
        None if is_agent => (format!("agents.{name}"), &AGENT_KEYS[..]),
        None => (format!("constellations.{name}"), &CONSTELLATION_KEYS[..]),
        Some(agent) => {
            let members: Vec<String> = routine.names("agents").iter().map(|member| agent_in(member).to_string()).collect();
            if is_agent || !members.iter().any(|member| slug(member) == *agent) {
                let runs = if is_agent { String::new() } else { format!(". It runs {}", members.join(", ")) };
                return fail(format!("'{name}' does not run an agent '{agent}'{runs}"));
            }
            (format!("constellations.{name}.agents.{agent}"), &AGENT_KEYS[..])
        }
    };
    if change.value.is_none() != change.unset {
        return fail("give a value, or --unset for the usual one");
    }
    let value = change.value.map(|text| typed(key, text));
    if let Some(problem) =
        local::problem(keys, key, value.as_ref().unwrap_or(&Value::Null)).filter(|_| value.is_some() || !keys.contains(&key))
    {
        return fail(problem);
    }
    let _alone = one_change(computer, repo)?;
    let also = if keys == AGENT_KEYS {
        ask(agents, repo, key, value.as_ref())?;
        fitting(computer, &here[&format!("{repo}-{}", middle.as_ref().unwrap_or(&name))], &name, middle.as_deref(), key)?
    } else {
        Vec::new()
    };
    local::or_restore(computer, repo, &format!(", {} stays as it was", change.setting), |_| {
        local::change(computer, repo, &table, key, value.as_ref())?;
        also.iter().try_for_each(|(other, new)| local::change(computer, repo, &table, other, new.as_ref()))?;
        sync::repository(computer, repo, routine.text("url"))
    })?;
    let setting = [Some(name.as_str()), middle.as_deref(), Some(key)].into_iter().flatten().collect::<Vec<_>>().join(".");
    let line = if is_agent {
        let now = routines::load(computer, routine.id())?;
        let value = with_default(key, now.0.get(key).cloned().unwrap_or_default());
        let usual = now.local().get(key).map_or_else(|| value.clone(), |usual| with_default(key, usual.clone()));
        Some(Setting {
            setting: setting.clone(),
            value,
            repository: usual,
            from: if now.local().contains_key(key) { "agent" } else { "repository" },
        })
    } else {
        all(computer, repo)?.into_iter().find(|one| one.setting == setting)
    };
    let Some(line) = line else { return fail(format!("{setting} was changed, and it cannot be read back: look at `pulsar set`")) };
    let holds = match key {
        _ if keys == AGENT_KEYS => "from the next session",
        "schedule" | "enabled" | "runs" => "from the next start",
        _ => "from the next pass",
    };
    let whose = if line.is_usual() { "the usual value" } else { "on this machine only" };
    computer.tell(format!("{setting} is {}, {whose}. It holds {holds}", shown(&line.value)));
    for (other, new) in &also {
        let new = new.as_ref().map_or_else(|| "the usual one".into(), shown);
        computer.tell(format!("its {other} is now {new}: {} does not have the one it had", line.value.as_str().unwrap_or("")));
    }
    let mut answer = json!(line);
    answer["repo"] = json!(repo);
    if !also.is_empty() {
        answer["also"] = also.into_iter().map(|(key, value)| (key.to_string(), value.unwrap_or_default())).collect::<Table>().into();
    }
    Ok(answer)
}

/// One change of the settings at a time. A change that asks GitHub holds the lock while it waits, so whoever must not wait for
/// GitHub gives up after half a second.
pub(crate) fn one_change(computer: &Computer, repo: &str) -> Result<Option<File>> {
    let name = format!("{repo}.settings.lock");
    if !computer.as_fetched {
        return files::lock(computer, &name, true);
    }
    let began = Instant::now();
    loop {
        if let Some(lock) = files::lock(computer, &name, false)? {
            return Ok(Some(lock));
        }
        if began.elapsed() > Duration::from_millis(500) {
            return fail("Another change of the settings is under way, and it can wait for GitHub. Nothing changed. Send it again.");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A value as a person types it.
fn typed(key: &str, text: &str) -> Value {
    match (key, text.to_lowercase().as_str()) {
        ("prefer", _) => text.split(',').map(str::trim).filter(|title| !title.is_empty()).collect(),
        ("enabled", "on" | "true") => true.into(),
        ("enabled", "off" | "false") => false.into(),
        _ if !text.is_empty() && text.bytes().all(|c| c.is_ascii_digit()) => text.parse::<i64>().map_or_else(|_| text.into(), Value::from),
        _ => text.into(),
    }
}

fn has(key: &str, value: &str) -> bool {
    match key {
        "model" => claude_code::knows_model(value),
        _ => claude_code::EFFORTS.contains(&value),
    }
}

/// Checks a new `harness`, `model` or `effort` against the coding agent that will run the agent.
fn ask(agents: &dyn CodingAgents, repo: &str, key: &str, value: Option<&Value>) -> Result<()> {
    let there = match (key, value.and_then(Value::as_str)) {
        ("harness", Some(new)) => return agents.is_ready(repo, new),
        ("model" | "effort", Some(new)) if has(key, new) => return Ok(()),
        ("model", Some(_)) => agents.models(repo, claude_code::ID)?,
        ("effort", Some(_)) => claude_code::EFFORTS.map(str::to_string).to_vec(),
        _ => return Ok(()),
    };
    let (new, there) = (value.and_then(Value::as_str).unwrap_or(""), if there.is_empty() { "none".into() } else { there.join(", ") });
    fail(format!("{} has no {key} '{new}'. It has {there}", claude_code::NAME))
}

/// Another coding agent that does not have the present model or effort gets others: the answer has those, None for the usual one.
fn fitting(computer: &Computer, step: &Routine, name: &str, middle: Option<&str>, key: &str) -> Result<Vec<(&'static str, Option<Value>)>> {
    if key != "harness" {
        return Ok(Vec::new());
    }
    let given = local::read(computer, step.repo())?;
    let mut under = step.0.clone();
    under.extend(step.local().clone());
    let wide = given.agents.get(&slug(step.agent().unwrap_or(""))).cloned().unwrap_or_default();
    let mut now = under.clone();
    now.extend(wide.clone());
    if let Some(agent) = middle {
        under.extend(wide); // what holds when this place says nothing
        let here = given.constellations.get(name).and_then(|table| table.agents.get(agent));
        now.extend(here.cloned().unwrap_or_default());
    }
    let good = |table: &Table, key: &str| tables::text(table, key).is_empty() || has(key, tables::text(table, key));
    let other = |key: &str| if key == "model" { claude_code::MODEL } else { "max" };
    let new = |key: &'static str| (key, (!good(&under, key)).then(|| other(key).into()));
    Ok(["model", "effort"].into_iter().filter(|key| !good(&now, key)).map(new).collect())
}

/// `pulsar set messages on`, and `pulsar set messages.quiet 22:00-07:00`.
fn messages(computer: &Computer, repo: &str, change: &Change) -> Result<Value> {
    let value = if change.unset { "" } else { change.value.unwrap_or("") };
    let now = if change.setting == "messages" {
        let on = match value.to_lowercase().as_str() {
            "on" => true,
            "off" => false,
            "" if change.unset => false,
            _ => return fail("write `pulsar set messages on` or `pulsar set messages off`"),
        };
        messages::change(computer, repo, Some(on), None)?
    } else {
        if value.is_empty() && !change.unset {
            return fail("write `pulsar set messages.quiet 22:00-07:00`, or --unset to end the quiet hours");
        }
        messages::change(computer, repo, None, Some(value))?
    };
    let quiet = now.quiet.map(|quiet| quiet.text());
    let hours = quiet.as_ref().map_or_else(String::new, |quiet| format!(", none from {}", quiet.replace('-', " to ")));
    let said = if now.on { format!("pulsar sends a message when it needs you{hours}") } else { "a question calls you itself".into() };
    computer.tell(format!("{repo}: {said}. It holds from the next question"));
    Ok(json!({"repo": repo, "setting": "messages", "on": now.on, "quiet": quiet}))
}

/// Whether pulsar asks the person before two actions in the person's own sessions. It does not, by default. This is for this
/// computer, and all repositories. The guard reads the file.
fn questions(computer: &Computer, change: &Change) -> Result<Value> {
    let wanted = if change.unset { "off".to_string() } else { change.value.unwrap_or("").to_lowercase() };
    let file = computer.state.join("questions");
    let what = match wanted.as_str() {
        "on" => {
            files::write_whole(&file, "Pulsar asks before two actions. `pulsar set questions off` ends it.\n")?;
            "asks before an edit of its own files and before `pulsar approve`"
        }
        "off" => {
            files::remove(&file)?;
            "asks nothing"
        }
        _ => return fail("write `pulsar set questions on` or `pulsar set questions off`"),
    };
    computer.tell(format!("in a session that you start, pulsar {what}"));
    Ok(json!({"setting": "questions", "value": wanted}))
}
