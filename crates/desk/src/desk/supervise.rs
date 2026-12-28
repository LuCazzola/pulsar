//! The acts of a supervisor: `look`, `wait`, `advise`, `reply`, `note`, `report`, `file`, `instruct` and `order`, and
//! `send`, `call-back` and `start`, which the runner does through [`Teams`]. The runner takes these from it and nothing else, so a request that is
//! new to pulsar is refused by itself. Its token writes nothing on GitHub: what `advise` posts and what `file` opens, the
//! runner writes with its own hands, after its checks.
use std::collections::BTreeMap;

use base::supervisor::{self, ADVICE, Advice, PART, REPLY, Report, Said, Watch};
use base::text::random;
use base::{Result, claude_code, fail, limit, pause, routines, runs};
use github::Asks;
use github::blocks;
use github::board::{self, Board, Reads};
use github::checks;
use github::data::{self, Issue};
use github::labels::Labels;
use github::milestones::Only;
use github::struggles::{Here, timeless};
use github::waiting::{self, Waiting};
use github::writing::calls_nobody;
use jiff::Timestamp;
use serde_json::{Value, json};

use super::{Desk, no};
use crate::project::Now;
use crate::request::Request;

/// What a supervisor asks for: a team for one task or one goal.
pub struct Order {
    pub target: Only,
    /// The squad, or empty for a team of `agents`.
    pub squad: String,
    pub agents: Vec<String>,
    pub why: String,
    pub done: String,
    pub hours: u32,
    /// The start of its own time.
    pub watch: i64,
}

/// What starts and ends runs for a supervisor. It is the runner's part that runs constellations: it has the pause, the
/// budget and the usage limit, which each of these passes. Each answer is one line for the session.
pub trait Teams: std::marker::Send {
    fn send(&self, order: &Order) -> Result<String>;
    fn call_back(&self, id: u64) -> Result<String>;
    fn start(&self, squad: &str) -> Result<String>;
}

/// The most hours of a team.
const HOURS: u32 = 24;

/// A name of a squad or an agent: no path, no option and one line.
fn name(name: &str) -> Result<&str> {
    let fits = |sign: char| sign.is_alphanumeric() || [' ', '-', '_'].contains(&sign);
    if name.is_empty() || name.starts_with(['-', ' ']) || name.chars().count() > 60 || !name.chars().all(fits) {
        return fail("a name of a squad or an agent has letters, digits, `-` and `_`, and begins with a letter or a digit");
    }
    Ok(name)
}

fn line(text: &str) -> Result<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let fits = !text.is_empty() && text.chars().count() <= PART;
    if fits { Ok(text) } else { fail(format!("--why and --done have 1 to {PART} signs each")) }
}

impl Desk<'_> {
    pub(super) fn supervises(&mut self, request: &Request) -> Result<String> {
        let acts = matches!(
            request,
            Request::Look {}
                | Request::Wait {}
                | Request::Advise { .. }
                | Request::Reply { .. }
                | Request::Note { .. }
                | Request::Report { .. }
                | Request::File { .. }
                | Request::Instruct { .. }
                | Request::Order { .. }
                | Request::Send { .. }
                | Request::CallBack { .. }
                | Request::Start { .. }
        );
        if !acts {
            return fail("a supervisor session does not do this");
        }
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let Some(mut watch) = Watch::of(computer, repo)? else { return fail("no supervisor is switched on here") };
        let ended = if let Some(why) = &watch.stopped {
            Some(why.as_str())
        } else if supervisor::is_off(computer, repo) {
            Some("the person switched the supervisor off")
        } else if Timestamp::now().as_second() >= watch.ends {
            Some("the time of the supervisor is over")
        } else {
            None
        };
        if let Some(why) = ended.map(str::to_string) {
            // The one report is still owed to the person, so it passes. A wait is what a supervisor does all day, so it
            // hears the end as news and not as a fault.
            match request {
                Request::Report { .. } => {}
                Request::Wait {} => return Ok(format!("{why}: send your report if you have not, and end")),
                _ => return fail(format!("{why}: only `report` is left, then end")),
            }
        }
        match request {
            Request::Look {} => {
                let (local, board) = self.overview()?;
                watch.seen = sum(&local, &json!(board));
                watch.keep(computer, repo)?;
                let mut seen = local;
                // The words that a sum needs, and what still waits for a reply. Both come after the sum: a wait compares neither.
                seen["questions"] = self.questions(&board)?;
                let said = Said::of(computer, repo)?;
                seen["messages"] = json!(said.unanswered().collect::<Vec<_>>());
                seen["board"] = json!(board);
                serde_json::to_string_pretty(&seen).map_err(|error| base::Fault::new(format!("the overview: {error}")))
            }
            Request::Wait {} => {
                let before = watch.seen_board();
                let before = &before;
                let had = |part: &str| before["missing"].as_array().is_some_and(|parts| parts.iter().any(|one| one == part));
                // A part that GitHub gave then and does not give now is a fault, and no news: else each short one gave
                // the model two turns. What this computer knows is compared all the same.
                let now = match self.overview() {
                    Ok((local, board)) if board.unanswered().all(had) => sum(&local, &json!(board)),
                    Ok((local, _)) => sum(&local, before),
                    Err(_) => sum(&self.local()?, before),
                };
                if now == watch.seen {
                    return Ok(String::new());
                }
                watch.seen = now;
                watch.keep(computer, repo)?;
                Ok("something is new: look with `pulsar supervise look`".into())
            }
            Request::Advise { number, sum, text } => {
                guard::session::runner::decided(self.work, "supervise", 4, false).map_err(no)?;
                self.advise(*number, sum, text)
            }
            Request::Reply { id, text } => {
                guard::session::runner::decided(self.work, "supervise", 5, false).map_err(no)?;
                let text = text.trim();
                if text.is_empty() || text.chars().count() > REPLY {
                    return fail(format!("a reply has 1 to {REPLY} signs"));
                }
                shown_as_written(text)?;
                Said::change(computer, repo, |said| said.reply(*id, text))?;
                Ok("the person reads it on the control page".into())
            }
            Request::Send { task, goal, squad, agents, why, done, hours } => {
                guard::session::runner::decided(self.work, "supervise", 6, false).map_err(no)?;
                match (squad.is_empty(), agents.is_empty()) {
                    (false, true) => drop(name(squad)?),
                    (true, false) => drop(agents.iter().map(|one| name(one)).collect::<Result<Vec<_>>>()?),
                    _ => return fail("name a squad with `--squad`, or agents with `--team`, and not both"),
                }
                if !(1..=HOURS).contains(hours) {
                    return fail(format!("--hours is 1 to {HOURS}"));
                }
                let target = match (*task, *goal) {
                    (task, 0) if task > 0 => Only::Task(task),
                    (0, goal) if goal > 0 => Only::Goal(goal),
                    _ => return fail("name a task by its number, or a goal with `--goal`, and not both"),
                };
                let order = Order {
                    target,
                    squad: squad.clone(),
                    agents: agents.clone(),
                    why: line(why)?,
                    done: line(done)?,
                    hours: *hours,
                    watch: watch.started,
                };
                self.changes(&mut watch, |teams| teams.send(&order))
            }
            Request::CallBack { id } => {
                guard::session::runner::decided(self.work, "supervise", 7, false).map_err(no)?;
                self.changes(&mut watch, |teams| teams.call_back(*id))
            }
            Request::Start { squad } => {
                guard::session::runner::decided(self.work, "supervise", 8, false).map_err(no)?;
                name(squad)?;
                self.changes(&mut watch, |teams| teams.start(squad))
            }
            Request::Note { text } => {
                guard::session::runner::decided(self.work, "supervise", 1, false).map_err(no)?;
                watch.note(text)?;
                watch.keep(computer, repo)?;
                Ok("noted".into())
            }
            Request::Report { decided, waiting, wrong } => {
                guard::session::runner::decided(self.work, "supervise", 2, false).map_err(no)?;
                if watch.report.is_some() {
                    return fail("this time has its report already: there is one for each time that it is switched on");
                }
                let part = |text: &str| {
                    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    let fits = !text.is_empty() && text.chars().count() <= PART;
                    if fits { Ok(text) } else { fail(format!("each part of the report has 1 to {PART} signs: write `nothing` for none")) }
                };
                watch.report = Some(Report { decided: part(decided)?, waiting: part(waiting)?, wrong: part(wrong)? });
                watch.keep(computer, repo)?;
                Ok("the person reads it on the control page and with `pulsar status`".into())
            }
            Request::File { goal, title, text, cause } => {
                guard::session::runner::decided(self.work, "supervise", 3, false).map_err(no)?;
                self.file(&mut watch, *goal, title, text, cause)
            }
            Request::Instruct { squad, task, kind, text, why } => {
                guard::session::runner::decided(self.work, "supervise", 9, false).map_err(no)?;
                self.instruct(&mut watch, squad, *task, kind, text, why)
            }
            Request::Order { task, first, why } => {
                guard::session::runner::decided(self.work, "supervise", 10, false).map_err(no)?;
                self.order_tasks(&mut watch, *task, *first, why)
            }
            _ => fail("a supervisor session does not do this"),
        }
    }

    /// Post its advice under the open question of a task, and keep that it did. The page shows what is kept here, never
    /// what a comment says: a squad writes under the same login.
    fn advise(&mut self, number: u64, sum: &str, text: &str) -> Result<String> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let text = text.trim_matches('\n').trim_end();
        if text.trim().is_empty() || text.chars().count() > ADVICE {
            return fail(format!("an advice has 1 to {ADVICE} signs"));
        }
        shown_as_written(text)?;
        if self.project.is_paused() {
            return fail("pulsar is paused here, so nothing goes to GitHub");
        }
        let now = self.project.open()?;
        let waits = Labels::of(self.work)?.name("ready-for-human");
        let Some(open) = open_question(&now, &waits, number)? else {
            return fail(format!("no question of the agents waits for the person on #{number}"));
        };
        if open.question.sum() != sum {
            return fail(format!("the question on #{number} has other words now: look again, and advise on those"));
        }
        // Under the lock from the look to the note, so that one question gets one advice.
        Said::change(computer, repo, |said| {
            if let Some(at) = said.advice.iter().position(|one| one.task == number && one.sum == sum) {
                let noted = &said.advice[at];
                let posted = match noted.comment {
                    Some(comment) => Some(comment),
                    None => github::ask::advice_comment(now.hands.github(), number, &noted.id)?,
                };
                if posted.is_some() || noted.back {
                    said.advice[at].comment = posted;
                    said.keep(computer, repo)?;
                    return fail(format!("the question on #{number} has its advice already: new words of it allow a new one"));
                }
                // The runner was cut before GitHub had it.
                said.advice.remove(at);
            }
            let id = random::<16>()?;
            let when = Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
            // Indented, it is a block of code: nothing in it renders, and no line of it is read as one of the agents' own,
            // such as `Blocked by`.
            let shown: Vec<String> = text.lines().map(|line| format!("    {line}")).collect();
            let body = format!(
                "**supervisor** · advice · {when}\n\nThe supervisor advises. This is not the person's answer, and the question \
                 stays open.\n\n{}\n\n{}",
                shown.join("\n"),
                blocks::write(blocks::ADVICE, &json!({"sum": sum, "id": id}))
            );
            // Noted first: after a cut there is one advice, which the page shows and can take back.
            said.advice.push(Advice { task: number, sum: sum.into(), text: text.into(), when, id, comment: None, back: false });
            said.keep(computer, repo)?;
            let posted = now.hands.github().post(&format!("/issues/{number}/comments"), &json!({"body": body}))?;
            let Some(comment) = posted["id"].as_u64() else { return fail("GitHub did not say which comment it made") };
            if let Some(noted) = said.advice.last_mut() {
                noted.comment = Some(comment);
            }
            Ok(format!("your advice is on #{number}. The question stays open, for the person"))
        })
    }

    /// Each question that waits, with the sum that `advise` takes.
    fn questions(&mut self, board: &Board) -> Result<Value> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let now = self.project.open()?;
        let said = Said::of(computer, repo)?;
        let waits = Labels::of(self.work)?.name("ready-for-human");
        let mut questions = Vec::new();
        for named in &board.questions {
            let number = named.number;
            // One that GitHub does not give now is there again at the next look.
            let Ok(Some(open)) = open_question(&now, &waits, number) else { continue };
            let sum = open.question.sum();
            let advised = said.advice_on(number, &sum).is_some();
            questions.push(json!({"task": number, "sum": sum, "advised": advised, "question": open.question}));
        }
        Ok(questions.into())
    }

    /// An act that starts or ends a run. It counts with `file` in one count of the hour, and one too many ends the time.
    fn changes(&mut self, watch: &mut Watch, act: impl FnOnce(&dyn Teams) -> Result<String>) -> Result<String> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        if !watch.act(Timestamp::now().as_second()) {
            return self.too_many(watch);
        }
        watch.keep(computer, repo)?;
        let Some(teams) = self.teams.as_deref() else { return fail("this runner starts no team") };
        act(teams)
    }

    /// The board of the repository, and what this computer knows of its squads. No word of a stranger is in it.
    fn overview(&mut self) -> Result<(Value, Board)> {
        let local = self.local()?;
        let of_agent = self.squads_of_agents();
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let now = self.project.open()?;
        let (labels, here, when) = (Labels::of(self.work)?, Here::of(computer, repo), Timestamp::now());
        let mut board = board::read(now.hands.github(), &now.policy, &labels, &of_agent, Some(&here), when)?;
        board.read_checks(now.hands.github(), &now.policy, &checks::targets(&routines::of(computer, repo)));
        Ok((local, board))
    }

    fn squads_of_agents(&self) -> BTreeMap<String, Vec<String>> {
        let mut of_agent: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for routine in routines::of(self.project.computer, self.project.routine.repo()) {
            let Some(name) = routine.constellation() else { continue };
            for member in routine.names("agents") {
                of_agent.entry(routines::agent_in(&member).into()).or_default().push(name.into());
            }
        }
        of_agent
    }

    /// The part of the overview that GitHub has no say in.
    fn local(&self) -> Result<Value> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let all = routines::of(computer, repo);
        let mut squads = Vec::new();
        for routine in &all {
            let Some(name) = routine.constellation() else { continue };
            // A damaged record hides no overview: the board names it.
            let last = match runs::last(computer, routine.id()) {
                Ok(last) => json!(last.map(|run| json!({"outcome": run.text("outcome"), "ended": run.text("ended")}))),
                Err(_) => json!("damaged"),
            };
            squads.push(json!({
                "name": name,
                "works": runs::active(computer, routine)?.is_some(),
                "stop_planned": runs::wish_path(computer, routine.id()).exists(),
                "last_run": last,
            }));
        }
        // The number of the last one, so that a new message of the person is news and a reply is none.
        let heard = Said::of(computer, repo)?.messages.last().map_or(0, |message| message.id);
        let limit = match claude_code::account(computer, repo).and_then(|account| limit::until(computer, &account)) {
            Ok(until) => json!(until.map(limit::words)),
            Err(_) => json!("not known"),
        };
        Ok(json!({"paused": pause::on(computer, repo), "usage_limit_until": limit, "squads": squads, "last_message": heard}))
    }
}

/// The question of the agents that waits for the person on an open task of theirs. None where nothing waits, and where a
/// stranger had a hand in the task.
fn open_question(now: &Now, waits: &str, number: u64) -> Result<Option<Waiting>> {
    let github = now.hands.github();
    let found: Value = github.get(&format!("/issues/{number}"))?;
    let issue: Issue = data::read(found.clone(), "an issue")?;
    if issue.state != "open" || issue.pull_request.is_some() || !issue.label_names().contains(&waits) {
        return Ok(None);
    }
    let strange = now.policy.trust.changed_by(github, &found).map_err(no_word)?.stranger.is_some();
    if strange || !now.policy.trusts(issue.user.as_ref()) {
        return Ok(None);
    }
    Ok(waiting::question(&issue, &github.comments(number)?, &now.policy))
}

fn no_word(refused: guard::Refused) -> base::Fault {
    base::Fault::new(refused.to_string())
}

/// Words that reach the person as they were written: nothing hidden in them, no block of a program, and nobody called.
fn shown_as_written(text: &str) -> Result<()> {
    if supervisor::has_unseen_signs(text) {
        return fail("the text holds signs that nobody sees: write it in plain signs");
    }
    if text.contains("<!--") || text.contains("-->") {
        return fail("the text holds the start or the end of a hidden block: leave it out");
    }
    calls_nobody(text)
}

/// One text for one state of the overview, to tell whether it changed. A wait that grew longer by an hour is no change, and of
/// the checks only the red ones count.
fn sum(local: &Value, board: &Value) -> String {
    let mut board = board.clone();
    if let Some(checks) = board["checks"].as_array_mut() {
        checks.retain(|one| one["state"] == "red");
    }
    for one in board["struggles"].as_array_mut().into_iter().flatten() {
        if let Some(says) = one["says"].as_str().map(timeless) {
            one["says"] = says.into();
        }
    }
    json!({"local": local, "board": board}).to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::sum;

    #[test]
    fn the_passing_of_time_is_no_news() {
        let at = |says: &str| sum(&json!({}), &json!({"struggles": [{"task": 5, "says": says}]}));
        assert_eq!(at("its question waits for you for 13 hours: May I?"), at("its question waits for you for 14 hours: May I?"));
        assert_eq!(at("it is ready for 7 hours, and no squad took it"), at("it is ready for 30 hours, and no squad took it"));
        assert_ne!(at("its change #9 was sent back 3 times"), at("its change #9 was sent back 4 times"));
    }
}
