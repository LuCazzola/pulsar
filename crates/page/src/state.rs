//! `state.json`: what the control page shows, from GitHub and from this computer, with no model. The page reads its keys, so
//! each one stays.
use std::collections::BTreeMap;
use std::sync::LazyLock;

use base::computer::seconds_now;
use base::messages::Messages;
use base::repository::COLLECT;
use base::routines::{agent_in, in_constellation, members};
use base::supervisor::{self, Said, Sent, Watch};
use base::text::{cut, json, line_of, pattern, plain_text, slug};
use base::version::Version;
use base::{Computer, Result, Routine, Table, claude_code, copies, files, limit, local, pause, routines, runs, tables, trouble};
use desk::identity::Identity;
use jiff::Timestamp;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use session::{agent, offers};

use crate::goal;
use crate::jobs_view;
use jobs::names::Leaving;

use crate::known::{self, Known, Task};
use crate::plain::{LINE, capital};
use crate::report::{self, run_line};
use crate::standing;
use crate::store::{Kept, Store};
use crate::times::{is_recent, iso, iso_or_empty};
use crate::week;

const RUNS_SHOWN: usize = 20;
const MESSAGES_SHOWN: usize = 10;
const TROUBLE: usize = 400;
/// What this computer offers is measured again after this time: it starts programs.
const OFFERS_SECONDS: f64 = 300.0;

/// How much of this computer goes into the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Whole,
    /// Without the constellations, the talks and the pictures, when one of their files has a form that nobody knows.
    Bare,
}

/// The whole of it but its times, `written` and `seen` of the computer: two equal states then compare equal.
pub fn build(computer: &Computer, repo: &str, full: &str, known: &Known, depth: Depth) -> Result<Value> {
    let here = Identity::here(computer)?;
    let page = computer.state.join("page").join(repo);
    let (routines, (talks, about_jobs), media) = match depth {
        Depth::Whole => (routines::of(computer, repo), shown_talks(computer, repo)?, Store::of(computer, repo).items()?),
        Depth::Bare => Default::default(),
    };
    // Free texts that pulsar or an agent wrote here: a fault or a line of a run can name a folder or a machine.
    let leaving = Leaving::here(computer, full);
    // What the supervisor said is shown from the runner's own note alone, never from a comment: a squad writes comments
    // under the same login. A damaged note shows none and takes no question away, and a note on top says why.
    let (said, damaged) = match Said::of(computer, repo) {
        Ok(said) => (said, String::new()),
        Err(fault) => (Said::default(), format!("The supervisor's advice and your messages to it are not shown. {fault}")),
    };
    trouble::note(computer, repo, "said", &damaged, None)?;
    let ask = |ask: &Table| {
        // The words of a question are on GitHub already. Those of its picture come from this computer.
        let found = media.iter().find(|(id, _)| id == tables::text(ask, "media"));
        let shown = found.map(|(_, kept)| {
            let mut shown = Kept::for_the_page(kept);
            cleaned(&leaving, &mut shown);
            shown
        });
        let mut ask = ask.clone();
        ask.insert("media".into(), json!(shown));
        let number = tables::text(&ask, "id").strip_prefix("issue-").and_then(|number| number.parse().ok());
        let advice = number.and_then(|number| said.advice_on(number, tables::text(&ask, "head"))).filter(|one| !one.back);
        if let Some(advice) = advice {
            let mut told = json!({"text": advice.text, "when": advice.when});
            cleaned(&leaving, &mut told["text"]);
            ask.insert("advice".into(), told);
        }
        ask
    };
    // A copy stands in the card of its original, and the runs of one that is gone stay in the lists under its letter.
    let wholes = || routines.iter().filter(|routine| routine.constellation().is_some() && routine.copy().is_none());
    let mut constellations = Vec::new();
    for routine in wholes() {
        let mut one = constellation(computer, routine, known, &here.name)?;
        let mut copies = Vec::new();
        for id in copies::running(computer, routine).into_iter().skip(1) {
            let Some(copy) = routines.iter().find(|one| one.id() == id) else { continue };
            let steps: Vec<Routine> = members(computer, copy)?;
            if let Some(running) = running(computer, copy, &steps, &known.tasks, &here.name)? {
                let name = slug(copy.constellation().unwrap_or_default());
                copies.push(json!({"id": name, "letter": copy.copy(), "running": running}));
            }
        }
        one["copies"] = copies.into();
        one["most"] = copies::most(computer, repo)?.into();
        constellations.push(one);
    }
    // A team stands by itself: no constellation is its original.
    let mut teams = Vec::new();
    for team in routines.iter().filter(|routine| copies::is_team(routine) && routine.constellation().is_some()) {
        let steps: Vec<Routine> = members(computer, team)?;
        if let Some(running) = running(computer, team, &steps, &known.tasks, &here.name)? {
            let agents: Vec<String> = steps.iter().map(|step| slug(step.text("of"))).collect();
            teams.push(json!({"id": slug(team.constellation().unwrap_or_default()), "agents": agents, "running": running}));
        }
    }
    let mut history = routines.clone();
    history.extend(wholes().flat_map(|routine| copies::ended(computer, routine)));
    history.extend(copies::ended_teams(computer, repo));
    let removed: Vec<String> = match depth {
        Depth::Whole => {
            local::read(computer, repo)?.constellations.into_iter().filter(|(_, one)| one.removed()).map(|(name, _)| name).collect()
        }
        Depth::Bare => Vec::new(),
    };
    let report = report::build(computer, &history, &known.work, &media)?;
    // A book of texts that cannot be read holds back only the list: the page has none then, and never an empty one.
    let standing = match depth {
        Depth::Whole => {
            let (lines, why) = match standing::shown(computer, repo, &known.standing) {
                Ok(lines) => (Some(lines), String::new()),
                Err(fault) => (None, format!("Pulsar cannot show what the squads were told. {}", fault.first_line())),
            };
            trouble::note(computer, repo, "told", &why, Some(1))?;
            lines
        }
        Depth::Bare => Some(Vec::new()),
    };
    let results = files::text(&page.join("results.json"))?.and_then(|text| serde_json::from_str::<Vec<Value>>(&text).ok());
    let said_of = |job: &str| about_jobs.get(job).cloned().unwrap_or_default();
    let fit = |mut value: Value| {
        cleaned(&leaving, &mut value);
        value
    };
    for one in &mut constellations {
        let name = one["id"].as_str().unwrap_or_default().to_string();
        let (last, today) = lately(computer, &history, &name, &report)?;
        one["last"] = fit(last);
        one["today"] = today;
    }
    // The job's own words were cleaned with its place. What was said about it was not.
    let mut jobs = jobs_view::jobs(computer, repo, said_of)?;
    for job in &mut jobs {
        for key in ["say", "why"] {
            cleaned(&leaving, &mut job[key]);
        }
    }
    let mut state = json!({
        "v": 1, "written": "", "repo": full, "runner": Version::mine().to_string(), "marks": true, "paused": pause::on(computer, repo),
        "computers": [{"id": here.id, "name": here.name, "serves": true}],
        "troubles": troubles(computer, repo, full, &routines)?,
        "available": available(computer, repo)?,
        "asks": known.asks.iter().map(ask).collect::<Vec<_>>(),
        "constellations": constellations,
        "teams": teams,
        "crew": routines.iter().filter(|routine| routine.copy().is_none()).filter_map(crew).collect::<Vec<_>>(),
        "removed": removed,
        "milestones": known.milestones, "tasks": known.tasks, "merged": known.merged,
        "runs": fit(json!(runs_of(computer, &history)?)),
        "report": fit(json!(report)),
        "standing": fit(json!(standing)),
        "talks": fit(json!(talks)),
        "results": fit(json!(results.unwrap_or_default())),
        "jobs": jobs, "places": jobs_view::places(computer, full)?,
    });
    state["supervisor"] = json!({"on": supervisor::is_on(computer, repo), "messages": messages_of(&said, &leaving)});
    // No times where it never was on.
    if let Ok(Some(watch)) = Watch::of(computer, repo) {
        let time = |second: i64| Timestamp::from_second(second).map(|moment| moment.to_string()).unwrap_or_default();
        state["supervisor"]["started"] = json!(time(watch.started));
        state["supervisor"]["until"] = json!(time(watch.ends));
    }
    state["goal"] = json!(goal::here(computer, repo, known.goal.clone()));
    state["week"] = json!(known.week.as_ref().map(|week| week::told(computer, &history, week)));
    let messages = Messages::of(computer, repo)?;
    state["messages"] = json!({"on": messages.on, "quiet": messages.quiet.map(|quiet| quiet.text()).unwrap_or_default()});
    // Only while it waits: the page hides it once the moment passed. A note that cannot be read is told by the run.
    if let Ok(Some(until)) = agent::named("").and_then(|agent| limit::until(computer, &agent.account(computer, repo)?)) {
        state["waits_until"] = until.to_string().into();
    }
    Ok(state)
}

/// The state of one repository for the person at this computer, from what GitHub said last. It asks GitHub nothing, and it
/// needs no page for phones.
pub fn here(computer: &Computer, repo: &str) -> Result<Value> {
    let full = routines::full_name(&routines::address_of(computer, repo)?);
    let mut state = build(computer, repo, &full, &known::last(computer, repo).0, Depth::Whole)?;
    let now = trouble::time(Timestamp::now());
    state["written"] = json!(now);
    for one in state["computers"].as_array_mut().into_iter().flatten() {
        one["seen"] = json!(now);
    }
    Ok(state)
}

/// What goes out when the state cannot be built: who writes, and why the rest is missing. `said` is that reason, and the other
/// noted troubles go along. Nothing here reads a file that a session or a constellation can damage.
pub fn small(computer: &Computer, repo: &str, full: &str, said: &str) -> Result<Value> {
    let here = Identity::here(computer)?;
    let mut found = trouble::noted(computer, repo);
    let kept = trouble::as_kept(said);
    if !found.iter().any(|(text, _)| !text.is_empty() && kept.starts_with(text.as_str())) {
        found.push((said.into(), String::new()));
    }
    Ok(json!({
        "v": 1, "written": "", "repo": full, "runner": Version::mine().to_string(), "marks": true, "paused": pause::on(computer, repo),
        "computers": [{"id": here.id, "name": here.name, "serves": true}],
        "troubles": timed(computer, repo, full, found),
        "available": {"agents": [], "accounts": []},
        "asks": [], "constellations": [], "teams": [], "crew": [], "removed": [], "milestones": [], "tasks": [], "merged": [], "runs": [],
        "report": [], "standing": [], "talks": [], "results": [], "jobs": [], "places": [], "goal": null, "week": null,
    }))
}

/// How the last run of a constellation stopped, and since when. None when it worked, or while a run is at work.
pub(crate) fn stopped(computer: &Computer, routine: &Routine) -> Result<Option<(String, String)>> {
    let Some(name) = routine.constellation() else { return Ok(None) };
    let Ok(Some(last)) = runs::last(computer, routine.id()) else { return Ok(None) };
    let what = match last.text("outcome") {
        "success" | "paused" => return Ok(None),
        "preflight-failed" => "did not start",
        "budget" => "stopped at the budget",
        "blocked" => "is blocked",
        _ => "stopped",
    };
    if runs::active(computer, routine)?.is_some() {
        return Ok(None);
    }
    let name = name.split('-').map(capital).collect::<Vec<_>>().join("-");
    Ok(Some((format!("{name} {what}: {}", run_line(last.table(), TROUBLE)), last.text("started").into())))
}

/// What does not run, and why. That of a run goes away when the next run works.
fn troubles(computer: &Computer, repo: &str, full: &str, routines: &[Routine]) -> Result<Vec<Value>> {
    let mut found = trouble::noted(computer, repo);
    for routine in routines.iter().filter(|routine| routine.enabled()) {
        found.extend(stopped(computer, routine)?);
    }
    Ok(timed(computer, repo, full, found))
}

/// What names a thing or is an address, by its key. The page compares some with each other, and none is a free text.
const NAMES: [&str; 17] = [
    "id",
    "url",
    "constellation",
    "agent",
    "by",
    "do",
    "sum",
    "who",
    "when",
    "started",
    "ended",
    "state",
    "status",
    "kind",
    "file",
    "before",
    "after",
];

/// Each free text of this value as it may leave this computer. A key that is new counts as free.
fn cleaned(leaving: &Leaving, value: &mut Value) {
    match value {
        Value::String(text) => *text = leaving.fit(text),
        Value::Array(all) => all.iter_mut().for_each(|one| cleaned(leaving, one)),
        Value::Object(all) => {
            let free = all.iter_mut().filter(|(key, one)| !(one.is_string() && NAMES.contains(&key.as_str())));
            free.for_each(|(_, one)| cleaned(leaving, one));
        }
        _ => {}
    }
}

/// The troubles as the page gets them, the oldest first, and each with a time. One whose start is not known has the time
/// when it was first seen here, which a note keeps: else each look would give the state a new time.
fn timed(computer: &Computer, repo: &str, full: &str, found: Vec<(String, String)>) -> Vec<Value> {
    let news = trouble::news_of(computer, repo);
    let file = computer.state.join("page").join(repo).join("first_seen.json");
    let before = files::note(&file);
    let now = trouble::time(Timestamp::now());
    let mut seen = Table::new();
    let leaving = Leaving::here(computer, full);
    let mut found: Vec<(String, String, Option<&String>)> = found
        .into_iter()
        .map(|(whole, since)| {
            let text = leaving.fit(&whole);
            if text != whole {
                // The whole text stays on this computer: its log has it once, when the page first hears of it.
                if !before.contains_key(&text) {
                    computer.warn(format!("pulsar: the control page is told less than this: {whole}"));
                }
                seen.insert(text.clone(), iso(&since).unwrap_or_else(|| now.clone()).into());
            }
            let since = iso(&since).unwrap_or_else(|| {
                let first = before.get(&text).and_then(Value::as_str).and_then(iso).unwrap_or_else(|| now.clone());
                seen.insert(text.clone(), first.clone().into());
                first
            });
            (text, since, news.get(&whole))
        })
        .collect();
    if seen != before
        && let Err(fault) = files::write_whole(&file, &json(&seen))
    {
        // The state still goes out, with the time of this look.
        computer.warn(format!("the first sight of a trouble is not kept: {}", fault.first_line()));
    }
    found.sort_by(|(_, one, _), (_, other, _)| one.cmp(other));
    let told = |(text, since, news): (String, String, Option<&String>)| {
        let mut one = json!({"text": text, "since": since});
        if let Some(key) = news {
            one["news"] = key.as_str().into();
        }
        one
    };
    found.into_iter().map(told).collect()
}

/// What this computer offers, as the page has it. It is measured again after some minutes: that starts programs.
pub fn available(computer: &Computer, repo: &str) -> Result<Value> {
    let file = computer.state.join("page").join(repo).join("available.json");
    let mut known = files::note(&file);
    let age = seconds_now() - known.get("at").and_then(Value::as_f64).unwrap_or(0.0);
    if age <= OFFERS_SECONDS
        && let Some(found) = known.remove("found")
    {
        return Ok(found);
    }
    let found = offers::for_the_page(computer, &offers::found(computer, repo)?);
    files::write_whole(&file, &json(&json!({"at": seconds_now(), "found": found})))?;
    Ok(found)
}

/// The last messages of the person to the supervisor, each with its reply.
fn messages_of(said: &Said, leaving: &Leaving) -> Vec<Value> {
    let from = said.messages.len().saturating_sub(MESSAGES_SHOWN);
    let shown = |message: &supervisor::Message| {
        let mut told = json!({"text": message.text, "when": message.when, "reply": message.reply});
        cleaned(leaving, &mut told["reply"]);
        told
    };
    said.messages[from..].iter().map(shown).collect()
}

fn number(of: &Table, key: &str) -> Option<u64> {
    of.get(key).and_then(Value::as_u64)
}

fn constellation(computer: &Computer, routine: &Routine, known: &Known, here: &str) -> Result<Value> {
    let name = routine.constellation().unwrap_or_default();
    let steps: Vec<Routine> = members(computer, routine)?.iter().map(|step| in_constellation(computer, step, name)).collect();
    let (schedule, zone) = split_zone(routine.text("schedule"));
    let agent = |step: &Routine| {
        let harness = Some(step.text("harness")).filter(|id| !id.is_empty()).unwrap_or(claude_code::ID);
        let methods: &[String] = if step.text("method").is_empty() { &[] } else { &known.methods };
        json!({
            "id": slug(step.agent().unwrap_or("")), "harness": harness, "model": step.text("model"), "effort": step.text("effort"),
            "method": step.text("method"), "methods": methods, "max_minutes": number(&step.0, "max_minutes"), "max_tasks": number(&step.0, "max_tasks"),
        })
    };
    let is = |key: &str| tables::says(routine.0.get(key));
    let mut out = json!({
        "id": slug(name), "own": is("own"), "changed": is("changed"), "does": line_of(routine.text("description"), LINE), "on": routine.enabled(),
        "by_hand": schedule.is_empty(), "schedule": schedule, "timezone": if zone.is_empty() { &known.timezone } else { zone },
        "next": next(computer, routine), "rounds": number(&routine.0, "max_rounds").filter(|rounds| *rounds > 0).unwrap_or(1),
        "loop": routine.names("loop"), "agents": steps.iter().map(agent).collect::<Vec<_>>(),
        "running": running(computer, routine, &steps, &known.tasks, here)?,
    });
    let lines = routine.lines();
    if !lines.is_empty() {
        let ids = |members: &[String]| members.iter().map(|member| slug(agent_in(member))).collect::<Vec<_>>();
        out["first"] = json!(ids(&routine.names("first")));
        out["lines"] = lines.iter().map(|line| json!({"id": line.name, "mark": line.mark, "agents": ids(&line.agents)})).collect();
    }
    Ok(out)
}

/// A schedule, and the time zone at its end or "".
fn split_zone(schedule: &str) -> (&str, &str) {
    static ZONE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(.*\S)\s+([A-Za-z_]+/[A-Za-z_/+-]+|UTC)$"));
    ZONE.captures(schedule).and_then(|found| Some((found.get(1)?.as_str(), found.get(2)?.as_str()))).unwrap_or((schedule, ""))
}

/// When its timer fires next. The timer tells it in this computer's own time zone.
fn next(computer: &Computer, routine: &Routine) -> Option<String> {
    static TIME: LazyLock<Regex> = LazyLock::new(|| pattern(r"\d{4}-\d\d-\d\d \d\d:\d\d(:\d\d)?"));
    iso(TIME.find(&computer.timer.next_start(routine.id()))?.as_str())
}

/// What a constellation does now.
fn running(computer: &Computer, routine: &Routine, steps: &[Routine], tasks: &[Task], here: &str) -> Result<Option<Value>> {
    let Some(active) = runs::active(computer, routine)? else { return Ok(None) };
    let (agent, stops) = (tables::text(&active, "agent"), runs::planned(computer, routine.id(), &active)?.map(runs::Plan::word));
    let step = steps.iter().find(|step| step.agent() == Some(agent)).or(steps.first());
    let lines = routine.lines();
    let mark = lines.iter().find(|line| line.agents.iter().any(|one| agent_in(one) == agent)).map_or("", |line| &line.mark);
    let held = tables::text(&active, "held");
    let waits = tables::text(&active, "waiting_for");
    let (does, url) = match tables::says(active.get("waits")) {
        _ if !held.is_empty() => (format!("Waits: {held}."), String::new()),
        _ if !waits.is_empty() => {
            (format!("Waits since {} for {}.", tables::text(&active, "waiting_since"), cut(waits, 90)), String::new())
        }
        true => ("Waits for its turn: another constellation runs it now.".into(), String::new()),
        false => doing(step.map_or("", |step| step.text("can")), agent, tasks, mark, here),
    };
    let since = Some(tables::text(&active, "agent_since")).filter(|since| !since.is_empty()).unwrap_or(tables::text(&active, "started"));
    let until = (tables::text(&active, "mode") == "restless").then(|| iso(tables::text(&active, "until"))).flatten();
    let prefer = tables::get::<Vec<String>>(&active, "prefer").join(", ");
    // The branch of the task that it works on, else the one of its constellation.
    let branch = tasks.iter().find(|task| !url.is_empty() && task.url == url).map(|task| task.branch.as_str());
    let target = routine.text("target");
    let branch = branch.filter(|branch| !branch.is_empty()).unwrap_or(if target.is_empty() { COLLECT } else { target });
    Ok(Some(json!({
        "agent": agent, "since": iso_or_empty(since), "does": does, "url": url, "restless_until": until, "branch": branch,
        "stopping": stops.is_some(), "stops": stops.unwrap_or(""), // a page from before 0.3.18 reads the first one
        "run": runs::began(&active), "prefer": prefer,
        // The one task of the run, or null for a run that takes what comes.
        "task": files::note(&computer.state.join("prefers").join(format!("{}.json", routine.id()))).get("task").and_then(Value::as_u64),
    })))
}

/// What an agent does now, in one sentence, with its link: the task on GitHub says it.
fn doing(can: &str, agent: &str, tasks: &[Task], mark: &str, here: &str) -> (String, String) {
    let (state, does, idle) = match can {
        "code" => ("in-progress", "Works on", "Looks for its next task."),
        "review" => ("in-review", "Reviews", "Looks for work to review."),
        "research" => ("in-progress", "Looks for the answer to", "Looks for its next question."),
        "challenge" => ("in-review", "Tries to break the result of", "Looks for a result to check."),
        "plan" => ("", "", "Reads the project and plans."),
        _ => ("", "", "Works."),
    };
    // Another computer's task is not this agent's. Nor is one that another agent took, such as the same agent of a copy.
    let took = |task: &Task| !["code", "research"].contains(&can) || task.agents.is_empty() || task.agents.iter().any(|one| one == agent);
    let is_its = |task: &&Task| {
        task.state == state && task.mark.as_deref().unwrap_or("") == mark && ["", here].contains(&task.by.as_str()) && took(task)
    };
    match tasks.iter().rev().find(is_its) {
        Some(task) => (format!("{does} #{}: {}", task.number, cut(&task.title, 90)), task.url.clone()),
        None => (idle.into(), String::new()),
    }
}

/// The last runs of all constellations, the newest first.
fn runs_of(computer: &Computer, routines: &[Routine]) -> Result<Vec<Value>> {
    let mut found: Vec<(bool, String, Value)> = Vec::new();
    for routine in routines {
        let Some(name) = routine.constellation().map(slug) else { continue };
        if let Some(active) = runs::active(computer, routine)? {
            let started = iso_or_empty(tables::text(&active, "started"));
            let one = json!({
                "constellation": name, "started": started, "ended": null, "outcome": "running", "line": "", "cost_usd": null, "sessions": [],
            });
            found.push((true, started, one));
        }
        let folders = runs::of(computer, routine.id());
        for folder in &folders[folders.len().saturating_sub(RUNS_SHOWN)..] {
            let Ok(Some(run)) = runs::record(folder) else { continue }; // a damaged one does not take the others away
            let outcome = ended_as(run.text("outcome"));
            let session = |one: &Table| {
                let line = line_of(tables::text(one, "line"), LINE);
                let line = if line.is_empty() { tables::text(one, "outcome").into() } else { line };
                json!({"agent": tables::text(one, "agent"), "line": line, "cost_usd": one.get("cost_usd")})
            };
            let (started, sessions) = (iso_or_empty(run.text("started")), tables::get::<Vec<Table>>(run.table(), "sessions"));
            let one = json!({
                "constellation": name, "started": started, "ended": iso(run.text("ended")), "outcome": outcome,
                "line": run_line(run.table(), LINE), "cost_usd": run.table().get("cost_usd"), "sessions": sessions.iter().map(session).collect::<Vec<_>>(),
            });
            found.push((false, started, one));
        }
    }
    found.extend(supervised(computer, routines).unwrap_or_default()); // a damaged note does not take the others away
    found.sort_by(|one, other| (other.0, &other.1).cmp(&(one.0, &one.1)));
    Ok(found.into_iter().take(RUNS_SHOWN).map(|(_, _, one)| one).collect())
}

/// The last time of the supervisor, as a run of the page: its report has a line for each part.
fn supervised(computer: &Computer, routines: &[Routine]) -> Result<Option<(bool, String, Value)>> {
    let Some(repo) = routines.first().map(Routine::repo) else { return Ok(None) };
    let (on, watch) = supervisor::seen(computer, repo, || Watch::of(computer, repo));
    let Some(watch) = watch? else { return Ok(None) };
    let time = |second: i64| Timestamp::from_second(second).map(|moment| moment.to_string()).unwrap_or_default();
    let ended = watch.ended.filter(|_| !on);
    let spent = watch.spent(computer, repo, None, on.then(|| Timestamp::now().as_second()));
    let parts = watch.report.map(|report| report.parts());
    let said = |line: &String| json!({"agent": "supervisor", "line": line_of(line, LINE), "cost_usd": null});
    let teams = Sent::of(computer, repo)?.teams.into_iter().filter(|team| team.watch == watch.started);
    let teams = teams.map(|team| team.line(computer)).collect::<Result<Vec<_>>>()?;
    let sessions: Vec<Value> = parts.iter().flatten().cloned().chain(teams).map(|line| said(&line)).collect();
    let reported = if parts.is_some() { "It reported." } else { "No report yet." };
    let line = format!("{reported} {}", spent.sentence());
    let started = time(watch.started);
    let one = json!({
        "constellation": "supervisor", "started": started, "ended": ended.map(time),
        // One that was killed noted no end, and nobody knows when it stopped.
        "outcome": if on { "running" } else if ended.is_some() { "ok" } else { "failed" }, "line": line,
        "cost_usd": spent.whole().map(runs::cents), "sessions": sessions,
    });
    Ok(Some((on, started, one)))
}

/// How a run ended, in the three words of the page.
fn ended_as(outcome: &str) -> &'static str {
    match outcome {
        "success" => "ok",
        "blocked" | "budget" | "paused" => "blocked",
        _ => "failed",
    }
}

/// What the card of the constellation `name` says beside its times: how its last run ended, and what it did in the last
/// 24 hours. Its copies count as it.
fn lately(computer: &Computer, routines: &[Routine], name: &str, report: &[Value]) -> Result<(Value, Value)> {
    let is_it = |routine: &&Routine| {
        let Some(own) = routine.constellation().map(slug) else { return false };
        let original = routine.copy().and_then(|letter| own.strip_suffix(&format!("-{letter}")));
        original.unwrap_or(&own) == name
    };
    let (mut last, mut sessions, mut names): (Option<(String, Value)>, usize, Vec<String>) = (None, 0, vec![name.into()]);
    for routine in routines.iter().filter(is_it) {
        names.extend(routine.constellation().map(slug));
        let folders = runs::of(computer, routine.id());
        for folder in &folders[folders.len().saturating_sub(RUNS_SHOWN)..] {
            let Ok(Some(run)) = runs::record(folder) else { continue }; // a damaged one does not take the others away
            // Each session by its own time: a long run began before the day, and its last sessions are of it.
            let of_today = |one: &&Table| ["started", "ended"].iter().any(|key| is_recent(tables::text(one, key)));
            sessions += tables::get::<Vec<Table>>(run.table(), "sessions").iter().filter(of_today).count();
            let Some(ended) = iso(run.text("ended")) else { continue };
            if last.as_ref().is_none_or(|(before, _)| ended > *before) {
                let (outcome, line) = (ended_as(run.text("outcome")), run_line(run.table(), LINE));
                last = Some((ended.clone(), json!({"ended": ended, "outcome": outcome, "line": line})));
            }
        }
    }
    let items = report.iter().filter(|part| names.iter().any(|one| part["constellation"] == one.as_str()));
    let merged = items.filter_map(|part| part["items"].as_array()).flatten().filter(|item| item["state"] == "merged").count();
    Ok((last.map_or(Value::Null, |(_, one)| one), json!({"sessions": sessions, "merged": merged})))
}

/// An agent that a new constellation can have. The text of an agent starts with what it is for: "You keep …".
fn crew(routine: &Routine) -> Option<Value> {
    let (id, about) = (slug(routine.agent()?), line_of(routine.text("about"), LINE));
    let does = about.strip_prefix("You ").filter(|rest| !rest.starts_with("are ")).unwrap_or(&about);
    let can = Some(routine.text("can")).filter(|can| !can.is_empty()).unwrap_or("code");
    Some(json!({"id": id, "can": can, "does": capital(does)}))
}

// --- the talks -----------------------------------------------------------------

/// What a person and an agent said to each other on the page, as its loop keeps it.
#[derive(Deserialize)]
struct Talk {
    id: String,
    made: f64,
    status: String,
    /// "job" for one about a job, and "" for an interview about a milestone.
    #[serde(default)]
    kind: String,
    #[serde(default)]
    about: Value,
    #[serde(default)]
    wish: Value,
    #[serde(default)]
    count: Value,
    #[serde(default)]
    ask: Value,
    draft: Option<Draft>,
    #[serde(default)]
    said: Value,
    #[serde(default)]
    why: String,
}

/// The milestone that an interview led to.
#[derive(Deserialize)]
struct Draft {
    short: String,
    plain: String,
    title: String,
    outcome: String,
    due: Value,
    done_when: Vec<String>,
    in_scope: Vec<String>,
    #[serde(default)]
    out_of_scope: Vec<String>,
    #[serde(default)]
    decisions: Vec<String>,
    #[serde(default)]
    limits: Vec<String>,
    #[serde(default)]
    how_to_work: Vec<String>,
    #[serde(default)]
    branch: String,
    #[serde(default)]
    next: String,
    #[serde(default)]
    ask: String,
}

/// The talks of one repository as `state.json` has them: the interviews, the oldest first, and what was said about each
/// job, by the id of the job.
pub fn shown_talks(computer: &Computer, repo: &str) -> Result<(Vec<Value>, BTreeMap<String, Value>)> {
    let mut found = Vec::new();
    for file in files::with_ending(&computer.state.join("page").join(repo).join("talks"), "json") {
        let Some(table) = files::object(&file)? else { continue }; // it ended since
        found.push(serde_json::from_value::<Talk>(Value::Object(table)).map_err(|error| base::Fault::at(&file, error))?);
    }
    found.sort_by(|one, other| one.made.total_cmp(&other.made));
    let (jobs, interviews): (Vec<Talk>, Vec<Talk>) = found.into_iter().partition(|talk| talk.kind == "job");
    let said = |talk: Talk| (talk.id, json!({"say": talk.said, "thinking": talk.status == "thinking", "why": talk.why}));
    Ok((interviews.iter().filter(|talk| talk.kind.is_empty()).map(Talk::shown).collect(), jobs.into_iter().map(said).collect()))
}

impl Talk {
    fn shown(&self) -> Value {
        let ask = if self.status == "asking" { &self.ask } else { &Value::Null };
        let draft = self.draft.as_ref().filter(|_| ["draft", "done"].contains(&self.status.as_str()));
        json!({
            "id": self.id, "about": self.about, "wish": self.wish, "status": self.status, "count": self.count, "ask": ask,
            "draft": draft.map(Draft::shown), "why": self.why,
        })
    }
}

impl Draft {
    fn shown(&self) -> Value {
        let plain = |lines: &[String]| lines.iter().map(|line| plain_text(line)).collect::<Vec<_>>();
        // A part of its own, so that each page shows it.
        let way = [("Collected on", &self.branch), ("Then into", &self.next), ("Ask me to merge", &self.ask)];
        let way: Vec<String> = way.iter().filter(|(_, value)| !value.is_empty()).map(|(key, value)| format!("{key}: {value}")).collect();
        let parts = [
            ("Branch", &way),
            ("In scope", &self.in_scope),
            ("Out of scope", &self.out_of_scope),
            ("Decisions", &self.decisions),
            ("Limits", &self.limits),
            ("How to work", &self.how_to_work),
        ];
        let part = |(name, lines): (&str, &Vec<String>)| (!lines.is_empty()).then(|| json!({"name": name, "lines": plain(lines)}));
        json!({
            "short": self.short, "plain": self.plain, "done_when": plain(&self.done_when), "due": self.due, "tasks": self.in_scope.len(),
            "title": self.title, "outcome": plain_text(&self.outcome), "parts": parts.into_iter().filter_map(part).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn a_schedule_and_the_work_of_an_agent_are_told() {
        assert_eq!(split_zone("Mon..Fri 22:00 Europe/Rome"), ("Mon..Fri 22:00", "Europe/Rome"));
        assert_eq!(split_zone("Mon 22:00"), ("Mon 22:00", ""));
        let task = |number: u64, by: &str| Task {
            branch: String::new(),
            agents: Vec::new(),
            number,
            title: "The list".into(),
            state: "in-progress".into(),
            url: format!("u{number}"),
            by: by.into(),
            mark: None,
        };
        let tasks = [task(4, ""), task(5, "Vega"), task(6, "Mira")];
        assert_eq!(doing("code", "builder", &tasks, "", "Vega"), ("Works on #5: The list".into(), "u5".into()));
        assert_eq!(doing("review", "builder", &tasks, "", "Vega"), ("Looks for work to review.".into(), String::new()));
        assert_eq!(doing("code", "builder", &tasks, "x", "Vega").0, "Looks for its next task.");
    }

    #[test]
    fn today_counts_each_session_by_its_own_time_those_of_a_copy_and_the_merged_changes() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = computer(folder.path());
        let routine = |value: Value| Routine(value.as_object().cloned().expect("a table"));
        let squad = routine(json!({"id": "demo-squad", "repo": "demo", "constellation": "squad"}));
        let copy = routine(json!({"id": "demo-squad-b", "repo": "demo", "constellation": "squad-b", "copy": "b"}));
        let ago = |hours: i64| (Timestamp::now() - jiff::SignedDuration::from_hours(hours)).to_string();
        let run = |id: &str, sessions: Value| {
            let one = runs::folder(&computer, id).join("20260101T000000");
            std::fs::create_dir_all(&one).expect("a folder");
            let record = json!({"started": ago(48), "ended": ago(1), "outcome": "success", "sessions": sessions});
            std::fs::write(one.join("meta.json"), record.to_string()).expect("a record");
        };
        let session = |started: i64, ended: i64| json!({"agent": "zoe", "started": ago(started), "ended": ago(ended)});
        run("demo-squad", json!([session(47, 46), session(25, 23), session(3, 2)]));
        run("demo-squad-b", json!([session(2, 1)]));
        let report = [json!({"constellation": "squad-b", "items": [{"state": "merged"}, {"state": "in-review"}]})];
        let (last, today) = lately(&computer, &[squad, copy], "squad", &report).expect("counted");
        assert_eq!(today, json!({"sessions": 3, "merged": 1}));
        assert_eq!(last["outcome"], "ok");
    }

    #[test]
    fn a_copy_that_waits_is_told_since_when_and_for_what() {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = computer(folder.path());
        let squad =
            Routine(json!({"id": "demo-squad-b", "repo": "demo", "constellation": "squad-b"}).as_object().cloned().expect("a table"));
        let _runs = base::files::lock(&computer, "demo-squad-b.lock", false).expect("a lock").expect("free");
        let waiting = runs::Waiting { since: "2026-12-26T10:00:00".into(), what: "#5 not free now".into() };
        let way =
            runs::Way::Restless { run: 1, until: "2026-12-26T18:00:00".into(), goal: String::new(), since: String::new(), prefer: vec![] };
        let note = runs::Note { way, started: "2026-12-26T09:00:00".into(), held: None, at_work: None, waiting: Some(waiting) };
        runs::write_note(&computer, squad.id(), &note).expect("a note");
        let shown = running(&computer, &squad, &[], &[], "").expect("an answer").expect("at work");
        assert_eq!(shown["does"], "Waits since 2026-12-26T10:00:00 for #5 not free now.");
    }

    fn computer(folder: &std::path::Path) -> Computer {
        let timer = base::systemd::Systemd { units: folder.join("units"), live: false };
        Computer::at(folder, folder.join("state"), folder.join("config"), timer, vec![])
    }

    fn told(state: &Value) -> Vec<(String, String)> {
        let text = |one: &Value, key: &str| one[key].as_str().unwrap_or("").to_string();
        state["troubles"].as_array().into_iter().flatten().map(|one| (text(one, "text"), text(one, "since"))).collect()
    }

    fn is_time(text: &str) -> bool {
        text.len() == 20 && crate::times::iso(text).as_deref() == Some(text)
    }

    /// The note drops a `_` that opens or closes a word, and cuts a long text. Each once made the fault show twice, one time
    /// without a time.
    #[test]
    fn a_noted_fault_shows_once_with_its_time_however_the_note_changed_its_text() {
        let long = format!("This page is not brought up to date: {}", "word ".repeat(100));
        for said in ["Damaged: /tmp/s-_abc/x", "Damaged: /tmp/s-abc_/x", "`a` **b**", &long] {
            let made = tempfile::tempdir().expect("a folder");
            let computer = computer(made.path());
            trouble::note(&computer, "demo", "build", said, None).expect("a note");
            let found = told(&small(&computer, "demo", "acme/demo", said).expect("a state"));
            assert!(found.len() == 1 && is_time(&found[0].1), "{said}: {found:?}");
        }
    }

    #[test]
    fn a_trouble_with_no_known_start_keeps_the_time_when_it_was_first_seen() {
        let made = tempfile::tempdir().expect("a folder");
        let computer = computer(made.path());
        let file = computer.state.join("page/demo/trouble.json");
        files::write_whole(&file, r#"{"a": {"text": "No start."}, "b": {"text": "No time.", "since": "soon"}}"#).expect("a note");
        let small = || told(&small(&computer, "demo", "acme/demo", "Not noted.").expect("a state"));
        let first = small();
        assert!(first.len() == 3 && first.iter().all(|(_, since)| is_time(since)), "{first:?}");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        assert_eq!(small(), first);
        let whole = troubles(&computer, "demo", "acme/demo", &[]).expect("the troubles");
        assert!(whole.len() == 2 && whole.iter().all(|one| one["since"] == first[0].1.as_str()), "{whole:?}");
    }

    #[test]
    fn news_is_marked_with_its_name_and_a_stop_is_not() {
        let made = tempfile::tempdir().expect("a folder");
        let computer = computer(made.path());
        trouble::news(&computer, "demo", "settings-taken", "This computer took them.", 3).expect("a note");
        trouble::note(&computer, "demo", "build", "No state.", None).expect("a note");
        let troubles = troubles(&computer, "demo", "acme/demo", &[]).expect("the troubles");
        let mut marked: Vec<_> = troubles.iter().map(|one| (one["text"].as_str(), one["news"].as_str())).collect();
        marked.sort();
        assert_eq!(marked, [(Some("No state."), None), (Some("This computer took them."), Some("settings-taken"))]);
    }

    /// The picture of a question and what was said about a job come from this computer. An id and an address stay, also
    /// where they hold a hidden word, and a line that only begins like an address does not.
    #[test]
    fn each_free_text_leaves_clean_and_no_id_changes() {
        let made = tempfile::tempdir().expect("a folder");
        let computer = computer(made.path());
        let write = |name: &str, text: String| {
            let path = made.path().join(name);
            std::fs::create_dir_all(path.parent().expect("a folder above")).expect("a folder");
            std::fs::write(path, text).expect("a file");
        };
        let place = "kind = \"here\"\n[private]\nhide = [\"zofia\"]\n[box]\nkind = \"bwrap\"\n[limits]\nhours = 5\n";
        write("config/places/near.toml", place.into());
        for (name, mode) in [("config/places", 0o700), ("config/places/near.toml", 0o600)] {
            std::fs::set_permissions(made.path().join(name), std::fs::Permissions::from_mode(mode)).expect("a private file");
        }
        let words = "Ran as zofia.";
        let picture = json!({"task": 4, "title": "A picture", "text": words, "kind": "image", "file": format!("{}.png", "a".repeat(64)),
                             "at": seconds_now(), "by": "zofia-squad", "asked": true});
        write("state/page/demo/media/index.json", json!({"m1": picture}).to_string());
        let job = jobs::store::Job { id: "j00000001".into(), repo: "demo".into(), ..Default::default() };
        write("state/jobs/j00000001/job.json", serde_json::to_string(&job).expect("a record"));
        let talk = json!({"id": "j00000001", "made": 1.0, "status": "done", "kind": "job", "why": format!("{}: Is a directory", made.path().display())});
        write("state/page/demo/talks/j00000001.json", talk.to_string());
        let line = "https://github.com/acme/demo/pull/3 ran as zofia";
        let row = json!({"id": "zofia-1", "url": "https://x/zofia", "line": line});
        write("state/page/demo/results.json", json!([row]).to_string());
        let ask = json!({"id": "issue-5", "media": "m1"}).as_object().cloned().expect("a question");
        let known = Known { asks: vec![ask], ..Known::default() };
        let state = build(&computer, "demo", "acme/demo", &known, Depth::Whole).expect("a state");
        assert_eq!(state["asks"][0]["media"]["alt"], "A picture. Ran as [hidden].");
        assert_eq!(state["jobs"][0]["why"], "[a folder of this computer]: Is a directory");
        let result = &state["results"][0];
        assert_eq!((&result["id"], &result["url"]), (&json!("zofia-1"), &json!("https://x/zofia")));
        assert_eq!(result["line"], "https://github.com/acme/demo/pull/3 ran as [hidden]");
    }

    #[test]
    fn an_agent_is_told_by_what_it_does() {
        let does = |about: &str| {
            let table = json!({"agent": "Max", "about": about});
            crew(&Routine(table.as_object().cloned().expect("a table"))).expect("an agent")["does"].clone()
        };
        assert_eq!(
            (does("You keep the docs."), does("You are the one."), does("")),
            (json!("Keep the docs."), json!("You are the one."), json!(""))
        );
    }
}

#[cfg(test)]
mod copy_tests {
    use super::*;

    #[test]
    fn a_copy_and_its_original_each_show_the_task_that_their_own_agent_took() {
        let task = |number: u64, agents: &[&str]| Task {
            number,
            title: format!("Task {number}"),
            state: "in-progress".into(),
            url: format!("https://github.com/me/app/issues/{number}"),
            by: String::new(),
            mark: None,
            branch: String::new(),
            agents: agents.iter().map(ToString::to_string).collect(),
        };
        let tasks = [task(5, &["builder"]), task(6, &["builder-b"])];
        let shown = |agent: &str| doing("code", agent, &tasks, "", "pc").0;
        assert_eq!((shown("builder"), shown("builder-b")), ("Works on #5: Task 5".into(), "Works on #6: Task 6".into()));
        assert_eq!(shown("builder-c"), "Looks for its next task.");
        // Where no branch says whose it is, the guess stays.
        assert_eq!(doing("code", "builder-c", &[task(7, &[])], "", "pc").0, "Works on #7: Task 7");
    }
}
