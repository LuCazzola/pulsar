//! What this computer has for the agents: the coding agents with their models and accounts, and the timer.
use base::{Computer, Result, State, routines};
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

use crate::Environment;
use crate::agent::{self, CodingAgent, Fit};

/// The models with which the agents of the constellations run now, by the id of the coding agent.
fn models_in_use(computer: &Computer, repo: &str, agent: &dyn CodingAgent) -> Vec<String> {
    let mut used: Vec<String> = Vec::new();
    for routine in routines::all(computer).iter().filter(|routine| repo.is_empty() || routine.repo() == repo) {
        let Some(name) = routine.constellation() else { continue };
        for step in routines::members(computer, routine).unwrap_or_default() {
            let now = routines::in_constellation(computer, &step, name);
            let (harness, model) = (now.text("harness"), now.text("model").to_string());
            if (harness == agent.id() || harness.is_empty()) && !model.is_empty() && !used.contains(&model) {
                used.push(model);
            }
        }
    }
    used
}

/// One program as `--json` tells it.
fn about(id: &str, name: &str, state: &State) -> Value {
    json!({"id": id, "name": name, "installed": state.installed, "version": state.version, "configured": state.ready(),
           "ready": state.ready(), "why_not": state.reason()})
}

fn coding_agent(computer: &Computer, repo: &str, agent: &dyn CodingAgent) -> Result<Value> {
    let env = Environment::here();
    let folder = if repo.is_empty() { agent.default_account(computer) } else { agent.account(computer, repo)? };
    let mut state = agent.state(computer, &env, &folder);
    if let Err(lacks) = Fit::of(agent) {
        state = state.lacks(lacks.to_string(), "Use another coding agent");
    }
    let (ready, used) = (state.ready(), models_in_use(computer, repo, agent));
    let models = if ready { agent.models(computer, &env, &folder, &used) } else { Vec::new() };
    let efforts: Vec<&str> = if ready { agent.efforts().iter().rev().copied().collect() } else { Vec::new() };
    let account = |folder: &std::path::PathBuf| {
        let mark = digest(&SHA256, folder.as_os_str().as_encoded_bytes());
        let id: String = mark.as_ref().iter().take(4).map(|byte| format!("{byte:02x}")).collect();
        json!({"id": format!("a{id}"), "name": agent.account_name(computer, folder)})
    };
    let mut out = about(agent.id(), agent.name(), &state);
    out["unchecked"] = json!(state.unchecked);
    // Only a paid call could tell whether a login may use a model, so no model is checked.
    out["models"] = models.iter().map(|model| json!({"id": model.id, "name": model.name, "checked": false})).collect();
    out["efforts"] = json!(efforts);
    out["accounts"] = agent.accounts(computer).iter().map(account).collect();
    Ok(out)
}

/// The coding agents and the timer of this computer, as `pulsar available` tells them. An empty `repo` is none.
pub fn found(computer: &Computer, repo: &str) -> Result<Value> {
    let agents: Vec<Value> = agent::all().iter().map(|agent| coding_agent(computer, repo, agent.as_ref())).collect::<Result<_>>()?;
    Ok(json!({"agents": agents, "timers": [about("systemd", "systemd", &computer.timer.state())]}))
}

/// What the control page reads: its keys only, and no path of this computer.
pub fn for_the_page(computer: &Computer, found: &Value) -> Value {
    let list = |of: &Value, key: &str| of[key].as_array().cloned().unwrap_or_default();
    let (home, agents) = (computer.home.display().to_string(), list(found, "agents"));
    let agent = |one: &Value| {
        let models: Vec<Value> = list(one, "models").iter().map(|model| json!({"id": model["id"], "name": model["name"]})).collect();
        json!({"id": one["id"], "name": one["name"], "ready": one["ready"], "efforts": one["efforts"], "models": models,
               "why_not": one["why_not"].as_str().unwrap_or("").replace(&home, "~")})
    };
    let accounts: Vec<Value> = agents.iter().flat_map(|one| list(one, "accounts")).collect();
    json!({"agents": agents.iter().map(agent).collect::<Vec<_>>(), "accounts": accounts})
}
