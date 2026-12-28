//! Who struggles and what repeats, as a part of [`crate::board`]: a change that was sent back again and again, runs that fail
//! for one reason, a question that waits long, and a ready task that nobody takes. It only reads, and no model decides any of
//! it. `docs/design.md` has the same rules.
//!
//! What a run's record says is on this computer alone, and it is the person's: a session gets no [`Here`].
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use base::routines::Routine;
use base::text::{cut, pattern, plain_line};
use base::{Computer, runs, tables};
use jiff::{SignedDuration, Timestamp};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::data::{Comment, Issue};
use crate::{Policy, ask};

/// A question that waits longer than this is named.
pub const QUESTION_WAITS: SignedDuration = SignedDuration::from_hours(12);
/// A ready task that nobody took, and that nothing changed for this long, is named.
pub const TASK_WAITS: SignedDuration = SignedDuration::from_hours(6);
const REASON_CHARS: usize = 160;

/// What only the computer of the person knows.
#[derive(Debug, Default)]
pub struct Here {
    pub paused: bool,
    /// The account of the repository waits for its usage limit.
    pub limited: bool,
    pub ran: Vec<Ran>,
    /// What could not be read, one sentence each.
    pub damaged: Vec<String>,
}

/// The runs that ended of one squad or agent, the oldest first.
#[derive(Debug, Default)]
pub struct Ran {
    pub name: String,
    pub runs: Vec<Run>,
}

#[derive(Debug, Default)]
pub struct Run {
    /// The word of the record, such as `success` or `error`.
    pub outcome: String,
    pub summary: String,
    /// The usage limit ended it.
    pub limit: bool,
    pub tasks: Vec<u64>,
    /// A run of a squad whose sessions have records of their own, so it counts no reason a second time.
    pub told_by_sessions: bool,
}

/// The records of these squads and agents. A damaged one is named, and what comes before it is not read: whether the runs
/// before and after it follow each other is then not known.
pub fn runs_of(computer: &Computer, routines: &[Routine]) -> (Vec<Ran>, Vec<String>) {
    let (mut all, mut damaged) = (Vec::new(), Vec::new());
    for routine in routines {
        let Some(name) = routine.constellation().or_else(|| routine.agent()) else { continue };
        let mut ran = Ran { name: plain_line(name), runs: Vec::new() };
        // The newest first, up to the last one that went well.
        for folder in runs::of(computer, routine.id()).iter().rev() {
            let record = match runs::record(folder) {
                Ok(Some(record)) => record,
                Ok(None) => continue,
                Err(fault) => {
                    damaged.push(format!("A record of a run of {} is damaged: {}.", ran.name, plain_line(fault.first_line())));
                    break;
                }
            };
            let outcome = record.text("outcome");
            if outcome == "success" {
                break;
            }
            if outcome == "paused" {
                continue;
            }
            let table = record.table();
            ran.runs.push(Run {
                outcome: outcome.into(),
                summary: record.text("summary").into(),
                limit: tables::says(table.get("limit")),
                tasks: table.get("tasks").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64).collect(),
                told_by_sessions: table.get("sessions").and_then(Value::as_array).is_some_and(|all| !all.is_empty()),
            });
        }
        ran.runs.reverse();
        all.push(ran);
    }
    (all, damaged)
}

impl Run {
    /// The first line of its report, or its outcome where it has none. Reasons are compared whole, and cut only to be shown.
    fn reason(&self) -> String {
        let line = self.summary.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or(&self.outcome);
        plain_line(line)
    }
}

/// A reason without what differs from one run to the next: the folder of a run or of its scratch files, a time, a number.
pub fn same(reason: &str) -> String {
    static RULES: LazyLock<[(Regex, &str); 5]> = LazyLock::new(|| {
        [
            (pattern(r"[^\s'\x22`(]*runs/[^\s/]+/\d{8}-\d{6}x*"), "<run>"),
            (pattern(r"/tmp/[^\s'\x22`):]+"), "<tmp>"),
            (pattern(r"\d{4}-\d{2}-\d{2}([T ]\d{2}:\d{2}(:\d{2})?(\.\d+)?(Z|[+-]\d{2}:?\d{2})?)?"), "<time>"),
            // A commit or the id of a session: letters and digits of one long word.
            (pattern(r"\b[0-9a-f]*[0-9][0-9a-f]{6,}\b|\b[0-9a-f]{6,}[0-9][0-9a-f]*\b"), "0"),
            (pattern(r"\d+([.:,]\d+)*"), "0"),
        ]
    });
    RULES.iter().fold(reason.to_string(), |text, (rule, with)| rule.replace_all(&text, *with).into_owned())
}

/// One that struggles.
#[derive(Debug, PartialEq, Serialize)]
pub struct Struggle {
    /// The number of the task, or none for a squad or agent.
    pub task: Option<u64>,
    pub name: Option<String>,
    pub says: String,
    /// Why more hands do not help. None: they can.
    pub no_help: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Repeat {
    pub says: String,
    pub times: usize,
    /// The squads and agents, or the tasks.
    pub by: Vec<String>,
}

#[derive(Debug, Default)]
pub(crate) struct Found {
    pub struggles: Vec<Struggle>,
    pub repeats: Vec<Repeat>,
}

/// A change that was sent back often.
pub(crate) struct Sent {
    pub task: u64,
    pub change: u64,
    pub times: usize,
    pub or_more: bool,
}

/// An open task, as far as this part asks.
pub(crate) struct Task<'a> {
    pub issue: &'a Issue,
    pub state: &'a str,
    /// A work branch or an open change names it.
    pub taken: bool,
}

/// The question of a task that waits for the person.
struct Question {
    title: String,
    since: Option<Timestamp>,
    /// It is about a protected file.
    protected: bool,
}

fn question(comments: &[Comment], policy: &Policy) -> Option<Question> {
    let waiting = ask::waiting(comments, policy)?;
    let asks = comments.iter().find(|one| one.node_id == waiting.comment)?;
    Some(Question { title: plain_line(&waiting.title), since: asks.when().parse().ok(), protected: about_protected(asks.text()) })
}

fn about_protected(text: &str) -> bool {
    text.to_lowercase().contains("protected file")
}

fn hours(since: SignedDuration) -> String {
    format!("{} hours", since.as_hours())
}

/// Why more hands do not help, the widest cause first.
fn no_help(here: Option<&Here>, limit: bool, protected: bool, asks: bool) -> Option<String> {
    let cause = if here.is_some_and(|here| here.paused) {
        "a pause"
    } else if limit || here.is_some_and(|here| here.limited) {
        "a usage limit"
    } else if protected {
        "a protected file"
    } else if asks {
        "an open question"
    } else {
        return None;
    };
    Some(cause.into())
}

/// `comments` has those of each task that waits for the person.
pub(crate) fn find(
    tasks: &[Task],
    sent: &[Sent],
    comments: &BTreeMap<u64, Vec<Comment>>,
    policy: &Policy,
    here: Option<&Here>,
    now: Timestamp,
) -> Found {
    let mut found = Found::default();
    let questions: BTreeMap<u64, Question> = comments.iter().filter_map(|(&task, all)| Some((task, question(all, policy)?))).collect();
    let asks = |task: u64| tasks.iter().any(|one| one.issue.number == task && one.state == "ready-for-human");
    let protected = |task: u64| questions.get(&task).is_some_and(|one| one.protected);

    for one in sent {
        let more = if one.or_more { " or more" } else { "" };
        found.struggles.push(Struggle {
            task: Some(one.task),
            name: None,
            says: format!("its change #{} was sent back {} times{more}", one.change, one.times),
            no_help: no_help(here, false, protected(one.task), asks(one.task)),
        });
    }

    let ran = here.map_or(&[][..], |here| &here.ran);
    let mut reasons = BTreeMap::<String, (String, usize, BTreeSet<String>)>::new();
    for one in ran {
        for run in one.runs.iter().filter(|run| !run.told_by_sessions) {
            let reason = run.reason();
            let all = reasons.entry(same(&reason)).or_insert_with(|| (reason, 0, BTreeSet::new()));
            all.1 += 1;
            all.2.insert(one.name.clone());
        }
        let [.., before, last] = &one.runs[..] else { continue };
        let reason = last.reason();
        if same(&before.reason()) != same(&reason) {
            continue;
        }
        let waits = last.tasks.iter().copied().find(|&task| asks(task));
        let limit = last.limit || last.outcome == "budget";
        found.struggles.push(Struggle {
            task: None,
            name: Some(one.name.clone()),
            says: format!("its last two runs failed for the same reason: {}", cut(&reason, REASON_CHARS)),
            no_help: no_help(here, limit, about_protected(&reason) || waits.is_some_and(protected), waits.is_some()),
        });
    }
    found.repeats.extend(reasons.into_values().filter(|(_, times, _)| *times > 1).map(|(reason, times, by)| Repeat {
        says: format!("runs failed: {reason}"),
        times,
        by: by.into_iter().collect(),
    }));

    let mut titles = BTreeMap::<String, (&str, Vec<String>)>::new();
    for (&task, one) in &questions {
        let same: Vec<String> = one.title.split_whitespace().map(str::to_lowercase).collect();
        titles.entry(same.join(" ")).or_insert((&one.title, Vec::new())).1.push(format!("#{task}"));
        let Some(waited) = one.since.map(|since| now.duration_since(since)).filter(|waited| *waited > QUESTION_WAITS) else { continue };
        found.struggles.push(Struggle {
            task: Some(task),
            name: None,
            says: format!("its question waits for you for {}: {}", hours(waited), one.title),
            no_help: no_help(here, false, one.protected, true),
        });
    }
    found.repeats.extend(titles.into_values().filter(|(_, by)| by.len() > 1).map(|(title, by)| Repeat {
        says: format!("the question: {title}"),
        times: by.len(),
        by,
    }));

    // One line for each goal, with its lowest task.
    let mut goals = BTreeSet::new();
    for one in tasks.iter().filter(|one| one.state == "ready-for-agent" && !one.taken && !one.issue.is_assigned()) {
        let Some(goal) = &one.issue.milestone else { continue };
        let changed = one.issue.updated_at.as_deref().and_then(|at| at.parse::<Timestamp>().ok());
        let Some(waited) = changed.map(|at| now.duration_since(at)).filter(|waited| *waited > TASK_WAITS) else { continue };
        if !goals.insert(goal.number) {
            continue;
        }
        found.struggles.push(Struggle {
            task: Some(one.issue.number),
            name: None,
            says: format!("it is ready for {}, and no squad took it. Its goal: {}", hours(waited), plain_line(&goal.title)),
            no_help: no_help(here, false, false, false),
        });
    }
    found
}

impl Struggle {
    pub(crate) fn line(&self) -> String {
        let who = self.task.map_or_else(|| self.name.clone().unwrap_or_default(), |task| format!("#{task}"));
        let help = self.no_help.as_ref().map_or_else(|| "can help".into(), |cause| format!("no help, because of {cause}"));
        format!("  {who}: {}. More hands: {help}.", self.says.trim_end_matches('.'))
    }
}

impl Repeat {
    pub(crate) fn line(&self) -> String {
        format!("  {} times: {} ({})", self.times, self.says, self.by.join(", "))
    }
}
