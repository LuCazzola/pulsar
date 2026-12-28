//! A run for one goal: what its start refuses, what its sessions hear, and the one line at its end. What holds a session
//! to the goal is the runner's desk, and what a waiting run wakes for is [`crate::look`].
use std::collections::{BTreeMap, BTreeSet};

use base::repository::Clone;
use base::runs;
use base::text::plain_line;
use base::{Computer, Result, Routine, fail, routines};
use desk::Desk;
use github::data::Pull;
use github::milestones::{self, CRITICAL, Only, Preference};
use github::{Gh, Policy};
use jiff::Timestamp;
use serde_json::Value;

use crate::look::{self, Sight};
use crate::{one, passes};

/// The goal of a run, as GitHub had it at the start.
pub(super) struct Of {
    pub number: u64,
    /// On one line: it goes into words for sessions and into the record.
    pub title: String,
}

/// The open goal of the person with this number or title. Each refusal says what to do.
pub(super) fn named(computer: &Computer, routine: &Routine, name: &str) -> Result<Of> {
    let clone = Clone::open(computer, routine.repo(), routine.text("url"))?;
    let goal = milestones::goal_named(&Gh::at(&clone.folder), name)?;
    Ok(Of { number: goal.number, title: plain_line(&goal.title) })
}

/// What the sessions of the run hear. The runner holds them to it, and not these words.
pub(super) fn preference(goal: &Of) -> Preference {
    let Of { number, title } = goal;
    let words = format!(
        "This run is for goal #{number} \"{title}\" alone. Take only its tasks, and decide only their pull requests: the runner \
         refuses each other one. A planner cuts tasks for this goal alone, into this milestone. A red target branch and a \
         `{CRITICAL}` issue are left to the other squads. When this goal needs nothing from you, report `nothing to do`."
    );
    Preference { words, names: vec![title.clone()], only: Some(Only::Goal(*number)), ..Preference::default() }
}

/// Why the run is over, when the goal itself is: the person closed it.
pub(super) fn is_closed(clone: &Clone, goal: &Of) -> Result<bool> {
    let found: Value = Gh::at(&clone.folder).get(&format!("/milestones/{}", goal.number))?;
    Ok(found["state"] == "closed")
}

/// Refuse a team for a goal that more hands cannot move: each open task of it is done or waits for the person, or it has
/// none and nobody of the team cuts one.
pub(super) fn may_send(computer: &Computer, routine: &Routine, number: u64) -> Result<()> {
    let goal = named(computer, routine, &number.to_string())?;
    let clone = Clone::open(computer, routine.repo(), routine.text("url"))?;
    let narrow = look::Goal { number: goal.number, begins: None };
    match look::look(computer, &clone, routine, &mut BTreeMap::new(), Some(&narrow))? {
        Sight::Done => fail(format!("more hands do not help goal #{number}: each open task of it is done or waits for the person")),
        Sight::AsToday if !has_a_planner(computer, routine)? => {
            fail(format!("goal #{number} has no open task, and none of this team cuts one: send a team with a planner"))
        }
        Sight::AsToday | Sight::Wake(_) | Sight::Wait(_) => Ok(()),
    }
}

fn has_a_planner(computer: &Computer, routine: &Routine) -> Result<bool> {
    Ok(passes::parts(computer, routine)?.iter().any(|part| part.steps.iter().any(|step| step.text("can") == "plan")))
}

/// The issues that the sessions of this run worked on: what the guard of each noted, and the task of the pull request that
/// a reviewer decided. A session's record says which run it was part of.
fn worked_on(computer: &Computer, routine: &Routine, gh: &Gh, since: &str) -> Result<BTreeSet<u64>> {
    let mut worked = BTreeSet::new();
    for agent in routines::of(computer, routine.repo()) {
        for folder in runs::of(computer, agent.id()) {
            let Ok(Some(record)) = runs::record(&folder) else { continue };
            if record.text("by") != routine.id() || record.text("started") < since {
                continue;
            }
            worked.extend(base::tables::get::<Vec<u64>>(record.table(), "tasks"));
            if let Some((pull, _)) = Desk::decided_in(&one::worked_in(computer, agent.id(), &folder)) {
                let pull: Pull = gh.get(&format!("/pulls/{pull}"))?;
                worked.extend(pull.head.branch.rsplit_once("/issue-").and_then(|(_, number)| number.parse::<u64>().ok()));
            }
        }
    }
    Ok(worked)
}

/// The tasks of the goal that this run worked on and that were closed as done since it began, by their number.
fn finished(computer: &Computer, routine: &Routine, goal: u64, since_text: &str) -> Result<Vec<u64>> {
    let clone = Clone::open(computer, routine.repo(), routine.text("url"))?;
    let gh = Gh::at(&clone.folder);
    let policy = Policy::accepted(computer, &gh, &clone)?;
    let Some(since) = runs::moment(since_text).map(|moment| moment.timestamp()) else { return fail("the start of the run is no time") };
    let closed: Vec<Value> = gh.all(&format!("/issues?state=closed&milestone={goal}"))?;
    let worked = worked_on(computer, routine, &gh, since_text)?;
    let mut finished = Vec::new();
    for one in closed.into_iter().filter(|one| one["pull_request"].is_null()) {
        // Closed with no work, such as `not planned` or `duplicate`, is not finished. GitHub's `state` is `closed` for each.
        let done = matches!(one["state_reason"].as_str(), None | Some("completed"));
        let in_time = one["closed_at"].as_str().and_then(|at| at.parse::<Timestamp>().ok()).is_some_and(|at| at >= since);
        let issue: github::data::Issue = github::data::read(one, "an issue")?;
        if in_time
            && done
            && worked.contains(&issue.number)
            && issue.state == "closed"
            && milestones::of_goal(&issue, goal)
            && policy.trusts(issue.user.as_ref())
        {
            finished.push(issue.number);
        }
    }
    finished.sort_unstable();
    Ok(finished)
}

/// The goal, how the run ended, the tasks that it finished and what its passes cost, on one line.
pub(super) fn line(computer: &Computer, routine: &Routine, goal: &Of, since: &str, why: &str) -> String {
    let done = match finished(computer, routine, goal.number, since) {
        Ok(done) if done.is_empty() => "It finished no task".into(),
        Ok(done) => format!("It finished {}", done.iter().map(|task| format!("#{task}")).collect::<Vec<_>>().join(", ")),
        Err(_) => "Which tasks it finished is not known".into(),
    };
    let what = format!("goal #{} \"{}\"", goal.number, goal.title);
    super::task::line_of(computer, routine, &what, since, why, &format!("{done}. "))
}
