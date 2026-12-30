//! What `pulsar list`, `logs` and `status` show.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base::repository::Clone;
use base::routines::{self, Routine};
use base::supervisor::{self, Filed, Sent, Watch};
use base::text::{cut, json, plain_line};
use base::{Computer, Fault, Result, Table, files, limit, local, pause, programs, runs, set, tables, trouble};
use github::branches::{self, Look};
use github::data::Milestone;
use github::lines::marks;
use github::milestones::is_bucket;
use github::{Gh, Policy};
use jiff::Timestamp;
use page::Age;
use page::overview::{self, Ask, Kind, Overview, Repo};
use page::secret;
use page::setup::Setup;
use run::waiting::Tasks;
use serde_json::Value;
use session::agent;

fn or<'a>(text: &'a str, otherwise: &'a str) -> &'a str {
    if text.is_empty() { otherwise } else { text }
}

/// How the last run of a routine ended.
fn last(computer: &Computer, routine: &Routine) -> Result<String> {
    let last = runs::last(computer, routine.id())?;
    Ok(last.map_or_else(|| "never ran".into(), |last| format!("{} at {}", last.text("outcome"), last.text("started"))))
}

pub fn list(computer: &Computer) -> Result<()> {
    for routine in routines::all(computer) {
        let schedule = routine.text("schedule");
        let state = match () {
            () if pause::on(computer, routine.repo()) => "pau",
            () if routine.enabled() && !schedule.is_empty() => "on ",
            () => "off",
        };
        computer.tell(format!("{state} {:30} {:32} last: {}", routine.id(), or(schedule, "(manual)"), last(computer, &routine)?));
    }
    Ok(())
}

pub fn logs(computer: &Computer, id: &str, most: usize) -> Result<()> {
    let known = routines::load(computer, id);
    let all = if id.contains('/') { Vec::new() } else { runs::of(computer, id) };
    // The history of a copy stays after the copy is gone.
    if all.is_empty() {
        known?;
    }
    for run in &all[all.len().saturating_sub(most)..] {
        let name = run.file_name().unwrap_or_default().to_string_lossy();
        let Some(record) = runs::record(run)? else {
            computer.tell(format!("{name}  (running or interrupted)"));
            continue;
        };
        computer.tell(format!("{name}  {:12} session {}", record.text("outcome"), or(record.text("session_id"), "-")));
        for line in Some(record.text("summary")).filter(|text| !text.is_empty()).into_iter().flat_map(|text| text.split('\n')) {
            computer.tell(format!("    {}", plain_line(line)));
        }
    }
    computer.tell(format!("\nrun records: {}", runs::folder(computer, id).display()));
    Ok(())
}

/// What the agents run with now. A setting on a branch does nothing until it is merged, and nothing else says so.
pub fn status(computer: &Computer, repo: &str) -> Result<()> {
    let done = team(computer, repo).and_then(|()| supervised(computer, repo));
    // At the end: what was asked above can have got an answer. A fault above is often this silence, and the line says so.
    let silent = programs::silent(computer);
    if let Some(since) = silent.iter().map(|(_, since)| *since).min() {
        let programs: Vec<String> = silent.iter().map(|(program, _)| format!("`{program}`")).collect();
        let since = limit::words(since);
        computer.tell(format!("\nGitHub does not answer: no word to {} since {since}. The next run asks again", programs.join(" and ")));
    }
    done
}

/// What the supervisor of this repository reported, or until when it is on.
fn supervised(computer: &Computer, repo: &str) -> Result<()> {
    let (running, watch) = supervisor::seen(computer, repo, || Watch::of(computer, repo));
    let Some(watch) = watch? else { return Ok(()) };
    let until = Timestamp::from_second(watch.ends).map(limit::words).unwrap_or_default();
    let over = !running || supervisor::is_off(computer, repo);
    computer.tell(if over { "\nsupervisor: off".to_string() } else { format!("\nsupervisor: on until {until}") });
    if let Some(why) = &watch.stopped {
        computer.tell(format!("  {why}"));
    }
    for one in Filed::all(computer, repo)?.iter().filter(|one| one.at >= watch.started) {
        if let Some(number) = one.number {
            computer.tell(format!("  filed #{number}: {}", plain_line(&one.title)));
        }
    }
    for part in watch.report.iter().flat_map(|report| report.parts()) {
        computer.tell(format!("  {}", plain_line(&part)));
    }
    for team in Sent::of(computer, repo)?.teams.iter().filter(|team| team.watch == watch.started) {
        computer.tell(format!("  {}", plain_line(&team.line(computer)?)));
    }
    // A session has some time to end after `off`, and it still counts.
    let now = running.then(|| Timestamp::now().as_second());
    computer.tell(format!("  {}", watch.spent(computer, repo, None, now).sentence()));
    Ok(())
}

fn team(computer: &Computer, repo: &str) -> Result<()> {
    // A setup that failed after its merge made no routine yet, and its reason is all there is to say.
    let setup = trouble::under(computer, repo, "setup");
    if !setup.is_empty() {
        computer.tell(&setup);
        if routines::of(computer, repo).is_empty() {
            return Ok(());
        }
    }
    let here = routines::by_id(computer, repo)?;
    let url = here.values().next().map_or("", |routine| routine.text("url"));
    // After a silence, `status` asks once: each try could take as long again.
    let mut asking = computer.without_github();
    asking.as_fetched = false;
    if !programs::silent(computer).is_empty() {
        asking.fetch_retries.clear();
    }
    let clone = Clone::open(&asking, repo, url)?;
    let paused = if pause::on(computer, repo) { "paused" } else { "not paused" };
    computer.tell(format!("{repo}: {paused}. Your team, with the settings of `{}`:", clone.default));
    for routine in here.values() {
        if let Some(name) = routine.constellation() {
            constellation(computer, routine, name)?;
        }
    }
    match agent::named("").and_then(|agent| limit::wait(computer, &agent.account(computer, repo)?)) {
        Ok(Some(wait)) => {
            // The person reads an end that they did not read before, so the line says why.
            let back = if wait.jumped {
                ". The clock of this computer went back since then: if it is wrong now, set it, or `pulsar resume` ends the wait"
            } else {
                ""
            };
            computer.tell(format!("its account waits until {}: a session reached the usage limit{back}", limit::words(wait.until)));
        }
        Ok(None) => {}
        Err(fault) => computer.warn(fault.to_string()),
    }
    ready_tasks(computer, repo, url, &clone);
    goals(computer, repo, &clone);
    if let Some(goal) = page::first_goal(computer, repo, url) {
        let since = goal.since.as_deref().and_then(|since| since.parse().ok());
        let since = since.map_or_else(String::new, |since| format!(" Since {}.", limit::words(since)));
        let old = if goal.old { " GitHub does not answer, so this is old." } else { "" };
        computer.tell(format!("\n{}{since}{old}", goal.text));
    }
    let changed: Vec<String> =
        set::all(computer, repo)?.iter().filter(|one| !one.is_usual()).map(|one| format!("  {}", one.line(": ", " "))).collect();
    if !changed.is_empty() {
        computer.tell(format!("\nset on this machine only, in {}:\n{}", local::path(computer, repo).display(), changed.join("\n")));
    }
    if Setup::read(computer).is_ok_and(|page| page.is_some_and(|page| page.shows(repo))) {
        let lack = secret::lack(computer);
        if !lack.is_empty() {
            computer.tell(format!("\nThe control page is not brought up to date: {lack}"));
        }
    }
    let (said, asked) = trouble::from_the_page(computer, repo);
    if !said.is_empty() {
        computer.tell(format!("\n{said}"));
    }
    if !asked.is_empty() {
        let log = computer.state.join("page").join(repo).join("requests.log");
        computer.tell(format!("\nthe last requests from the control page (all: {}):\n  {}", log.display(), asked.join("\n  ")));
    }
    match waiting(computer, &clone) {
        Err(fault) => computer.tell(format!("\nopen pull requests: not read, {}", fault.first_line())),
        Ok(waiting) if waiting.is_empty() => computer.tell("\nno setting waits in an open pull request"),
        Ok(waiting) => waiting.iter().for_each(|text| computer.tell(text)),
    }
    Ok(())
}

/// The most time that `status --all` waits for GitHub.
const GITHUB: Duration = Duration::from_secs(20);

/// What needs the person now, then how each repository works.
pub fn all(computer: &Computer) -> Result<()> {
    let program = std::env::current_exe().map_err(|error| Fault::new(format!("pulsar does not find its own program: {error}")))?;
    computer.tell(said(&overview::look(computer, &Ask { program: &program, within: GITHUB })));
    Ok(())
}

fn said(all: &Overview) -> String {
    let since = |since: Option<Timestamp>| since.map_or_else(String::new, |since| format!(", since {}", limit::words(since)));
    let old: Vec<&str> = all.repos.iter().filter(|repo| repo.questions != Age::Current).map(|repo| repo.name.as_str()).collect();
    let whole = old.is_empty() && all.unread.is_empty() && all.repos.iter().all(|repo| repo.faults.is_empty());
    let first = match all.needs.len() {
        0 if all.repos.is_empty() && all.unread.is_empty() => "Nothing needs you: no repository has a routine on this computer.".into(),
        0 if whole => "Nothing needs you.".into(),
        0 => "Nothing that this computer could read needs you.".into(),
        1 => "1 thing needs you:".into(),
        many => format!("{many} things need you:"),
    };
    let mut out = vec![first];
    for need in &all.needs {
        let what = match need.kind {
            Kind::Paused => "paused",
            Kind::Settings => "settings wait for your yes",
            Kind::Stopped => "stopped",
            Kind::Question => "a question",
        };
        out.push(format!("\n{}: {what}{}\n  {}\n  next: {}", need.repo, since(need.since), need.text, need.next));
    }
    if !all.repos.is_empty() {
        out.push(String::new());
        out.extend(all.repos.iter().map(works));
    }
    out.extend(all.unread.iter().map(|path| format!("not read: {path} is damaged: `pulsar sync` in its repository writes it again")));
    if !old.is_empty() {
        out.push(format!("No new answer of GitHub for {}, so questions there can be old or missing.", old.join(", ")));
    }
    if !all.news.is_empty() {
        out.push("\nnews:".into());
        out.extend(all.news.iter().map(|news| format!("  {}: {}{}", news.repo, news.text, since(news.since))));
    }
    out.join("\n")
}

/// One line for one repository.
fn works(repo: &Repo) -> String {
    let mut parts = vec![format!("{} of {} constellations on", repo.on, repo.constellations)];
    if repo.paused {
        parts.push("paused".into());
    }
    if let Some(until) = repo.waits_until {
        parts.push(format!("its account waits until {}", limit::words(until)));
    }
    if !repo.at_work.is_empty() {
        parts.push(format!("at work: {}", repo.at_work.join(", ")));
    }
    parts.extend(repo.faults.iter().map(|fault| format!("not read: {fault}")));
    format!("{}: {}", repo.name, parts.join(", "))
}

/// The branch of each open goal, the same facts that the control page shows.
fn goals(computer: &Computer, repo: &str, clone: &Clone) {
    let gh = Gh::at(&clone.folder);
    let read = Policy::accepted(computer, &gh, clone).and_then(|policy| Ok((policy, gh.all::<Milestone>("/milestones?state=open")?)));
    let (policy, mut open) = match read {
        Ok(read) => read,
        Err(fault) => return computer.tell(format!("\nthe branches of the goals: not read, {}", fault.first_line())),
    };
    open.retain(|one| !is_bucket(&one.title));
    let usual = branches::usual(routines::of(computer, repo).iter().map(|routine| routine.text("target")));
    let look = Look { computer, clone, gh: &gh, policy: &policy, usual: &usual };
    for (at, (number, way)) in look.at(&open).into_iter().enumerate() {
        if at == 0 {
            computer.tell("\nthe goals, change one with `pulsar milestone way <number>`:");
        }
        let title = open.iter().find(|one| one.number == number).map_or_else(String::new, |one| plain_line(&one.title));
        computer.tell(format!("  #{number} {}: {}", cut(&title, 50), way.sentence()));
    }
}

/// How many tasks wait for each line, and those with a label that no constellation takes now. A team without lines has no such line.
fn ready_tasks(computer: &Computer, repo: &str, url: &str, clone: &Clone) {
    let here = routines::of(computer, repo);
    let mut there: Vec<(String, String)> = Vec::new(); // each mark once, with the name of its line
    for line in here.iter().flat_map(Routine::lines) {
        match there.iter_mut().find(|(mark, _)| *mark == line.mark) {
            Some((_, name)) => *name = line.name,
            None => there.push((line.mark, line.name)),
        }
    }
    if there.is_empty() {
        return;
    }
    let gh = Gh::at(&clone.folder);
    let count = Policy::accepted(computer, &gh, clone)
        .and_then(|policy| Tasks { computer, clone, repo, url, gh: &gh, policy: &policy }.waiting(None, |_| true));
    let count = match count {
        Ok(count) => count,
        Err(fault) => return computer.tell(format!("\nthe tasks of each line: not read, {}", fault.first_line())),
    };
    let of = |(mark, name): &(String, String)| format!("{} for {name}", count.get(mark).unwrap_or(&0));
    computer.tell(format!("\nready tasks: {}", there.iter().map(of).collect::<Vec<_>>().join(", ")));
    let taken = marks(here.iter().filter(|routine| routine.enabled()));
    for (mark, waiting) in count.iter().filter(|(mark, _)| !mark.is_empty() && !taken.contains(*mark)) {
        computer.tell(format!("{waiting} with the label {mark} wait: no constellation that is on takes them"));
    }
}

fn constellation(computer: &Computer, routine: &Routine, name: &str) -> Result<()> {
    let number = |routine: &Routine, key: &str| tables::get::<Option<i64>>(&routine.0, key).unwrap_or(1);
    // A run that left no record is the last one. So nothing may be said of an older run as the last.
    let unrecorded = no_record(computer, routine)?;
    let last = match &unrecorded {
        Some(_) => String::new(),
        None => match last(computer, routine)? {
            never if never == "never ran" => format!(", {never}"),
            ran => format!(", last {ran}"),
        },
    };
    computer.tell(format!(
        "\n{name}: {}, {}, {} run(s), {} round(s){last}",
        if routine.enabled() { "on" } else { "off" },
        or(routine.text("schedule"), "started by hand"),
        number(routine, "runs"),
        number(routine, "max_rounds")
    ));
    if let Some(folder) = unrecorded {
        computer.tell(format!(
            "  its last run left no record: see that the disk of {} has free space, then `pulsar run {}`",
            folder.display(),
            routine.id()
        ));
    } else if let Some(why) = why_not_started(computer, routine)? {
        computer.tell(format!("  its last run did not start: {why}. When that is repaired: `pulsar run {}`", routine.id()));
    }
    let lines = routine.lines();
    if !lines.is_empty() {
        let mark = |mark: &str| if mark.is_empty() { String::new() } else { format!(", for tasks with the label {mark}") };
        let said: Vec<String> = lines.iter().map(|line| format!("{}: {}{}", line.name, line.agents.join(", "), mark(&line.mark))).collect();
        computer.tell(format!("  {}. Only a line with a ready task runs", said.join("; ")));
    }
    for step in routines::members(computer, routine)? {
        let agent = routines::in_constellation(computer, &step, name);
        let method = agent.text("method");
        let who = format!("{}{}{method}", agent.agent().unwrap_or(""), if method.is_empty() { "" } else { ":" });
        computer.tell(format!(
            "  {who:24} {}, effort {}, {} min, {} task(s)",
            or(agent.text("model"), "default model"),
            or(agent.text("effort"), "default"),
            number(&agent, "max_minutes"),
            number(&agent, "max_tasks")
        ));
    }
    if let Some(active) = runs::active(computer, routine)? {
        let plan = runs::planned_end(computer, routine.id(), &active)?;
        let plan = if plan.is_empty() { plan } else { format!(". {name} {plan}") };
        let waits = tables::text(&active, "waiting_for");
        let since = tables::text(&active, "waiting_since");
        // `held`: a usage limit or a failed pass holds the run back, so nothing of it is at work.
        computer.tell(match (waits, tables::text(&active, "held")) {
            ("", "") => format!("  at work: {}{plan}", or(tables::text(&active, "agent"), "it starts")),
            ("", held) => format!("  no session starts: {held}{plan}"),
            _ => format!("  waits since {since} for {waits}{plan}"),
        });
    }
    Ok(())
}

/// Why the last run did not start, when nothing runs now. A run that starts takes it away.
fn why_not_started(computer: &Computer, routine: &Routine) -> Result<Option<String>> {
    let Some(last) = runs::last(computer, routine.id())? else { return Ok(None) };
    if last.text("outcome") != "preflight-failed" || runs::active(computer, routine)?.is_some() {
        return Ok(None);
    }
    let why = last.text("summary").lines().next().unwrap_or("");
    Ok((!why.is_empty()).then(|| plain_line(why).trim_end_matches('.').to_string()))
}

/// The folder of the last run, when nothing runs and it holds nothing. The record of a run of a constellation is all that its
/// folder holds, so this one could not be written. A full disk is the usual reason, and then no other note can say it.
fn no_record(computer: &Computer, routine: &Routine) -> Result<Option<PathBuf>> {
    let Some(folder) = runs::of(computer, routine.id()).pop() else { return Ok(None) };
    let empty = |folder: &Path| std::fs::read_dir(folder).is_ok_and(|mut inside| inside.next().is_none());
    if !empty(&folder) || runs::active(computer, routine)?.is_some() {
        return Ok(None);
    }
    // A run that just began holds this lock before it has its note.
    let free = files::lock(computer, &format!("{}.lock", routine.id()), false)?.is_some();
    // It can have ended with its record since the first look.
    Ok((free && empty(&folder)).then_some(folder))
}

/// What of a repository binds the agents of everybody.
const SHARED: [&str; 4] = [".skills/pulsar/config.toml", ".skills/pulsar/RULES.md", ".skills/pulsar/STANDARDS.md", ".skills/pulsar/notes"];

/// The open pull requests of trusted people that change a setting: what each changes against its own start, where the default
/// branch differs still.
fn waiting(computer: &Computer, clone: &Clone) -> Result<Vec<String>> {
    let pulls = base::github::all(&clone.folder, "repos/{owner}/{repo}/pulls?state=open")?;
    let policy = Policy::accepted(computer, &Gh::at(&clone.folder), clone).unwrap_or_default(); // without GitHub's answer nobody is trusted
    let mut out = Vec::new();
    for pull in pulls.iter().filter(|pull| policy.trust.strange(pull).is_none()) {
        let head = pull["head"]["sha"].as_str().unwrap_or("");
        if head.is_empty() || head.starts_with('-') {
            continue; // an option for git is no commit
        }
        let start = clone.git(&["merge-base", &clone.main(), head]).text();
        if start.is_empty() {
            continue;
        }
        let changed = clone.git(&[&["diff", "--name-only", &start, head, "--"], &SHARED[..]].concat()).text();
        let lines: Vec<String> = changed.lines().flat_map(|path| changes(clone, path, &start, head)).collect();
        if !lines.is_empty() {
            let title: String = plain_line(pull["title"].as_str().unwrap_or("")).chars().take(60).collect();
            let (number, url) = (&pull["number"], pull["html_url"].as_str().unwrap_or(""));
            out.push(format!("\nnot in use yet, #{number} is not merged: {title}  {}\n  {}", plain_line(url), lines.join("\n  ")));
        }
    }
    Ok(out)
}

fn changes(clone: &Clone, path: &str, start: &str, head: &str) -> Vec<String> {
    let at = |commit: &str| settings_in(path, clone.show(commit, path));
    let (before, after, live) = (at(start), at(head), at(&clone.main()));
    let mut keys: Vec<&String> = before.keys().chain(after.keys()).collect();
    keys.sort();
    keys.dedup();
    let short = path.strip_prefix(".skills/pulsar/").unwrap_or(path);
    let said = |value: Option<&Value>| value.map_or_else(|| "(not set)".into(), json);
    let line = |key: &String| {
        let (old, new) = (live.get(key), after.get(key));
        let news = before.get(key) != new && old != new;
        news.then(|| match key.as_str() {
            "text" => format!("{short}: its text"),
            _ => plain_line(&format!("{short}: {key} {} -> {}", said(old), said(new))),
        })
    };
    keys.into_iter().filter_map(line).collect()
}

/// The settings of one file as name to value. A file of words is the one entry `text`.
fn settings_in(path: &str, bytes: Option<Vec<u8>>) -> BTreeMap<String, Value> {
    fn walk(table: &Table, prefix: &str, flat: &mut BTreeMap<String, Value>) {
        for (key, value) in table {
            match value {
                Value::Object(inner) => walk(inner, &format!("{prefix}{key}."), flat),
                _ => drop(flat.insert(format!("{prefix}{key}"), value.clone())),
            }
        }
    }
    let mut flat = BTreeMap::new();
    let Some(bytes) = bytes else { return flat };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    match tables::parse(&text) {
        Ok(table) if path.ends_with(".toml") => walk(&table, "", &mut flat),
        _ => drop(flat.insert("text".into(), text.into())),
    }
    flat
}
