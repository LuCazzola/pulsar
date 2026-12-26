//! `pulsar constellation` and `pulsar agent`: a constellation of this computer alone, and what is wrong with an agent's file.
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use crate::computer::in_session_of_an_agent;
use crate::local::{self, AGENT_KEYS, CONSTELLATION_KEYS, MADE_KEYS};
use crate::team::{self, CONSTELLATIONS, METHODS, ROLES};
use crate::text::{first_sentence, one_spaced, pattern, slug};
use crate::{Computer, Fault, Result, fail, files, routines, runs, sync};

pub enum Action<'a> {
    Add {
        agents: &'a [String],
        description: &'a str,
        schedule: &'a str,
    },
    /// Other agents, or with none the usual ones again.
    Agents(&'a [String]),
    Remove,
    Back,
}

/// Change a constellation on this computer only: no commit, and no other computer changes. It can only put the agents that are
/// here in an order. What an agent may do stands in its own file.
pub fn change(computer: &Computer, repo: &str, name: &str, action: &Action) -> Result<()> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| pattern("^[a-z0-9][a-z0-9-]{0,39}$"));
    if in_session_of_an_agent() {
        return fail("constellations are the owner's; an agent session changes none");
    }
    if matches!(action, Action::Add { .. }) && !NAME.is_match(name) {
        return fail("a name has small letters, digits and `-`, 40 at most");
    }
    let _alone = files::lock(computer, &format!("{repo}.settings.lock"), true)?; // one change at a time
    let here = routines::by_id(computer, repo)?;
    let given = local::read(computer, repo)?;
    let (table, id) = (format!("constellations.{name}"), format!("{repo}-{name}"));
    let own = given.constellations.get(name);
    let there = here.get(&id);
    let ours = there.is_some_and(|routine| routine.0.contains_key("own"));
    let is_one = there.is_some_and(|routine| routine.constellation().is_some());
    // A file can say `removed` of a name that nothing has. Then there is nothing to bring back, and the name is free.
    let removed = own.is_some_and(local::OfConstellation::removed);
    let has_agents = own.is_some_and(|own| own.order().is_some());
    let unknown = there.is_none() && !has_agents && !team::files_of(computer, repo, CONSTELLATIONS)?.contains_key(name);
    let no_agent = |agents: &[String]| {
        let unknown =
            agents.iter().find(|agent| here.get(&format!("{repo}-{}", slug(agent))).is_none_or(|routine| routine.agent().is_none()));
        unknown.map_or(Ok(()), |unknown| fail(format!("there is no agent '{unknown}' here")))
    };
    // None takes a line out. An empty list takes out the whole table.
    let changes: Vec<(&str, Option<Value>)> = match action {
        Action::Add { .. } if removed && !unknown => {
            return fail(format!("'{name}' was removed here: bring it back, or choose another name"));
        }
        Action::Add { .. } if there.is_some() || routines::path_of(computer, &id).exists() => {
            return fail(format!("the name '{name}' is taken"));
        }
        Action::Add { agents, description, schedule } => {
            no_agent(agents)?;
            vec![
                ("removed", None),
                ("order", Some(json!(agents))),
                ("description", Some(json!(description))),
                ("schedule", Some(json!(schedule))),
            ]
        }
        Action::Agents(agents) => {
            no_agent(agents)?;
            if !is_one {
                return fail(format!("there is no constellation '{name}' here"));
            }
            if agents.is_empty() && there.is_none_or(|routine| !routine.0.contains_key("changed")) {
                return fail(if ours { "name one agent or more".to_string() } else { format!("'{name}' has its usual agents") });
            }
            vec![("order", (!agents.is_empty()).then(|| json!(agents)))]
        }
        Action::Remove => {
            if !is_one && !has_agents {
                return fail(format!("there is no constellation '{name}' here"));
            }
            if let Some(routine) = there
                && runs::active(computer, routine)?.is_some()
            {
                return fail(format!("'{name}' runs now: stop it first"));
            }
            if there.is_some() && !ours { vec![("removed", Some(true.into()))] } else { Vec::new() }
        }
        Action::Back if unknown => return fail(format!("there is no constellation '{name}' here")),
        Action::Back if !removed => return fail(format!("'{name}' was not removed here")),
        Action::Back => vec![("removed", None)],
    };
    let keys = [&MADE_KEYS[..], &CONSTELLATION_KEYS].concat();
    if let Some(problem) = changes.iter().find_map(|(key, value)| local::problem(&keys, key, value.as_ref()?)) {
        return fail(problem);
    }
    let path = local::path(computer, repo);
    let before = files::text(&path)?;
    let write = || {
        if changes.is_empty() {
            files::write_whole(&path, &local::without_table(before.as_deref().unwrap_or(""), &table))?;
        }
        // Each new line goes to the top of its table, so the last one is written first.
        changes.iter().rev().try_for_each(|(key, value)| local::change(computer, repo, &table, key, value.as_ref()))?;
        let url = here.values().next().map_or("", |routine| routine.text("url"));
        sync::repository(computer, repo, url)?;
        let gone = !routines::path_of(computer, &id).exists();
        if gone == matches!(action, Action::Remove) { Ok(()) } else { fail("something changed meanwhile: look again") }
    };
    write().or_else(|fault: Fault| {
        local::restore(computer, repo, before.as_deref())?;
        fail(format!("nothing changed: {fault}"))
    })
}

/// What is wrong with an agent's file, before it is used: it would stop every timer.
pub fn agent_problems(file: &Path) -> Result<Vec<String>> {
    let Some(text) = files::text(file)?.filter(|_| file.is_file()) else { return fail(format!("there is no file {}", file.display())) };
    let (settings, body) = team::parse_agent(&text);
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    let real = file.canonicalize().map_err(|error| Fault::at(file, error))?;
    let team_folder = real.ancestors().nth(2).unwrap_or(Path::new("/"));
    let mut methods = team::own_methods();
    methods.extend(
        files::with_ending(&team_folder.join(METHODS.0), METHODS.1).iter().filter_map(|path| Some(path.file_stem()?.to_str()?.to_string())),
    );
    methods.sort();
    methods.dedup();
    let mut out = setting_problems(&name, &settings, &methods);
    if team_folder.join("constellations").join(format!("{name}.toml")).exists() {
        out.push(format!("a constellation has the name '{name}' already"));
    }
    let body = one_spaced(body);
    if !body.starts_with("You ") || first_sentence(&body).split(' ').count() > 20 {
        out.push("its text starts with its job: \"You …\", one sentence of 20 words at most".into());
    }
    if body.split(' ').count() < 40 {
        out.push("its text also says what it takes first, what one task is, and when a task is done".into());
    }
    Ok(out)
}

pub(crate) fn setting_problems(name: &str, settings: &BTreeMap<String, String>, methods: &[String]) -> Vec<String> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| pattern("^[a-z0-9][a-z0-9-]{0,40}$"));
    const WHOLE: [&str; 6] = ["name", "can", "model", "effort", "max_minutes", "max_tasks"];
    const MORE: [&str; 4] = ["harness", "method", "schedule", "max_tries"];
    let given = |key: &str| settings.get(key).map(String::as_str).filter(|value| !value.is_empty());
    let mut out: Vec<String> = WHOLE.iter().filter(|key| given(key).is_none()).map(|key| format!("`{key}` is missing")).collect();
    let strange = settings.keys().filter(|key| !WHOLE.contains(&key.as_str()) && !MORE.contains(&key.as_str()));
    out.extend(strange.map(|key| format!("`{key}` is no setting of an agent")));
    if given("name").is_some_and(|its| !NAME.is_match(its) || its != name) {
        out.push(format!("`name` has small letters, digits and `-`, and is the name of the file: {name}"));
    }
    if let Some(can) = given("can").filter(|can| !ROLES.contains(can)) {
        out.push(format!("`can` is one of {}, not '{can}'", ROLES.join(", ")));
    }
    out.extend(AGENT_KEYS.iter().filter_map(|key| local::problem(&AGENT_KEYS, key, &local::typed(key, given(key)?))));
    if let Some(method) = given("method").filter(|method| !methods.iter().any(|known| known == method)) {
        out.push(format!("there is no method '{method}', only {}", methods.join(", ")));
    }
    out
}
