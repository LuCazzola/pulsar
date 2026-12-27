//! What the runner asks of a session that it serves: the rules and the memory of its guard, held as for a tool call.
use super::*;

/// From the command that the guard saw to its request.
const DECISION_SECONDS: f64 = 600.0;

/// The commits that the reviewer read, when the model itself typed this decision. It counts once.
///
/// The code under review runs in the same sandbox as the reviewer's commands, and can leave a request too. So a request alone
/// decides nothing: the guard, which runs outside, noted the very command.
pub fn decided(work: &Path, act: &str, number: u64, approve: bool) -> Result<Vec<String>> {
    let mut held = Held::of(work)?;
    let noted = held.memory.decision.take();
    held.save()?;
    let now = now()?;
    let typed = noted.is_some_and(|noted| {
        noted.act == act && noted.number == number && noted.approve == approve && (0.0..=DECISION_SECONDS).contains(&(now - noted.at))
    });
    if typed {
        return Ok(held.memory.read.clone());
    }
    refuse(format!("nobody typed this decision. Write `pulsar {act} {number} ...` as a command of its own, not in a script"))
}

/// Refuse unless somebody who is trusted wrote this issue. `claims` is for one that the session takes as its work.
pub fn trusted_issue(work: &Path, github: &dyn GitHub, number: u64, claims: bool) -> Result {
    let doing = if claims { Doing::Claiming } else { Doing::Writing };
    with(work, github, |session| session.trusted_issue(&number.to_string(), doing))
}

/// Count an issue as a task of the session, and refuse one past `max_tasks` or of another line. True when it is new:
/// [`settle`] then says how it went. It comes after [`trusted_issue`], which learns the line of the issue.
pub fn count_task(work: &Path, github: &dyn GitHub, number: u64) -> Result<bool> {
    with(work, github, |session| {
        session.task(&number.to_string())?;
        Ok(!session.next.tasks.is_empty())
    })
}

/// Note that the session opened this pull request for an issue: a record on one is a record on the other.
pub fn opened(work: &Path, pull: u64, issue: u64) -> Result {
    let mut held = Held::of(work)?;
    held.memory.pulls.insert(pull.to_string(), issue.to_string());
    held.save()
}

/// A text that the person reads. It is refused twice at most for its shape, so it never stops the work.
pub fn well_written(work: &Path, kind: &str, text: &str) -> Result {
    let faults = writing::count(text).faults;
    let mut held = Held::of(work)?;
    let tries = held.memory.writing.entry(kind.into()).or_default();
    if faults.is_empty() || *tries >= 2 {
        return Ok(());
    }
    *tries += 1;
    held.save()?;
    let more = if faults.len() > 6 { format!("\n- and {} more", faults.len() - 6) } else { String::new() };
    let shown = faults.iter().take(6).map(|fault| format!("\n- {fault}")).collect::<String>();
    refuse(format!(
        "the human reads this {kind}, and it breaks WRITING.md of pulsar. Split these, and lose no fact:{shown}{more}\nThen send it again"
    ))
}

fn with<T>(work: &Path, github: &dyn GitHub, act: impl FnOnce(&mut Session) -> Result<T>) -> Result<T> {
    // The rules that the runner asks read no path that somebody wrote.
    let places = Places { home: work.into(), state: work.into(), temporary: work.into() };
    let given = Given { work, places: &places, github, efforts: &[] };
    let (note, now, mut held) = (Note::of(work)?, now()?, Held::of(work)?);
    let memory = std::mem::take(&mut held.memory);
    let mut session = Session {
        given: &given,
        note,
        memory,
        cwd: work.into(),
        now,
        next: Next::default(),
        typed: String::new(),
        unwritten: false,
        splits: Vec::new(),
        unseen: Default::default(),
        line: Default::default(),
        beside: false,
        moved: false,
        queued: Vec::new(),
        unqueued: Vec::new(),
    };
    let answer = act(&mut session);
    held.memory = session.memory;
    held.save()?;
    answer
}
