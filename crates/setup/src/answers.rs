//! Every value of the setup: a good default for each, and what is wrong with one that was given.
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use base::ordered::{Json, Ordered};
use base::team::ROLES;
use base::text::{pattern, printable};
use base::{Computer, Fault, Result, claude_code, fail, github, places, tables};
use jiff::tz::TimeZone;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::facts;
use crate::project::Project;

/// The answers that are parts of `config.toml`.
pub const SECTIONS: [&str; 7] = ["checks", "environment", "sandbox", "protect", "review", "trust", "ci"];
/// The two hosts without which no agent works.
const HOSTS: [&str; 2] = ["github.com", "api.github.com"];

/// They stand in this order in the plan file and in the setup record, which Python reads too.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Answers {
    /// Name to command.
    pub checks: Ordered<String>,
    pub environment: Environment,
    pub sandbox: Sandbox,
    pub protect: Protect,
    pub review: Review,
    pub trust: Trust,
    pub ci: Ci,
    /// Whether another person approves each pull request into the default branch.
    pub second_person: bool,
    pub timezone: String,
    /// Constellation to the time when it starts, "" for one that is started by hand.
    pub schedules: Ordered<String>,
    pub account: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Environment {
    pub setup: String,
    pub setup_roles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sandbox {
    pub allowed_domains: Vec<String>,
    pub deny_read: Vec<String>,
    pub allow_read: Vec<String>,
    pub allow_write: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Protect {
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Review {
    /// `agents` or `all`.
    pub scope: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trust {
    pub people: Vec<String>,
    /// Answers from before it was there have none.
    #[serde(default)]
    pub control: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ci {
    pub runs_checks: bool,
}

/// Where a proposal comes from, for the parts that could be wrong: a part of the answers to a few words.
pub type Sources = BTreeMap<&'static str, String>;

/// The answers, and what the plan says of them.
pub struct Proposal {
    pub answers: Answers,
    pub sources: Sources,
    /// Nothing in the repository names a check.
    pub no_checks: bool,
}

impl Proposal {
    /// Answers that the person or the repository gave before.
    fn known(answers: Answers) -> Proposal {
        Proposal { answers, sources: Sources::new(), no_checks: false }
    }
}

impl Answers {
    pub fn json(&self) -> Json {
        same(self)
    }

    fn of(json: &Json, what: &str) -> Result<Answers> {
        let read = serde_json::from_value(json!(json));
        let mut answers: Answers = read.map_err(|error| Fault::new(format!("{what} cannot be used: {error}")))?;
        // A value of JSON sorts its names, and these two keep their order.
        for (part, to) in [("checks", &mut answers.checks), ("schedules", &mut answers.schedules)] {
            if let Some(Json::Object(there)) = json.get(part) {
                let place = |name: &String| there.0.iter().position(|(its, _)| its == name);
                to.0.sort_by_key(|(name, _)| place(name));
            }
        }
        Ok(answers)
    }

    /// These with those that a person gives. A fault names all that is wrong, and nothing is written then.
    pub fn with(&self, given: &Json, project: &Project) -> Result<Answers> {
        let mut problems = Vec::new();
        strange(given, &self.json(), "", &mut problems);
        let mut answers = self.clone();
        if problems.is_empty() {
            answers = Answers::of(&over(self.json(), given), "the answers")?;
            problems = answers.problems(project.computer, project.root(), project.has_azimuth());
        }
        if problems.is_empty() {
            return Ok(answers);
        }
        let all: String = problems.iter().map(|problem| format!("\n- {problem}")).collect();
        fail(format!("the answers are refused; nothing changed:{all}"))
    }

    /// What is wrong with the values, one line each with the way to make it right.
    pub fn problems(&self, computer: &Computer, root: &Path, azimuth: bool) -> Vec<String> {
        static NAME: LazyLock<Regex> = LazyLock::new(|| pattern("^[A-Za-z0-9_-]+$"));
        static HOST: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(\*\.)?([a-z0-9]([a-z0-9-]*[a-z0-9])?\.)+[a-z][a-z0-9-]*$"));
        static LOGIN: LazyLock<Regex> = LazyLock::new(|| pattern("^[A-Za-z0-9-]+(:[1-9][0-9]*)?$"));
        let mut out = Vec::new();
        if self.checks.0.is_empty() && !azimuth {
            out.push("checks: name one command that must pass, such as {\"test\": \"pytest -q\"}".into());
        }
        let setup = &self.environment.setup;
        for (name, command) in &self.checks.0 {
            if NAME.is_match(name) {
                out.extend(command_problem(computer, root, command, !setup.is_empty()).map(|why| format!("checks.{name}: {why}")));
            } else {
                out.push(format!("checks.{name}: a name has letters, digits, - and _ only"));
            }
        }
        if !setup.is_empty() {
            out.extend(command_problem(computer, root, setup, false).map(|why| format!("environment.setup: {why}")));
        }
        let roles = self.environment.setup_roles.iter().filter(|role| !ROLES.contains(&role.as_str()));
        out.extend(roles.map(|role| format!("environment.setup_roles: {role} is no role. Use {}", ROLES.join(", "))));
        let hosts = &self.sandbox.allowed_domains;
        let wrong = hosts.iter().filter(|host| !HOST.is_match(host));
        out.extend(
            wrong.map(|host| {
                format!("sandbox.allowed_domains: {host} is no host name. Give a name such as pypi.org, with no address or path")
            }),
        );
        let missing = HOSTS.iter().filter(|host| !hosts.iter().any(|there| there == *host));
        out.extend(missing.map(|host| format!("sandbox.allowed_domains: {host} is missing, and no agent works without it")));
        out.extend(json!(self.sandbox).as_object().map(|sandbox| places::problems(computer, sandbox)).unwrap_or_default());
        // It could hide a line of the plan.
        let mut all = Vec::new();
        texts(&self.json(), &mut all);
        let unseen = all.iter().filter(|text| !printable(text));
        out.extend(unseen.map(|text| format!("{text:?} holds a sign that cannot be shown. Take it out")));
        let is_outside = |path: &String| path.starts_with(['/', '~']) || path.split('/').any(|part| part == "..");
        let outside = self.protect.paths.iter().filter(|path| is_outside(path));
        out.extend(outside.map(|path| format!("protect.paths: {path} must be a path from the top of the repository")));
        // What no run takes, the setup takes neither: the same reader says it here.
        let inside = self.protect.paths.iter().filter(|path| !is_outside(path));
        out.extend(inside.filter_map(|path| {
            let mut alone = base::Table::new();
            alone.insert("protect".into(), json!({"paths": [path]}));
            base::tables::protect_paths(&alone).err().map(|fault| format!("protect.paths: {fault}"))
        }));
        for (key, people) in [("people", &self.trust.people), ("control", &self.trust.control)] {
            let wrong = people.iter().filter(|login| !LOGIN.is_match(login));
            out.extend(wrong.map(|login| format!("trust.{key}: {login} is no GitHub login. Write it as `login` or `login:id`")));
        }
        if !["agents", "all"].contains(&self.review.scope.as_str()) {
            out.push(format!("review.scope: {} is not one of agents, all", self.review.scope));
        }
        // systemd takes the name in its own large and small letters only.
        if !TimeZone::get(&self.timezone).is_ok_and(|zone| zone.iana_name() == Some(&self.timezone)) {
            out.push(format!("timezone: {:?} is no time zone. Give a name such as Europe/Paris", self.timezone));
        }
        let times = self.schedules.0.iter().filter(|(_, time)| !time.is_empty());
        out.extend(times.filter_map(|(name, time)| {
            let fault = computer.timer.check(time).err()?;
            Some(format!("schedules.{name}: {fault}. An example: *-*-* 01:00:00"))
        }));
        if !computer.full(&self.account).is_dir() {
            let (agent, usual) = (claude_code::NAME, claude_code::default_account(computer));
            let usual = usual.display();
            out.push(format!("account: {} is not a folder. Give the {agent} configuration folder, {usual} by default", self.account));
        }
        out
    }
}

/// A value of the program as JSON that keeps the order of its names.
fn same(value: &impl Serialize) -> Json {
    serde_json::to_string(value).and_then(|text| serde_json::from_str(&text)).expect("a value of the program is JSON")
}

/// Unknown keys and wrong types, one line each. The proposal has every key, with a value of its type.
fn strange(given: &Json, proposed: &Json, at: &str, out: &mut Vec<String>) {
    let (Json::Object(given), Json::Object(proposed)) = (given, proposed) else {
        out.push(format!("{}: must be an object", if at.is_empty() { "the answers" } else { at.trim_end_matches('.') }));
        return;
    };
    let a_command = Json::Text(String::new());
    let says = |one: &Json| matches!(one, Json::Text(text) if !text.trim().is_empty());
    for (key, value) in &given.0 {
        // A check has any name.
        let Some(usual) = (if at == "checks." { Some(&a_command) } else { proposed.get(key) }) else {
            let known: Vec<&str> = proposed.0.iter().map(|(name, _)| name.as_str()).collect();
            out.push(format!("{at}{key}: unknown. Use {}", known.join(", ")));
            continue;
        };
        let (good, what) = match usual {
            Json::Object(_) => {
                strange(value, usual, &format!("{at}{key}."), out);
                continue;
            }
            Json::Switch(_) => (matches!(value, Json::Switch(_)), "true or false"),
            Json::List(_) => (matches!(value, Json::List(all) if all.iter().all(says)), "a list of texts"),
            _ => (matches!(value, Json::Text(_)), "a text"),
        };
        if !good {
            out.push(format!("{at}{key}: must be {what}"));
        }
    }
}

/// The answers over the proposal. `checks` is replaced as a whole, and the other parts key by key.
fn over(mut proposed: Json, given: &Json) -> Json {
    if let (Json::Object(all), Json::Object(given)) = (&mut proposed, given) {
        for (key, value) in &given.0 {
            match (all.0.iter_mut().find(|(its, _)| its == key), value) {
                (Some((_, Json::Object(there))), Json::Object(new)) if key != "checks" => {
                    new.0.iter().for_each(|(name, value)| there.put(name, value.clone()));
                }
                _ => all.put(key, value.clone()),
            }
        }
    }
    proposed
}

/// Each text in a value, the names too, once.
fn texts(value: &Json, out: &mut Vec<String>) {
    match value {
        Json::Text(text) if !out.contains(text) => out.push(text.clone()),
        Json::List(all) => all.iter().for_each(|value| texts(value, out)),
        Json::Object(all) => {
            for (name, value) in &all.0 {
                texts(&Json::Text(name.clone()), out);
                texts(value, out);
            }
        }
        _ => {}
    }
}

fn command_problem(computer: &Computer, root: &Path, command: &str, has_setup: bool) -> Option<String> {
    if command.trim().is_empty() || command.contains(|sign: char| sign.is_ascii_control()) {
        return Some("must be one line of text".into());
    }
    let word = facts::first_word(command)?;
    if !word.contains('/') {
        let gone = facts::found(&word).is_none();
        return gone.then(|| format!("`{word}` is not on this computer. Install it, or use the command that this repository has"));
    }
    // A file that the setup makes, such as .venv/bin/pytest, is not here yet.
    let there = if word.starts_with('~') { computer.full(&word) } else { root.join(&word) }.exists();
    (!there && !has_setup).then(|| format!("there is no {word} in the repository, and no setup command makes it"))
}

/// Every value: as the repository or the person has it already, or with a good default. `about` is what GitHub says of the
/// repository.
pub fn propose(project: &Project, about: &Value) -> Result<Proposal> {
    let fresh = first(project, about)?;
    if let Some((config, text)) = project.installed() {
        return installed(&fresh.answers, config, text).map(Proposal::known);
    }
    let Some(mut before) = project.answered.clone() else { return Ok(fresh) };
    if let Json::Object(all) = &mut before
        && all.get("second_person").is_none()
    {
        all.put("second_person", Json::Switch(fresh.answers.second_person));
    }
    Answers::of(&before, "the answers that this computer keeps").map(Proposal::known)
}

/// The proposal for a repository without pulsar.
fn first(project: &Project, about: &Value) -> Result<Proposal> {
    let (computer, facts) = (project.computer, project.facts());
    let (account, whose) = match claude_code::chosen_account(computer, &project.repo)? {
        Some(chosen) => (chosen, "set with `pulsar account`"),
        None => {
            let (here, ready) = (claude_code::session_account(computer), claude_code::accounts(computer));
            match ready.first() {
                Some(first) if !ready.contains(&here) => (first.clone(), "an account with a login; this session's has none"),
                _ => (here, "this session's account"),
            }
        }
    };
    let people = if about["owner"]["type"] == "Organization" {
        // An organization is no person, so its people are named.
        let me = github::ask(project.root(), "user").ok().and_then(|me| me["login"].as_str().map(str::to_string));
        me.into_iter().collect()
    } else {
        Vec::new()
    };
    let mut hosts: Vec<String> = HOSTS.map(String::from).into();
    for host in &facts.hosts {
        if !hosts.contains(host) {
            hosts.push(host.clone());
        }
    }
    let reads = facts.folders_to_read(computer);
    let answers = Answers {
        environment: Environment { setup: facts.setup, setup_roles: usual_roles() },
        sandbox: Sandbox { allowed_domains: hosts, deny_read: vec!["~".into()], allow_read: reads, allow_write: Vec::new() },
        protect: Protect { paths: facts.protect },
        review: Review { scope: "agents".into() },
        trust: Trust { people, control: Vec::new() },
        ci: Ci { runs_checks: false },
        second_person: project.people_who_push() > 1,
        timezone: facts::time_zone(),
        schedules: project.schedules()?,
        account: account.display().to_string(),
        checks: facts.checks.commands,
    };
    let no_checks = facts.checks.source.is_none();
    let manifests = if facts.manifests.is_empty() { "nothing to build".into() } else { facts.manifests };
    let checks = facts.checks.source.unwrap_or_else(|| "nothing found".into());
    let sources = Sources::from([("checks", checks), ("environment", manifests), ("account", whose.to_string())]);
    Ok(Proposal { answers, sources, no_checks })
}

/// The repository has its values, and this computer its account and its times: they stay as they are.
fn installed(usual: &Answers, config: &tables::Table, text: &str) -> Result<Answers> {
    let usual = usual.json();
    let mut all = Ordered(Vec::new());
    let Json::Object(parts) = &usual else { return fail("the proposal has no parts") };
    for (part, usual) in &parts.0 {
        let there = tables::table(config, part);
        let value = match usual {
            _ if part == "checks" => {
                let names = tables::written_order(text, part).into_iter();
                Json::Object(Ordered(names.filter_map(|name| there.get(&name).map(|value| (name.clone(), same(value)))).collect()))
            }
            Json::Object(keys) if SECTIONS.contains(&part.as_str()) => {
                let value = |(key, usual): &(String, Json)| (key.clone(), there.get(key).map_or_else(|| unset(key, usual), same));
                Json::Object(Ordered(keys.0.iter().map(value).collect()))
            }
            _ => usual.clone(),
        };
        all.put(part, value);
    }
    let zone = tables::text(tables::table(config, "schedule"), "timezone");
    if !zone.is_empty() {
        all.put("timezone", Json::Text(zone.into()));
    }
    Answers::of(&Json::Object(all), "the settings on the default branch")
}

fn usual_roles() -> Vec<String> {
    vec!["code".into(), "review".into()]
}

/// What a missing line of `config.toml` means.
fn unset(key: &str, usual: &Json) -> Json {
    match (key, usual) {
        ("setup_roles", _) => same(&usual_roles()),
        ("scope", _) => Json::Text("agents".into()),
        (_, Json::List(_)) => Json::List(Vec::new()),
        (_, Json::Switch(_)) => Json::Switch(false),
        _ => Json::Text(String::new()),
    }
}
