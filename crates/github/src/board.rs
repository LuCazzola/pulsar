//! The whole of one repository at a look, for `pulsar board`: each goal with its open tasks, who has a work branch, the open
//! changes, the questions that wait, what each task waits for, and which open changes touch the same files. It only reads.
//!
//! [`struggles`] adds who struggles and what repeats.
//!
//! One [`Board`] gives the text and the JSON, so neither knows more. All words that others wrote become one plain line when
//! the board is read. What a stranger wrote is left out and counted. A part that GitHub did not give is named in `missing`,
//! and a list that is not whole is never taken for "nothing".
use std::collections::{BTreeMap, BTreeSet};

use base::Result;
use base::text::plain_line;
use guard::trust::{Account, Written};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::checks::{self, Check};
use crate::data::{Comment, Issue, Milestone, Pull};
use crate::labels::Labels;
use crate::runner::Runner;
use crate::struggles::{self, Here, Repeat, Sent, Struggle};
use crate::trust::Whose;
use crate::unblock::waits_for;
use crate::writers::comments_of;
use crate::{Asks, Gh, Policy, reviews};

/// GitHub lists this many files of a pull request at most.
const FILES_MOST: usize = 3000;
const STATES: [&str; 8] =
    ["ready-for-agent", "in-progress", "in-review", "changes-requested", "blocked", "ready-for-human", "needs-triage", "idea"];
const LEFT_OUT: &str = "(title left out: somebody who is not trusted changed it)";

/// What the board asks GitHub.
pub trait Reads: Asks + guard::GitHub {
    /// The comments of an issue, each with the one who wrote its present text.
    fn comments(&self, number: u64) -> Result<Vec<Comment>>;
}

impl Reads for Gh {
    fn comments(&self, number: u64) -> Result<Vec<Comment>> {
        comments_of(self, number)
    }
}

/// The runner reads it for a supervisor.
impl Reads for Runner {
    fn comments(&self, number: u64) -> Result<Vec<Comment>> {
        comments_of(self, number)
    }
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Board {
    /// What GitHub did not give, one sentence each. Empty: the board is whole.
    pub missing: Vec<String>,
    pub goals: Vec<Goal>,
    pub agents: Vec<Agent>,
    pub changes: Vec<Change>,
    pub questions: Vec<Named>,
    pub waits: Vec<Wait>,
    pub shared: Vec<Pair>,
    pub struggles: Vec<Struggle>,
    pub repeats: Vec<Repeat>,
    /// What the checks on GitHub say. None where [`Board::read_checks`] did not ask: a session's board has no such part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<Vec<Check>>,
    /// The head commit of each open change of the agents.
    #[serde(skip)]
    heads: Vec<(u64, String)>,
    /// What nobody could see from where the board was read. It is no fault, and the board is whole without it.
    pub unseen: Vec<String>,
    /// How many of `missing` are damaged records of this computer, which hide nothing that GitHub knows.
    #[serde(skip)]
    damaged: usize,
    /// Issues and pull requests of people who are not trusted: nothing of them is on the board.
    pub left_out: Vec<u64>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Goal {
    /// "" for the tasks of no milestone.
    pub title: String,
    pub tasks: Vec<Task>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Task {
    pub number: u64,
    pub state: String,
    pub title: String,
}

/// One that has a work branch for an open task or an open change.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Agent {
    pub name: String,
    /// The constellations of this computer that have it. A session is not told.
    pub squads: Vec<String>,
    pub tasks: Vec<u64>,
    pub changes: Vec<u64>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Change {
    pub number: u64,
    pub author: String,
    pub branch: String,
    pub into: String,
    pub draft: bool,
    pub title: String,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Named {
    pub number: u64,
    pub title: String,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Wait {
    pub task: u64,
    /// The whole sentence, also through others.
    pub says: String,
}

/// Two open changes that touch the same files.
#[derive(Debug, PartialEq, Serialize)]
pub struct Pair {
    /// The one to merge first.
    pub first: u64,
    pub second: u64,
    pub why: String,
    pub files: Vec<String>,
}

/// An open change, with what the order asks of it.
struct Open {
    number: u64,
    branch: String,
    into: String,
    draft: bool,
    /// None where GitHub did not give them.
    files: Option<BTreeSet<String>>,
}

#[derive(Deserialize)]
struct Ref {
    #[serde(rename = "ref")]
    name: String,
}

#[derive(Deserialize)]
struct Changed {
    filename: String,
    previous_filename: Option<String>,
}

/// Read the board of this repository. `squads` names the constellations of each agent, as far as the caller knows them.
///
/// It asks for four lists, the files and the comments of each open change, and the comments of each task that is blocked or
/// waits for the person. For a change that was sent back three times or more it asks for some statuses too.
///
/// `here` is what this computer knows. A session has none.
pub fn read(
    github: &impl Reads,
    policy: &Policy,
    labels: &Labels,
    squads: &BTreeMap<String, Vec<String>>,
    here: Option<&Here>,
    now: Timestamp,
) -> Result<Board> {
    let mut board = Board::default();
    let milestones: Vec<Milestone> = github.all("/milestones?state=open").unwrap_or_else(|_| {
        board.missing.push(unanswered("the goals with no open task are not known"));
        Vec::new()
    });
    let issues: Option<Vec<Issue>> = github.all("/issues?state=open").ok();
    if issues.is_none() {
        board.missing.push(unanswered("the tasks, the questions and what waits are not known"));
    }
    let pulls: Option<Vec<Pull>> = github.all("/pulls?state=open").ok();
    if pulls.is_none() {
        board.missing.push(unanswered("the open changes and their shared files are not known"));
    }
    let branches: Vec<Ref> = github.all("/git/matching-refs/heads/agents/pulsar/").unwrap_or_else(|_| {
        board.missing.push(unanswered("who has a task is not known"));
        Vec::new()
    });
    let mut issues = issues.unwrap_or_default();
    issues.retain(|issue| issue.pull_request.is_none());
    let mut pulls = pulls.unwrap_or_default();
    pulls.sort_by_key(|pull| pull.number);
    issues.sort_by_key(|issue| issue.number);

    // Who changed what. A title that a stranger changed is a stranger's.
    let nobody = Account::default();
    let asked: Vec<Written> = issues
        .iter()
        .map(|one| (one.number, &one.node_id, &one.user))
        .chain(pulls.iter().map(|one| (one.number, &one.node_id, &one.user)))
        .map(|(number, id, user)| Written { number, id, author: user.as_ref().unwrap_or(&nobody) })
        .collect();
    let changed = policy.trust.each_changed_by(github, &asked).map_err(base::Fault::new)?;
    let changed: BTreeSet<u64> = asked.iter().zip(changed).filter(|(_, by)| by.stranger.is_some()).map(|(one, _)| one.number).collect();
    let title = |number: u64, title: &str| if changed.contains(&number) { LEFT_OUT.to_string() } else { plain_line(title) };

    board.left_out.extend(issues.iter().filter(|issue| !policy.trusts(issue.user.as_ref())).map(|issue| issue.number));
    issues.retain(|issue| policy.trusts(issue.user.as_ref()));
    board.left_out.extend(pulls.iter().filter(|pull| policy.whose(pull).strange().is_some()).map(|pull| pull.number));
    pulls.retain(|pull| policy.whose(pull).strange().is_none());
    board.left_out.sort_unstable();

    let state = |issue: &Issue| {
        let names = issue.label_names();
        STATES.iter().find(|state| names.contains(&&*labels.name(state))).map_or("no state", |state| state)
    };
    let mut goals: BTreeMap<(bool, u64), Goal> =
        milestones.iter().map(|one| ((false, one.number), Goal { title: plain_line(&one.title), tasks: Vec::new() })).collect();
    for issue in &issues {
        let key = issue.milestone.as_ref().map_or((true, 0), |one| (false, one.number));
        let name = issue.milestone.as_ref().map_or_else(String::new, |one| plain_line(&one.title));
        let goal = goals.entry(key).or_insert_with(|| Goal { title: name, tasks: Vec::new() });
        goal.tasks.push(Task { number: issue.number, state: state(issue).into(), title: title(issue.number, &issue.title) });
        if state(issue) == "ready-for-human" {
            board.questions.push(Named { number: issue.number, title: title(issue.number, &issue.title) });
        }
    }
    board.goals = goals.into_values().collect();

    let open: BTreeSet<u64> = issues.iter().map(|issue| issue.number).collect();
    let mut agents = BTreeMap::<String, Agent>::new();
    for branch in &branches {
        let Some((name, Some(task))) = work(branch.name.strip_prefix("refs/heads/").unwrap_or("")) else { continue };
        if open.contains(&task) {
            agent_of(&mut agents, squads, name).tasks.push(task);
        }
    }

    let mut changes = Vec::new();
    let (mut sent, mut taken) = (Vec::new(), BTreeSet::new());
    taken.extend(branches.iter().filter_map(|one| work(one.name.strip_prefix("refs/heads/")?)?.1));
    for pull in &pulls {
        let number = pull.number;
        let whose = policy.whose(pull);
        if whose == Whose::Agent {
            board.heads.push((number, pull.head.sha.clone()));
        }
        if let Some((name, task)) = work(&pull.head.branch).filter(|_| whose == Whose::Agent) {
            agent_of(&mut agents, squads, name).changes.push(number);
            if let Some(task) = task {
                taken.insert(task);
                match reviews::struggles(github, policy, number, &pull.head.sha) {
                    Ok(found) => sent.extend(found.map(|(times, or_more)| Sent { task, change: number, times, or_more })),
                    Err(_) => board.missing.push(unanswered(&format!("how often #{number} was sent back is not known"))),
                }
            }
        }
        board.changes.push(Change {
            number,
            author: pull.user.as_ref().map_or_else(String::new, |user| plain_line(&user.login)),
            branch: plain_line(&pull.head.branch),
            into: plain_line(&pull.base.branch),
            draft: pull.draft,
            title: title(number, &pull.title),
        });
        // What collects the merged work holds the files of all changes: it meets each one, and no order follows from that.
        if whose == Whose::Collection {
            continue;
        }
        let files = match github.all::<Changed>(&format!("/pulls/{number}/files")) {
            Ok(files) => {
                if files.len() >= FILES_MOST {
                    board.missing.push(format!("GitHub cut the list of files of #{number}: it can share more files than named here."));
                }
                let names = files.iter().flat_map(|one| std::iter::once(&one.filename).chain(&one.previous_filename));
                Some(names.map(|name| plain_line(name)).collect())
            }
            Err(_) => {
                board.missing.push(unanswered(&format!("the files that #{number} touches are not known")));
                None
            }
        };
        let (branch, into) = (pull.head.branch.clone(), pull.base.branch.clone());
        changes.push(Open { number, branch, into, draft: pull.draft, files });
    }
    for agent in agents.values_mut() {
        agent.tasks.sort_unstable();
        agent.tasks.dedup();
    }
    board.agents = agents.into_values().collect();
    board.shared = pairs(&changes);

    let mut blocked = BTreeMap::new();
    for issue in issues.iter().filter(|issue| state(issue) == "blocked") {
        let number = issue.number;
        // Nobody takes a word on an issue that a stranger changed, as at a release.
        if changed.contains(&number) {
            blocked.insert(number, Blocked::Unread);
            continue;
        }
        let Ok(comments) = github.comments(number) else {
            board.missing.push(unanswered(&format!("what #{number} waits for is not known")));
            blocked.insert(number, Blocked::NotRead);
            continue;
        };
        let by = match waits_for(&comments, policy) {
            Ok((_, (Some(by), _))) => Blocked::By(by),
            Ok((_, (None, _))) => Blocked::Job,
            Err(_) => Blocked::Unread,
        };
        blocked.insert(number, by);
    }
    let states: BTreeMap<u64, &str> = issues.iter().map(|issue| (issue.number, state(issue))).collect();
    for &task in blocked.keys() {
        let says = format!("#{task} {}", chain(task, &blocked, &states, &mut BTreeSet::new()));
        board.waits.push(Wait { task, says });
    }

    let mut asked = BTreeMap::new();
    for issue in issues.iter().filter(|issue| state(issue) == "ready-for-human") {
        match github.comments(issue.number) {
            Ok(comments) => drop(asked.insert(issue.number, comments)),
            Err(_) => board.missing.push(unanswered(&format!("what #{} asks is not known", issue.number))),
        }
    }
    let tasks: Vec<_> =
        issues.iter().map(|issue| struggles::Task { issue, state: state(issue), taken: taken.contains(&issue.number) }).collect();
    let found = struggles::find(&tasks, &sent, &asked, policy, here, now);
    (board.struggles, board.repeats) = (found.struggles, found.repeats);
    match here {
        Some(here) => {
            board.damaged = here.damaged.len();
            board.missing.extend(here.damaged.iter().cloned());
            board.unseen.push("Only the runs that this computer made are counted: those of another computer are not known here.".into());
        }
        None => board.unseen.push("The runs, the pause and the usage limit of this computer are not told to a session.".into()),
    }
    Ok(board)
}

fn agent_of<'a>(agents: &'a mut BTreeMap<String, Agent>, squads: &BTreeMap<String, Vec<String>>, name: &str) -> &'a mut Agent {
    let name = plain_line(name);
    let squads = squads.get(&name).cloned().unwrap_or_default();
    agents.entry(name.clone()).or_insert_with(|| Agent { name, squads, ..Agent::default() })
}

const UNANSWERED: &str = "GitHub did not answer: ";

fn unanswered(what: &str) -> String {
    format!("{UNANSWERED}{what}.")
}

/// The agent of a work branch, and the task that the branch names.
fn work(branch: &str) -> Option<(&str, Option<u64>)> {
    let (agent, rest) = branch.strip_prefix("agents/pulsar/")?.split_once('/')?;
    let task = rest.strip_prefix("issue-").and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
    // `takeback` is no agent: the runner makes its branches.
    (agent != "takeback" && !rest.is_empty()).then_some((agent, task))
}

enum Blocked {
    By(Vec<u64>),
    Job,
    Unread,
    /// GitHub did not give its comments.
    NotRead,
}

/// What `task` waits for, in words, through each task that waits too.
fn chain(task: u64, blocked: &BTreeMap<u64, Blocked>, states: &BTreeMap<u64, &str>, seen: &mut BTreeSet<u64>) -> String {
    seen.insert(task);
    match blocked.get(&task) {
        Some(Blocked::Job) => "waits for a job to end".into(),
        Some(Blocked::NotRead) => "waits, and it is not known for what".into(),
        Some(Blocked::Unread) | None => "waits, and no comment that counts says for what".into(),
        Some(Blocked::By(by)) => {
            let each: Vec<String> = by
                .iter()
                .map(|&on| {
                    let then = match states.get(&on).copied() {
                        _ if seen.contains(&on) => ", in a circle".into(),
                        Some("blocked") => format!(", which {}", chain(on, blocked, states, &mut seen.clone())),
                        Some("ready-for-human") => ", which waits for your answer".into(),
                        Some(state) => format!(", which is {state}"),
                        None => ", which is not an open task".into(),
                    };
                    format!("#{on}{then}")
                })
                .collect();
            format!("waits for {}", each.join("; and for "))
        }
    }
}

/// The change after all that it is built on, the bottom one first, also through others. A circle of branches ends where it
/// would begin again.
fn stack<'a>(change: &'a Open, changes: &'a [Open]) -> Vec<&'a Open> {
    let mut stack = vec![change];
    let mut top = change;
    while let Some(under) = changes.iter().find(|one| one.branch == top.into) {
        if stack.iter().any(|one| one.number == under.number) {
            break;
        }
        stack.push(under);
        top = under;
    }
    stack.reverse();
    stack
}

/// What tells two changes apart that are not built on each other. One whose files are not known counts as the largest.
fn rank(change: &Open) -> (bool, usize, u64) {
    (change.draft, change.files.as_ref().map_or(usize::MAX, BTreeSet::len), change.number)
}

/// Which of two changes goes first, and why. No model decides it, and `docs/design.md` has the same rules.
///
/// Their stacks are compared from the bottom up, so all pairs follow one order, and no three of them go in a circle.
fn order<'a>(one: &'a Open, other: &'a Open, changes: &'a [Open]) -> (&'a Open, &'a Open, &'static str) {
    let [under_one, under_other] = [one, other].map(|change| stack(change, changes));
    let apart = under_one.iter().zip(&under_other).find(|(a, b)| a.number != b.number);
    let (before, why) = match apart {
        // One stack is the start of the other: that change is under it.
        None => (under_one.len() < under_other.len(), "the other is built on it"),
        Some((a, b)) => {
            let why = if a.number != one.number || b.number != other.number {
                "the changes under the two give this order"
            } else if a.draft != b.draft {
                "the other is a draft"
            } else if rank(a).1 != rank(b).1 {
                "it touches fewer files, so the larger change takes it in once"
            } else {
                "it is the older one"
            };
            (rank(a) < rank(b), why)
        }
    };
    if before { (one, other, why) } else { (other, one, why) }
}

fn pairs(changes: &[Open]) -> Vec<Pair> {
    let mut found = Vec::new();
    for (at, one) in changes.iter().enumerate() {
        for other in &changes[at + 1..] {
            let (Some(of_one), Some(of_other)) = (&one.files, &other.files) else { continue };
            let files: Vec<String> = of_one.intersection(of_other).cloned().collect();
            if files.is_empty() {
                continue;
            }
            let (first, second, why) = order(one, other, changes);
            found.push(Pair { first: first.number, second: second.number, why: why.into(), files });
        }
    }
    found
}

fn numbers(all: &[u64]) -> String {
    all.iter().map(|number| format!("#{number}")).collect::<Vec<_>>().join(", ")
}

impl Board {
    /// The parts that GitHub did not give this time, in the words of `missing`. A list that it always cuts is none.
    pub fn unanswered(&self) -> impl Iterator<Item = &str> {
        self.missing.iter().map(String::as_str).filter(|one| one.starts_with(UNANSWERED))
    }

    /// Add what the checks on GitHub say of each of `targets` and of each open change of the agents. It asks GitHub once.
    pub fn read_checks(&mut self, github: &impl Asks, policy: &Policy, targets: &[String]) {
        let runs = checks::newest(github, policy).unwrap_or_else(|_| {
            self.missing.push(unanswered("the checks on GitHub are not known"));
            Vec::new()
        });
        let branches = targets.iter().map(|target| {
            let here = runs.iter().filter(move |run| run.head_branch.as_deref() == Some(target));
            checks::check(plain_line(target), here)
        });
        let changes =
            self.heads.iter().map(|(number, sha)| checks::check(format!("#{number}"), runs.iter().filter(|run| run.head_sha == *sha)));
        self.checks = Some(branches.chain(changes).collect());
    }

    /// The board for a person. Each value of the JSON is in it.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.missing.is_empty() {
            lines.push("NOT COMPLETE".into());
            lines.extend(self.missing.iter().map(|one| format!("  {one}")));
        }
        lines.push("Goals".into());
        for goal in &self.goals {
            lines.push(format!("  {}", if goal.title.is_empty() { "(no goal)" } else { &goal.title }));
            lines.extend(goal.tasks.iter().map(|one| format!("    #{} [{}] {}", one.number, one.state, one.title)));
        }
        lines.push("Who works on what".into());
        for agent in &self.agents {
            let squads = if agent.squads.is_empty() { String::new() } else { format!(" ({})", agent.squads.join(", ")) };
            let mut has = Vec::new();
            if !agent.tasks.is_empty() {
                has.push(format!("tasks {}", numbers(&agent.tasks)));
            }
            if !agent.changes.is_empty() {
                has.push(format!("changes {}", numbers(&agent.changes)));
            }
            lines.push(format!("  {}{squads}: {}", agent.name, has.join("; ")));
        }
        lines.push("Open changes".into());
        for one in &self.changes {
            let draft = if one.draft { ", draft" } else { "" };
            lines.push(format!("  #{} by {}, {} into {}{draft}: {}", one.number, one.author, one.branch, one.into, one.title));
        }
        if let Some(checks) = &self.checks {
            lines.push("Checks on GitHub".into());
            lines.extend(checks.iter().map(Check::line));
        }
        lines.push("Questions that wait for you".into());
        lines.extend(self.questions.iter().map(|one| format!("  #{} {}", one.number, one.title)));
        lines.push("What waits".into());
        lines.extend(self.waits.iter().map(|one| format!("  {}", one.says)));
        lines.push("Open changes that touch the same files".into());
        for pair in &self.shared {
            lines.push(format!("  #{} and #{}: {}", pair.first, pair.second, pair.files.join(", ")));
            lines.push(format!("    merge #{} before #{}: {}", pair.first, pair.second, pair.why));
        }
        if self.shared.is_empty() {
            // "None" is said only of a whole list.
            let whole = self.missing.len() == self.damaged;
            lines.push(if whole { "  none".into() } else { "  not known: see NOT COMPLETE".into() });
        }
        lines.push("Who struggles".into());
        lines.extend(self.struggles.iter().map(Struggle::line));
        if self.struggles.is_empty() {
            lines.push(if self.missing.is_empty() { "  nothing struggles".into() } else { "  not known: see NOT COMPLETE".into() });
        }
        lines.push("What repeats".into());
        lines.extend(self.repeats.iter().map(Repeat::line));
        lines.extend(self.unseen.iter().cloned());
        if !self.left_out.is_empty() {
            lines.push(format!("Left out, by people who are not trusted: {}", numbers(&self.left_out)));
        }
        lines
    }
}
