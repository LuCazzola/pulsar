//! The part of the state that GitHub knows: the questions, the milestones, the tasks, and what came of them. It costs calls, so
//! the last answer is kept in `github.json`, and the page shows it while GitHub does not answer.
//!
//! The page's loop, a refresh of the app and `pulsar status --all` all ask. One lock for each repository lets one of them at
//! a time ask and write `github.json` and `github.note`.
use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use base::computer::seconds_now;
use base::repository::Clone;
use base::text::{cut, json};
use base::version::Version;
use base::{Computer, Fault, Result, Routine, Table, consent, files, lines, routines, runs, tables, team, trouble};
use desk::hands::Hands;
use desk::locks::{Locks, Name};
use github::ask::{Matter, matter};
use github::blocks::{a_question_waits, said};
use github::branches::{self, Look};
use github::collection::Collected;
use github::data::{Issue, Milestone, Pull};
use github::labels::Labels;
use github::milestones::{is_bucket, rank_of};
use github::takeback;
use github::trust::Whose;
use github::waiting::{self, Waiting};
use github::writers::{Writers, comments_of};
use github::{Gh, Policy};
use guard::role::PROTECTED;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::goal::{self, Blocks, Goal, Seen};
use crate::merge_ask::Asker;
use crate::plain::{LINE, words_of};
use crate::report::{Item, Moved, by_whom, items};
use crate::standing::{self, Standing};
use crate::times::{iso, iso_or_empty};
use crate::week::{self, Week};

const MERGED_SHOWN: usize = 20;
const TASKS_SHOWN: usize = 100;
const SAID_SHOWN: usize = 10;
/// So long GitHub is asked again for the replies to a question about the report.
const ASKED_SECONDS: f64 = 7.0 * 86400.0;
/// What GitHub said last is read again after this time, changed or not.
const OLD_SECONDS: f64 = 8.0 * 60.0;
/// After a repository could not be read, the time to the next try.
const AGAIN_SECONDS: f64 = 5.0 * 60.0;
/// Refreshes that are asked within this time make one look at GitHub.
const TOGETHER_SECONDS: f64 = 1.0;

/// Both programs keep it in this form.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Known {
    pub asks: Vec<Table>,
    pub milestones: Vec<Value>,
    pub tasks: Vec<Task>,
    pub merged: Vec<Value>,
    pub methods: Vec<String>,
    pub work: Vec<Item>,
    #[serde(default)]
    pub timezone: String,
    /// What holds the first goal back, as GitHub says it.
    #[serde(default)]
    pub goal: Option<Goal>,
    /// The last week of each goal. None where GitHub did not give it, or an older pulsar wrote.
    #[serde(default)]
    pub(crate) week: Option<Week>,
    /// The `Blocked by` lines that were read, so that the next look asks for the changed ones only.
    #[serde(default)]
    pub(crate) blocks: Blocks,
    /// The orders of the person, and what stands beside their texts.
    #[serde(default)]
    pub(crate) standing: Standing,
}

/// An open issue in one of the states of the work.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub url: String,
    /// The computer that works on it, or "".
    #[serde(default)]
    pub by: String,
    /// The mark of its line. None where no constellation has lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    /// The branch that its work goes to, "" where an older pulsar wrote.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub branch: String,
    /// The agents that have a branch for it: who took it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<String>,
}

/// What GitHub says now. When it does not answer, what it said last, and the page tells the person.
///
/// While another process asks about this repository, this one does not wait, because a GitHub that hangs must hold up no
/// loop. It gives what GitHub said last, and notes that the loop asks again: the other one may have asked too early.
pub fn now(computer: &Computer, repo: &str, url: &str) -> Result<Known> {
    let folder = computer.state.join("page").join(repo);
    let Some(_alone) = hold(&folder, false)? else {
        files::write_whole(&folder.join("github.again"), "")?;
        return Ok(last_said(&folder.join("github.json")));
    };
    asked_now(computer, repo, url)
}

/// Bring the kept answer of GitHub up to date, for a refresh. It waits while another process asks, and asks nothing more
/// when that look began no earlier than this refresh was asked.
pub(crate) fn renew(computer: &Computer, repo: &str, url: &str) -> Result<()> {
    let asked = seconds_now();
    let folder = computer.state.join("page").join(repo);
    let _alone = hold(&folder, true)?;
    let began = files::note(&folder.join("github.note")).get("began").and_then(Value::as_f64);
    // A time in the future is of a clock that went back since.
    if began.is_some_and(|began| (asked - TOGETHER_SECONDS..=seconds_now()).contains(&began)) {
        return Ok(());
    }
    asked_now(computer, repo, url).map(drop)
}

/// The right to ask about one repository. None when another process has it and `wait` is off.
fn hold(folder: &Path, wait: bool) -> Result<Option<File>> {
    files::lock_at(&folder.join("github.lock"), wait)
}

/// Ask and keep the answer. The caller holds the repository's lock.
fn asked_now(computer: &Computer, repo: &str, url: &str) -> Result<Known> {
    let folder = computer.state.join("page").join(repo);
    let (file, note) = (folder.join("github.json"), folder.join("github.note"));
    let began = seconds_now();
    files::remove(&folder.join("github.again"))?;
    match read(computer, repo, url) {
        Ok(known) => {
            files::write_whole(&file, &json(&known))?;
            // Python makes another mark of the runs, so its loop reads GitHub once more.
            files::write_whole(&note, &json(&json!({"at": seconds_now(), "began": began, "runs": runs_mark(computer, repo)})))?;
            trouble::note(computer, repo, "github", "", None)?;
            Ok(known)
        }
        Err(fault) => {
            let mut before = files::note(&note);
            before.insert("failed".into(), seconds_now().into());
            before.insert("began".into(), began.into());
            files::write_whole(&note, &json(&before))?;
            let (full, why) = (routines::full_name(url), fault.first_line());
            let said = format!("This computer cannot read {full}, so the tasks and questions here can be old. {why}");
            trouble::note(computer, repo, "github", &said, None)?;
            Ok(last_said(&file))
        }
    }
}

fn last_said(file: &std::path::Path) -> Known {
    let mut known: Known = serde_json::from_value(Value::Object(files::note(file))).unwrap_or_default();
    // An older pulsar kept questions that no answer could name.
    known.asks.retain(|ask| !tables::text(ask, "head").is_empty());
    let note = files::note(&file.with_extension("note"));
    let time = |key: &str| note.get(key).and_then(Value::as_f64).unwrap_or(0.0);
    if let Some(goal) = &mut known.goal {
        goal.old = time("failed") > time("at");
    }
    known
}

/// How old the questions of the last answer are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    /// GitHub gave them a few minutes ago.
    Current,
    /// GitHub did not answer since, or nobody asked for a while.
    Old,
    /// There is no answer that can be read.
    Never,
}

/// What GitHub said last, and how old that is. It asks nothing.
pub(crate) fn last(computer: &Computer, repo: &str) -> (Known, Age) {
    let folder = computer.state.join("page").join(repo);
    let (file, note) = (folder.join("github.json"), files::note(&folder.join("github.note")));
    let number = |key: &str| note.get(key).and_then(Value::as_f64).unwrap_or(0.0);
    let read = serde_json::from_value::<Known>(Value::Object(files::note(&file)));
    let age = match read {
        Err(_) => Age::Never,
        Ok(_) if seconds_now() - number("at") <= OLD_SECONDS && number("failed") <= number("at") => Age::Current,
        Ok(_) => Age::Old,
    };
    (last_said(&file), age)
}

/// What GitHub said last, for the page's loop, which looks each minute: it asks again only when something changed or the
/// answer is old, and `again` says that something did.
pub(crate) fn kept(computer: &Computer, repo: &str, url: &str, again: bool) -> Result<Known> {
    let folder = computer.state.join("page").join(repo);
    let (file, note) = (folder.join("github.json"), files::note(&folder.join("github.note")));
    let number = |key: &str| note.get(key).and_then(Value::as_f64).unwrap_or(0.0);
    let again = again || folder.join("github.again").exists();
    let due = again
        || !file.exists()
        || tables::text(&note, "runs") != runs_mark(computer, repo)
        || seconds_now() - number("at") > OLD_SECONDS
        || answered_there(computer, repo, &last_said(&file));
    if due && (again || seconds_now() - number("failed") > AGAIN_SECONDS) { now(computer, repo, url) } else { Ok(last_said(&file)) }
}

/// Changes when a session starts or ends, so GitHub is read again after each one. Also after an update.
fn runs_mark(computer: &Computer, repo: &str) -> String {
    let mark = |routine: &Routine| {
        let last = runs::of(computer, routine.id()).pop().and_then(|run| run.file_name().map(|name| name.to_string_lossy().into_owned()));
        let ended = runs::last(computer, routine.id()).ok().flatten().map(|run| run.text("ended").to_string());
        format!("{}:{}:{}", routine.id(), last.unwrap_or_default(), ended.unwrap_or_default())
    };
    let all: Vec<String> = routines::of(computer, repo).iter().map(mark).collect();
    base::text::sha256(format!("{} {}", Version::mine(), all.join(" ")).as_bytes())
}

/// Whether a pull request that waits for the person's merge changed on GitHub: one call for each.
fn answered_there(computer: &Computer, repo: &str, known: &Known) -> bool {
    let gh = Gh::at(computer.state.join("repos").join(repo).join("base"));
    let changed = |ask: &Table| {
        let number = tables::text(ask, "id").strip_prefix("merge-")?.parse::<u64>().ok()?;
        let pull: Pull = gh.get(&format!("/pulls/{number}")).ok()?; // the next look asks again
        Some(pull.state != "open" || pull.head.sha != tables::text(ask, "head"))
    };
    known.asks.iter().filter(|ask| tables::text(ask, "kind") == "merge").any(|ask| changed(ask) == Some(true))
}

fn read(computer: &Computer, repo: &str, url: &str) -> Result<Known> {
    let clone = Clone::open(computer, repo, url)?;
    let gh = Gh::at(&clone.folder);
    let policy = Policy::accepted(computer, &gh, &clone)?;
    let mut open = Open::read(computer, &clone, &gh, &policy, url)?;
    let mut pulls: Vec<Pull> = gh.all("/pulls?state=open")?;
    let is_ours = |pull: &&Pull| policy.whose(pull) == Whose::Collection && pull.base.branch == clone.default;
    let collected: Vec<u64> = pulls.iter().filter(is_ours).map(|pull| pull.number).collect();
    // The questions that cannot be made now. None of them left takes the trouble away.
    let mut unsaid = Vec::new();
    if !collected.is_empty() {
        let declined = files::note(&computer.state.join("page").join(repo).join("declined.json"));
        let work = Collected::of(computer, &clone)?;
        let labels = lines::labels(clone.text(".skills/azimuth/azimuth.toml")?.as_deref());
        let waits = Labels::noted(&labels).name("ready-for-human").to_string();
        let asker = Asker { computer, waits: &waits, clone: &clone, gh: &gh, policy: &policy, work: &work, declined: &declined };
        for number in collected {
            // A question that cannot be made holds back only itself: the rest of the state is told.
            match asker.ask(number) {
                // A merge is the person's own act, so its question is never the work's.
                Ok(ask) => open.asks.extend(ask.and_then(|ask| ask.as_object().cloned()).map(|mut ask| {
                    ask.insert("matter".into(), json!(Matter::Danger));
                    ask
                })),
                Err(fault) => unsaid.push(format!("Pulsar cannot say whether to ask about #{number}: {}", fault.first_line())),
            }
        }
    }
    trouble::note(computer, repo, "merge-question", &unsaid.join(" "), Some(1))?;
    open.asks.sort_by(|one, other| tables::text(one, "asked").cmp(tables::text(other, "asked")));
    let (closed, cut_short) = week::closed(&gh)?;
    let merged = merged(computer, &clone, &gh, &policy, &closed)?;
    let open_pulls = pulls.len();
    pulls.extend(closed);
    let asked = Asked::of(computer, repo);
    let numbers = asked.numbers();
    let mut answered = Vec::new();
    let mut work = items(&open.moved, &pulls, &policy, &numbers);
    for number in numbers {
        let Ok(comments) = comments_of(&gh, number) else { continue }; // one that is gone does not hold the state up
        let said = said(&comments, &policy);
        if !said.is_empty() && !a_question_waits(&comments, &policy) {
            answered.push(number);
        }
        for item in work.iter_mut().filter(|item| item.number == number || item.issue == Some(number)) {
            item.hears(&said[said.len().saturating_sub(SAID_SHOWN)..]);
        }
    }
    asked.answered(computer, repo, &answered)?;
    open.tasks.truncate(TASKS_SHOWN);
    let config = clone.config()?.unwrap_or_default();
    let all_milestones: Vec<Milestone> = gh.all("/milestones?state=open")?;
    let mut milestones = milestones(all_milestones.clone());
    let here = routines::of(computer, repo);
    let usual = branches::usual(here.iter().map(|routine| routine.text("target")));
    let look = Look { computer, clone: &clone, gh: &gh, policy: &policy, usual: &usual };
    let goals: Vec<Milestone> = all_milestones.iter().filter(|one| !is_bucket(&one.title)).cloned().collect();
    let ways = look.at(&goals);
    for one in &mut milestones {
        if let Some((_, way)) = ways.iter().find(|(number, _)| one["number"] == *number) {
            one["way"] = json!(way);
        }
    }
    let before = last_said(&computer.state.join("page").join(repo).join("github.json"));
    let seen = week::Seen {
        policy: &policy,
        closed: &pulls[open_pulls..],
        cut_short,
        open: &open.issues,
        asks: &open.asks,
        milestones: &mut milestones,
    };
    // A week that cannot be counted holds back only itself, and what was counted before stays.
    let (week, why) = match week::read(&gh, seen, before.week.as_ref()) {
        Ok(week) => (Some(week), String::new()),
        Err(fault) => (before.week.clone(), format!("Pulsar cannot count the last week. {}", fault.first_line())),
    };
    trouble::note(computer, repo, "week", &why, Some(1))?;
    let claims = claims(&clone);
    for task in &mut open.tasks {
        let goal = open.issues.iter().find(|issue| issue.number == task.number).and_then(|issue| issue.milestone.as_ref());
        task.branch = look.of_task(task.number, goal.map(|goal| goal.number), &ways);
        task.agents = claims.get(&task.number).cloned().unwrap_or_default();
    }
    let mut blocks = before.blocks;
    let seen = Seen {
        computer,
        clone: &clone,
        gh: &gh,
        policy: &policy,
        milestones: &milestones,
        all_milestones: &all_milestones,
        issues: &open.issues,
        pulls: &pulls[..open_pulls],
        held: &open.held,
    };
    let asked_of = |issue: &Issue| {
        let id = format!("issue-{}", issue.number);
        let ask = open.asks.iter().find(|ask| tables::text(ask, "id") == id);
        Ok(ask.map(|ask| (tables::text(ask, "asked").into(), tables::text(ask, "url").into())))
    };
    let goal = seen.goal(&mut blocks, asked_of)?;
    let standing = standing::read(computer, repo, &gh, &policy, &open.issues, &pulls[open_pulls..], before.standing)?;
    Ok(Known {
        standing,
        goal,
        week,
        blocks,
        asks: open.asks,
        milestones,
        tasks: open.tasks,
        merged,
        methods: team::methods(computer, repo)?,
        work,
        timezone: tables::text(tables::table(&config, "schedule"), "timezone").into(),
    })
}

/// Who has a work branch for which issue, as the last fetch saw it.
fn claims(clone: &Clone) -> BTreeMap<u64, Vec<String>> {
    let mut claims = BTreeMap::<u64, Vec<String>>::new();
    let listed = clone.git(&["for-each-ref", "--format=%(refname)", "refs/remotes/origin/agents/pulsar"]);
    for name in String::from_utf8_lossy(&listed.out).lines() {
        let found = name.strip_prefix("refs/remotes/origin/agents/pulsar/").and_then(|rest| rest.split_once("/issue-"));
        if let Some((agent, number)) = found
            && let Ok(number) = number.parse()
        {
            claims.entry(number).or_default().push(agent.into());
        }
    }
    claims
}

/// The open issues that are in a state of the work.
#[derive(Default)]
struct Open {
    /// The questions that wait for a person.
    asks: Vec<Table>,
    tasks: Vec<Task>,
    /// What the report may tell of.
    moved: Vec<Moved>,
    /// The open issues, without the pull requests.
    issues: Vec<Issue>,
    /// Who works on what.
    held: BTreeMap<Name, String>,
}

impl Open {
    fn read(computer: &Computer, clone: &Clone, gh: &Gh, policy: &Policy, url: &str) -> Result<Open> {
        let mut issues: Vec<Issue> = gh.all("/issues?state=open")?;
        issues.retain(|issue| issue.pull_request.is_none());
        let writers = Writers::of_issues(gh, policy, issues.iter().filter(|issue| policy.trusts(issue.user.as_ref())))?;
        let labels = lines::labels(clone.text(".skills/azimuth/azimuth.toml")?.as_deref());
        let marks = marks(&routines::of(computer, &clone.repo));
        // Who works on what. The page does without it where GitHub takes no locks.
        let held = || Locks::of(computer, &clone.repo, "page")?.workers(&Hands::open(computer, &clone.repo, url)?);
        let workers: BTreeMap<Name, String> = held().unwrap_or_default();
        let protected = protected(computer, clone)?;
        let mut open = Open { issues: issues.clone(), ..Open::default() };
        for mut issue in issues {
            let names = issue.label_names();
            let of_label = |name: &&str| labels.iter().find(|(_, label)| label == name).map(|(state, _)| state.as_str());
            let Some(state) = names.iter().find_map(of_label) else { continue };
            let mark = names.iter().find(|name| marks.iter().any(|mark| mark == *name)).map_or_else(String::new, ToString::to_string);
            let strange = match (policy.trusts(issue.user.as_ref()), writers.stranger(issue.number)) {
                (false, _) => Some("opened"),
                (true, Some(_)) => Some("changed"),
                (true, None) => None,
            };
            if let Some(what) = strange {
                // The page never shows the words of somebody who is not trusted.
                issue.title = format!("({what} by somebody who is not trusted)");
                issue.body = None;
            }
            open.tasks.push(Task {
                number: issue.number,
                title: cut(&issue.title, LINE),
                state: state.into(),
                url: issue.html_url.clone(),
                by: workers.get(&Name::Issue(issue.number)).cloned().unwrap_or_default(),
                mark: (!marks.is_empty()).then_some(mark),
                branch: String::new(),
                agents: Vec::new(),
            });
            let (mut now, mut by) = (state, String::new());
            if state == "ready-for-human" {
                let comments = if issue.comments == Some(0) { Vec::new() } else { comments_of(gh, issue.number)? };
                by = by_whom(&comments, policy);
                match waiting::question(&issue, &comments, policy) {
                    Some(waiting) => {
                        let comment = waiting.comment.and_then(|at| comments.get(at));
                        let about = matter(gh, policy, issue.number, comment, &waiting.question, &protected);
                        open.asks.push(question(issue.number, &waiting, about)?);
                    }
                    None => now = "",
                }
            }
            if strange.is_none() {
                open.moved.push(Moved::new(&issue, now, by));
            }
        }
        open.held = workers;
        Ok(open)
    }
}

/// What holds the first goal back, for the terminal: read now, or what GitHub said last when it does not answer. None where
/// no goal has open work.
pub fn first_goal(computer: &Computer, repo: &str, url: &str) -> Option<Goal> {
    let folder = computer.state.join("page").join(repo);
    let goal = match goal_now(computer, repo, url) {
        Ok(goal) => goal,
        Err(_) => last_said(&folder.join("github.json")).goal.map(|goal| Goal { old: true, ..goal }),
    };
    goal::here(computer, repo, goal)
}

fn goal_now(computer: &Computer, repo: &str, url: &str) -> Result<Option<Goal>> {
    let clone = Clone::open(computer, repo, url)?;
    let gh = Gh::at(&clone.folder);
    let policy = Policy::accepted(computer, &gh, &clone)?;
    let all_milestones: Vec<Milestone> = gh.all("/milestones?state=open")?;
    let milestones = milestones(all_milestones.clone());
    let mut issues: Vec<Issue> = gh.all("/issues?state=open")?;
    issues.retain(|issue| issue.pull_request.is_none());
    let pulls: Vec<Pull> = gh.all("/pulls?state=open")?;
    let held = || Locks::of(computer, &clone.repo, "page")?.workers(&Hands::open(computer, &clone.repo, url)?);
    let held = held().unwrap_or_default();
    let seen = Seen {
        computer,
        clone: &clone,
        gh: &gh,
        policy: &policy,
        milestones: &milestones,
        all_milestones: &all_milestones,
        issues: &issues,
        pulls: &pulls,
        held: &held,
    };
    let mut blocks = last_said(&computer.state.join("page").join(repo).join("github.json")).blocks;
    seen.goal(&mut blocks, |issue| {
        let comments = comments_of(&gh, issue.number)?;
        Ok(waiting::question(issue, &comments, &policy).map(|one| (one.asked, one.url)))
    })
}

/// Every mark that a line of a constellation here has.
fn marks(routines: &[Routine]) -> Vec<String> {
    let mut marks: Vec<String> = routines.iter().flat_map(Routine::lines).map(|line| line.mark).filter(|mark| !mark.is_empty()).collect();
    marks.sort();
    marks.dedup();
    marks
}

/// A question of an issue in the form of the page. `head` names what the person saw: an answer to another one does not count.
fn question(number: u64, waiting: &Waiting, about: Matter) -> Result<Table> {
    let Ok(Value::Object(mut ask)) = serde_json::to_value(&waiting.question) else {
        return Err(Fault::new(format!("the question of #{number} has no form")));
    };
    ask.entry("media").or_insert(Value::Null);
    let more = [
        ("id", format!("issue-{number}")),
        ("url", waiting.url.clone()),
        ("asked", iso_or_empty(&waiting.asked)),
        ("head", waiting.question.sum()),
    ];
    ask.extend(more.map(|(key, value)| (key.to_string(), value.into())));
    ask.insert("matter".into(), json!(about));
    Ok(ask)
}

/// The owner's ranking first, then the due date.
fn milestones(all: Vec<Milestone>) -> Vec<Value> {
    let mut all: Vec<Milestone> = all.into_iter().filter(|one| !is_bucket(&one.title)).collect();
    let due = |one: &Milestone| one.due_on.as_deref().unwrap_or("").chars().take(10).collect::<String>();
    all.sort_by_key(|one| {
        let (rank, due) = (rank_of(one).unwrap_or(9999), due(one));
        (rank, if due.is_empty() { "9999".into() } else { due }, one.number)
    });
    let shown = |one: &Milestone| {
        let words = words_of(&one.title, one.description.as_deref().unwrap_or(""));
        json!({
            "number": one.number, "short": words.short, "title": one.title, "plain": words.plain, "done_when": words.proofs,
            "done": one.closed_issues, "total": one.closed_issues + one.open_issues, "due": due(one), "rank": rank_of(one).unwrap_or(0), "url": one.html_url,
        })
    };
    all.iter().map(shown).collect()
}

/// The paths that only the person changes: pulsar's own, and those that this computer accepted.
fn protected(computer: &Computer, clone: &Clone) -> Result<Vec<String>> {
    let theirs = tables::protect_paths(&consent::accepted_config(computer, clone)?)?;
    Ok(PROTECTED.iter().map(ToString::to_string).chain(theirs).collect())
}

fn merged(computer: &Computer, clone: &Clone, gh: &Gh, policy: &Policy, closed: &[Pull]) -> Result<Vec<Value>> {
    let mut merged: Vec<(String, &Pull)> = closed.iter().filter_map(|pull| Some((iso(pull.merged_at.as_deref()?)?, pull))).collect();
    merged.sort_by(|(one, _), (other, _)| other.cmp(one));
    merged.truncate(MERGED_SHOWN);
    // The page never shows the words of somebody who is not trusted. A fork's author can change a title after the merge.
    let trusted = |pull: &Pull| policy.trusts(pull.user.as_ref()) || pull.user.as_ref().is_some_and(|user| policy.trust.is_me(user));
    let writers = Writers::of_pulls(gh, policy, merged.iter().map(|(_, pull)| *pull).filter(|pull| trusted(pull)))?;
    let protected = protected(computer, clone)?;
    let title_of = |pull: &Pull| {
        let strange = match (trusted(pull), writers.stranger(pull.number)) {
            (false, _) => Some("opened"),
            (true, Some(_)) => Some("changed"),
            (true, None) => None,
        };
        strange.map_or_else(|| cut(&pull.title, LINE), |what| format!("({what} by somebody who is not trusted)"))
    };
    // What the person reads before they take a change back: whether git can undo it, and if not, what stands on it.
    let back = |pull: &Pull| -> Value {
        if policy.whose(pull) != Whose::Agent {
            return Value::Null;
        }
        if takeback::is_shipped(pull, clone) {
            return json!({"shipped": true});
        }
        let Ok((sha, _)) = takeback::of(pull, policy, clone, &protected) else { return Value::Null };
        let git = |args: &[&str]| clone.git(args);
        let tip = format!("origin/{}", pull.base.branch);
        if takeback::undone(git, &sha, &tip).is_some() {
            return json!({"conflict": false, "later": []});
        }
        let commits = takeback::later(git, &sha, &tip);
        let made = |one: &&Pull| one.merge_commit_sha.as_ref().is_some_and(|sha| commits.contains(sha));
        let later: Vec<Value> = closed.iter().filter(made).map(|one| json!({"number": one.number, "title": title_of(one)})).collect();
        json!({"conflict": true, "later": later})
    };
    let shown = |(when, pull): &(String, &Pull)| json!({"number": pull.number, "title": title_of(pull), "when": when, "url": pull.html_url, "back": back(pull)});
    Ok(merged.iter().map(shown).collect())
}

/// The issues and pull requests where a question of the person has no reply yet, the lowest number first.
pub fn open_questions(computer: &Computer, repo: &str) -> Vec<u64> {
    let asked = Asked::of(computer, repo);
    asked.notes.iter().filter(|(_, note)| note["open"] == true).map(|(number, _)| *number).collect()
}

/// Note that the person asked about an issue or a pull request, and that the question waits for a reply.
pub fn note_question(computer: &Computer, repo: &str, number: u64) -> Result<()> {
    let _alone = Asked::hold(computer, repo)?;
    let mut asked = Asked::of(computer, repo);
    asked.notes.insert(number, json!({"at": seconds_now(), "open": true}));
    asked.write()
}

/// `questions.json`: the issues and pull requests that the person asked about on the page, with the time and whether the
/// question still waits.
struct Asked {
    file: PathBuf,
    /// By number, not by the key in the file: `"007"` and `"7"` are one question. A key that is no number is none.
    notes: BTreeMap<u64, Value>,
}

impl Asked {
    fn of(computer: &Computer, repo: &str) -> Asked {
        let file = computer.state.join("page").join(repo).join("questions.json");
        let fresh = |note: &Value| seconds_now() - note["at"].as_f64().unwrap_or(0.0) < ASKED_SECONDS;
        let notes = files::note(&file).into_iter().filter(|(_, note)| fresh(note));
        let notes = notes.filter_map(|(key, note)| Some((key.parse().ok()?, note))).collect();
        Asked { file, notes }
    }

    fn numbers(&self) -> Vec<u64> {
        self.notes.keys().copied().collect()
    }

    /// Held around each change of the file, never around a call to GitHub.
    fn hold(computer: &Computer, repo: &str) -> Result<Option<File>> {
        files::lock_at(&computer.state.join("page").join(repo).join("questions.lock"), true)
    }

    /// Close the questions that have a reply. It reads the file again: since `self` was read, the person may have asked
    /// about one of them again, and that question still waits.
    fn answered(&self, computer: &Computer, repo: &str, numbers: &[u64]) -> Result<()> {
        let _alone = Asked::hold(computer, repo)?;
        let mut kept = Asked::of(computer, repo);
        for number in numbers {
            if let Some(note) = kept.notes.get_mut(number)
                && self.notes.get(number).is_some_and(|seen| seen["at"] == note["at"])
            {
                note["open"] = false.into();
            }
        }
        kept.write()
    }

    fn write(&self) -> Result<()> {
        let notes: Table = self.notes.iter().map(|(number, note)| (number.to_string(), note.clone())).collect();
        if notes == files::note(&self.file) { Ok(()) } else { files::write_whole(&self.file, &json(&notes)) }
    }
}

#[cfg(test)]
mod asked_tests {
    use base::systemd::Systemd;

    use super::*;

    #[test]
    fn a_reply_closes_no_question_that_was_asked_after_the_look_began() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let computer = Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, vec![]);
        note_question(&computer, "demo", 4).expect("noted");
        note_question(&computer, "demo", 5).expect("noted");
        let seen = Asked::of(&computer, "demo");
        std::thread::sleep(std::time::Duration::from_millis(20));
        note_question(&computer, "demo", 5).expect("noted again");
        seen.answered(&computer, "demo", &[4, 5]).expect("written");
        assert_eq!(open_questions(&computer, "demo"), [5]);
    }
}

#[cfg(test)]
mod claim_tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn the_work_branches_of_the_clone_say_who_took_each_issue() {
        let folder = tempfile::tempdir().expect("a folder");
        let git = |args: &[&str]| {
            let mut git = Command::new("git");
            git.arg("-C").arg(folder.path()).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args);
            assert!(git.output().expect("git starts").status.success(), "{args:?}");
        };
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "x"]);
        for name in ["builder/issue-5", "builder-b/issue-6", "builder-b/chores", "builder/issue-six"] {
            git(&["update-ref", &format!("refs/remotes/origin/agents/pulsar/{name}"), "HEAD"]);
        }
        let clone = Clone { repo: "demo".into(), folder: folder.path().into(), default: "main".into() };
        assert_eq!(claims(&clone), BTreeMap::from([(5, vec!["builder".to_string()]), (6, vec!["builder-b".to_string()])]));
    }
}
