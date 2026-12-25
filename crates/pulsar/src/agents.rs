//! `pulsar account` and `pulsar available`: the coding agents of this computer, their logins, and the timer.
use std::path::Path;

use base::set::CodingAgents;
use base::{Computer, Result, State, claude_code, fail, routines};
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use session::Environment;
use session::agent::{self, CodingAgent, Fit};

/// Show the account that a repository's sessions use, or let them use the one in `folder`. Whether it has a login.
pub fn account(computer: &Computer, folder: Option<&Path>, repo: &str, harness: &str) -> Result<bool> {
    let (repo, agent) = (routines::named_or_here(computer, repo)?, agent::named(harness)?);
    let usual = agent.default_account(computer);
    if let Some(folder) = folder {
        if base::computer::in_session_of_an_agent() {
            return fail("the account is the owner's choice; an agent session changes none");
        }
        let given = computer.full(&folder.to_string_lossy());
        let Some(folder) = given.canonicalize().ok().filter(|folder| folder.is_dir()) else {
            return fail(format!(
                "{} is not a folder: give the {} configuration folder of the account ({} by default)",
                given.display(),
                agent.name(),
                usual.display()
            ));
        };
        agent.set_account(computer, &repo, &folder)?;
        // The timers name the account too.
        routines::of(computer, &repo).iter().try_for_each(|routine| routines::save(computer, routine))?;
    }
    let now = agent.account(computer, &repo)?;
    let same = |folder: &Path| claude_code::same(folder, &now);
    let default = if same(&usual) { format!(" ({}'s default)", agent.name()) } else { String::new() };
    computer.tell(format!("{repo}: pulsar's sessions use the {} in {}{default}", agent.account_word(), now.display()));
    let logged_in = agent.logged_in(&now);
    computer.tell(if logged_in { "pass  logged in".into() } else { format!("FAIL  not logged in. {}", agent.login_step(computer, &now)) });
    let others: Vec<String> =
        agent.accounts(computer).iter().filter(|folder| !same(folder)).map(|folder| folder.display().to_string()).collect();
    if !others.is_empty() {
        computer
            .tell(format!("other accounts on this machine: {}. `pulsar account <folder>` moves the sessions to one", others.join(", ")));
    }
    Ok(logged_in)
}

/// The coding agents of this computer, as `pulsar set` asks about them.
pub struct Asked<'a>(pub &'a Computer);

impl CodingAgents for Asked<'_> {
    fn is_ready(&self, repo: &str, harness: &str) -> Result<()> {
        let agent = agent::named(harness)?;
        Fit::of(agent.as_ref())?;
        let state = agent.state(self.0, &Environment::here(), &agent.account(self.0, repo)?);
        if state.ready() { Ok(()) } else { fail(format!("{} is not ready: {}", agent.name(), state.reason())) }
    }

    fn models(&self, repo: &str, harness: &str) -> Result<Vec<String>> {
        let agent = agent::named(harness)?;
        let models = agent.models(self.0, &Environment::here(), &agent.account(self.0, repo)?, &[]);
        Ok(models.into_iter().map(|model| model.id).collect())
    }
}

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

fn found(computer: &Computer, repo: &str) -> Result<Value> {
    let agents: Vec<Value> = agent::all().iter().map(|agent| coding_agent(computer, repo, agent.as_ref())).collect::<Result<_>>()?;
    Ok(json!({"agents": agents, "timers": [about("systemd", "systemd", &computer.timer.state())]}))
}

/// What the control page reads: its keys only, and no path of this computer.
fn for_the_page(computer: &Computer, found: &Value) -> Value {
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

/// What is installed and configured on this computer, and the one step that repairs what is not.
pub fn available(computer: &Computer, repo: &str, as_json: bool, details: bool) -> Result<()> {
    let repo = match routines::address_in(Path::new(".")) {
        Some(url) if repo.is_empty() => routines::short_name(computer, &url)?,
        _ => repo.to_string(),
    };
    let found = found(computer, &repo)?;
    if as_json {
        let out = if details { found } else { for_the_page(computer, &found) };
        computer.tell(format!("{out:#}"));
        return Ok(());
    }
    let words = |value: &Value| value.as_str().unwrap_or("").to_string();
    let listed = |of: &Value, key: &str| -> Vec<Value> { of[key].as_array().cloned().unwrap_or_default() };
    for one in listed(&found, "agents").iter().chain(&listed(&found, "timers")) {
        let (mark, version, why) = (one["ready"] == true, words(&one["version"]), words(&one["why_not"]));
        let version = if version.is_empty() { version } else { format!(" {version}") };
        let why = if why.is_empty() { why } else { format!(": {why}") };
        computer.tell(format!("{}  {}{version}{why}", if mark { "ready" } else { "NOT READY" }, words(&one["name"])));
        let names = |key: &str, of: &dyn Fn(&Value) -> String| listed(one, key).iter().map(of).collect::<Vec<_>>().join(", ");
        let models = names("models", &|model| format!("{} (not checked)", words(&model["id"])));
        for (what, said) in [
            ("models", models),
            ("efforts", names("efforts", &words)),
            ("accounts with a login", names("accounts", &|a| words(&a["name"]))),
        ] {
            if !said.is_empty() {
                computer.tell(format!("  {what}: {said}"));
            }
        }
        listed(one, "unchecked").iter().for_each(|line| computer.tell(format!("  not checked: {}", words(line))));
    }
    Ok(())
}
