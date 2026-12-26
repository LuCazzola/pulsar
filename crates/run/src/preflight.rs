//! What must be true before a session starts: each fault that would end every session of a run, found before one is paid for.
use base::programs::find;
use base::repository::Clone;
use base::runs::{self, Outcome};
use base::text::plain_line;
use base::version::Version;
use base::{Computer, Fault, Result, Routine, Table, claude_code, fail, routines};
use desk::watch;
use github::api::Api;
use github::app::{App, Bot, Role};
use github::rights::no_workflow_writes;
use page::setup::{Setup, readers};
use session::Environment;
use session::agent::{self, CodingAgent, Fit};

use crate::disk::{Limits, has_room};
use crate::spend::Budget;

/// All that is against a start of this constellation, or of this agent alone. Nothing starts unless it is empty.
pub fn problems(computer: &Computer, routine: &Routine) -> Vec<String> {
    let mut found = Vec::new();
    let mut budget = Budget::default(); // one that cannot be read is a fault of the settings below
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
            look(clone.config().and_then(|config| {
                let config = config.unwrap_or_default();
                budget = Budget::of(&config).unwrap_or_default();
                settings(computer, &config)
            }));
            look(no_workflow_writes(&clone, url));
        }
    }
    match steps(computer, routine) {
        Err(fault) => look(Err(fault)),
        Ok(steps) => steps.iter().for_each(|step| look(agent(computer, step, &budget))),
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

/// Whether a constellation may start. When something is against it, that is recorded.
pub(crate) fn may_start(computer: &Computer, routine: &Routine) -> Result<bool> {
    let problems = problems(computer, routine);
    if problems.is_empty() {
        return Ok(true);
    }
    refuse(computer, routine, &problems)?;
    Ok(false)
}

/// Record why something did not start, where `pulsar logs` shows it: no stop is silent.
pub fn refuse(computer: &Computer, routine: &Routine, problems: &[String]) -> Result<()> {
    refuse_as(computer, routine, problems, Outcome::PreflightFailed)
}

/// The same for a start that something else than a fault held back.
pub(crate) fn refuse_as(computer: &Computer, routine: &Routine, problems: &[String], outcome: Outcome) -> Result<()> {
    problems.iter().for_each(|problem| computer.warn(format!("not started: {problem}")));
    stopped(computer, routine, problems, outcome)
}

/// Write why something stopped, and bring that to the control page.
pub(crate) fn stopped(computer: &Computer, routine: &Routine, why: &[String], outcome: Outcome) -> Result<()> {
    runs::write_stop(computer, routine.id(), why, outcome)?;
    show_on_the_page(computer, routine.repo());
    Ok(())
}

/// Bring what came of a run to the control page. A page that cannot be written stops no run.
pub fn show_on_the_page(computer: &Computer, repo: &str) {
    if let page::publish::Outcome::Failed(fault) = page::publish::publish(computer, repo) {
        computer.warn(format!("the control page does not show this yet: {}", fault.first_line()));
    }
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
pub fn is_new_enough(config: &Table) -> Result<()> {
    let Some(theirs) = config.get("version") else { return Ok(()) };
    let needed = theirs.as_str().and_then(Version::of);
    let needed = needed.ok_or_else(|| Fault::new("`version` in the settings of the repository is no version"))?;
    if needed <= Version::mine() {
        return Ok(());
    }
    fail(format!("this project needs pulsar {needed}, and this computer has {}: run `pulsar update` in a terminal on it", Version::mine()))
}

/// The coding agent of a step, once it may run it: it holds each guarantee, it tells what `budget` needs, and it knows the
/// model and the effort.
pub fn fit(step: &Routine, budget: &Budget) -> Result<Box<dyn CodingAgent>> {
    let who = step.agent().unwrap_or(step.id());
    let agent = agent::named(step.text("harness")).map_err(|fault| fault.after(who))?;
    Fit::of(agent.as_ref()).and_then(|fit| fit.within(budget.is_set())).map_err(|fault| fault.after(who))?;
    let (model, effort) = (step.text("model"), step.text("effort"));
    if !model.is_empty() && !claude_code::knows_model(model) {
        return fail(format!("{who}: {} has no model '{}'", agent.name(), plain_line(model)));
    }
    if !effort.is_empty() && !agent.efforts().contains(&effort) {
        return fail(format!("{who}: {} has no effort '{}', only {}", agent.name(), plain_line(effort), agent.efforts().join(", ")));
    }
    Ok(agent)
}

fn agent(computer: &Computer, step: &Routine, budget: &Budget) -> Result<()> {
    let agent = fit(step, budget)?;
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
pub fn page_is_closed(computer: &Computer, repo: &str, url: &str) -> Result<()> {
    let Some(page) = Setup::read(computer)?.filter(|page| page.shows(repo)) else { return Ok(()) };
    let theirs = page.state_repo();
    let readers = readers(computer, repo, url, theirs)?;
    if readers.is_empty() {
        return Ok(());
    }
    fail(format!(
        "the token of {} sessions reads {theirs}, the control page's repository, so an agent could send a request as you. It must open this \
         one repository alone: `pulsar app` checks the app",
        readers.join(", ")
    ))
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

    /// What a coding agent that tells no cost is refused under.
    #[test]
    fn a_budget_is_set_by_a_limit_and_by_nothing_else() {
        let is_set = |budget: Value| Budget::of(&table(json!({"budget": budget}))).expect("a budget").is_set();
        for none in [json!({}), json!({"daily_usd": 0, "run_usd": ""})] {
            assert!(!is_set(none.clone()), "{none}");
        }
        for limit in [json!({"daily_usd": 5}), json!({"run_usd": 0.5})] {
            assert!(is_set(limit.clone()), "{limit}");
        }
    }

    #[test]
    fn an_agent_starts_with_a_connector_a_model_and_an_effort_that_are_known() {
        let step = |more: Value| {
            let mut step = table(json!({"id": "demo-max", "agent": "max", "model": "opus", "effort": "high"}));
            step.extend(table(more));
            fit(&Routine(step), &Budget::default()).err().map(|fault| fault.to_string()).unwrap_or_default()
        };
        assert_eq!(step(json!({})), "");
        assert_eq!(step(json!({"model": "", "effort": "", "harness": "claude-code"})), "");
        assert!(step(json!({"model": "gpt"})).contains("max: Claude Code has no model 'gpt'"));
        assert!(step(json!({"effort": "endless"})).contains("max: Claude Code has no effort 'endless'"));
        assert!(step(json!({"harness": "other"})).starts_with("max: "));
    }
}
