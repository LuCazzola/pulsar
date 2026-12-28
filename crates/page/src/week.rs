//! The last week of each goal, and about when its open tasks end: counted from GitHub and from the records of this computer's
//! runs, with no model.
//!
//! Only a merged pull request of the agents counts, and only a question of a record of theirs. So no stranger's text and no
//! other merge changes a number, and no title is told.
use std::collections::{BTreeMap, BTreeSet};

use base::{Computer, Result, Routine, Table, runs, tables};
use github::blocks::{self, is_persons_question};
use github::data::{Comment, Issue, Pull};
use github::trust::Whose;
use github::{Asks, Policy};
use jiff::{SignedDuration, Timestamp};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::report::issue_of;
use crate::times::moment;

/// The days of the week, which are also the most that the pace looks back.
const DAYS: i64 = 7;
/// A list of GitHub is read so far: 1000 entries. Past it, the numbers are told as too low.
const PAGES: usize = 10;
/// The comments are many more. The first look reads so far, and each later one only what is new.
const COMMENT_PAGES: usize = 30;
/// One look asks how often so many merged changes were sent back. The others wait for the next look: each costs calls.
const COUNTED: usize = 20;
/// So many numbers of merged changes are told for a goal.
const SHOWN: usize = 30;
/// With fewer merged tasks, one more or less moves the end too much to name it.
const FEW: usize = 3;
/// The pace of a goal that began later than this counts as of this many days.
const LEAST_DAYS: f64 = 2.0;

/// What `github.json` keeps of the week.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Week {
    /// A list of GitHub was longer than what is read.
    partial: bool,
    goals: Vec<Of>,
    /// The goal of each task that was read: the cost of a session goes to it.
    of_task: BTreeMap<u64, u64>,
    /// How often each merged change of the week was sent back. A merged one stays so, and is not asked again.
    rounds: BTreeMap<u64, usize>,
    /// The questions that were read in the comments, so that a later look reads the newer ones only.
    #[serde(default)]
    questions: Questions,
}

/// The times of GitHub, as it wrote them.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Questions {
    /// The newest change of a comment that was read, "" before the first look.
    read_to: String,
    /// The list was longer than what is read: the comments before this time are not in it. "" when whole.
    cut_at: String,
    /// By task: when a question was asked that no answer was read for.
    asked: BTreeMap<u64, String>,
    /// The task, the question's time and the answer's.
    answered: Vec<(u64, String, String)>,
}

/// One goal.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Of {
    number: u64,
    /// The merged changes: their numbers and addresses, the newest first.
    merged: Vec<(u64, String)>,
    questions: usize,
    waited_hours: f64,
}

/// Every page of a list, until one ends with an entry that is `old`. True when the list is longer than what was read.
fn pages<T: DeserializeOwned>(gh: &impl Asks, path: &str, most: usize, old: impl Fn(&T) -> bool) -> Result<(Vec<T>, bool)> {
    let mut all = Vec::new();
    for page in 1..=most {
        let further = if page == 1 { String::new() } else { format!("&page={page}") };
        let found: Vec<T> = gh.get(&format!("{path}{further}"))?;
        let ends = found.len() < 100 || found.last().is_some_and(&old);
        all.extend(found);
        if ends {
            return Ok((all, false));
        }
    }
    Ok((all, true))
}

fn ago(days: i64) -> Timestamp {
    Timestamp::now() - SignedDuration::from_hours(24 * days)
}

/// The closed pull requests that changed in the last week, and whether there were more. Each one that merged in it is there.
pub(crate) fn closed(gh: &impl Asks) -> Result<(Vec<Pull>, bool)> {
    let since = ago(DAYS);
    pages(gh, "/pulls?state=closed&sort=updated&direction=desc&per_page=100", PAGES, |pull: &Pull| {
        pull.updated_at.as_deref().and_then(moment).is_some_and(|updated| updated < since)
    })
}

/// A comment of the list of all of them, which names its issue by its address.
#[derive(Deserialize)]
struct Posted {
    issue_url: String,
    #[serde(flatten)]
    comment: Comment,
}

/// What `read` takes from the rest of the look.
pub(crate) struct Seen<'a> {
    pub policy: &'a Policy,
    /// What `closed` gave.
    pub closed: &'a [Pull],
    pub cut_short: bool,
    pub open: &'a [Issue],
    /// The questions that wait now.
    pub asks: &'a [Table],
    /// The open goals, as the state has them.
    pub milestones: &'a mut [Value],
}

/// Count the week, and write into each goal with open tasks about when they end.
pub(crate) fn read(gh: &impl Asks, seen: Seen, before: Option<&Week>) -> Result<Week> {
    let since = ago(DAYS);
    // Twice the week: a question that was answered in it can be older.
    let longer = ago(2 * DAYS).strftime("%Y-%m-%dT%H:%M:%SZ");
    let path = format!("/issues?state=closed&since={longer}&per_page=100");
    let (done, more_issues): (Vec<Issue>, _) = pages(gh, &path, PAGES, |_| false)?;
    let questions = questions(gh, seen.policy, before.map(|before| &before.questions), &longer.to_string())?;
    let goal_of = |issue: &Issue| Some((issue.number, issue.milestone.as_ref()?.number));
    let of_task: BTreeMap<u64, u64> = seen.open.iter().chain(&done).filter(|one| one.pull_request.is_none()).filter_map(goal_of).collect();

    let mut merged: Vec<(Timestamp, &Pull, u64)> = seen
        .closed
        .iter()
        .filter(|pull| seen.policy.whose(pull) == Whose::Agent)
        .filter_map(|pull| Some((pull.merged_at.as_deref().and_then(moment)?, pull, issue_of(pull)?)))
        .filter(|(when, ..)| *when >= since)
        .collect();
    merged.sort_by_key(|(when, pull, _)| (std::cmp::Reverse(*when), pull.number));
    merged.retain(|(.., task)| of_task.contains_key(task));

    let mut rounds: BTreeMap<u64, usize> = before.map(|before| before.rounds.clone()).unwrap_or_default();
    rounds.retain(|number, _| merged.iter().any(|(_, pull, _)| pull.number == *number));
    let unknown: Vec<u64> = merged.iter().map(|(_, pull, _)| pull.number).filter(|number| !rounds.contains_key(number)).collect();
    for number in unknown.into_iter().take(COUNTED) {
        // One that GitHub does not tell now stays uncounted, and the page says how many are.
        if let Ok(times) = desk::after::sent_back(gh, seen.policy, number) {
            rounds.insert(number, times);
        }
    }

    let waits = waits(&questions, seen.asks);
    let mut goals = Vec::new();
    for milestone in seen.milestones {
        let Some(number) = milestone["number"].as_u64() else { continue };
        let of_goal: Vec<_> = merged.iter().filter(|(.., task)| of_task.get(task) == Some(&number)).collect();
        let mut goal =
            Of { number, merged: of_goal.iter().map(|(_, pull, _)| (pull.number, pull.html_url.clone())).collect(), ..Of::default() };
        for (task, from, to) in &waits {
            let from = (*from).max(since);
            if of_task.get(task) == Some(&number) && *to > from {
                goal.questions += 1;
                goal.waited_hours += to.duration_since(from).as_secs_f64() / 3600.0;
            }
        }
        goal.waited_hours = (goal.waited_hours * 10.0).round() / 10.0;
        goals.push(goal);

        let open = seen.open.iter().filter(|one| one.milestone.as_ref().is_some_and(|goal| goal.number == number));
        let open: Vec<u64> = open.filter(|one| seen.policy.trusts(one.user.as_ref())).map(|one| one.number).collect();
        if !open.is_empty() {
            let asked = open.iter().filter(|task| asked_of(seen.asks, **task).is_some()).count();
            let tasks: BTreeSet<u64> = of_goal.iter().map(|(.., task)| *task).collect();
            let first = of_goal.iter().map(|(when, ..)| *when).min();
            let days = first.map_or(0.0, |first| Timestamp::now().duration_since(first).as_secs_f64() / 86400.0);
            milestone["ends"] = ends(open.len() - asked, asked, tasks.len(), days);
        }
    }
    let cut = moment(&questions.cut_at).is_some_and(|cut| cut > since);
    Ok(Week { partial: seen.cut_short || more_issues || cut, goals, of_task, rounds, questions })
}

/// When the question of this task was asked, if it waits now.
fn asked_of(asks: &[Table], task: u64) -> Option<Timestamp> {
    let id = format!("issue-{task}");
    moment(tables::text(asks.iter().find(|ask| tables::text(ask, "id") == id)?, "asked"))
}

/// Read the comments that are new since the last look, or since `longer` ago, and go on with what was known.
fn questions(gh: &impl Asks, policy: &Policy, before: Option<&Questions>, longer: &str) -> Result<Questions> {
    let mut out = before.cloned().unwrap_or_default();
    let first = moment(&out.read_to) < moment(longer);
    let since = if first { longer.to_string() } else { out.read_to.clone() };
    let path = format!("/issues/comments?since={since}&sort=created&direction=desc&per_page=100");
    let (mut posted, more): (Vec<Posted>, _) = pages(gh, &path, COMMENT_PAGES, |_| false)?;
    posted.sort_by(|one, other| one.comment.when().cmp(other.comment.when()));
    if more {
        out.cut_at = posted.first().map(|one| one.comment.when().to_string()).unwrap_or_default();
    } else if first {
        out.cut_at.clear();
    }
    for Posted { issue_url, comment } in &posted {
        let changed = comment.updated_at.as_deref().unwrap_or(comment.when());
        if moment(changed) > moment(&out.read_to) {
            out.read_to = changed.into();
        }
        let number = issue_url.rsplit('/').next().and_then(|number| number.parse::<u64>().ok());
        let Some(task) = number else { continue };
        let when = comment.when().to_string();
        if policy.is_record(comment) {
            // The newest comment of a look comes again in the next one: an answered question is not asked again.
            let known = out.answered.iter().any(|(one, asked, _)| *one == task && *asked == when);
            if !known && blocks::read::<Value>(blocks::ASK, comment.text()).is_some() {
                out.asked.entry(task).or_insert(when);
            }
        } else if policy.may_answer(comment.user.as_ref())
            && !is_persons_question(comment, policy)
            && let Some(asked) = out.asked.remove(&task)
        {
            out.answered.push((task, asked, when));
        }
    }
    let longer = moment(longer);
    out.answered.retain(|(.., answered)| moment(answered) >= longer);
    out.asked.retain(|_, asked| moment(asked) >= longer);
    Ok(out)
}

/// Each time that a task waited for a person: from the question to the answer, or to now.
fn waits(questions: &Questions, asks: &[Table]) -> Vec<(u64, Timestamp, Timestamp)> {
    let answered = questions.answered.iter().filter_map(|(task, asked, answered)| Some((*task, moment(asked)?, moment(answered)?)));
    let now = Timestamp::now();
    let waiting = asks.iter().filter_map(|ask| tables::text(ask, "id").strip_prefix("issue-")?.parse::<u64>().ok());
    answered.chain(waiting.filter_map(|task| Some((task, asked_of(asks, task)?, now)))).collect()
}

/// About when the open tasks of a goal end. `work` is what the squads can do, `asked` what waits for the person, `done`
/// the tasks that were merged in the last `days`.
///
/// The span is the pace of those days, more or less by the square root of their count: what chance moves a count by.
fn ends(work: usize, asked: usize, done: usize, days: f64) -> Value {
    let mut out = json!({"waits": asked, "few": false, "low": null, "high": null});
    if work == 0 {
        return out;
    }
    if done < FEW {
        out["few"] = true.into();
        return out;
    }
    let days = days.clamp(LEAST_DAYS, DAYS as f64);
    let (work, done) = (work as f64, done as f64);
    let spread = done.sqrt();
    let low = (work * days / (done + spread)).floor().max(1.0);
    out["low"] = json!(low as u64);
    out["high"] = json!((work * days / (done - spread)).ceil().max(low) as u64);
    out
}

/// What some sessions cost: the sum of what was told, and whether one that could spend told none.
#[derive(Debug, Default, Clone, Copy)]
struct Cost {
    usd: Option<f64>,
    unknown: bool,
}

impl Cost {
    fn add(&mut self, share: Option<f64>) {
        match share {
            Some(usd) => self.usd = Some(self.usd.unwrap_or(0.0) + usd),
            None => self.unknown = true,
        }
    }
}

/// A record with one of these ends and no cost is of a start that the coding agent never saw, so it spent nothing.
const NEVER_BEGAN: [&str; 5] = ["preflight-failed", "setup-failed", "budget", "busy", "paused"];

/// What the sessions of this computer cost in the last week: for each of the `goals`, and for no one of them, such as a
/// review or a plan, which notes no task. A session with several tasks gives each the same part.
fn costs(computer: &Computer, routines: &[Routine], of_task: &BTreeMap<u64, u64>, goals: &BTreeSet<u64>) -> (BTreeMap<u64, Cost>, Cost) {
    let since = ago(DAYS);
    let (mut of_goal, mut other) = (BTreeMap::<u64, Cost>::new(), Cost::default());
    // The record of a constellation's run has the sum of its sessions, and each of those has a record of its own.
    let folders = routines.iter().filter(|one| one.constellation().is_none()).flat_map(|one| runs::of(computer, one.id()));
    for record in folders.filter_map(|folder| runs::record(&folder).ok().flatten()) {
        // A session that was stopped from outside has no end.
        let ended = record.text("ended");
        let last = if ended.is_empty() { record.text("started") } else { ended };
        if !moment(last).is_some_and(|last| last >= since) {
            continue;
        }
        let cost = record.table().get("cost_usd").and_then(Value::as_f64);
        if cost.is_none() && NEVER_BEGAN.contains(&record.text("outcome")) {
            continue;
        }
        let tasks: Vec<u64> = tables::get(record.table(), "tasks");
        if tasks.is_empty() {
            other.add(cost);
        }
        for task in &tasks {
            let share = cost.map(|cost| cost / tasks.len() as f64);
            match of_task.get(task).filter(|goal| goals.contains(goal)) {
                Some(goal) => of_goal.entry(*goal).or_default().add(share),
                None => other.add(share),
            }
        }
    }
    (of_goal, other)
}

/// `week` of the state.
pub(crate) fn told(computer: &Computer, routines: &[Routine], week: &Week) -> Value {
    let goals = week.goals.iter().map(|one| one.number).collect();
    let (costs, other) = costs(computer, routines, &week.of_task, &goals);
    let goal = |one: &Of| {
        let cost = costs.get(&one.number).copied().unwrap_or_default();
        let back: Vec<usize> = one.merged.iter().filter_map(|(number, _)| week.rounds.get(number).copied()).collect();
        let shown = one.merged.iter().take(SHOWN).map(|(number, url)| json!({"number": number, "url": url}));
        json!({
            "number": one.number, "count": one.merged.len(), "merged": shown.collect::<Vec<_>>(),
            "sent_back": back.iter().sum::<usize>(), "uncounted": one.merged.len() - back.len(),
            "cost_usd": cost.usd.map(base::runs::cents), "cost_partial": cost.unknown,
            "questions": one.questions, "waited_hours": one.waited_hours,
        })
    };
    json!({
        "partial": week.partial, "goals": week.goals.iter().map(goal).collect::<Vec<_>>(),
        "other_usd": other.usd.map(base::runs::cents), "other_partial": other.unknown,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// A list of so many numbers, 100 to a page.
    struct List(usize, RefCell<Vec<String>>);

    impl Asks for List {
        fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
            self.1.borrow_mut().push(path.into());
            let page: usize = path.split("&page=").nth(1).and_then(|page| page.parse().ok()).unwrap_or(1);
            let numbers: Vec<usize> = (0..self.0).skip((page - 1) * 100).take(100).collect();
            github::data::read(json!(numbers), path)
        }

        fn all<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
            self.get(path)
        }

        fn all_under<T: DeserializeOwned>(&self, path: &str, _: &str) -> Result<Vec<T>> {
            self.get(path)
        }
    }

    #[test]
    fn a_list_is_read_over_its_pages_and_no_further_than_needed() {
        let read = |count: usize, old: usize| {
            let list = List(count, RefCell::default());
            let (found, more) = pages(&list, "/x?a=1", PAGES, |number: &usize| *number >= old).expect("a list");
            (found.len(), more, list.1.into_inner().len())
        };
        assert_eq!(read(150, 9999), (150, false, 2), "a week with more than 100 merges");
        assert_eq!(read(500, 120), (200, false, 2), "the first page that ends with an old one is the last");
        assert_eq!(read(5000, 9999), (1000, true, 10), "the calls of one look are bounded");
    }

    /// The closed pull requests of GitHub: so many that merged now, 100 to a page.
    struct Merged(usize);

    impl Asks for Merged {
        fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
            let page: usize = path.split("&page=").nth(1).and_then(|page| page.parse().ok()).unwrap_or(1);
            let now = Timestamp::now().to_string();
            let side = json!({"ref": "x", "sha": "0", "repo": null});
            let pull = |number| {
                json!({"number": number, "node_id": "P", "title": "t", "user": null, "head": side, "base": side, "body": null,
                       "updated_at": now, "merged_at": now})
            };
            github::data::read(json!((0..self.0).skip((page - 1) * 100).take(100).map(pull).collect::<Vec<_>>()), path)
        }

        fn all<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
            self.get(path)
        }

        fn all_under<T: DeserializeOwned>(&self, path: &str, _: &str) -> Result<Vec<T>> {
            self.get(path)
        }
    }

    #[test]
    fn a_week_with_150_merges_is_read_whole() {
        let (found, more) = closed(&Merged(150)).expect("a list");
        assert_eq!((found.len(), found.last().map(|pull| pull.number), more), (150, Some(149), false));
    }

    #[test]
    fn an_end_is_a_span_and_is_named_only_with_enough_to_go_by() {
        let span = |work, done, days| {
            let out = ends(work, 0, done, days);
            (out["few"] == true, out["low"].as_u64(), out["high"].as_u64())
        };
        assert_eq!(span(10, 2, 7.0), (true, None, None));
        assert_eq!(span(10, 16, 4.0), (false, Some(2), Some(4)));
        assert_eq!(span(1, 100, 7.0), (false, Some(1), Some(1)));
        assert_eq!(span(3, 3, 0.1), (false, Some(1), Some(5)), "a young goal counts as two days old");
        assert_eq!(ends(0, 2, 9, 3.0), json!({"waits": 2, "few": false, "low": null, "high": null}));
    }
}
