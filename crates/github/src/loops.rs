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
use base::text::{pattern, random};
use base::{Fault, Result, fail};
use guard::notebook::Entry;
use guard::trust::{Account, Standing};
use jiff::Timestamp;
use rustix::process::{Pid, Signal, kill_process_group};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::asking::No;
use crate::loop_form::{Form, Outcome, Row, Table, number};
use crate::loop_tree::Tree;
use crate::records::signed;
use crate::writers::comments_of;
use crate::{Gh, Held, Policy, Session, asking, pushing, writing};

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
    /// Put the branch that is checked out on GitHub. `force` drops the commit of a try that was not kept.
    fn push(&self, force: bool) -> Result<()>;
    /// Start a job for the pushed commit `sha`. The issue of the question then waits for it. `tag` goes into its name. Only
    /// `No::NotAsked` says for sure that there is no job.
    fn start_job(&self, form: &Form, sha: &str, tag: &str) -> std::result::Result<Started, No>;
    /// The jobs of this repository that were started with `tag`: the runner says which.
    fn named(&self, tag: &str) -> Result<Vec<String>>;
    /// What the runner knows of a job of this repository.
    fn job(&self, id: &str) -> Result<Ran>;
}

/// A job that is in the queue.
pub struct Started {
    pub id: String,
    /// Why no place takes it now, such as a limit that is used up.
    pub waits: Option<String>,
}

/// A job as the runner has it: its state by name, what it ran, for which issue, and what it printed.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct Ran {
    pub state: String,
    pub sha: String,
    pub issue: u64,
    pub run: Vec<String>,
    pub number: String,
    pub note: String,
}

/// What the job of a run does: the command, with all that it prints in a file of the results, and no number when it changed
/// what measures it.
fn job_command(form: &Form) -> Vec<String> {
    let mut run = vec!["sh".into(), "-c".into(), include_str!("loop_job.sh").into(), "sh".into(), form.command.clone()];
    run.extend(form.measures.iter().map(|place| format!("./{place}")));
    run
}

/// The notebook on GitHub.
pub struct Hosted<'a> {
    pub gh: &'a Gh,
    pub session: &'a Session,
    pub policy: &'a Policy,
    pub number: u64,
}

impl Hosted<'_> {
    /// The name of the job that the run with `tag` started.
    fn job_name(&self, tag: &str) -> String {
        format!("loop of #{} [{tag}]", self.number)
    }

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

    fn push(&self, force: bool) -> Result<()> {
        let work = self.session.work();
        let branch = pushing::branch_or_here(&work, None, "push")?;
        pushing::push(self.session, &work, &branch, force, false).map(drop)
    }

    fn start_job(&self, form: &Form, sha: &str, tag: &str) -> std::result::Result<Started, No> {
        let needs = form.job.clone().unwrap_or_default();
        let hours = (form.longest.as_secs_f64() / 3600.0).max(0.01);
        let request = json!({
            "sha": sha, "issue": self.number, "name": self.job_name(tag), "run": job_command(form), "hours": hours,
            "gpus": needs.gpus, "gpu_gb": needs.gpu_gb, "cpus": needs.cpus, "memory_gb": needs.memory_gb, "image": needs.image,
            "data": needs.data, "results": "out", "progress": "", "wanted": needs.place, "short": false,
        });
        let unsaid = || No::Unknown(Fault::new("the runner did not say which job it started"));
        let said: Value = serde_json::from_str(&self.session.request("job", request)?).map_err(|_| unsaid())?;
        let id = said["id"].as_str().filter(|id| !id.is_empty()).ok_or_else(unsaid)?.to_string();
        Ok(Started { id, waits: said["waits"].as_str().map(str::to_string) })
    }

    fn named(&self, tag: &str) -> Result<Vec<String>> {
        let said = self.session.ask("jobs", json!({"act": "named", "id": self.job_name(tag)}))?;
        serde_json::from_str(&said).map_err(|_| Fault::new("the runner did not say which jobs have this name"))
    }

    fn job(&self, id: &str) -> Result<Ran> {
        let said = self.session.ask("jobs", json!({"act": "facts", "id": id}))?;
        serde_json::from_str(&said).map_err(|_| Fault::new("the runner did not say what came of the job"))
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
    if form.job.is_none() && needed > Duration::from_secs(minutes.saturating_mul(60)) {
        return fail(format!(
            "a try is a run and its repeat, and a command of this session runs {minutes} minutes at most: `Longest try` is {} seconds \
             at most. Or let each run be a job at a place, with the line `- Job: yes` or `- Job: gpus 1` in `## Loop`",
            minutes.saturating_mul(30).saturating_sub(15)
        ));
    }
    let tree = Tree(work);
    tree.takeable(&form)?;
    if !tree.changes(&form)?.is_empty() {
        return fail("the plan is compared with the last commit: commit your files first, or take them back");
    }
    if let Some(gone) = form.measures.iter().find(|place| !work.join(place).exists()) {
        return fail(format!("`{gone}` measures, and it is not there"));
    }
    if form.job.is_some() {
        tree.tracked(&form)?;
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
            let table = Table { rows: vec![row], ..Table::default() };
            let stamp = book.post(&table.text())?;
            let time = stamp.at;
            self.tables.push((stamp, table));
            return Ok(time);
        };
        let (stamp, table) = &mut self.tables[at];
        if row.outcome != Outcome::Running {
            table.waits = None;
        }
        match table.rows.iter_mut().find(|one| one.count == row.count) {
            Some(old) => *old = row,
            None => table.rows.push(row),
        }
        Ok(book.edit(stamp.id, &table.text())?.at)
    }

    /// Take away the row of a try whose job did not start: it is no try.
    fn drop_row(&mut self, book: &dyn Book, count: u32) -> Result<()> {
        for (stamp, table) in &mut self.tables {
            if table.rows.iter().any(|row| row.count == count) {
                table.rows.retain(|row| row.count != count);
                book.edit(stamp.id, &table.text())?;
            }
        }
        Ok(())
    }

    /// Start the job of a running row, and put its name into the row. Until then the row has `~` and a tag that the job's
    /// name carries too, so a later session finds the job, also when this one could not name it.
    ///
    /// `Err` says that no job started, so the caller takes back what it did. `Ok(Err)` says that a job runs or may run, so the
    /// row stays.
    fn job_of(&mut self, book: &dyn Book, form: &Form, row: Row) -> Result<Result<String>> {
        let count = row.count;
        let tag = random::<4>()?;
        self.put(book, Row { job: format!("~{tag}"), ..row.clone() })?;
        // A runner that answers nothing may have queued the job, and so may one that says it failed. A question about the name is
        // still not too early. The runner does one request at a time, and `ask` takes away a request that was not read before
        // it returns. So a question asked after the start returned is answered after that start is done, or the start never runs.
        // The requests have no order of their own: their names are random.
        let (started, unsure) = match book.start_job(form, &row.commit, &tag) {
            Ok(started) => (Some(started), None),
            Err(No::NotAsked(fault)) => return Err(fault),
            Err(No::Unknown(fault)) => (None, Some(fault)),
            Err(No::Refused(why)) => match book.named(&tag) {
                Ok(ids) => match ids.into_iter().next() {
                    Some(id) => (Some(Started { id, waits: None }), None),
                    None => return Err(Fault::new(why)),
                },
                Err(_) => (None, Some(Fault::new(why))),
            },
        };
        let Some(started) = started else {
            let why = unsure.map_or_else(String::new, |fault| format!(" ({})", fault.first_line()));
            return Ok(Err(Fault::new(format!(
                "a job may run{why}, so the row stays: `--judge` looks for it. Your work on this issue ends here: record it"
            ))));
        };
        let job = started.id.clone();
        if let Some((_, table)) = self.tables.iter_mut().find(|(_, table)| table.rows.iter().any(|one| one.count == count)) {
            table.waits.clone_from(&started.waits);
        }
        if let Err(fault) = self.put(book, Row { job: job.clone(), ..row }) {
            return Ok(Err(fault.after(format!(
                "job {job} runs and is not stopped, but its name is not in the notebook: `--judge` finds it. Your work on this issue \
                 ends here: record it"
            ))));
        }
        let waits = started.waits.map_or_else(String::new, |why| format!(" It waits for room, and no try counts as failed: {why}."));
        Ok(Ok(format!(
            "job {job} runs it.{waits} Your work on this issue ends here: record it. The issue comes back when the job ended, and then \
             `--judge`"
        )))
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

/// The loop of question `number` in the working copy `work`.
pub struct Loop<'a> {
    pub work: &'a Path,
    pub number: u64,
    pub book: &'a dyn Book,
}

impl Loop<'_> {
    /// Only one call at a time: two would read the same notebook, and count one try.
    fn alone(&self) -> Result<Held> {
        let path = self.work.join(".pulsar-run/loop.lock");
        let folder = path.parent().unwrap_or(self.work);
        std::fs::create_dir_all(folder).map_err(|error| Fault::at(folder, error))?;
        let file = File::create(&path).map_err(|error| Fault::at(&path, error))?;
        file.try_lock().map_err(|_| Fault::new("a try of this loop runs now: wait for its end"))?;
        Ok(Held(file))
    }

    /// Run the command on the tree `tree`, and take back all that it wrote there.
    fn run(&self, state: &State, tree: &str) -> Result<std::result::Result<f64, Outcome>> {
        let copy = Tree(self.work);
        let before = copy.files(&state.form.measures)?;
        let stamps = copy.stamps(&before);
        let folders = copy.folders()?;
        // The system notes a change time in steps of some milliseconds: a change of the run gets a later one.
        std::thread::sleep(Duration::from_millis(20));
        let came = measure(self.work, &state.form)?;
        // A file that a run changed and put back has its content again, and a later change time.
        let untouched = copy.stamps(&before) == stamps;
        copy.clear(&state.form, &before)?;
        let same = untouched && copy.measured(&state.form.measures)? == state.measured;
        copy.restore(tree, &state.form)?;
        // No commit holds an empty folder, so the next run must not find one that this run made.
        copy.remove_new(&folders)?;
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
        if state.form.job.is_some() && state.rows().any(|row| row.outcome == Outcome::Running) {
            return fail(format!("the job of the start is not judged yet: `pulsar loop {} --judge` is next", self.number));
        }
        if let Some(why) = state.over(self.book)? {
            return fail(format!("no loop starts now: {why}"));
        }
        let copy = Tree(self.work);
        copy.takeable(&state.form)?;
        if !copy.changes(&state.form)?.is_empty() || copy.head()? != state.commit || copy.measured(&state.form.measures)? != state.measured
        {
            return fail("the start is measured before any change, at the commit of the plan: take your changes back, or write a new plan");
        }
        self.book.push(false)?;
        let commit = state.commit.clone();
        state.put(self.book, row_of(0, Outcome::Running, &commit))?;
        if let Some(form) = state.form.job.is_some().then(|| state.form.clone()) {
            return match state.job_of(self.book, &form, row_of(0, Outcome::Running, &commit)) {
                Ok(said) => said.map(|said| format!("the start: {said}")),
                Err(fault) => {
                    state.drop_row(self.book, 0)?;
                    Err(fault)
                }
            };
        }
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
            self.book.push(false)?;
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
        if state.form.job.is_some() && state.rows().any(|row| row.outcome == Outcome::Running) {
            return fail(format!("a job of this loop is not judged yet: `pulsar loop {} --judge` is next", self.number));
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
        let mut row = Row { note, ..row_of(count, Outcome::Running, &candidate) };
        if state.form.job.is_some() {
            // A job takes a commit that is on GitHub. `--judge` takes it away again when the try is not kept.
            row.commit = copy.commit(&candidate, &format!("loop #{} try {count}: {}", self.number, row.note))?;
        }
        // The row comes before the push: a session that ends between the two leaves a row, which `--judge` or the next `--try`
        // finishes.
        let now = state.put(self.book, row.clone())?;
        if let Some(hours) = state.form.hours {
            let begun = state.tables.first().and_then(|(stamp, _)| stamp.at);
            let (Some(begun), Some(now)) = (begun, now) else {
                return fail("GitHub did not say the time, so the hours of the loop cannot be checked: try again");
            };
            if now.duration_since(begun).as_secs_f64() >= hours * 3600.0 {
                self.uncommit(&state, &best)?;
                let note = "did not run: the hours were over".into();
                state.put(self.book, Row { outcome: Outcome::Cut, commit: String::new(), note, ..row })?;
                return Ok(format!("{before}{}", state.end(self.book, "its hours")?));
            }
        }
        if state.form.job.is_some()
            && let Err(fault) = self.book.push(false)
        {
            self.uncommit(&state, &best)?;
            state.drop_row(self.book, count)?;
            return Err(fault);
        }
        if let Some(form) = state.form.job.is_some().then(|| state.form.clone()) {
            return match state.job_of(self.book, &form, row) {
                Ok(said) => Ok(format!("{before}try {count}: {}", said?)),
                Err(fault) => {
                    self.uncommit(&state, &best)?;
                    self.book.push(true)?;
                    state.drop_row(self.book, count)?;
                    Err(fault)
                }
            };
        }
        let row = self.judged(&state, &candidate, old, Row { commit: String::new(), ..row })?;
        let said = if row.outcome == Outcome::Kept {
            let (first, again) = (row.number.unwrap_or(old), row.repeat.unwrap_or(old));
            let message = format!("loop #{} try {count}: {first} then {again}, kept\n\n{}", self.number, row.note);
            let commit = copy.commit(&candidate, &message)?;
            self.book.push(false)?;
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

    /// Take the branch and the files back to the best try: the commit of a try that was not kept goes.
    fn uncommit(&self, state: &State, best: &str) -> Result<()> {
        let copy = Tree(self.work);
        copy.restore(best, &state.form)?;
        copy.back_to(best)
    }

    /// Read what came of the job of the running row, and keep the try, take it back, or start its repeat.
    pub fn judge(&self) -> Result<String> {
        let _alone = self.alone()?;
        let mut state = State::read(self.book)?;
        let running = state.rows().find(|row| row.outcome == Outcome::Running).cloned();
        let (Some(form), Some(mut row)) = (state.form.job.is_some().then(|| state.form.clone()), running) else {
            return fail("no job of this loop waits for its end");
        };
        if self.book.goes()? == Goes::Paused {
            return Ok("pulsar is paused: no job starts, and nothing goes to GitHub. `--judge` after the pause".into());
        }
        let copy = Tree(self.work);
        // A try that is not kept leaves the branch before its row says so. A session that ended between the two left the
        // branch at the best try, and the judgement is made again.
        let head = copy.head()?;
        let taken_back = row.count > 0 && head != row.commit && state.best().is_some_and(|(_, best)| best == head);
        if row.count > 0 && head != row.commit && !taken_back {
            return fail(format!("the branch is not at the commit of try {}: check out your branch as GitHub has it", row.count));
        }
        if !copy.changes(&form)?.is_empty() {
            return fail("change nothing before the judgement: take your changes back");
        }
        // Only the job of this very commit and question, with the command of the plan, says anything.
        let (commit, issue, command) = (row.commit.clone(), self.number, job_command(&form));
        let its = |ran: &Ran| ran.sha == commit && ran.issue == issue && ran.run == command;
        // The session that started a job did not name it: it ended first, or GitHub refused the write.
        if let Some(tag) = row.job.strip_prefix('~') {
            let mut found = String::new();
            for id in self.book.named(tag)? {
                if its(&self.book.job(&id)?) {
                    found = id;
                    break;
                }
            }
            row.job = found;
            if !row.job.is_empty() {
                let job = row.job.clone();
                state.put(self.book, row.clone()).map_err(|fault| {
                    fault.after(format!("job {job} of this loop is found, and its name was not written: `--judge` again"))
                })?;
            }
        }
        // The first run looked better, and the job of its repeat did not start. A stop starts no further job.
        if row.job.is_empty() && row.number.is_some() && !taken_back && self.book.goes()? != Goes::Stopped {
            let (count, said) = (row.count, state.job_of(self.book, &form, row)??);
            return Ok(format!("try {count}. The repeat: {said}"));
        }
        let ran = if row.job.is_empty() { None } else { Some(self.book.job(&row.job)?) };
        if let Some(ran) = &ran
            && ["queued", "sending", "running"].contains(&ran.state.as_str())
        {
            if ran.state == "queued"
                && let Some((stamp, table)) = state.tables.last_mut()
                && table.waits.as_ref() != Some(&ran.note)
            {
                table.waits = Some(ran.note.clone());
                self.book.edit(stamp.id, &table.text())?;
            }
            return Ok(format!("job {} is {}: {}. Judge it after its end", row.job, ran.state, ran.note));
        }
        let came = match &ran {
            Some(ran) if its(ran) => Ok(number(&ran.number).filter(|_| ran.state == "done").ok_or(Outcome::Crashed)),
            Some(_) => Err("the job is not the one of this try, so it counts for nothing"),
            None => Err("the session ended before a job started"),
        };
        if row.count == 0 {
            let row = Row { job: String::new(), ..row };
            let row = match came {
                Ok(Ok(value)) => Row { outcome: Outcome::Start, number: Some(value), ..row },
                Ok(Err(outcome)) => Row { outcome, ..row },
                Err(_) => Row { outcome: Outcome::Cut, ..row },
            };
            let value = row.number;
            state.put(self.book, row)?;
            return match value {
                Some(value) => Ok(format!("the start is {value}. Change a file of `May change`, then `--try \"<what changed>\"`")),
                None => fail("the start gave no number: its job must end well and print one number and nothing else. `--start` again"),
            };
        }
        let Some((old, best)) = state.best() else { return fail("the notebook has a try and no start: write a new plan") };
        let count = row.count;
        let better = |value: f64| form.counts(form.gain(old, value));
        let mut why = String::new();
        let row = match came {
            // Only a commit that is on the branch can be kept or run again. This push drops none: the runner takes it only when
            // GitHub is at the best try too. So a stop took this one back, and an old checkout loses no better try.
            Ok(Ok(value)) if taken_back && better(value) => {
                self.book.push(false).map_err(|fault| {
                    fault.after(format!("the branch is not at the commit of try {count}: check out your branch as GitHub has it"))
                })?;
                Row { outcome: Outcome::Cut, number: Some(value), ..row }
            }
            Ok(Ok(value)) => match row.number {
                None if !better(value) => Row { outcome: Outcome::Worse, number: Some(value), ..row },
                // A stop starts no further job, so the try has no repeat.
                None if self.book.goes()? == Goes::Stopped => Row { outcome: Outcome::Cut, number: Some(value), ..row },
                None => {
                    // The repeat is a second job of the same commit.
                    let again = Row { number: Some(value), job: String::new(), ..row };
                    let said = state.job_of(self.book, &form, again)??;
                    return Ok(format!("try {count}: {value}. The repeat: {said}"));
                }
                Some(_) if better(value) => Row { outcome: Outcome::Kept, repeat: Some(value), ..row },
                Some(_) => Row { outcome: Outcome::NotRepeated, repeat: Some(value), ..row },
            },
            Ok(Err(outcome)) => Row { outcome, ..row },
            Err(reason) => {
                why = format!(": {reason}");
                Row { outcome: Outcome::Cut, ..row }
            }
        };
        let row = Row { job: String::new(), ..row };
        let said = if row.outcome == Outcome::Kept {
            let (first, again) = (row.number.unwrap_or(old), row.repeat.unwrap_or(old));
            let commit = row.commit.clone();
            state.put(self.book, row)?;
            format!("try {count}: {first}, and the repeat {again}: kept as {commit}")
        } else {
            self.uncommit(&state, &best)?;
            self.book.push(true)?;
            let value = row.number.map_or_else(String::new, |value| format!(" at {value}"));
            let said = format!("try {count}: {}{value}{why}, so its commit is taken back. The best is {old}", row.outcome.said());
            state.put(self.book, Row { commit: String::new(), ..row })?;
            said
        };
        match state.over(self.book)? {
            Some(why) => Ok(format!("{said}\n{}", state.end(self.book, why)?)),
            None => Ok(said),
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
    Row { count, outcome, number: None, repeat: None, commit: commit.to_string(), note: String::new(), job: String::new() }
}

#[cfg(test)]
mod tests;
