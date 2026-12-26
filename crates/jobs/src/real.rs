//! The real test of a place: the test of its box, a job from its start to its result, a job whose line is cut and a job that
//! is stopped. The jobs go the way of each other job, so the limits of the place hold for them.
//!
//! The person pastes the [`Report`] elsewhere, so it names nothing private: each of its sentences is a fixed one of ours. What
//! a place or `ssh` says goes to the person's terminal alone.
use std::fmt::Write as _;
use std::fs;
use std::time::{Duration, Instant};

use base::text::{random, sha256};
use base::{Computer, Fault, Result};

use crate::place::{Kind, Place};
use crate::reach::Way;
use crate::store::{self, Job, State, hours_since};
use crate::there::{Seen, There};
use crate::{choose, step, trial};

/// Between two looks at a job. A cluster is asked less often.
const LOOK: Duration = Duration::from_millis(500);
const CLUSTER_LOOK: Duration = Duration::from_secs(15);
/// A job that its place does not know for so long, in seconds: a start or an end can take a moment.
const GONE_SECONDS: f64 = 20.0;
/// For a job to end after its stop, and for its processes to go.
const STOP: Duration = Duration::from_secs(120);
/// For a stopped job that the place cannot say anything about, such as on a cluster with no record of past jobs: the watcher
/// gives it up after some minutes, and it is stopped then.
const STOP_UNKNOWN: Duration = Duration::from_secs(8 * 60);
const PROCESSES: Duration = Duration::from_secs(10);
/// The same on a cluster, which can take its time to end a job.
const CLUSTER_PROCESSES: Duration = Duration::from_secs(120);
/// For how long the job that is stopped would go on, in seconds.
const LONG: u64 = 300;
const PRESSED: &str = "you pressed Ctrl-C";
const BOX: &str = "the box holds back what it must";
const WHOLE: &str = "a job from its start to its result";
const CUT: &str = "a job whose line is cut while it runs";
const STOPPED: &str = "a job that is stopped while it runs";

/// The person at the terminal, while the test runs.
pub trait Person {
    fn tell(&self, line: String);
    /// How often Ctrl-C was pressed so far.
    fn presses(&self) -> u32;
    /// Sign in, with the terminal as `ssh` needs it. True at once when the connection stands.
    fn sign_in(&self, way: &Way) -> Result<bool>;
}

pub struct Options {
    pub gpus: usize,
    /// "" for a place with no image.
    pub image: String,
    /// How long the line stays cut.
    pub cut: Duration,
    /// The longest that each job may wait for its turn.
    pub wait: Duration,
}

/// What came out of a step. Each sentence is one of ours, so that no private word gets in.
enum Outcome {
    Passed(&'static str),
    /// It has no meaning here, or an earlier step leaves it none.
    NotDone(&'static str),
    Failed {
        why: &'static str,
        next: &'static str,
    },
}

struct Line {
    step: &'static str,
    outcome: Outcome,
    took: Duration,
    /// The job whose log says more.
    job: Option<String>,
}

pub struct Report {
    kind: Kind,
    gpus: usize,
    lines: Vec<Line>,
    /// What a Ctrl-C or a fault left at the place.
    left: Option<&'static str>,
}

impl Report {
    /// Whether no step failed, and the person let each one run.
    pub fn passed(&self) -> bool {
        self.left.is_none() && self.lines.iter().all(|line| !matches!(line.outcome, Outcome::Failed { .. }))
    }

    pub fn text(&self) -> String {
        let date = jiff::Zoned::now().strftime("%Y-%m-%d").to_string();
        let mut text = format!(
            "pulsar {}: the real test of a place\ndate: {date}\nkind: {}\nGPUs of each job: {}\n",
            env!("CARGO_PKG_VERSION"),
            self.kind.name(),
            self.gpus
        );
        for Line { step, outcome, took, job } in &self.lines {
            let seconds = took.as_secs();
            let _ = match outcome {
                Outcome::Passed(what) => write!(text, "pass      {step}: {what} ({seconds} s)"),
                Outcome::NotDone(why) => write!(text, "not done  {step}: {why}"),
                Outcome::Failed { why, next } => {
                    let log = job.as_ref().map_or_else(String::new, |id| format!(". Its log: `pulsar job log {id}`"));
                    write!(text, "FAIL      {step}: {why} ({seconds} s). Next: {next}{log}")
                }
            };
            text.push('\n');
        }
        if let Some(left) = self.left {
            let _ = writeln!(text, "at the place: {left}");
        }
        text
    }
}

/// Why a step did not come to its own end.
enum Halt {
    Failed(&'static str, &'static str),
    Pressed,
    Fault(Fault),
}

impl From<Fault> for Halt {
    fn from(fault: Fault) -> Halt {
        Halt::Fault(fault)
    }
}

/// What a step that did not come to its own end leaves at the place.
struct Left {
    words: &'static str,
    /// Whether its job may still count at the place.
    open: bool,
}

type Step = std::result::Result<&'static str, Halt>;

struct Real<'a> {
    there: &'a There<'a>,
    person: &'a dyn Person,
    options: &'a Options,
    /// The job of the step that runs now.
    job: Option<String>,
}

/// Do all steps at the place, one after the other.
pub fn run(there: &There, person: &dyn Person, options: &Options) -> Report {
    let kind = there.place().kind();
    let mut real = Real { there, person, options, job: None };
    let mut report = Report { kind, gpus: options.gpus, lines: Vec::new(), left: None };
    person.tell(format!("each job waits {} minutes for its turn at most. Ctrl-C stops the test", options.wait.as_secs() / 60));
    let mut seen = None;
    let mut bar: Option<&'static str> = None;
    for name in [BOX, WHOLE, CUT, STOPPED] {
        let skip = bar.or_else(|| (name == CUT && kind == Kind::Here).then_some("this computer has no line to cut"));
        if let Some(why) = skip {
            report.lines.push(Line { step: name, outcome: Outcome::NotDone(why), took: Duration::ZERO, job: None });
            continue;
        }
        person.tell(format!("step: {name}"));
        let began = Instant::now();
        real.job = None;
        let done = match name {
            BOX => real.boxed().map(|found| {
                seen = Some(found);
                "each line of the test said pass"
            }),
            _ => match &seen {
                Some(seen) if name == WHOLE => real.whole(seen),
                Some(seen) if name == CUT => real.cut(seen),
                Some(seen) => real.stopped(seen),
                None => Err(Halt::Failed("the place was not looked at", "run this command again")),
            },
        };
        let outcome = match done {
            Ok(what) => Outcome::Passed(what),
            Err(halt) => {
                // Whatever went wrong: no job of this test goes on.
                let left = real.abandon();
                if left.open {
                    bar = Some("the job of an earlier step is not closed yet: run this command again in some minutes");
                    report.left = Some(left.words);
                }
                match halt {
                    Halt::Failed(why, next) => Outcome::Failed { why, next },
                    Halt::Pressed => {
                        (bar, report.left) = (Some(PRESSED), Some(left.words));
                        Outcome::Failed { why: PRESSED, next: "run this command again" }
                    }
                    Halt::Fault(fault) => {
                        person.tell(format!("  {fault}"));
                        report.left = Some(left.words);
                        Outcome::Failed { why: "this computer had a fault", next: "the lines on your terminal say which" }
                    }
                }
            }
        };
        if name == BOX && matches!(outcome, Outcome::Failed { .. }) {
            bar = bar.or(Some("the test of the box did not pass"));
        }
        report.lines.push(Line { step: name, outcome, took: began.elapsed(), job: real.job.take() });
    }
    report
}

impl Real<'_> {
    fn computer(&self) -> &Computer {
        self.there.computer()
    }

    fn place(&self) -> &Place {
        self.there.place()
    }

    fn look_every(&self) -> Duration {
        // Never less often than a cut line lasts, so that one look falls in it.
        if self.place().kind() == Kind::Slurm { CLUSTER_LOOK.min(self.options.cut) } else { LOOK }
    }

    fn processes_go_within(&self) -> Duration {
        if self.place().kind() == Kind::Slurm { CLUSTER_PROCESSES } else { PROCESSES }
    }

    /// Wait, and hear a Ctrl-C soon.
    fn sleep(&self, how_long: Duration) -> std::result::Result<(), Halt> {
        let end = Instant::now() + how_long;
        loop {
            if self.person.presses() > 0 {
                return Err(Halt::Pressed);
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            std::thread::sleep(left.min(Duration::from_millis(100)));
        }
    }

    fn sign_in(&self) -> std::result::Result<(), Halt> {
        if self.place().kind() == Kind::Here || self.person.sign_in(self.there.way())? {
            return Ok(());
        }
        Err(Halt::Failed("ssh did not sign in", "run `pulsar place login <nickname>`, then this command again"))
    }

    /// The test of the box, as `pulsar place test` runs it alone.
    fn boxed(&mut self) -> std::result::Result<Seen, Halt> {
        self.sign_in()?;
        let seen = self.there.look().map_err(|trouble| {
            self.person.tell(format!("  {trouble}"));
            Halt::Failed("the place did not answer", "`pulsar place test <nickname>` says why")
        })?;
        if let Some(why) = self.there.unfit(&seen)? {
            self.person.tell(format!("  {why}"));
            return Err(Halt::Failed("the place is unfit for jobs", "change what the line on your terminal names"));
        }
        let job = trial::begin(self.there, &seen, self.options.gpus, &self.options.image)?;
        self.job = Some(job.id.clone());
        self.fits(&job, &seen)?;
        let job = self.drive(&job.id, self.options.wait + STOP, |_| false)?;
        for (held, what) in self.there.facts().verdict {
            self.person.tell(format!("  {}  {what}", if held { "pass" } else { "FAIL" }));
        }
        if job.state != State::Done || !self.there.is_ready() {
            return Err(Halt::Failed("the box did not hold", "read the lines on your terminal, and change the box of the place"));
        }
        Ok(seen)
    }

    /// A job that the limits of the place never let in would wait for days.
    fn fits(&self, job: &Job, seen: &Seen) -> std::result::Result<(), Halt> {
        let Some(why) = choose::too_small(self.there, job, seen)? else { return Ok(()) };
        self.person.tell(format!("  the place {why}"));
        Err(Halt::Failed("the place takes no such job", "change --gpus, --image or the limits in the file of the place"))
    }

    /// Put a job of ours in the queue, with a file of random content as its code. `seconds`: how long it runs at least.
    fn queue(&mut self, seen: &Seen, name: &str, script: &str, seconds: u64) -> std::result::Result<(Job, String), Halt> {
        let id = store::new_id()?;
        // A first byte of nothing: the file is no text, so nothing in it is rewritten on its way back.
        let sent = format!("\0{}", random::<4096>()?);
        let limit = self.place().limits().hours;
        let hours = (2.0 * seconds as f64 / 3600.0).max(0.1);
        let job = Job {
            id: id.clone(),
            asked: store::now(),
            name: format!("real test: {name}"),
            // The last word marks its processes, so that a look can find them.
            run: ["sh", "-c", script, &format!("pulsar-left-{id}")].map(String::from).into(),
            hours: if limit > 0.0 { hours.min(limit) } else { hours },
            results: "out".into(),
            real: true,
            wanted: self.place().name().to_string(),
            waited_for: self.place().kind() != Kind::Slurm,
            gpus: self.options.gpus,
            image: self.options.image.clone(),
            note: "waits to be sent".into(),
            told: true,
            ..Job::default()
        };
        self.fits(&job, seen)?;
        let code = trial::tar_of("sent", sent.as_bytes())?;
        store::prepare(self.computer(), &job, |file| fs::write(file, code).map_err(|error| Fault::at(file, error)))?;
        self.job = Some(id);
        store::queue(self.computer(), &job)?;
        Ok((job, sha256(sent.as_bytes())))
    }

    /// Look at the job until it ended or is `there`. A job that the place does not know any more ends the step.
    fn drive(&self, id: &str, longest: Duration, there: impl Fn(&Job) -> bool) -> std::result::Result<Job, Halt> {
        let end = Instant::now() + longest;
        let mut said = String::new();
        loop {
            self.sleep(Duration::ZERO)?;
            let job = step::pass_over(self.computer(), id)?;
            let note = if job.note.is_empty() { String::new() } else { format!(": {}", job.note) };
            let now = format!("  {}{note}", job.state.name());
            if now != said {
                said = now;
                self.person.tell(said.clone());
            }
            // A job that was stopped can be unknown for a while: then the rule of each job closes it.
            let unknown = !job.gone.is_empty() && hours_since(&job.gone) * 3600.0 >= GONE_SECONDS;
            if job.state == State::Lost || unknown && store::stopping(self.computer(), &job).is_none() {
                return Err(Halt::Failed("the job vanished: the place does not know it any more", "see whether the place started anew"));
            }
            if !job.state.is_active() || there(&job) {
                return Ok(job);
            }
            if Instant::now() > end {
                return Err(Halt::Failed("the job did not get so far in its longest wait", "run again with a longer --wait"));
            }
            self.sleep(self.look_every())?;
        }
    }

    /// Wait until the job runs.
    fn started(&self, id: &str) -> std::result::Result<(), Halt> {
        let job = self.drive(id, self.options.wait, |job| job.state == State::Running)?;
        if job.state == State::Running {
            return Ok(());
        }
        Err(Halt::Failed("the job ended before it was seen to run", "read its log"))
    }

    /// Whether the job ended well, and the file that came back is the one that was sent.
    fn came_back(&self, job: &Job, sent: &str) -> std::result::Result<(), Halt> {
        if job.state != State::Done {
            return Err(Halt::Failed("the job did not end well", "read its log"));
        }
        let back = fs::read(job.folder(self.computer()).join("results/back"));
        if back.as_ref().is_ok_and(|back| sha256(back) == sent) {
            return Ok(());
        }
        if back.is_err() {
            return Err(Halt::Failed("the file did not come back", "`pulsar job show <id>` says why, such as a limit of the place"));
        }
        Err(Halt::Failed("the file that came back is not the one that was sent", "give this place no work before its log says why"))
    }

    fn whole(&mut self, seen: &Seen) -> Step {
        let (job, sent) = self.queue(seen, "a result", r#"cp sent "$PULSAR_OUT/back""#, 1)?;
        let job = self.drive(&job.id, self.options.wait + STOP, |_| false)?;
        self.came_back(&job, &sent)?;
        Ok("a file went there, and came back with the same digest")
    }

    fn cut(&mut self, seen: &Seen) -> Step {
        let way = self.there.way();
        // It goes on for a while after the line is back.
        let runs = (2 * self.options.cut).max(4 * self.look_every()).as_secs().max(2);
        let script = format!(r#"sleep {runs} && cp sent "$PULSAR_OUT/back""#);
        let (job, sent) = self.queue(seen, "a cut line", &script, runs)?;
        self.started(&job.id)?;
        way.cut(self.options.cut)?;
        self.person.tell(format!("  the line is cut for {} seconds", self.options.cut.as_secs()));
        let mut silent = false;
        while way.is_cut() {
            silent |= !step::pass_over(self.computer(), &job.id)?.unseen.is_empty();
            self.sleep(self.look_every().min(self.options.cut / 4))?;
        }
        way.mend()?;
        self.person.tell("  the line is back".into());
        self.sign_in()?;
        let job = self.drive(&job.id, self.options.wait + Duration::from_secs(runs) + STOP, |_| false)?;
        if !silent {
            return Err(Halt::Failed("no look found the line cut", "run this command again"));
        }
        self.came_back(&job, &sent)?;
        Ok("it went on without the line, and its whole result came after it")
    }

    /// How much of the job goes on there, asked until `enough` says so or the time is over. None when the place never said.
    fn processes(&self, job: &Job, longest: Duration, enough: impl Fn(u64) -> bool) -> std::result::Result<Option<u64>, Halt> {
        let end = Instant::now() + longest;
        let mut last = None;
        loop {
            match self.there.left(job) {
                Ok(count) => last = Some(count),
                Err(trouble) => self.person.tell(format!("  {trouble}")),
            }
            if last.is_some_and(&enough) || Instant::now() > end {
                return Ok(last);
            }
            self.sleep(self.look_every())?;
        }
    }

    fn stopped(&mut self, seen: &Seen) -> Step {
        // `; :` keeps the shell, and with it the mark, beside the `sleep`.
        let (job, _) = self.queue(seen, "a stop", &format!("sleep {LONG}; :"), LONG)?;
        self.started(&job.id)?;
        let job = step::pass_over(self.computer(), &job.id)?;
        // A look that sees nothing now would see nothing after the stop too.
        if !self.processes(&job, self.processes_go_within(), |count| count > 0)?.is_some_and(|count| count > 0) {
            return Err(Halt::Failed("the look at the place does not see the job while it runs", "report this: no stop can be shown here"));
        }
        store::stop(self.computer(), &job, "the real test stops it")?;
        let job = self.drive(&job.id, STOP_UNKNOWN, |_| false)?;
        if job.state != State::Stopped {
            return Err(Halt::Failed("it did not end as a stopped job", "read its log"));
        }
        match self.processes(&job, self.processes_go_within(), |count| count == 0)? {
            Some(0) => Ok("it ended as stopped, and no process of it is left"),
            Some(_) => Err(Halt::Failed("a process of the job goes on after the stop", "end it at the place by hand, and report this")),
            None => Err(Halt::Failed("the place did not say what is left of the job", "look there by hand, then run this again")),
        }
    }

    /// Stop the job of the step, when it has not ended, and say what stays at the place. A second Ctrl-C does not wait for it.
    fn abandon(&self) -> Left {
        const LATER: Left =
            Left { words: "a job may run on: the timer stops it as soon as the place answers, and `pulsar job list` shows it", open: true };
        const NOTHING: Left = Left { words: "no job of this test runs there", open: false };
        let presses = self.person.presses();
        if let Err(fault) = self.there.way().mend() {
            self.person.tell(format!("  {fault}"));
        }
        let Some(id) = &self.job else { return NOTHING };
        let end = Instant::now() + STOP;
        let mut asked = false;
        loop {
            let job = match step::pass_over(self.computer(), id) {
                Ok(job) => job,
                Err(fault) => {
                    self.person.tell(format!("  {fault}"));
                    return LATER;
                }
            };
            if !job.state.is_active() {
                let folder = Left { words: "no job of this test runs there, and the folder of one stays", open: false };
                return if job.note.contains("stay") { folder } else { NOTHING };
            }
            // Its stop went there once already. The timer closes a job that the place never knows again.
            if asked && !job.gone.is_empty() {
                return Left { words: "the place does not know the job of a step any more, and the timer closes it", open: true };
            }
            if !asked {
                self.person.tell("  the job of this step is stopped".into());
                if let Err(fault) = store::stop(self.computer(), &job, "the real test of the place ended") {
                    self.person.tell(format!("  {fault}"));
                    return LATER;
                }
                asked = true;
            }
            if Instant::now() > end || self.person.presses() > presses.max(1) {
                return LATER;
            }
            std::thread::sleep(LOOK);
        }
    }
}
