//! Which of two tasks goes first, as a person says it: `pulsar order`, and the page's "Take it back" of such an order.
use base::repository::Clone;
use base::supervisor::{Acted, Filed, STARTS_WITHIN, Sent, Started};
use base::text::plain_line;
use base::{Computer, Result, Routine, fail, lines, routines, runs};
use desk::Hands;
use desk::desk::handover::at_work;
use github::data::{Issue, Pull};
use github::labels::Labels;
use github::order::{lift_supervised, order as put, take_back, tasks_of};
use github::{Gh, Policy};
use jiff::Timestamp;
use serde_json::json;

/// Give the order, or with `undo` take it back. The answer is one line that says what happens. Nothing changes while a session
/// works on the task that would wait, or reviews its change.
pub fn order(computer: &Computer, repo: &str, task: u64, first: u64, undo: bool) -> Result<String> {
    let all = routines::of(computer, repo);
    let Some(url) = all.first().map(|one| one.text("url")) else { return fail(format!("no routines for '{repo}'")) };
    let clone = Clone::open(computer, repo, url)?;
    let gh = Gh::at(&clone.folder);
    let policy = Policy::accepted(computer, &gh, &clone)?;
    let labels = Labels::noted(&lines::labels(clone.text(".skills/azimuth/azimuth.toml")?.as_deref()));

    let hands = Hands::open(computer, repo, url)?;
    if let Some(held) = at_work(computer, repo, &hands, &gh, task)? {
        return fail(format!("a session works on #{task} now, so nothing changed: {held}. Try again after it, or stop it"));
    }
    // The person's word holds: a supervisor's order the other way round goes before theirs comes.
    if !undo && Acted::of(computer, repo)?.before(first).contains(&task) {
        supervised_back(computer, repo, &gh, &policy, &labels, first, task)?;
    }
    if undo { take_back(&gh, &policy, &labels, task, first) } else { put(&gh, &policy, &labels, task, first) }
}

/// The states in which somebody has a task already.
const CLAIMED: [&str; 3] = ["in-progress", "in-review", "changes-requested"];

/// "Take it back" of a line of the supervisor that is an act and no text: an order (`s<task>-<first>`), a filed task
/// (`f<number>`), a sent team (`m<id>`) or a start of a squad (`a<id>`). The answer says what happened.
pub fn acted_back(computer: &Computer, repo: &str, line: &str) -> Result<String> {
    let unknown = || base::Fault::new("the list has no such line of the supervisor. Nothing changed");
    let (kind, rest) = line.split_at_checked(1).ok_or_else(unknown)?;
    match kind {
        "s" => {
            let (task, first) = rest.split_once('-').ok_or_else(unknown)?;
            let (task, first) = (task.parse().map_err(|_| unknown())?, first.parse().map_err(|_| unknown())?);
            let (gh, policy, labels, _) = github_of(computer, repo)?;
            supervised_back(computer, repo, &gh, &policy, &labels, task, first)
        }
        "f" => filed_back(computer, repo, rest.parse().map_err(|_| unknown())?),
        "m" => team_back(computer, repo, rest.parse().map_err(|_| unknown())?),
        "a" => start_back(computer, repo, rest.parse().map_err(|_| unknown())?),
        _ => Err(unknown()),
    }
}

fn github_of(computer: &Computer, repo: &str) -> Result<(Gh, Policy, Labels, String)> {
    let all = routines::of(computer, repo);
    let Some(url) = all.first().map(|one| one.text("url")) else { return fail(format!("no routines for '{repo}'")) };
    let clone = Clone::open(computer, repo, url)?;
    let gh = Gh::at(&clone.folder);
    let policy = Policy::accepted(computer, &gh, &clone)?;
    let labels = Labels::noted(&lines::labels(clone.text(".skills/azimuth/azimuth.toml")?.as_deref()));
    Ok((gh, policy, labels, url.to_string()))
}

/// Close a task that the supervisor filed, when nobody claimed it. Else say who did.
fn filed_back(computer: &Computer, repo: &str, number: u64) -> Result<String> {
    if !Filed::all(computer, repo)?.iter().any(|one| one.number == Some(number)) {
        return fail(format!("the supervisor did not file #{number}. Nothing changed"));
    }
    let (gh, _, labels, url) = github_of(computer, repo)?;
    let issue: Issue = gh.get(&format!("/issues/{number}"))?;
    if issue.state != "open" {
        return Ok(format!("#{number} is closed already"));
    }
    let hands = Hands::open(computer, repo, &url)?;
    if let Some(held) = at_work(computer, repo, &hands, &gh, number)? {
        return fail(format!("#{number} stays open, because it was claimed: {held}"));
    }
    let names = issue.label_names();
    if let Some(state) = CLAIMED.iter().find(|state| names.contains(&&*labels.name(state))) {
        let pulls: Vec<Pull> = gh.all("/pulls?state=open")?;
        let by = pulls.iter().find(|pull| tasks_of(pull).contains(&number));
        let by = by.map_or_else(String::new, |pull| format!(" by #{} from `{}`", pull.number, plain_line(&pull.head.branch)));
        return fail(format!("#{number} stays open, because it was claimed: it is `{state}`{by}"));
    }
    gh.patch(&format!("/issues/{number}"), &json!({"state": "closed", "state_reason": "not_planned"}))?;
    let mut all = Filed::all(computer, repo)?;
    for one in all.iter_mut().filter(|one| one.number == Some(number)) {
        one.back = Some(Timestamp::now().as_second());
    }
    Filed::keep(computer, repo, &all)?;
    Ok(format!("#{number} is closed: nobody had claimed it"))
}

/// Stop a team that the supervisor sent, at its next safe point.
fn team_back(computer: &Computer, repo: &str, id: u64) -> Result<String> {
    Sent::change(computer, repo, |sent| {
        let Some(team) = sent.team(id) else { return fail(format!("the supervisor sent no team {id}. Nothing changed")) };
        if team.ended.is_some() || team.never_started() {
            return Ok(format!("team {id} has ended already, so nothing is stopped"));
        }
        let now = Timestamp::now().as_second();
        if team.run.is_empty() {
            team.called_back = true;
            team.back = Some(now);
            return Ok(format!("team {id} ends as soon as it starts"));
        }
        let Some(routine) = team.running(computer)? else { return Ok(format!("team {id} has ended already, so nothing is stopped")) };
        stop(computer, routine.id())?;
        team.back = Some(now);
        Ok(format!("team {id} stops at its next safe point"))
    })
}

/// A stop that is planned already stays as it is.
fn stop(computer: &Computer, run: &str) -> Result<()> {
    if runs::wish(computer, run)?.is_none() && !runs::taken_path(computer, run).exists() {
        runs::call_back(computer, run)?;
    }
    Ok(())
}

/// Stop the run that the supervisor started. One that ended, or that somebody else started later, is none of its.
fn start_back(computer: &Computer, repo: &str, id: u64) -> Result<String> {
    let Some(start) = Acted::of(computer, repo)?.starts.into_iter().find(|one| one.id == id) else {
        return fail(format!("the supervisor started nothing under {id}. Nothing changed"));
    };
    let squad = plain_line(&start.squad);
    let Some(routine) = started_run(computer, &start)? else {
        return Ok(format!("the run of {squad} that the supervisor started has ended, so nothing is stopped"));
    };
    stop(computer, routine.id())?;
    Acted::change(computer, repo, |acted| {
        for one in acted.starts.iter_mut().filter(|one| one.id == id) {
            one.back = Some(Timestamp::now().as_second());
        }
        Ok(())
    })?;
    Ok(format!("{squad} stops at its next safe point"))
}

/// The routine of a start, while the run that it began goes on: that run began soon after the act, and no other one did
/// in between.
pub(crate) fn started_run(computer: &Computer, start: &Started) -> Result<Option<Routine>> {
    let Ok(routine) = routines::load(computer, &start.run) else { return Ok(None) };
    let Some(began) = runs::active(computer, &routine)?.and_then(|note| runs::began_at(&note)) else { return Ok(None) };
    let began = began.timestamp().as_second();
    // Noted after the start was asked for, so its run can seem a little older.
    let soon = began >= start.at - STARTS_WITHIN && began < start.at + STARTS_WITHIN;
    let earlier = runs::of(computer, &start.run).iter().any(|folder| {
        let name = folder.file_name().and_then(|name| name.to_str());
        let second = name.and_then(runs::start_of).map(|then| then.timestamp().as_second());
        second.is_some_and(|second| second >= start.at && second < began - 60)
    });
    Ok((soon && !earlier).then_some(routine))
}

/// Take the supervisor's order back, with its wait. The record says so first, so that it does not give it again.
pub(crate) fn supervised_back(
    computer: &Computer,
    repo: &str,
    gh: &Gh,
    policy: &Policy,
    labels: &Labels,
    task: u64,
    first: u64,
) -> Result<String> {
    let order = Acted::change(computer, repo, |acted| {
        let held = acted.orders.iter_mut().rfind(|one| one.task == task && one.first == first && one.holds());
        let Some(one) = held else { return fail(format!("the supervisor did not put #{first} before #{task}. Nothing changed")) };
        one.back = Some(jiff::Timestamp::now().as_second());
        Ok(one.clone())
    })?;
    lift_supervised(gh, policy, labels, &order)
}
