//! What a waiting copy looks at before it starts any session. The look is the program's own: it asks GitHub and needs no model.
//!
//! A copy waits when it was started beside a run, and the first run waits while a copy goes on. A session starts only for a
//! task that nobody else holds, a pull request that waits, a red target branch that nobody repairs, or news for the planner.
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use base::lines::{self, Line};
use base::repository::Clone;
use base::supervisor::Acted;
use base::{Computer, Result, Routine, copies, files, routines};
use desk::hands::Hands;
use desk::locks::{Locks, Name};
use github::data::{Comment, Issue, Pull};
use github::lines::marks;
use github::milestones::{self, Preference};
use github::reviews::{Checks, review_of};
use github::unblock::waits_for;
use github::writers::comments_of;
use github::{Gh, Policy, order};
use serde_json::{Value, json};

use crate::passes::{self, Part};
use crate::waiting::{self, AZIMUTH, Tasks};

/// A planning round that ended less than this many seconds ago on this computer is recent enough: a waiting copy skips its own.
const ROUND: i64 = 30 * 60;
/// The states of a task that an agent moves on. `in-review` counts for a line with a mark, else its pull request does.
const AGENTS: [&str; 3] = ["ready-for-agent", "changes-requested", "in-progress"];

#[derive(Debug)]
pub enum Sight {
    /// GitHub has nothing open to wait for, so the pass runs as that of a single start.
    AsToday,
    Wake(Wake),
    /// There is something to wait for, in words.
    Wait(String),
    /// Each open task is done or waits for the person.
    Done,
}

/// The one goal of a run that is for one goal alone.
pub struct Goal {
    pub number: u64,
    /// What wakes its planner at the start of the run, to cut the first tasks. None where nothing should start for it.
    pub begins: Option<String>,
}

/// What a pass of a waiting copy starts.
#[derive(Debug, Default)]
pub struct Wake {
    /// The lines whose work starts a session, by name, each with what the work is. "" is the one line of a constellation
    /// without lines.
    pub lines: BTreeMap<String, String>,
    /// The sessions, as the parts of the pass.
    pub(crate) parts: Vec<Part>,
    /// What the planner is woken for. It is noted once its session ran.
    pub news: BTreeSet<String>,
}

/// Which sessions a wake starts: the one decision. The pass starts exactly these, and judges no line and no planner again.
/// `work` is by line. `planner`: there is news for one, and none plans now. `repaired`: the target branch is red, and another
/// one repairs it, so no coder of the line without a mark starts.
fn to_start(parts: Vec<Part>, work: BTreeMap<String, String>, planner: bool, repaired: bool, news: BTreeSet<String>) -> Wake {
    let any = !work.is_empty();
    let parts = passes::only(parts, |step, line| {
        if step.text("can") == "plan" {
            // It starts for its news, also in a line that has no work.
            return planner;
        }
        let waits = line.map_or(any, |line| work.contains_key(&line.name));
        waits && !(repaired && step.text("can") == "code" && step.text("mark").is_empty())
    });
    // What starts no session is not noted as seen.
    let works = |part: &Part| part.steps.iter().any(|step| step.text("can") != "plan");
    let first = parts.iter().any(|part| part.line.is_none() && works(part));
    let starts = |name: &String| first || parts.iter().any(|part| part.line.as_ref().is_some_and(|line| line.name == *name) && works(part));
    Wake { lines: work.into_iter().filter(|(name, _)| starts(name)).collect(), parts, news }
}

/// Whether this run waits when there is nothing for it, and does not end.
pub fn waits(computer: &Computer, routine: &Routine) -> bool {
    routine.copy().is_some() || copies::running(computer, routine).len() > 1
}

fn note_path(computer: &Computer, repo: &str) -> std::path::PathBuf {
    computer.state.join("planned").join(format!("{repo}.json"))
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// Whether a planner of this computer ended its round a short time ago.
pub fn planned_lately(computer: &Computer, repo: &str) -> bool {
    files::note(&note_path(computer, repo)).get("at").and_then(Value::as_i64).is_some_and(|at| now() - at < ROUND)
}

/// A planner's session ended. `news` is what it was woken for, and empty when a pass started it anyway.
///
/// The note of what was seen is one for the repository, and each round replaces it. So a run for one goal, `alone` by its id,
/// has a note of its own too, which only that run writes, and in the shared one it takes nothing away.
pub fn planned(computer: &Computer, repo: &str, news: Option<&BTreeSet<String>>, alone: Option<&str>) -> Result<()> {
    let mut shared = seen(&note_path(computer, repo));
    if let Some(news) = news {
        match alone {
            Some(run) => {
                files::write_whole(&own_note_path(computer, repo, run), &json!({"seen": news}).to_string())?;
                shared.extend(news.iter().cloned());
            }
            None => shared.clone_from(news),
        }
    }
    files::write_whole(&note_path(computer, repo), &json!({"at": now(), "seen": shared}).to_string())
}

fn own_note_path(computer: &Computer, repo: &str, run: &str) -> std::path::PathBuf {
    computer.state.join("planned").join(run).join(format!("{repo}.json"))
}

fn seen(note: &std::path::Path) -> BTreeSet<String> {
    base::tables::get(&files::note(note), "seen")
}

/// The comments of a task, which one look reads once.
fn said<'a>(gh: &Gh, read: &'a mut BTreeMap<u64, Vec<Comment>>, task: u64) -> Result<&'a Vec<Comment>> {
    if let Entry::Vacant(new) = read.entry(task) {
        new.insert(comments_of(gh, task)?);
    }
    Ok(&read[&task])
}

/// How the work of a line begins to name a change.
pub(crate) fn named(pull: &Pull) -> String {
    format!("#{} {} ", pull.number, pull.head.sha)
}

/// One look. A fault says that GitHub did not answer: the caller then starts nothing and looks again.
///
/// `idle` has, by line, the work for which its agents found nothing to do: it wakes nobody a second time. Work with a change
/// that is held now is forgotten: nobody looked at that change.
///
/// `goal` narrows the look to one goal: its tasks and their changes, no `Prio:CRITICAL` one and no red target branch.
pub fn look(
    computer: &Computer,
    clone: &Clone,
    routine: &Routine,
    idle: &mut BTreeMap<String, String>,
    goal: Option<&Goal>,
) -> Result<Sight> {
    let gh = Gh::at(&clone.folder);
    let policy = Policy::accepted(computer, &gh, clone)?;
    let (repo, url) = (routine.repo(), routine.text("url"));
    let labels = lines::labels(clone.text(AZIMUTH)?.as_deref());
    let label = |state: &str| labels.get(state).cloned().unwrap_or_else(|| state.to_string());
    let has = |issue: &Issue, state: &str| issue.label_names().contains(&label(state).as_str());
    let known = marks(&routines::of(computer, repo));

    let all: Vec<Issue> = gh.all("/issues?state=open")?;
    let open: BTreeMap<u64, &Issue> = all.iter().filter(|issue| issue.pull_request.is_none()).map(|issue| (issue.number, issue)).collect();
    let in_scope = |issue: &Issue| goal.is_none_or(|goal| milestones::of_goal(issue, goal.number));
    let trusted: Vec<&Issue> = open.values().copied().filter(|issue| policy.trusts(issue.user.as_ref()) && in_scope(issue)).collect();

    // Who holds what. A sibling's task and another computer's one wake nobody.
    let hands = Hands::open(computer, repo, url)?;
    let held = Locks::of(computer, repo, "")?.held(&hands)?;
    let of_another = |agent: &str| routines::load(computer, agent).is_ok_and(|agent| agent.copy() != routine.copy());
    let elsewhere = |name: Name| held.iter().any(|lock| lock.name == Some(name) && (!lock.here || of_another(&lock.agent)));

    // The pull requests that wait for the reviewer or for their author.
    let mut pulls = Vec::new();
    // `ordered`: the changes that an order holds, which are no work.
    let (mut ordered, mut read) = (Vec::new(), BTreeMap::new());
    let supervised = Acted::of(computer, repo)?;
    let mut a_repair = false;
    // An approved one whose checks still run: the runner merges it when they end.
    let mut unchecked = false;
    for pull in gh.all::<Pull>("/pulls?state=open")?.iter().filter(|pull| policy.is_reviewed(policy.whose(pull))) {
        a_repair |= pull.head.branch.ends_with("/repair");
        let task = pull.head.branch.rsplit_once("/issue-").and_then(|(_, number)| number.parse::<u64>().ok());
        if goal.is_some() && !task.is_some_and(|task| open.get(&task).is_some_and(|issue| in_scope(issue))) {
            continue;
        }
        let (review, checks) = review_of(&gh, &pull.head.sha, &policy)?;
        if review != "success" || checks == Checks::Failure {
            // A sent-back one waits for its author.
            let comments = |task| said(&gh, &mut read, task).cloned();
            if review != "failure" && !order::held_change_by(&gh, &policy, pull, &supervised, comments)?.is_empty() {
                let of = named(pull);
                idle.retain(|_, noted| !noted.contains(&of));
                ordered.push(format!("#{}", pull.number));
                continue;
            }
            let taken = elsewhere(Name::Pull(pull.number)) || task.is_some_and(|task| elsewhere(Name::Issue(task)));
            // With its checks: when they end, it is new work for a reviewer that found nothing to do.
            pulls.push((taken, format!("#{} {} {review} {checks:?}", pull.number, pull.head.sha)));
        } else {
            unchecked |= checks == Checks::Pending;
        }
    }
    let red = goal.is_none() && waiting::target_is_red(clone, routine, &gh, &policy)?;

    let tasks = Tasks { computer, clone, repo, url, gh: &gh, policy: &policy };
    let mut numbers = tasks.takeable(&all, routine.copy(), |_| true)?;
    for found in numbers.values_mut() {
        found.retain(|number| open.get(number).is_some_and(|issue| in_scope(issue)));
    }
    let mut found_work = BTreeMap::new();
    let mut lines = routine.lines();
    if lines.is_empty() {
        lines.push(Line { name: String::new(), mark: String::new(), agents: Vec::new() });
    }
    let whole = routine.lines().is_empty();
    for line in &lines {
        let mut work: Vec<String> = Vec::new();
        for (mark, found) in &numbers {
            if whole || *mark == line.mark {
                work.extend(found.iter().map(|number| {
                    let names = open.get(number).map(|issue| issue.label_names().join(",")).unwrap_or_default();
                    format!("#{number} {names}")
                }));
            }
        }
        if line.mark.is_empty() {
            // A red target branch: its repair is the only code work, and one copy does it.
            if red {
                work.clear();
                if !a_repair && !elsewhere(Name::Repair) {
                    work.push("a red target branch".into());
                }
            }
            work.extend(pulls.iter().filter(|(taken, _)| !taken).map(|(_, said)| said.clone()));
        }
        let work = work.join("; ");
        if !work.is_empty() && idle.get(&line.name) != Some(&work) {
            found_work.insert(line.name.clone(), work);
        }
    }

    // What an agent still moves on, and what only the person can.
    let state_of = |issue: &Issue| {
        let marked = issue.label_names().iter().any(|name| known.contains(*name));
        AGENTS.iter().any(|state| has(issue, state)) || marked && has(issue, "in-review")
    };
    // A task that a person took waits for them, as a question does.
    let theirs = |issue: &Issue| has(issue, "ready-for-human") || issue.is_assigned() && state_of(issue);
    let mut on_person: BTreeSet<u64> = trusted.iter().filter(|issue| theirs(issue)).map(|issue| issue.number).collect();
    let mut news = BTreeSet::new();
    let mut blocked = Vec::new();
    for issue in &trusted {
        let number = issue.number;
        let moving = ["blocked", "ready-for-human", "in-review"].iter().any(|state| has(issue, state)) || state_of(issue);
        if !moving && policy.may_answer(issue.user.as_ref()) {
            news.insert(format!("new #{number}"));
        }
        if has(issue, "ready-for-human")
            && let Some(last) = said(&gh, &mut read, number)?.last()
            && policy.may_answer(last.user.as_ref())
        {
            news.insert(format!("answer #{number} {}", last.node_id));
        }
        if has(issue, "blocked") {
            let by = waits_for(said(&gh, &mut read, number)?, &policy).ok().and_then(|(_, (by, _))| by);
            if let Some(by) = &by
                && !by.is_empty()
                && by.iter().all(|by| !open.contains_key(by))
            {
                news.insert(format!("free #{number}"));
            }
            blocked.push((number, by));
        }
    }
    match goal {
        None => news.extend(page::open_questions(computer, repo).iter().map(|number| format!("question #{number}"))),
        Some(goal) => news.extend(goal.begins.clone()),
    }
    // A task that waits for one which waits for the person waits for the person too.
    loop {
        let more: Vec<u64> = blocked
            .iter()
            .filter(|(number, _)| !on_person.contains(number))
            .filter(|(_, by)| by.as_ref().is_some_and(|by| by.iter().any(|by| on_person.contains(by))))
            .map(|(number, _)| *number)
            .collect();
        if more.is_empty() {
            break;
        }
        on_person.extend(more);
    }

    let parts = passes::parts(computer, routine)?;
    let plans = parts.iter().any(|part| part.steps.iter().any(|step| step.text("can") == "plan"));
    let mut before = seen(&note_path(computer, repo));
    if goal.is_some() {
        before.extend(seen(&own_note_path(computer, repo, routine.id())));
    }
    let unseen = !news.is_subset(&before);
    // While another one has the round, its planner would only find it taken. The same holds for a coder and a repair.
    // A run for one goal starts its own planner: another round on this computer a short time ago cut nothing for it.
    let planner = unseen && (goal.is_some() || !planned_lately(computer, repo)) && !elsewhere(Name::PlanRound);
    let wake = to_start(parts, found_work, planner, red && elsewhere(Name::Repair), news);
    if wake.parts.iter().any(|part| !part.steps.is_empty()) {
        return Ok(Sight::Wake(wake));
    }

    let moving: Vec<u64> = trusted.iter().filter(|issue| state_of(issue) && !issue.is_assigned()).map(|issue| issue.number).collect();
    let waiting: Vec<u64> = blocked.iter().map(|(number, _)| *number).filter(|number| !on_person.contains(number)).collect::<Vec<_>>();
    // A task in review with no pull request that waits is approved, and the person merges it.
    let in_review = trusted.iter().any(|issue| has(issue, "in-review"));
    let anything = !moving.is_empty()
        || !pulls.is_empty()
        || red
        || !blocked.is_empty()
        || !on_person.is_empty()
        || in_review
        || unchecked
        || !ordered.is_empty();
    if !anything {
        return Ok(Sight::AsToday);
    }
    if moving.is_empty() && waiting.is_empty() && pulls.is_empty() && ordered.is_empty() && !red && !unchecked && !(plans && unseen) {
        return Ok(Sight::Done);
    }
    let said: BTreeSet<u64> = moving.into_iter().chain(waiting).collect();
    let said: Vec<String> = said.iter().take(5).map(|number| format!("#{number}")).collect();
    Ok(Sight::Wait(match (said.is_empty(), pulls.is_empty()) {
        (false, _) => format!("a task that it can take: {} not free now", said.join(", ")),
        (true, false) => "a pull request that another one has".into(),
        (true, true) if red => "the repair of the target branch".into(),
        (true, true) if unchecked => "the checks of an approved pull request".into(),
        (true, true) if !ordered.is_empty() => format!("a change that your order holds: {}", ordered.join(", ")),
        (true, true) => "the next planning round".into(),
    }))
}

/// The priorities of a run, for the planner of another one. They are kept as data, not as the words of its own prompt: an order
/// for that run is false for any other.
pub fn prefer(computer: &Computer, id: &str, wish: Option<(&Preference, &str)>) -> Result<()> {
    let path = computer.state.join("prefers").join(format!("{id}.json"));
    match wish.filter(|(of, goal)| of.order.is_some() || of.only.is_some() || !of.names.is_empty() || !goal.is_empty()) {
        Some((of, goal)) => files::write_whole(
            &path,
            &json!({"names": of.names, "order": of.order, "goal": goal, "task": of.only.and_then(milestones::Only::task)}).to_string(),
        ),
        None => files::remove(&path),
    }
}

/// What the other runs of this constellation want, "" when none says so.
pub fn of_the_others(computer: &Computer, routine: &Routine) -> String {
    let others = copies::running(computer, routine).into_iter().filter(|id| id != routine.id());
    let wishes = |id: String| {
        let note = files::note(&computer.state.join("prefers").join(format!("{id}.json")));
        let names = base::tables::get::<Vec<String>>(&note, "names").join("; ");
        let order = milestones::wish_of(base::tables::text(&note, "order"));
        let goal = base::tables::text(&note, "goal").trim_end_matches('.');
        let copy = id.strip_prefix(&format!("{}-", routine.repo())).unwrap_or(&id);
        let said = [
            (!names.is_empty()).then(|| format!("wants progress on: {names}.")),
            order.map(|wish| format!("wants {wish}.")),
            (!goal.is_empty()).then(|| format!("has the goal: {goal}.")),
        ];
        said.into_iter().flatten().map(|said| format!(" Copy `{copy}` {said}")).collect::<String>()
    };
    let said: String = others.map(wishes).collect();
    if said.is_empty() {
        return said;
    }
    format!("Other copies run beside this one. Cut tasks that serve their wishes too; your own priorities and ranking stay.{said}")
}
