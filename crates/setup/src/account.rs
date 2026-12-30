//! The account that the sessions of a repository use: its login, what they cost, and how long it waits for its usage limit.
//! [`read`] and [`change`] print nothing, so the terminal and another front end show the same facts.
use std::path::{Path, PathBuf};

use base::consent;
use base::repository::Clone;
use base::routines::{self, Routine};
use base::runs::{cents, time};
use base::{Computer, Fault, Result, Table, claude_code, fail, files, limit};
use jiff::{SignedDuration, Timestamp, Zoned};
use run::spend::{Budget, Ledger};
use serde_json::Value;
use session::agent::{self, CodingAgent};

/// What a repository's account is now.
pub struct Account {
    pub repo: String,
    /// The coding agent's name, and its word for an account.
    pub agent: &'static str,
    pub word: &'static str,
    pub folder: PathBuf,
    /// Whether it is the folder that the coding agent uses by itself.
    pub is_usual: bool,
    pub logged_in: bool,
    /// How to log in, when it is not.
    pub login_step: String,
    pub others: Vec<PathBuf>,
    /// The fault of a damaged record of costs. The rest stands without it.
    pub spending: Result<Spending>,
    /// None when nothing holds the account. The fault of a damaged note of the wait.
    pub wait: Result<Option<Wait>>,
}

/// What the sessions of the repository on this computer cost.
pub struct Spending {
    /// None when no session has run here yet.
    pub all: Option<Sums>,
    /// Each constellation by its name. Its copies spend as part of it.
    pub constellations: Vec<(String, Sums)>,
    /// The sessions that no constellation started.
    pub alone: Option<Sums>,
    /// `[budget] daily_usd` of the settings that hold here. The fault says why they cannot be read.
    pub daily_budget: Result<Option<f64>>,
}

pub struct Sums {
    /// Since midnight of this computer, as the budget counts it.
    pub today: Cost,
    pub week: Cost,
}

#[derive(Debug, PartialEq)]
pub enum Cost {
    Usd(f64),
    /// Some of these sessions told no cost. Each counts at the highest cost of an earlier one.
    Estimate {
        usd: f64,
        sessions: usize,
    },
    Unknown,
}

impl Cost {
    /// The amount as a person reads it. An unknown one is never 0.
    pub fn words(&self) -> String {
        match self {
            Cost::Usd(usd) | Cost::Estimate { usd, .. } => format!("${usd:.2}"),
            Cost::Unknown => "not known".into(),
        }
    }
}

/// What an amount means, for who pays no bill by the token.
pub fn meaning_of_amounts(agent: &str) -> String {
    format!("The amounts are what {agent} reports. On a subscription, an amount is the price of the same use by the token, and no bill.")
}

/// The repositories that have a routine on this computer.
pub fn linked(computer: &Computer) -> Vec<String> {
    let mut repos: Vec<String> = routines::all(computer).iter().map(|routine| routine.repo().to_string()).collect();
    repos.sort();
    repos.dedup();
    repos
}

pub struct Wait {
    pub until: Timestamp,
    /// The repositories here whose sessions use this account.
    pub repos: Vec<String>,
}

/// The account of `repo`, or of the repository of this folder when it is "".
pub fn read(computer: &Computer, repo: &str, harness: &str) -> Result<Account> {
    let (repo, agent) = (routines::named_or_here(computer, repo)?, agent::named(harness)?);
    let folder = agent.account(computer, &repo)?;
    let same = |other: &Path| claude_code::same(other, &folder);
    let logged_in = agent.logged_in(&folder);
    Ok(Account {
        agent: agent.name(),
        word: agent.account_word(),
        is_usual: same(&agent.default_account(computer)),
        logged_in,
        login_step: if logged_in { String::new() } else { agent.login_step(computer, &folder) },
        others: agent.accounts(computer).into_iter().filter(|other| !same(other)).collect(),
        spending: spending(computer, &repo),
        wait: wait(computer, agent.as_ref(), &repo, &folder),
        repo,
        folder,
    })
}

/// Let the sessions of `repo` use the account in `folder`. The owner alone does this.
pub fn change(computer: &Computer, folder: &Path, repo: &str, harness: &str) -> Result<()> {
    let (repo, agent) = (routines::named_or_here(computer, repo)?, agent::named(harness)?);
    if base::computer::in_session_of_an_agent() {
        return fail("the account is the owner's choice; an agent session changes none");
    }
    let given = computer.full(&folder.to_string_lossy());
    let Some(folder) = given.canonicalize().ok().filter(|folder| folder.is_dir()) else {
        return fail(format!(
            "{} is not a folder: give the {} configuration folder of the account ({} by default)",
            given.display(),
            agent.name(),
            agent.default_account(computer).display()
        ));
    };
    agent.set_account(computer, &repo, &folder)?;
    // The timers name the account too.
    routines::of(computer, &repo).iter().try_for_each(|routine| routines::save(computer, routine))
}

/// End the wait of the account that the sessions of `repo` use, such as when the person bought more. The owner alone does
/// this. False when nothing held it.
pub fn end_wait(computer: &Computer, repo: &str, harness: &str) -> Result<bool> {
    if base::computer::in_session_of_an_agent() {
        return fail("the wait for a usage limit is the owner's to end; an agent session ends none");
    }
    limit::lift(computer, &agent::named(harness)?.account(computer, repo)?)
}

fn wait(computer: &Computer, agent: &dyn CodingAgent, repo: &str, folder: &Path) -> Result<Option<Wait>> {
    let Some(until) = limit::until(computer, folder)? else { return Ok(None) };
    let mut repos = linked(computer);
    repos.push(repo.to_string());
    repos.sort();
    repos.dedup();
    repos.retain(|one| agent.account(computer, one).is_ok_and(|account| claude_code::same(&account, folder)));
    Ok(Some(Wait { until, repos }))
}

fn spending(computer: &Computer, repo: &str) -> Result<Spending> {
    let ledger = Ledger::of(computer, repo);
    let now = Zoned::now();
    let midnight = now.start_of_day().map_err(|error| Fault::new(format!("this computer's clock: {error}")))?;
    let week = &now - SignedDuration::from_hours(24 * 7);
    let damaged = |fault: Fault| Fault::new(format!("what was spent cannot be read. {fault}. Delete the file to start at 0"));
    // The ledger tells a sum alone. Whether a session is there, and one without a cost, is read from its lines.
    let lines = files::object(&computer.state.join("spent").join(format!("{repo}.json"))).map_err(damaged)?;
    let here = routines::of(computer, repo);
    let daily_budget = daily_budget(computer, repo, &here);
    let Some(lines) = lines else { return Ok(Spending { all: None, constellations: Vec::new(), alone: None, daily_budget }) };
    let cost = |since: &Zoned, by: Option<&str>| -> Result<Cost> {
        let usd = cents(ledger.spent(since, by).map_err(damaged)?.usd);
        Ok(match (usd > 0.0, untold(&lines, since, by)) {
            (_, 0) => Cost::Usd(usd),
            (true, sessions) => Cost::Estimate { usd, sessions },
            // With no earlier one to judge by, such a session is not free either.
            (false, _) => Cost::Unknown,
        })
    };
    let sums = |by: Option<&str>| -> Result<Sums> { Ok(Sums { today: cost(&midnight, by)?, week: cost(&week, by)? }) };
    let constellations = here
        .iter()
        .filter(|routine| routine.copy().is_none())
        .filter_map(|routine| Some((routine.constellation()?, routine.id())))
        .map(|(name, id)| Ok((name.to_string(), sums(Some(id))?)))
        .collect::<Result<_>>()?;
    Ok(Spending { all: Some(sums(None)?), constellations, alone: Some(sums(Some(""))?), daily_budget })
}

/// How many sessions since then have told no cost.
fn untold(lines: &Table, since: &Zoned, by: Option<&str>) -> usize {
    let since = time(since);
    let counts = |line: &&Value| {
        line["at"].as_str().is_some_and(|at| at >= since.as_str()) && by.is_none_or(|by| line["by"] == by) && line["usd"] == Value::Null
    };
    lines.values().filter(counts).count()
}

fn daily_budget(computer: &Computer, repo: &str, here: &[Routine]) -> Result<Option<f64>> {
    // A repository that no run and no sync has read here has no settings, and so no budget.
    if here.is_empty() || !computer.state.join("repos").join(repo).join("base").is_dir() {
        return Ok(None);
    }
    let config = consent::accepted_config(computer, &Clone::as_fetched(computer, repo)?)?;
    Budget::of(&config)?; // what it refuses holds nothing
    Ok(config.get("budget").and_then(|budget| budget["daily_usd"].as_f64()).filter(|usd| *usd != 0.0))
}
