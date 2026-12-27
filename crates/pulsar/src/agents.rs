//! `pulsar account` and `pulsar available`: the coding agents of this computer, their logins, and the timer.
use std::path::Path;

use base::set::CodingAgents;
use base::text::plain_line;
use base::{Computer, Result, fail, limit, routines};
use serde_json::Value;
use session::agent::{self, Fit};
use session::{Environment, offers};
use setup::account::{self, Cost, Spending};

/// Show the account that a repository's sessions use, or let them use the one in `folder`. Whether it has a login.
pub fn account(computer: &Computer, folder: Option<&Path>, repo: &str, harness: &str) -> Result<bool> {
    if let Some(folder) = folder {
        account::change(computer, folder, repo, harness)?;
    }
    let now = account::read(computer, repo, harness)?;
    let repo = &now.repo;
    let default = if now.is_usual { format!(" ({}'s default)", now.agent) } else { String::new() };
    computer.tell(format!("{repo}: pulsar's sessions use the {} in {}{default}", now.word, now.folder.display()));
    computer.tell(if now.logged_in { "pass  logged in".into() } else { format!("FAIL  not logged in. {}", now.login_step) });
    if !now.others.is_empty() {
        let others: Vec<String> = now.others.iter().map(|folder| folder.display().to_string()).collect();
        computer
            .tell(format!("other accounts on this machine: {}. `pulsar account <folder>` moves the sessions to one", others.join(", ")));
    }
    match &now.spending {
        Ok(spending) => costs(computer, repo, now.agent, spending),
        Err(fault) => computer.warn(fault.to_string()),
    }
    match &now.wait {
        Ok(Some(wait)) => computer.tell(format!(
            "the account waits until {}: a session reached the usage limit. Waiting for it here: {}",
            limit::words(wait.until),
            wait.repos.join(", ")
        )),
        Ok(None) => {}
        Err(fault) => computer.warn(fault.to_string()),
    }
    Ok(now.logged_in)
}

fn costs(computer: &Computer, repo: &str, agent: &str, spending: &Spending) {
    let budget = match &spending.daily_budget {
        Ok(budget) => *budget,
        Err(fault) => {
            computer.warn(format!("the budget of a day cannot be read: {fault}"));
            None
        }
    };
    let Some(all) = &spending.all else {
        let budget = budget.map_or_else(String::new, |usd| format!(" The budget of a day is ${usd:.2}"));
        computer.tell(format!("spent on {repo}: no session has run here yet.{budget}"));
        return;
    };
    let words = |cost: &Cost| match cost {
        Cost::Usd(usd) | Cost::Estimate { usd, .. } => format!("${usd:.2}"),
        Cost::Unknown => "not known".into(),
    };
    let budget = budget.map_or_else(String::new, |usd| format!(" of the budget of ${usd:.2} a day"));
    computer.tell(format!("spent on {repo}: {} today{budget}, {} in the last 7 days", words(&all.today), words(&all.week)));
    let alone = spending.alone.iter().map(|sums| ("with no constellation (an agent alone, or an interview)".to_string(), sums));
    for (name, sums) in spending.constellations.iter().map(|(name, sums)| (plain_line(name), sums)).chain(alone) {
        computer.tell(format!("  {name}: {} today, {} in the last 7 days", words(&sums.today), words(&sums.week)));
    }
    // The repository's 7 days hold each session of every line above.
    if let Cost::Estimate { sessions, .. } = all.week {
        let (noun, each) = if sessions == 1 { ("session", "It") } else { ("sessions", "Each") };
        computer.tell(format!("{sessions} {noun} of the last 7 days told no cost. {each} counts at the highest cost of an earlier one."));
    }
    computer.tell(format!(
        "The amounts are what {agent} reports. On a subscription, an amount is the price of the same use by the token, and no bill."
    ));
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

/// What is installed and configured on this computer, and the one step that repairs what is not.
pub fn available(computer: &Computer, repo: &str, as_json: bool, details: bool) -> Result<()> {
    let repo = match routines::address_in(Path::new(".")) {
        Some(url) if repo.is_empty() => routines::short_name(computer, &url)?,
        _ => repo.to_string(),
    };
    let found = offers::found(computer, &repo)?;
    if as_json {
        let out = if details { found } else { offers::for_the_page(computer, &found) };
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
