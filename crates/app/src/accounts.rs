//! The screen Accounts: for each linked repository its account, what was spent, and until when a usage limit holds. All
//! of it comes from [`setup::account`], which `pulsar account` shows too. The app takes no path: an account is one of those
//! that the screen offered.
use std::path::Path;

use base::{Computer, Result, fail, limit};
use serde::Deserialize;
use serde_json::{Value, json};
use setup::account::{self, Account, Cost, Spending, Sums};

/// All that the screen can ask for. A request with another word, or with one key more, is refused.
#[derive(Deserialize)]
#[serde(tag = "act", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Act {
    /// Let the sessions of `repo` use another account.
    Account { repo: String, folder: String },
    /// End the wait of the account of `repo` for its usage limit.
    Wait { repo: String },
}

/// Do the act: whether it went well, and what to tell the person.
pub(crate) fn done(computer: &Computer, act: Act) -> Value {
    match act_on(computer, act) {
        Ok(said) => json!({"ok": true, "lines": [said]}),
        Err(fault) => json!({"ok": false, "lines": [fault.to_string()]}),
    }
}

pub(crate) fn act_on(computer: &Computer, act: Act) -> Result<String> {
    let (Act::Account { repo, .. } | Act::Wait { repo }) = &act;
    if !account::linked(computer).contains(repo) {
        return fail("this repository is not linked on this computer");
    }
    match act {
        Act::Account { repo, folder } => {
            let offered = account::read(computer, &repo, "")?.others;
            let Some(chosen) = offered.iter().find(|other| shown(other) == folder) else {
                return fail("that account is not one that this screen offers: open the screen again");
            };
            account::change(computer, chosen, &repo, "")?;
            Ok(format!("{repo}: the next session uses the account in {folder}. A session that runs keeps its own."))
        }
        Act::Wait { repo } => Ok(if account::end_wait(computer, &repo, "")? {
            format!("{repo}: its account waits for its usage limit no more.")
        } else {
            format!("{repo}: its account waited for nothing.")
        }),
    }
}

fn shown(folder: &Path) -> String {
    folder.display().to_string()
}

/// What the screen shows. Only what is written here leaves this computer's files.
pub(crate) fn view(computer: &Computer) -> Value {
    let repos: Vec<Value> = account::linked(computer)
        .into_iter()
        .map(|repo| match account::read(computer, &repo, "") {
            Ok(now) => of(&now),
            Err(fault) => json!({"repo": repo, "fault": fault.to_string()}),
        })
        .collect();
    json!({"repos": repos})
}

fn of(now: &Account) -> Value {
    let wait = match &now.wait {
        Ok(wait) => json!(wait.as_ref().map(|wait| json!({"until": limit::words(wait.until), "repos": wait.repos}))),
        Err(fault) => json!({"fault": fault.to_string()}),
    };
    let spending = match &now.spending {
        Ok(spending) => spent(spending),
        Err(fault) => json!({"fault": fault.to_string()}),
    };
    json!({
        "repo": now.repo,
        "word": now.word,
        "folder": shown(&now.folder),
        "usual": now.is_usual,
        "logged_in": now.logged_in,
        "login_step": now.login_step,
        "others": now.others.iter().map(|folder| shown(folder)).collect::<Vec<_>>(),
        "meaning": account::meaning_of_amounts(now.agent),
        "spending": spending,
        "wait": wait,
    })
}

fn spent(spending: &Spending) -> Value {
    let cost = |cost: &Cost| match cost {
        Cost::Estimate { sessions, .. } => format!("{} (an estimate: {sessions} told no cost)", cost.words()),
        _ => cost.words(),
    };
    let row = |name: &str, sums: &Sums| json!({"name": name, "today": cost(&sums.today), "week": cost(&sums.week)});
    let mut rows = Vec::new();
    if let Some(all) = &spending.all {
        rows.push(row("All of it", all));
        rows.extend(spending.constellations.iter().map(|(name, sums)| row(name, sums)));
        rows.extend(spending.alone.iter().map(|sums| row("With no constellation", sums)));
    }
    let budget = match &spending.daily_budget {
        Ok(budget) => json!(budget.map(|usd| format!("The budget of a day is ${usd:.2}."))),
        Err(fault) => json!(format!("The budget of a day cannot be read: {fault}")),
    };
    let usd = |cost: &Cost| match cost {
        Cost::Usd(usd) | Cost::Estimate { usd, .. } => Some(*usd),
        Cost::Unknown => None,
    };
    let today = spending.all.as_ref().and_then(|all| usd(&all.today));
    let most = spending.daily_budget.as_ref().ok().copied().flatten();
    json!({"rows": rows, "budget": budget, "today_usd": today, "budget_usd": most})
}
