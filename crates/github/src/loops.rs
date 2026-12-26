//! A loop on one number: `pulsar loop` measures the start, and then each try. It keeps the better ones as commits and takes
//! the others back, so that the agent decides neither. All that a later session needs is in the notebook and on the branch.
//!
//! The command runs as a part of the session, in its sandbox. So the number is the session's own word until another agent
//! repeats it from the commit.
use std::fs::File;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use base::programs::ends_by;
use base::text::pattern;
use base::{Fault, Result, fail};
use guard::notebook::Entry;
use guard::trust::{Account, Standing};
use jiff::Timestamp;
use rustix::process::{Pid, Signal, kill_process_group};
use serde_json::{Value, json};

use crate::loop_form::{Form, Outcome, Row, Table, number};
use crate::loop_tree::Tree;
use crate::records::signed;
use crate::writers::comments_of;
use crate::{Gh, Policy, Session, asking, pushing, writing};

/// The rows of one comment. Many comments would hide the plan.
const GROUP: usize = 25;
/// The longest note in a row.
const NOTE: usize = 100;

/// A comment of an agent on the question.
pub struct Written {
    pub id: u64,
    pub text: String,
    pub created: Option<Timestamp>,
}

/// A comment that was just written: its number, and GitHub's time of that.
pub struct Stamp {
    pub id: u64,
    pub at: Option<Timestamp>,
}

/// What a person or pulsar wishes for this run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goes {
    On,
    Paused,
    Stopped,
}

/// The notebook of the question, and what of the runner a loop needs.
pub trait Book {
    /// The comments of the agents, oldest first.
    fn written(&self) -> Result<Vec<Written>>;
    fn post(&self, text: &str) -> Result<Stamp>;
    fn edit(&self, id: u64, text: &str) -> Result<Stamp>;
    fn goes(&self) -> Result<Goes>;
    /// Put the branch that is checked out on GitHub.
    fn push(&self) -> Result<()>;
}

/// The notebook on GitHub.
pub struct Hosted<'a> {
    pub gh: &'a Gh,
    pub session: &'a Session,
    pub policy: &'a Policy,
    pub number: u64,
}

impl Hosted<'_> {
    fn stamp(&self, answer: &Value) -> Stamp {
        let time = answer["updated_at"].as_str().and_then(|time| time.parse().ok());
        Stamp { id: answer["id"].as_u64().unwrap_or(0), at: time }
    }
}

impl Book for Hosted<'_> {
    fn written(&self) -> Result<Vec<Written>> {
        let nobody = Account::default();
        let comments = comments_of(self.gh, self.number)?;
        let agents = comments
            .iter()
            .filter(|one| matches!(self.policy.trust.standing(one.user.as_ref().unwrap_or(&nobody)), Some(Standing::Agents)));
        Ok(agents
            .map(|one| Written {
                id: one.html_url.rsplit_once("#issuecomment-").and_then(|(_, id)| id.parse().ok()).unwrap_or(0),
                text: one.text().to_string(),
                created: one.created_at.as_deref().and_then(|time| time.parse().ok()),
            })
            .collect())
    }

    fn post(&self, text: &str) -> Result<Stamp> {
        let body = json!({"body": signed(self.session, text)?});
        Ok(self.stamp(&self.gh.post(&format!("/issues/{}/comments", self.number), &body)?))
    }

    fn edit(&self, id: u64, text: &str) -> Result<Stamp> {
        let body = json!({"body": signed(self.session, text)?});
        Ok(self.stamp(&self.gh.patch(&format!("/issues/comments/{id}"), &body)?))
    }

    fn goes(&self) -> Result<Goes> {
        if !asking::is_served(&self.session.work().join("..")) {
            return Ok(Goes::On);
        }
        Ok(match self.session.ask("goes", json!({}))?.as_str() {
            "paused" => Goes::Paused,
            "stops" => Goes::Stopped,
            _ => Goes::On,
        })
    }

    fn push(&self) -> Result<()> {
        let work = self.session.work();
        let branch = pushing::branch_or_here(&work, None, "push")?;
        pushing::push(self.session, &work, &branch, false, false).map(drop)
    }
}

/// How long one command of this session may run, as the runner says it.
pub fn command_minutes() -> u64 {
    std::env::var("PULSAR_COMMAND_MINUTES").ok().and_then(|minutes| minutes.parse().ok()).unwrap_or(10)
}

/// What the plan of a loop gets before it goes into the notebook: the commit and the state of what measures, as they are now.
/// `minutes` is what one command of the session may run. None for a plan with no loop.
pub fn planned(work: &Path, text: &str, minutes: u64) -> Result<Option<String>> {
    let Some(form) = Form::in_plan(text)? else { return Ok(None) };
    // A try is the run and, when it looks better, its repeat, in one command.
    let needed = form.longest.saturating_mul(2).saturating_add(Duration::from_secs(30));
    if needed > Duration::from_secs(minutes.saturating_mul(60)) {
        return fail(format!(
            "a try is a run and its repeat, and a command of this session runs {minutes} minutes at most: `Longest try` is {} seconds \
             at most. A try cannot be a job yet",
            minutes.saturating_mul(30).saturating_sub(15)
        ));
    }
    let tree = Tree(work);
    tree.none_ignored(&form)?;
    if !tree.changes(&form)?.is_empty() {
        return fail("the plan is compared with the last commit: commit your files first, or take them back");
    }
    if let Some(gone) = form.measures.iter().find(|place| !work.join(place).exists()) {
        return fail(format!("`{gone}` measures, and it is not there"));
    }
    let (commit, measured) = (tree.head()?, tree.measured(&form.measures)?);
    Ok(Some(format!("{}\n\nPlan commit: `{commit}`\nMeasured files: `{measured}`", text.trim())))
}

/// The loop of the last plan, as the notebook has it.
struct State {
    form: Form,
    commit: String,
    measured: String,
    /// The comments with the tries, oldest first.
    tables: Vec<(Stamp, Table)>,
}

impl State {
    fn read(book: &dyn Book) -> Result<State> {
        let written = book.written()?;
        let heading = |one: &Written| Entry::in_text(&one.text);
        let Some(at) = written.iter().rposition(|one| heading(one) == Some(Entry::Experiment)) else {
            return fail("there is no plan: `pulsar notebook <n> --plan <file>`, with a `## Loop` part");
        };
        let plan = &written[at].text;
        let Some(form) = Form::in_plan(plan)? else { return fail("the last plan has no `## Loop` part: it is a single question") };
        let noted = |name: &str| {
            let found = pattern(&format!(r"(?m)^{name}: `([0-9a-f]{{40,64}})`")).captures_iter(plan).last();
            found
                .map(|found| found[1].to_string())
                .ok_or_else(|| Fault::new("the plan was not written by `pulsar notebook`: write it again"))
        };
        let (commit, measured) = (noted("Plan commit")?, noted("Measured files")?);
        let tables = written[at..]
            .iter()
            .filter(|one| heading(one) == Some(Entry::Loop))
            .map(|one| (Stamp { id: one.id, at: one.created }, Table::read(&one.text)))
            .collect();
        Ok(State { form, commit, measured, tables })
    }

    fn rows(&self) -> impl DoubleEndedIterator<Item = &Row> {
        self.tables.iter().flat_map(|(_, table)| &table.rows)
    }

    fn started(&self) -> bool {
        self.rows().any(|row| row.outcome == Outcome::Start)
    }

    /// The last kept try, or the start.
    fn best(&self) -> Option<(f64, String)> {
        let kept = self.rows().rev().find(|row| matches!(row.outcome, Outcome::Start | Outcome::Kept))?;
        let value = kept.repeat.map_or(kept.number, |again| kept.number.map(|first| worse(&self.form, first, again)))?;
        Some((value, kept.commit.clone()))
    }

    fn tries(&self) -> u32 {
        self.rows().map(|row| row.count).max().unwrap_or(0)
    }

    fn ended(&self) -> Option<&str> {
        self.tables.iter().find_map(|(_, table)| table.ended.as_deref())
    }

    /// Put a row into the notebook, in the place of the one with its number. It gives GitHub's time.
    fn put(&mut self, book: &dyn Book, row: Row) -> Result<Option<Timestamp>> {
        let here = self.tables.iter().position(|(_, table)| table.rows.iter().any(|one| one.count == row.count));
        let room = self.tables.len().checked_sub(1).filter(|last| self.tables[*last].1.rows.len() < GROUP);
        let Some(at) = here.or(room) else {
            let table = Table { rows: vec![row], ended: None };
            let stamp = book.post(&table.text())?;
            let time = stamp.at;
            self.tables.push((stamp, table));
            return Ok(time);
        };
        let (stamp, table) = &mut self.tables[at];
        match table.rows.iter_mut().find(|one| one.count == row.count) {
            Some(old) => *old = row,
            None => table.rows.push(row),
        }
        Ok(book.edit(stamp.id, &table.text())?.at)
    }

    fn end(&mut self, book: &dyn Book, why: &str) -> Result<String> {
        if let Some((stamp, table)) = self.tables.last_mut() {
            table.ended = Some(why.to_string());
            book.edit(stamp.id, &table.text())?;
        }
        let best =
            self.best().map_or_else(String::new, |(value, commit)| format!(" The branch is at the best kept try, {commit}: {value}."));
        Ok(format!("the loop ended: {why}.{best}"))
    }

    /// Why no further try starts.
    fn over(&self, book: &dyn Book) -> Result<Option<&'static str>> {
        Ok(match book.goes()? {
            Goes::Paused => Some("a pause"),
            Goes::Stopped => Some("a stop"),
            Goes::On if self.form.tries.is_some_and(|most| self.tries() >= most) => Some("its number of tries"),
            Goes::On => None,
        })
    }
}

fn worse(form: &Form, one: f64, other: f64) -> f64 {
    if form.gain(one, other) < 0.0 { other } else { one }
}

/// Run the command once, for `longest` at most. It and all that it started are stopped then.
fn measure(work: &Path, form: &Form) -> Result<std::result::Result<f64, Outcome>> {
    let mut child = Command::new("sh")
        .args(["-c", &form.command])
        .current_dir(work)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|error| Fault::new(format!("`sh` did not start: {error}")))?;
    let (send, out) = mpsc::channel();
    let from = child.stdout.take();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut from) = from {
            // More than this is no number. The rest is read, so that the command does not wait for a reader.
            let _ = (&mut from).take(4096).read_to_end(&mut bytes);
            let _ = std::io::copy(&mut from, &mut std::io::sink());
        }
        let _ = send.send(bytes);
    });
    let done = ends_by(&mut child, Instant::now() + form.longest);
    let _ = kill_process_group(Pid::from_child(&child), Signal::KILL); // none is left when all ended
    let _ = child.wait();
    let done = done.map_err(|error| Fault::new(format!("the wait for the command: {error}")))?;
    let Some(status) = done else { return Ok(Err(Outcome::OutOfTime)) };
    let bytes = out.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
    let value = number(&String::from_utf8_lossy(&bytes)).filter(|_| status.success());
    Ok(value.ok_or(Outcome::Crashed))
}

/// The lock of a call. It is let go by name: a program that another thread starts just now holds the file for a moment too.
struct Alone(File);

impl Drop for Alone {
    fn drop(&mut self) {
        let _ = self.0.unlock(); // it ends with the program at the latest
    }
}

/// The loop of question `number` in the working copy `work`.
pub struct Loop<'a> {
    pub work: &'a Path,
    pub number: u64,
    pub book: &'a dyn Book,
}

impl Loop<'_> {
    /// Only one call at a time: two would read the same notebook, and count one try.
    fn alone(&self) -> Result<Alone> {
        let path = self.work.join(".pulsar-run/loop.lock");
        let folder = path.parent().unwrap_or(self.work);
        std::fs::create_dir_all(folder).map_err(|error| Fault::at(folder, error))?;
        let file = File::create(&path).map_err(|error| Fault::at(&path, error))?;
        file.try_lock().map_err(|_| Fault::new("a try of this loop runs now: wait for its end"))?;
        Ok(Alone(file))
    }

    /// Run the command on the tree `tree`, and take back all that it wrote there.
    fn run(&self, state: &State, tree: &str) -> Result<std::result::Result<f64, Outcome>> {
        let copy = Tree(self.work);
        let before = copy.files(&state.form.measures)?;
        let came = measure(self.work, &state.form)?;
        copy.clear(&state.form, &before)?;
        let same = copy.measured(&state.form.measures)? == state.measured;
        copy.restore(tree, &state.form)?;
        // A run that changes what measures it has measured nothing.
        Ok(if same { came } else { Err(Outcome::Crashed) })
    }

    /// Measure the number before any change.
    pub fn start(&self) -> Result<String> {
        let _alone = self.alone()?;
        let mut state = State::read(self.book)?;
        if state.started() {
            return fail("the start is measured: `--try \"<what changed>\"` is next. Another start is a new plan");
        }
        if let Some(why) = state.over(self.book)? {
            return fail(format!("no loop starts now: {why}"));
        }
        let copy = Tree(self.work);
        copy.none_ignored(&state.form)?;
        if !copy.changes(&state.form)?.is_empty() || copy.head()? != state.commit || copy.measured(&state.form.measures)? != state.measured
        {
            return fail("the start is measured before any change, at the commit of the plan: take your changes back, or write a new plan");
        }
        self.book.push()?;
        let commit = state.commit.clone();
        state.put(self.book, row_of(0, Outcome::Running, &commit))?;
        match self.run(&state, &commit)? {
            Ok(value) => {
                state.put(self.book, Row { number: Some(value), ..row_of(0, Outcome::Start, &commit) })?;
                Ok(format!(
                    "the start is {value}. Change a file of `May change`, then `pulsar loop {} --try \"<what changed>\"`",
                    self.number
                ))
            }
            Err(outcome) => {
                state.put(self.book, row_of(0, outcome, &commit))?;
                fail(format!(
                    "the start {}: the command must end well within its time, print one number and nothing else, and leave what measures \
                     as it is",
                    outcome.said()
                ))
            }
        }
    }

    /// A try that the last session did not finish. It counts once. Its changes are taken back, and a change that is not of it
    /// stays: the answer then says to go on with that one.
    fn recover(&self, state: &mut State, cut: Row) -> Result<(String, bool)> {
        let copy = Tree(self.work);
        let Some((_, best)) = state.best() else { return fail("the notebook has a try and no start: write a new plan") };
        let count = cut.count;
        // The try can have been kept, with the end of the session before the notebook said so.
        let kept = pattern(&format!(r"^loop #{} try {count}: (\S+) then (\S+), kept", self.number));
        let subject = copy.subject()?;
        if let Some(found) = kept.captures(&subject)
            && copy.head()? != best
            && copy.parent()? == best
        {
            self.book.push()?;
            let commit = copy.head()?;
            let row = Row { outcome: Outcome::Kept, number: number(&found[1]), repeat: number(&found[2]), commit, ..cut };
            state.put(self.book, row)?;
            return Ok((format!("try {count} was cut after it was kept, and now the notebook has it"), false));
        }
        // Only the copy that ran the try has it in its index. A fresh copy has none of its changes.
        let here = copy.head()? == best && copy.staged()? == cut.commit;
        if here {
            copy.restore(&best, &state.form)?;
        }
        state.put(self.book, Row { outcome: Outcome::Cut, commit: String::new(), ..cut })?;
        if !here && !copy.changes(&state.form)?.is_empty() {
            return Ok((format!("try {count} was cut. It counts. The change that the files hold now is the next try"), true));
        }
        let back = if here { "the files are at the best try again, so make your change again" } else { "make the next change" };
        Ok((format!("try {count} was cut. It counts, and {back}. Then `--try`"), false))
    }

    /// Measure the change that the files hold now, and keep it or take it back.
    pub fn attempt(&self, note: &str) -> Result<String> {
        let _alone = self.alone()?;
        let mut state = State::read(self.book)?;
        let note: String = note.split_whitespace().collect::<Vec<_>>().join(" ").replace('|', "/").chars().take(NOTE).collect();
        if note.is_empty() {
            return fail("say what changed: `--try \"<what changed>\"`");
        }
        writing::calls_nobody(&note)?;
        if let Some(why) = state.ended() {
            return fail(format!("the loop ended: {why}. Another loop is a new plan, with a new start"));
        }
        let cut = state.rows().find(|row| row.outcome == Outcome::Running && row.count > 0).cloned();
        let mut before = String::new();
        if let Some(cut) = cut {
            let (said, go_on) = self.recover(&mut state, cut)?;
            if !go_on {
                return Ok(said);
            }
            before = format!("{said}\n");
        }
        let (true, Some((old, best))) = (state.started(), state.best()) else {
            return fail(format!("measure the start first: `pulsar loop {} --start`", self.number));
        };
        if let Some(why) = state.over(self.book)? {
            return Ok(format!("{before}{}", state.end(self.book, why)?));
        }
        let copy = Tree(self.work);
        if copy.head()? != best {
            return fail(format!("the branch holds only kept tries, and it is not at the last one: `git reset --soft {best}`"));
        }
        let changes = copy.changes(&state.form)?;
        copy.refuse(&state.form, &changes, &state.measured)?;
        let candidate = copy.candidate(&changes)?;
        let count = state.tries() + 1;
        let row = Row { count, outcome: Outcome::Running, number: None, repeat: None, commit: candidate.clone(), note };
        let now = state.put(self.book, row.clone())?;
        if let Some(hours) = state.form.hours {
            let begun = state.tables.first().and_then(|(stamp, _)| stamp.at);
            let (Some(begun), Some(now)) = (begun, now) else {
                return fail("GitHub did not say the time, so the hours of the loop cannot be checked: try again");
            };
            if now.duration_since(begun).as_secs_f64() >= hours * 3600.0 {
                copy.restore(&best, &state.form)?;
                let note = "did not run: the hours were over".into();
                state.put(self.book, Row { outcome: Outcome::Cut, commit: String::new(), note, ..row })?;
                return Ok(format!("{before}{}", state.end(self.book, "its hours")?));
            }
        }
        let row = self.judged(&state, &candidate, old, Row { commit: String::new(), ..row })?;
        let said = if row.outcome == Outcome::Kept {
            let (first, again) = (row.number.unwrap_or(old), row.repeat.unwrap_or(old));
            let message = format!("loop #{} try {count}: {first} then {again}, kept\n\n{}", self.number, row.note);
            let commit = copy.commit(&candidate, &message)?;
            self.book.push()?;
            state.put(self.book, Row { commit: commit.clone(), ..row })?;
            format!("try {count}: {first}, and the repeat {again}: kept as {commit}")
        } else {
            copy.restore(&best, &state.form)?;
            let value = row.number.map_or_else(String::new, |value| format!(" at {value}"));
            let said = format!("try {count}: {}{value}, so the files are taken back. The best is {old}", row.outcome.said());
            state.put(self.book, row)?;
            said
        };
        match state.over(self.book)? {
            Some(why) => Ok(format!("{before}{said}\n{}", state.end(self.book, why)?)),
            None => Ok(format!("{before}{said}")),
        }
    }

    /// The row of a try after its run, and after its repeat when it looked better.
    fn judged(&self, state: &State, candidate: &str, old: f64, row: Row) -> Result<Row> {
        let better = |value: f64| state.form.counts(state.form.gain(old, value));
        let first = match self.run(state, candidate)? {
            Ok(first) => first,
            Err(outcome) => return Ok(Row { outcome, ..row }),
        };
        let row = Row { number: Some(first), ..row };
        if !better(first) {
            return Ok(Row { outcome: Outcome::Worse, ..row });
        }
        Ok(match self.run(state, candidate)? {
            // A pause lets no push through.
            _ if self.book.goes()? == Goes::Paused => Row { outcome: Outcome::Cut, ..row },
            Ok(again) if better(again) => Row { outcome: Outcome::Kept, repeat: Some(again), ..row },
            Ok(again) => Row { outcome: Outcome::NotRepeated, repeat: Some(again), ..row },
            Err(outcome) => Row { outcome, ..row },
        })
    }
}

fn row_of(count: u32, outcome: Outcome, commit: &str) -> Row {
    Row { count, outcome, number: None, repeat: None, commit: commit.to_string(), note: String::new() }
}

#[cfg(test)]
mod tests;
