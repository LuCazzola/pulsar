//! What holds the first goal back, and since when: one sentence that the page and `pulsar status` both show.
//!
//! It comes from labels, `Blocked by` lines, questions, locks, pull requests and checks, with no model. It names numbers and
//! the goal's short name, and no title of an issue, so no word of a stranger is in it.
use std::collections::{BTreeMap, BTreeSet};

use base::repository::Clone;
use base::{Computer, Fault, Result, consent, limit, lines, pause, routines};
use desk::locks::Name;
use github::data::{Issue, Milestone, Pull};
use github::reviews::{Checks, MergeRules, review_of};
use github::trust::Whose;
use github::unblock::waits_for;
use github::way;
use github::writers::comments_of;
use github::{Gh, Policy};
use guard::trust::{Account, Written};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use session::agent;

use crate::times::iso;

/// The sentence of `state.json`, and what goes with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Goal {
    /// The number of the milestone.
    pub milestone: u64,
    /// Its short name, which starts the sentence.
    pub name: String,
    pub cause: Cause,
    pub text: String,
    /// Since when it holds. None where nothing says it.
    pub since: Option<String>,
    /// The question or the pull request of a cause that waits for the person, else "".
    pub url: String,
    /// GitHub did not answer since this was read.
    #[serde(default)]
    pub old: bool,
}

/// In this order, when several hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cause {
    Paused,
    Limit,
    Red,
    Moves,
    You,
    Circle,
    Chain,
    Review,
    /// A task is blocked, and no release can read by what.
    Unread,
    /// No task of the goal is ready, and none of the causes above holds.
    Idle,
}

/// An open issue, as far as the sentence asks.
#[derive(Debug, Default)]
struct Node {
    state: String,
    /// Somebody works on it, or on its pull request.
    held: bool,
    /// No person took it.
    free: bool,
    /// The open issues that it waits for, and since when.
    by: Vec<u64>,
    since: Option<String>,
    /// It is blocked, and no release can read by what.
    unread: bool,
}

/// What the sentence is made from.
#[derive(Default)]
struct Facts {
    /// The open issues of the goal, of trusted people and of the agents.
    goal: BTreeSet<u64>,
    /// Those, and each open issue that one of them waits for, also through others.
    nodes: BTreeMap<u64, Node>,
    /// The target branch, when its checks fail, and since when.
    red: Option<(String, Option<String>)>,
    /// By issue: a question that waits for the person, with its time and link.
    asks: BTreeMap<u64, (Option<String>, String)>,
    /// By issue: a pull request that only the person merges, with its number, time and link.
    merges: BTreeMap<u64, (u64, Option<String>, String)>,
}

/// The sentence without the goal's name.
#[derive(Debug, PartialEq)]
struct Found {
    cause: Cause,
    words: String,
    since: Option<String>,
    url: String,
    /// The issue of a review or a rework, whose time is asked for after.
    issue: Option<u64>,
}

impl Found {
    fn new(cause: Cause, words: String) -> Found {
        Found { cause, words, since: None, url: String::new(), issue: None }
    }
}

const TAKEN: [&str; 2] = ["ready-for-agent", "in-progress"];
const JUDGED: [&str; 2] = ["in-review", "changes-requested"];

fn decide(facts: &Facts) -> Found {
    if let Some((target, since)) = &facts.red {
        return Found { since: since.clone(), ..Found::new(Cause::Red, format!("waits: the checks of {target} fail")) };
    }
    let mine = || facts.goal.iter().filter_map(|number| Some((*number, facts.nodes.get(number)?)));
    if let Some((number, _)) = mine().find(|(_, node)| node.held) {
        return Found::new(Cause::Moves, format!("moves: an agent works on #{number}"));
    }
    if let Some((number, _)) = mine().find(|(_, node)| node.free && node.by.is_empty() && TAKEN.contains(&node.state.as_str())) {
        return Found::new(Cause::Moves, format!("moves: #{number} is ready"));
    }
    let asked = facts.asks.iter().map(|(number, (since, url))| (since, url, format!("waits for your answer on #{number}")));
    let merged = facts.merges.values().map(|(pull, since, url)| (since, url, format!("waits for you to merge #{pull}")));
    if let Some((since, url, words)) = asked.chain(merged).min_by_key(|(since, ..)| (since.is_none(), (*since).clone())) {
        return Found { since: since.clone(), url: url.clone(), ..Found::new(Cause::You, words) };
    }
    if let Some(found) = circle(&facts.nodes).map(|ring| {
        let since = ring.iter().filter_map(|number| facts.nodes.get(number)?.since.clone()).max();
        Found { since, ..Found::new(Cause::Circle, format!("waits in a circle: {}", around(&ring))) }
    }) {
        return found;
    }
    if let Some(found) = chain(facts) {
        return found;
    }
    if let Some((number, node)) = mine().find(|(_, node)| JUDGED.contains(&node.state.as_str())) {
        let what = if node.state == "in-review" { "reviews" } else { "reworks" };
        return Found { issue: Some(number), ..Found::new(Cause::Review, format!("waits: nobody {what} #{number}")) };
    }
    if let Some((number, _)) = mine().find(|(_, node)| node.unread) {
        return Found::new(Cause::Unread, format!("waits: the blocker of #{number} cannot be read"));
    }
    Found::new(Cause::Idle, "waits: no task of it is ready".into())
}

/// Who waits for whom in a circle, one pair after the other.
fn around(ring: &[u64]) -> String {
    let next = ring.iter().cycle().skip(1);
    let mut pairs: Vec<String> = ring.iter().zip(next).map(|(one, other)| format!("#{one} waits for #{other}")).collect();
    match pairs.pop() {
        Some(_) if ring.len() == 1 => format!("#{} waits for itself", ring[0]),
        Some(last) => format!("{}, and {last}", pairs.join(", ")),
        None => String::new(),
    }
}

/// The first chain that leads back to itself, from its lowest number on. It keeps its own stack, so no chain is too long.
fn circle(nodes: &BTreeMap<u64, Node>) -> Option<Vec<u64>> {
    let by = |number: u64| nodes.get(&number).map_or(&[][..], |node| &node.by);
    let mut done = BTreeSet::new();
    for &start in nodes.keys() {
        if done.contains(&start) {
            continue;
        }
        // The way from `start`, each with the number of its blockers that were looked at.
        let (mut way, mut on_way) = (vec![(start, 0)], BTreeSet::from([start]));
        while let Some((number, looked)) = way.last_mut() {
            let number = *number;
            let next = by(number).get(*looked).copied();
            *looked += 1;
            match next {
                Some(next) if on_way.contains(&next) => {
                    let mut ring: Vec<u64> = way.iter().map(|(number, _)| *number).skip_while(|number| *number != next).collect();
                    let lowest = (0..ring.len()).min_by_key(|&at| ring[at]).unwrap_or(0);
                    ring.rotate_left(lowest);
                    return Some(ring);
                }
                Some(next) if !done.contains(&next) => {
                    way.push((next, 0));
                    on_way.insert(next);
                }
                Some(_) => {}
                None => {
                    done.insert(number);
                    on_way.remove(&number);
                    way.pop();
                }
            }
        }
    }
    None
}

/// The open issue at the end of a chain that most issues of the goal wait for.
fn chain(facts: &Facts) -> Option<Found> {
    let mut waiters: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for (number, node) in &facts.nodes {
        for blocker in &node.by {
            waiters.entry(*blocker).or_default().push(*number);
        }
    }
    let behind = |end: u64| {
        let (mut all, mut next) = (BTreeSet::new(), vec![end]);
        while let Some(number) = next.pop() {
            next.extend(waiters.get(&number).into_iter().flatten().copied().filter(|one| all.insert(*one)));
        }
        all
    };
    let ends = waiters.keys().filter(|end| facts.nodes.get(end).is_some_and(|node| node.by.is_empty()));
    let (end, all) =
        ends.map(|&end| (end, behind(end))).max_by_key(|(end, all)| (all.intersection(&facts.goal).count(), std::cmp::Reverse(*end)))?;
    let count = all.intersection(&facts.goal).count();
    let since = all.iter().filter_map(|number| facts.nodes.get(number)?.since.clone()).min();
    let tasks = if count == 1 { "1 task waits".to_string() } else { format!("{count} tasks wait") };
    Some(Found { since, ..Found::new(Cause::Chain, format!("waits: {tasks} for #{end}")) })
}

/// What a `Blocked by` line said when the issue was last changed at `updated`. It is kept, so that a comment is read once.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Blocked {
    updated: String,
    by: Vec<u64>,
    since: Option<String>,
    /// None in a note of an older version: the comments are then read again.
    unread: Option<bool>,
}

pub(crate) type Blocks = BTreeMap<u64, Blocked>;

/// What of GitHub and of this computer was read already.
pub(crate) struct Seen<'a> {
    pub computer: &'a Computer,
    pub clone: &'a Clone,
    pub gh: &'a Gh,
    pub policy: &'a Policy,
    /// The open milestones, the first one of the owner's ranking first, as the state has them.
    pub milestones: &'a [Value],
    /// The same as GitHub gave them, for the branch that each one collects on.
    pub all_milestones: &'a [Milestone],
    /// The open issues, without the pull requests.
    pub issues: &'a [Issue],
    pub pulls: &'a [Pull],
    pub held: &'a BTreeMap<Name, String>,
}

impl Seen<'_> {
    /// The sentence on the first goal that has open work. `ask` gives the time and the link of an issue's open question.
    pub(crate) fn goal(&self, blocks: &mut Blocks, ask: impl Fn(&Issue) -> Result<Option<(String, String)>>) -> Result<Option<Goal>> {
        let open: BTreeMap<u64, &Issue> = self.issues.iter().map(|issue| (issue.number, issue)).collect();
        let of = |number: u64| {
            let trusted = |issue: &&&Issue| self.policy.trusts(issue.user.as_ref());
            let in_it = |issue: &&&Issue| issue.milestone.as_ref().is_some_and(|one| one.number == number);
            open.values().filter(trusted).filter(in_it).map(|issue| issue.number).collect::<BTreeSet<u64>>()
        };
        let first = self.milestones.iter().filter_map(|one| Some((one["number"].as_u64()?, one["short"].as_str()?)));
        let Some((milestone, name, goal)) = first.map(|(number, name)| (number, name, of(number))).find(|(.., issues)| !issues.is_empty())
        else {
            return Ok(None);
        };
        let labels = lines::labels(self.clone.text(".skills/azimuth/azimuth.toml")?.as_deref());
        let mut facts = Facts { goal, red: self.red(milestone)?, ..Facts::default() };
        let mut next: Vec<u64> = facts.goal.iter().copied().collect();
        let mut kept = Blocks::new();
        while let Some(number) = next.pop() {
            let Some(issue) = open.get(&number) else { continue };
            if facts.nodes.contains_key(&number) {
                continue;
            }
            let names = issue.label_names();
            let state = labels.iter().find(|(_, label)| names.contains(&label.as_str()));
            let state = state.map(|(state, _)| state.clone()).unwrap_or_default();
            let mut node = Node { free: !issue.is_assigned(), held: self.held.contains_key(&Name::Issue(number)), ..Node::default() };
            if state == "blocked" {
                let blocked = self.blocked(issue, blocks.get(&number))?;
                node.by = blocked.by.iter().copied().filter(|one| open.contains_key(one)).collect();
                node.since.clone_from(&blocked.since);
                node.unread = blocked.unread == Some(true);
                next.extend(&node.by);
                kept.insert(number, blocked);
            }
            if state == "ready-for-human"
                && let Some((since, url)) = ask(issue)?
            {
                facts.asks.insert(number, (iso(&since), url));
            }
            node.state = state;
            facts.nodes.insert(number, node);
        }
        *blocks = kept;
        self.pulls_of(&mut facts)?;
        let mut found = decide(&facts);
        if let Some(number) = found.issue
            && let Some(label) = facts.nodes.get(&number).and_then(|node| labels.get(&node.state))
        {
            found.since = self.labelled(number, label)?;
        }
        let text = format!("{name} {}.", found.words);
        let (cause, since, url) = (found.cause, found.since, found.url);
        Ok(Some(Goal { milestone, name: name.into(), cause, text, since, url, old: false }))
    }

    /// What the newest word of a trusted person or of the agents says about the blockers.
    fn blocked(&self, issue: &Issue, before: Option<&Blocked>) -> Result<Blocked> {
        let updated = issue.updated_at.clone().unwrap_or_default();
        if let Some(before) = before.filter(|one| !updated.is_empty() && one.updated == updated && one.unread.is_some()) {
            return Ok(before.clone());
        }
        // A release takes no word on an issue that a stranger changed.
        let nobody = Account::default();
        let written = Written { number: issue.number, id: &issue.node_id, author: issue.user.as_ref().unwrap_or(&nobody) };
        let changed = self.policy.trust.each_changed_by(self.gh, &[written]).map_err(Fault::new)?;
        let (by, since, unread) = if changed.iter().any(|one| one.stranger.is_some()) {
            (Vec::new(), None, true)
        } else {
            match waits_for(&comments_of(self.gh, issue.number)?, self.policy) {
                Ok((comment, (Some(by), _))) => (by, iso(comment.when()), false),
                Ok((_, (None, _))) => (Vec::new(), None, false),
                Err(_) => (Vec::new(), None, true),
            }
        };
        Ok(Blocked { updated, by, since, unread: Some(unread) })
    }

    /// Which pull requests of these issues somebody reviews, and which only the person merges.
    fn pulls_of(&self, facts: &mut Facts) -> Result<()> {
        let rules = MergeRules::of(&consent::accepted_config(self.computer, self.clone)?)?;
        let keeps_any = rules.keeps_files() || !rules.branches.is_empty();
        for pull in self.pulls.iter().filter(|pull| self.policy.whose(pull) == Whose::Agent) {
            let issue = pull.head.branch.rsplit_once("/issue-").and_then(|(_, number)| number.parse::<u64>().ok());
            let Some((number, node)) = issue.and_then(|number| Some((number, facts.nodes.get_mut(&number)?))) else { continue };
            node.held |= self.held.contains_key(&Name::Pull(pull.number));
            if keeps_any && review_of(self.gh, &pull.head.sha, self.policy)?.0 == "success" && rules.are_the_owners(self.gh, pull)? {
                let since = pull.created_at.as_deref().and_then(iso);
                facts.merges.insert(number, (pull.number, since, pull.html_url.clone()));
            }
        }
        Ok(())
    }

    /// The branch that collects the goal's work, chosen as the runner chooses it for a task. None where the choice cannot
    /// be read: no task goes to any branch then.
    fn collects_on(&self, milestone: u64) -> Option<way::Collection> {
        let of_a_routine = routines::of(self.computer, &self.clone.repo);
        let usual = of_a_routine.iter().map(|routine| routine.text("target")).find(|target| !target.is_empty()).unwrap_or_default();
        let milestone = self.all_milestones.iter().find(|one| one.number == milestone)?;
        let way = way::trusted(self.computer, &self.clone.repo, milestone, &self.clone.default).ok()?;
        way.target(usual, &self.clone.default).ok()
    }

    /// The branch of the goal, when a check of its head failed, and when the first one did.
    fn red(&self, milestone: u64) -> Result<Option<(String, Option<String>)>> {
        let Some(branch) = self.collects_on(milestone) else { return Ok(None) };
        let target = branch.branch().to_string();
        // A branch that is not there yet is not red.
        let Ok(head) = self.gh.get::<Value>(&format!("/commits/{}", github::gh::quoted(&target))) else { return Ok(None) };
        let Some(sha) = head["sha"].as_str() else { return Ok(None) };
        if review_of(self.gh, sha, self.policy)?.1 != Checks::Failure {
            return Ok(None);
        }
        let runs: Value = self.gh.get(&format!("/commits/{sha}/check-runs?per_page=100"))?;
        let failed = |run: &&Value| !["success", "neutral", "skipped"].map(Value::from).contains(&run["conclusion"]);
        let ended = |run: &Value| run["completed_at"].as_str().and_then(iso);
        let since = runs["check_runs"].as_array().into_iter().flatten().filter(failed).filter_map(ended).min();
        Ok(Some((target, since)))
    }

    /// When the label of its state came to an issue.
    fn labelled(&self, number: u64, label: &str) -> Result<Option<String>> {
        let events: Vec<Value> = self.gh.all(&format!("/issues/{number}/events"))?;
        let came = |one: &&Value| one["event"] == "labeled" && one["label"]["name"] == label;
        Ok(events.iter().rev().find(came).and_then(|one| one["created_at"].as_str()).and_then(iso))
    }
}

/// The sentence as it holds on this computer: its pause and its wait for the usage limit come before what GitHub says.
pub(crate) fn here(computer: &Computer, repo: &str, goal: Option<Goal>) -> Option<Goal> {
    let goal = goal?;
    let account = agent::named("").and_then(|agent| agent.account(computer, repo));
    let waits = |account: &std::path::PathBuf| matches!(limit::until(computer, account), Ok(Some(_)));
    let (cause, words, since) = if pause::on(computer, repo) {
        (Cause::Paused, "waits: pulsar is paused", pause::since(computer, repo))
    } else if let Some(account) = account.ok().filter(waits) {
        (Cause::Limit, "waits: the account reached its usage limit", limit::noted(computer, &account))
    } else {
        return Some(goal);
    };
    let text = format!("{} {words}.", goal.name);
    Some(Goal { cause, text, since: since.map(base::trouble::time), url: String::new(), ..goal })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u8) -> Option<String> {
        Some(format!("2026-12-{day:02}T00:00:00Z"))
    }

    /// Issues by number, with their state and what they wait for. The goal is all below 100.
    fn facts(all: &[(u64, &str, &[u64])]) -> Facts {
        let node = |&(number, state, by): &(u64, &str, &[u64])| {
            let since = (!by.is_empty()).then(|| at(u8::try_from(number % 28).unwrap_or(0) + 1)).flatten();
            (number, Node { state: state.into(), free: true, by: by.to_vec(), since, ..Node::default() })
        };
        let goal = all.iter().map(|one| one.0).filter(|number| *number < 100).collect();
        Facts { goal, nodes: all.iter().map(node).collect(), ..Facts::default() }
    }

    fn said(facts: &Facts) -> (Cause, String) {
        let found = decide(facts);
        (found.cause, found.words)
    }

    #[test]
    fn each_cause_shows_in_its_order() {
        let mut all = facts(&[(1, "blocked", &[3]), (2, "blocked", &[3]), (3, "ready-for-human", &[]), (4, "in-review", &[])]);
        all.red = Some(("agents/pulsar/main".into(), at(2)));
        all.asks.insert(3, (at(9), "question".into()));
        all.merges.insert(4, (7, at(5), "pull".into()));
        assert_eq!(said(&all), (Cause::Red, "waits: the checks of agents/pulsar/main fail".into()));
        all.red = None;
        // The oldest thing of the person first.
        assert_eq!(said(&all), (Cause::You, "waits for you to merge #7".into()));
        assert_eq!(decide(&all).url, "pull");
        all.merges.clear();
        assert_eq!((said(&all).1, decide(&all).since), ("waits for your answer on #3".into(), at(9)));
        all.asks.clear();
        let chain = decide(&all);
        assert_eq!((chain.cause, chain.words, chain.since), (Cause::Chain, "waits: 2 tasks wait for #3".into(), at(2)));
        let review = decide(&facts(&[(4, "in-review", &[]), (5, "changes-requested", &[])]));
        assert_eq!((review.words, review.issue), ("waits: nobody reviews #4".into(), Some(4)));
        assert_eq!(said(&facts(&[(5, "changes-requested", &[])])).1, "waits: nobody reworks #5");
        assert_eq!(said(&facts(&[(5, "idea", &[])])).0, Cause::Idle);
        let mut held = facts(&[(5, "blocked", &[]), (6, "ready-for-human", &[])]);
        held.nodes.entry(5).and_modify(|node| node.unread = true);
        assert_eq!(said(&held), (Cause::Unread, "waits: the blocker of #5 cannot be read".into()));
        held.asks.insert(6, (at(9), "question".into()));
        assert_eq!(said(&held).0, Cause::You);
    }

    #[test]
    fn a_ready_task_or_one_at_work_names_no_blocker() {
        let mut all = facts(&[(1, "blocked", &[3]), (3, "ready-for-human", &[]), (4, "ready-for-agent", &[])]);
        all.asks.insert(3, (at(9), "question".into()));
        assert_eq!(said(&all), (Cause::Moves, "moves: #4 is ready".into()));
        all.nodes.entry(4).and_modify(|node| node.free = false); // a person took it
        assert_eq!(said(&all).0, Cause::You);
        all.nodes.entry(1).and_modify(|node| node.held = true);
        assert_eq!(said(&all), (Cause::Moves, "moves: an agent works on #1".into()));
    }

    #[test]
    fn the_end_of_a_chain_counts_who_waits_through_others() {
        // #100 is of another goal, and #6 waits for it alone.
        let all = facts(&[(1, "blocked", &[2]), (2, "blocked", &[100]), (6, "blocked", &[101]), (100, "", &[]), (101, "", &[])]);
        assert_eq!(said(&all).1, "waits: 2 tasks wait for #100");
        assert_eq!(said(&facts(&[(1, "blocked", &[100]), (100, "", &[])])).1, "waits: 1 task waits for #100");
    }

    #[test]
    fn a_circle_is_named_and_hangs_nothing() {
        let all = facts(&[(1, "blocked", &[5]), (5, "blocked", &[3]), (3, "blocked", &[5]), (7, "blocked", &[7])]);
        assert_eq!(said(&all), (Cause::Circle, "waits in a circle: #3 waits for #5, and #5 waits for #3".into()));
        assert_eq!(said(&facts(&[(7, "blocked", &[7])])).1, "waits in a circle: #7 waits for itself");
        assert_eq!(around(&[1, 2, 3]), "#1 waits for #2, #2 waits for #3, and #3 waits for #1");
        assert_eq!(decide(&all).since, at(6));
        // A long chain ends no program.
        let chain: Vec<(u64, Vec<u64>)> = (1..100_000).map(|one| (one, vec![one + 1])).collect();
        let mut long = facts(&chain.iter().map(|(number, by)| (*number, "blocked", &by[..])).collect::<Vec<_>>());
        long.nodes.insert(100_000, Node::default());
        assert_eq!(circle(&long.nodes), None);
    }
}
