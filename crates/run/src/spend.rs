//! What the sessions of a repository cost, for `[budget]`: one line for each start, also of an interview and of an agent that is
//! gone since.
//!
//! A session that was cut tells no cost. It counts at the highest cost that its agent has had here in [`KEPT_DAYS`], else at the
//! highest of the repository. With neither, no session starts until midnight, once that session ended or its time is over.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use base::runs::{cents, time};
use base::{Computer, Fault, Result, Table, fail, files, text};
use jiff::{SignedDuration, Zoned};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const KEPT_DAYS: i64 = 14;

#[derive(Serialize, Deserialize)]
struct Line {
    agent: String,
    /// The id of the constellation that started it, "" for none.
    by: String,
    at: String,
    /// None until it tells its cost.
    usd: Option<f64>,
    ended: bool,
    /// When its time is over. Later it was killed.
    #[serde(default)]
    until: String,
}

impl Line {
    /// Whether it can be counted: a time that is none could hide a session, and a cost below 0 could pay for another.
    fn is_sound(&self) -> bool {
        self.at.parse::<jiff::civil::DateTime>().is_ok() && self.usd.is_none_or(|usd| usd >= 0.0)
    }
}

type Lines = BTreeMap<String, Line>;

/// The costs of one repository on this computer.
pub struct Ledger<'a> {
    computer: &'a Computer,
    path: PathBuf,
}

/// A session in the ledger that did not end yet.
#[must_use = "a session that never ends in the ledger counts at the highest cost"]
pub struct Started(String);

/// What the sessions of some time cost.
#[derive(Debug, PartialEq)]
pub struct Spent {
    pub usd: f64,
    /// The cost of one of them cannot be told at all.
    pub unknown: bool,
}

impl Ledger<'_> {
    pub fn of<'a>(computer: &'a Computer, repo: &str) -> Ledger<'a> {
        Ledger { computer, path: computer.state.join("spent").join(format!("{repo}.json")) }
    }

    fn read(&self) -> Result<Lines> {
        let Some(text) = files::text(&self.path)? else { return Ok(Lines::new()) };
        let lines: Lines = serde_json::from_str(&text).map_err(|error| Fault::at(&self.path, format!("is damaged: {error}")))?;
        match lines.iter().find(|(_, line)| !line.is_sound()) {
            Some((key, _)) => Err(Fault::at(&self.path, format!("is damaged: the time or the cost of the session {key} is wrong"))),
            None => Ok(lines),
        }
    }

    /// Change the lines while no other process does. A damaged ledger stays as it is and is named: [`Budget::allows`] stops a
    /// repository with a budget for it, and without one no run ends for it.
    fn change(&self, change: impl FnOnce(&mut Lines)) -> Result<()> {
        let _alone = files::lock_at(&self.path.with_extension("lock"), true)?;
        let mut lines = match self.read() {
            Ok(lines) => lines,
            Err(fault) => {
                self.computer.warn(format!("pulsar: no cost is noted. {fault}. Delete the file to start at 0"));
                return Ok(());
            }
        };
        change(&mut lines);
        let since = time(&(&Zoned::now() - SignedDuration::from_hours(24 * KEPT_DAYS)));
        lines.retain(|_, line| line.at > since);
        files::write_whole(&self.path, &text::json(&lines))
    }

    /// A session starts, for `limit` at most. Write this before it runs, so that one that is killed is not free. `by` is the id
    /// of the constellation that started it, "" for none.
    pub fn begin(&self, agent: &str, by: &str, limit: Duration) -> Result<Started> {
        let now = Zoned::now();
        let until = now.checked_add(limit).map_err(|error| Fault::new(format!("the time of a session is too long: {error}")))?;
        let mut key = format!("{:x}-{:x}", now.timestamp().as_nanosecond(), std::process::id());
        let line = Line { agent: agent.into(), by: by.into(), at: time(&now), usd: None, ended: false, until: time(&until) };
        self.change(|lines| {
            while lines.contains_key(&key) {
                key.push('x'); // two threads of this process, in one nanosecond
            }
            lines.insert(key.clone(), line);
        })?;
        Ok(Started(key))
    }

    /// It ended. `usd` is None when it told no cost.
    pub fn end(&self, session: Started, usd: Option<f64>) -> Result<()> {
        self.change(|lines| {
            if let Some(line) = lines.get_mut(&session.0) {
                (line.usd, line.ended) = (usd, true);
            }
        })
    }

    /// What the sessions since then cost, those of the constellation `by` or of all.
    pub fn spent(&self, since: &Zoned, by: Option<&str>) -> Result<Spent> {
        let (lines, since, now) = (self.read()?, time(since), time(&Zoned::now()));
        // The highest cost that was told, of these sessions.
        let highest = |of: &dyn Fn(&Line) -> bool| {
            lines.values().filter(|line| of(line)).filter_map(|line| line.usd).filter(|usd| *usd > 0.0).reduce(f64::max)
        };
        let mut spent = Spent { usd: 0.0, unknown: false };
        for line in lines.values().filter(|line| line.at >= since && by.is_none_or(|by| line.by == by)) {
            let usd = line.usd.or_else(|| highest(&|one| one.agent == line.agent)).or_else(|| highest(&|_| true));
            let over = line.ended || !line.until.is_empty() && line.until < now;
            spent.unknown |= usd.is_none() && over;
            spent.usd += usd.unwrap_or(0.0);
        }
        spent.usd = cents(spent.usd);
        Ok(spent)
    }
}

/// `[budget]`: the most that the sessions of a day and of one run may cost. Costs are what the coding agent reports; on a
/// subscription they are the price of the same use by the token.
#[derive(Debug, Default, PartialEq)]
pub struct Budget {
    daily: Option<f64>,
    run: Option<f64>,
}

impl Budget {
    /// Out of `config.toml`. Empty or 0 is no limit. What is no number is a fault: it would hold nothing.
    pub fn of(config: &Table) -> Result<Budget> {
        let budget = match config.get("budget") {
            None => return Ok(Budget { daily: None, run: None }),
            Some(Value::Object(budget)) => budget,
            Some(_) => return fail("`[budget]` in config.toml must be a table"),
        };
        let limit = |key: &str| match budget.get(key) {
            None => Ok(None),
            Some(Value::String(none)) if none.is_empty() => Ok(None),
            Some(Value::Number(usd)) => Ok(usd.as_f64().filter(|usd| *usd != 0.0)),
            Some(_) => fail(format!("`[budget] {key}` in config.toml must be a number, so the budget cannot hold")),
        };
        Ok(Budget { daily: limit("daily_usd")?, run: limit("run_usd")? })
    }

    /// Whether it limits anything.
    pub fn is_set(&self) -> bool {
        self.daily.is_some() || self.run.is_some()
    }

    /// Whether a further session may start. The fault is the reason why not. `run` is the id of the constellation that asks, and
    /// when its run started.
    pub fn allows(&self, ledger: &Ledger, run: Option<(&str, &Zoned)>) -> Result<()> {
        if let (Some(limit), Some((id, started))) = (self.run, run) {
            holds(ledger, limit, started, Some(id), "this run reached its budget")?;
        }
        let Some(limit) = self.daily else { return Ok(()) };
        let midnight = Zoned::now().start_of_day().map_err(|error| Fault::new(format!("this computer's clock: {error}")))?;
        holds(ledger, limit, &midnight, None, "today's budget is spent")
    }
}

fn holds(ledger: &Ledger, limit: f64, since: &Zoned, by: Option<&str>, reached: &str) -> Result<()> {
    let path = ledger.path.display();
    let spent = ledger.spent(since, by).map_err(|_| {
        Fault::new(format!("what was spent cannot be read, so `[budget]` cannot hold: look at {path}, and delete it to start at 0"))
    })?;
    if spent.usd >= limit {
        return fail(format!("{reached} (${:.2} of ${limit})", spent.usd));
    }
    if spent.unknown {
        return fail(
            "a session ended today without its cost, and no earlier one tells what it can be: `[budget]` cannot hold until midnight",
        );
    }
    Ok(())
}
