//! What must be true before a session starts: each fault that would end every session of a run, found before one is paid for.
use base::programs::find;
use base::repository::Clone;
use base::runs::{self, Outcome};
use base::text::plain_line;
use base::version::Version;
use base::{Computer, Fault, Result, Routine, Table, claude_code, fail, files, routines, tables};
use desk::watch;
use github::api::Api;
use github::app::{App, Bot, Role};
use github::rights::no_workflow_writes;
use session::Environment;
use session::agent::{self, CodingAgent, Fit};

use crate::disk::{Limits, has_room};
use crate::spend::Budget;

/// All that is against a start of this constellation, or of this agent alone. Nothing starts unless it is empty.
pub fn problems(computer: &Computer, routine: &Routine) -> Vec<String> {
    let mut found = Vec::new();
    let mut look = |done: Result<()>| {
        if let Err(fault) = done
            && !found.contains(&fault.to_string())
        {
            found.push(fault.to_string());
        }
    };
    let (repo, url) = (routine.repo(), routine.text("url"));
    match Clone::open(computer, repo, url) {
        Err(fault) => look(Err(fault)),
        Ok(clone) => {
            look(clone.config().and_then(|config| settings(computer, &config.unwrap_or_default())));
            look(no_workflow_writes(&clone, url));
        }
    }
    match steps(computer, routine) {
        Err(fault) => look(Err(fault)),
        Ok(steps) => steps.iter().for_each(|step| look(agent(computer, step))),
    }
    if find("gh", &std::env::var_os("PATH").unwrap_or_default()).is_none() {
        look(fail("`gh` is not on the PATH of this run"));
    }
    look(app(computer, repo, url).map(drop));
    // These two ask the most of GitHub, and the first can pause the repository.
    if found.is_empty() {
        let broken = watch::look(computer, repo, url).and_then(|look| look.refuses().map_or(Ok(()), fail));
        found.extend(broken.and_then(|()| page_is_closed(computer, repo, url)).err().map(|fault| fault.to_string()));
    }
    found
}

/// Record why something did not start, where `pulsar logs` shows it: no stop is silent.
pub fn refuse(computer: &Computer, routine: &Routine, problems: &[String]) -> Result<()> {
    refuse_as(computer, routine, problems, Outcome::PreflightFailed)
}

/// The same for a start that something else than a fault held back.
pub(crate) fn refuse_as(computer: &Computer, routine: &Routine, problems: &[String], outcome: Outcome) -> Result<()> {
    problems.iter().for_each(|problem| computer.warn(format!("not started: {problem}")));
    runs::write_stop(computer, routine.id(), problems, outcome).map(drop)
}

/// The agents that would run, with the settings of now.
fn steps(computer: &Computer, routine: &Routine) -> Result<Vec<Routine>> {
    let Some(name) = routine.constellation() else { return Ok(vec![routine.clone()]) };
    let members = routines::members(computer, routine)?;
    Ok(members.iter().map(|step| routines::in_constellation(computer, step, name)).collect())
}

/// A limit that cannot be read would not hold, so it is a fault. What was spent is asked before each session.
fn settings(computer: &Computer, config: &Table) -> Result<()> {
    is_new_enough(config)?;
    Budget::of(config)?;
    has_room(computer, Limits::of(config)?)
}

/// A fault when the project's files come from a later pulsar: this one can read a setting that they do not use any more.
pub(crate) fn is_new_enough(config: &Table) -> Result<()> {
    let Some(theirs) = config.get("version") else { return Ok(()) };
    let needed = theirs.as_str().and_then(Version::of);
    let needed = needed.ok_or_else(|| Fault::new("`version` in the settings of the repository is no version"))?;
    if needed <= Version::mine() {
        return Ok(());
    }
    fail(format!("this project needs pulsar {needed}, and this computer has {}: run `pulsar update` in a terminal on it", Version::mine()))
}

/// The coding agent of a step, once it may run it: it holds each guarantee, and it knows the model and the effort.
pub(crate) fn fit(step: &Routine) -> Result<Box<dyn CodingAgent>> {
    let who = step.agent().unwrap_or(step.id());
    let agent = agent::named(step.text("harness")).map_err(|fault| fault.after(who))?;
    Fit::of(agent.as_ref()).map_err(|fault| fault.after(who))?;
    let (model, effort) = (step.text("model"), step.text("effort"));
    if !model.is_empty() && !claude_code::knows_model(model) {
        return fail(format!("{who}: {} has no model '{}'", agent.name(), plain_line(model)));
    }
    if !effort.is_empty() && !agent.efforts().contains(&effort) {
        return fail(format!("{who}: {} has no effort '{}', only {}", agent.name(), plain_line(effort), agent.efforts().join(", ")));
    }
    Ok(agent)
}

fn agent(computer: &Computer, step: &Routine) -> Result<()> {
    let agent = fit(step)?;
    let env = Environment::here().for_session(step);
    let state = agent.state(computer, &env, &agent.account(computer, step.repo())?);
    if state.ready() { Ok(()) } else { fail(format!("{}: {}", agent.name(), state.reason())) }
}

/// The agents' app and its account, once a token of it read this repository. That token was only a test.
pub(crate) fn app(computer: &Computer, repo: &str, url: &str) -> Result<(App, Bot)> {
    let works = || {
        let app = App::of(computer, repo)?;
        let token = app.token(Api::here(), url, Role::Code)?;
        let bot = app.bot(computer, repo, &token)?;
        if token.reads(&routines::full_name(url))? { Ok((app, bot)) } else { fail("its token does not read this repository") }
    };
    works().map_err(|fault| fault.after("the agents' GitHub App"))
}

/// A fault when a session could read the private repository of the control page: a request there counts as the person's.
fn page_is_closed(computer: &Computer, repo: &str, url: &str) -> Result<()> {
    let file = computer.config.join("page.json");
    let strange = || {
        let why = "cannot be read, so it is not known where the control page's requests are: set up the page again with `pulsar page`, or \
                   delete the file";
        Fault::at(&file, why)
    };
    let Some(page) = files::object(&file).map_err(|_| strange())? else { return Ok(()) };
    let theirs = tables::text(&page, "state_repo");
    let plain = |name: &str| !name.is_empty() && name.bytes().all(|sign| sign.is_ascii_alphanumeric() || b"_.-".contains(&sign));
    if !theirs.split_once('/').is_some_and(|(owner, name)| plain(owner) && plain(name)) {
        return Err(strange());
    }
    let repos = page.get("repos").map_or(Some(Vec::new()), |repos| serde_json::from_value::<Vec<String>>(repos.clone()).ok());
    if !repos.ok_or_else(strange)?.iter().any(|one| one == repo) {
        return Ok(());
    }
    let app = App::of(computer, repo)?;
    for role in Role::ALL {
        let reads = app.token(Api::here(), url, role).and_then(|token| token.reads(theirs));
        if reads.map_err(|fault| fault.after("it is not known whether an agent session reaches the control page's repository"))? {
            return fail(format!(
                "the token of {} sessions reads {theirs}, the control page's repository, so an agent could send a request as you. It must open \
                 this one repository alone: `pulsar app` checks the app",
                role.name()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;
    use serde_json::{Value, json};

    use super::*;

    fn table(of: Value) -> Table {
        of.as_object().cloned().expect("a table")
    }

    #[test]
    fn a_limit_that_would_not_hold_starts_nothing() {
        let folder = tempfile::tempdir().expect("a folder");
        let timer = Systemd { units: folder.path().join("units"), live: false };
        let here = Computer::at(folder.path(), folder.path().join("state"), folder.path().join("config"), timer, vec![]);
        let refused = |mut config: Value| {
            if config.get("limits").is_none() {
                config["limits"] = json!({"free_gb": 0}); // the disk under this test can be full
            }
            settings(&here, &table(config)).err().map(|fault| fault.to_string()).unwrap_or_default()
        };
        let budgets = [json!({}), json!({"daily_usd": 0, "run_usd": ""}), json!({"daily_usd": 5, "run_usd": 0.5})];
        for fine in budgets.map(|budget| json!({"version": "0.3.22", "budget": budget})).into_iter().chain([json!({})]) {
            assert_eq!(refused(fine.clone()), "", "{fine}");
        }
        for budget in [json!({"daily_usd": "5"}), json!({"run_usd": "5"}), json!({"run_usd": true}), json!(5)] {
            assert!(refused(json!({"budget": budget})).contains("[budget]"), "{budget}");
        }
        assert!(refused(json!({"limits": {"free_gb": "5"}})).contains("free_gb"));
        assert!(refused(json!({"limits": {"free_gb": 1_000_000_000}})).contains("the disk has"));
        assert!(refused(json!({"version": "99.0.0"})).contains("needs pulsar 99.0.0"));
        assert!(refused(json!({"version": 1})).contains("no version"));
    }

    #[test]
    fn an_agent_starts_with_a_connector_a_model_and_an_effort_that_are_known() {
        let step = |more: Value| {
            let mut step = table(json!({"id": "demo-max", "agent": "max", "model": "opus", "effort": "high"}));
            step.extend(table(more));
            fit(&Routine(step)).err().map(|fault| fault.to_string()).unwrap_or_default()
        };
        assert_eq!(step(json!({})), "");
        assert_eq!(step(json!({"model": "", "effort": "", "harness": "claude-code"})), "");
        assert!(step(json!({"model": "gpt"})).contains("max: Claude Code has no model 'gpt'"));
        assert!(step(json!({"effort": "endless"})).contains("max: Claude Code has no effort 'endless'"));
        assert!(step(json!({"harness": "other"})).starts_with("max: "));
    }
}
