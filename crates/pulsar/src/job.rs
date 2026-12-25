//! `pulsar places` and `pulsar job`: in a session each asks the runner, and in the person's terminal it answers itself.
use std::time::{Duration, Instant};

use base::programs::git;
use base::{Computer, Fault, Result, fail};
use clap::{Args, Subcommand};
use github::Session;
use jobs::store::{self, Job};
use jobs::{asked, view};
use serde::Deserialize;
use serde_json::json;

/// One command of a session may run 10 minutes.
const WAIT: Duration = Duration::from_secs(9 * 60);
/// Between two questions how a short job goes, from the first to the longest.
const ASKS: [Duration; 2] = [Duration::from_millis(200), Duration::from_secs(2)];

#[derive(Subcommand)]
pub enum Action {
    /// For an agent session: `pulsar job start --issue 12 --name "train base" --hours 6 --gpus 1 -- python train.py`
    Start(Box<Start>),
    /// The jobs, the oldest first
    List,
    /// One job: its state, its command and the end of its log
    Show { id: String },
    /// The log of a job
    Log { id: String },
    /// Where the results of a job are
    Result { id: String },
    /// End a job
    Stop {
        #[arg(required_unless_present = "all", conflicts_with = "all", default_value = "", hide_default_value = true)]
        id: String,
        /// For a person: each job of this computer
        #[arg(long)]
        all: bool,
    },
}

#[derive(Args)]
pub struct Start {
    /// A few plain words
    #[arg(long)]
    name: String,
    /// It waits for the job, and gets the result
    #[arg(long, default_value_t = 0)]
    issue: u64,
    /// Your estimate, from a measured step. The job is stopped at 1.5 times of it
    #[arg(long, default_value = "0", value_parser = amount)]
    hours: f64,
    #[arg(long, default_value_t = 0)]
    gpus: u32,
    /// Free memory that each GPU needs
    #[arg(long, default_value = "0", value_parser = amount)]
    gpu_gb: f64,
    #[arg(long, default_value = "0", value_parser = amount)]
    cpus: f64,
    #[arg(long, default_value = "0", value_parser = amount)]
    memory_gb: f64,
    /// A name from `pulsar places`
    #[arg(long, default_value = "")]
    image: String,
    /// The job reads it in /data/<name>; repeat for more
    #[arg(long, value_name = "NAME")]
    data: Vec<String>,
    /// What the job writes there comes back; its path is in $PULSAR_OUT too
    #[arg(long, value_name = "FOLDER", default_value = "out")]
    results: String,
    /// A line of the log, such as `step {n}/{of}`
    #[arg(long, value_name = "FORM", default_value = "")]
    progress: String,
    /// A nickname from `pulsar places`
    #[arg(long, default_value = "any")]
    place: String,
    /// Wait here for a job of some minutes
    #[arg(long)]
    wait: bool,
    /// The command inside the box
    #[arg(last = true, value_name = "COMMAND")]
    run: Vec<String>,
}

/// JSON has no sign for a number without an end, so such a one would reach the runner as none at all.
fn amount(text: &str) -> Result<f64, String> {
    text.parse().ok().filter(|number: &f64| number.is_finite() && *number >= 0.0).ok_or_else(|| "a number, 0 or more".into())
}

/// The session that types this. None for a person, and a fault for a session that hides its note.
fn session() -> Result<Option<Session>> {
    let session = Session::here()?;
    if session.is_none() && base::computer::in_session_of_an_agent() {
        return fail("the note of this session is not named in PULSAR_SESSION, so the runner cannot be asked");
    }
    Ok(session)
}

pub fn places(computer: &Computer) -> Result<()> {
    let Some(session) = session()? else {
        return fail("this is for an agent session. `pulsar place list` shows a person their places");
    };
    computer.tell(session.ask("jobs", json!({"act": "places"}))?);
    Ok(())
}

/// Whether all went well: a short job that failed ends the command that waited for it with 1.
pub fn job(computer: &Computer, action: Action) -> Result<bool> {
    let session = session()?;
    let (id, act) = match &action {
        Action::Start(wanted) => return start(computer, &Session::needed("job start")?, wanted),
        Action::List => ("", "list"),
        Action::Show { id } => (id.as_str(), "show"),
        Action::Log { id } => (id.as_str(), "log"),
        Action::Result { id } => (id.as_str(), "result"),
        Action::Stop { id, .. } => (id.as_str(), "stop"),
    };
    if let Some(session) = session {
        computer.tell(session.ask("jobs", json!({"act": act, "id": id}))?);
        return Ok(true);
    }
    match action {
        Action::Start(_) => {}
        Action::List => {
            let (jobs, damaged) = store::all(computer);
            jobs.iter().for_each(|job| computer.tell(view::line(job)));
            damaged.iter().for_each(|fault| computer.warn(format!("pulsar: {fault}")));
            if jobs.is_empty() {
                computer.tell("no job yet");
            }
        }
        Action::Show { id } => computer.tell(view::whole(&named(computer, &id)?)),
        Action::Log { id } => computer.tell(view::log(computer, &named(computer, &id)?)?),
        Action::Result { id } => {
            let folder = named(computer, &id)?.folder(computer);
            let [results, held] = ["results", "held"].map(|name| folder.join(name).display().to_string());
            computer.tell(format!("{results}\nwith a private name in them, not shown to agents: {held}"));
        }
        Action::Stop { all: true, .. } => {
            for job in store::active(computer) {
                computer.tell(asked::stop(computer, &job, "the person stopped all jobs")?);
            }
        }
        Action::Stop { id, all: false } => {
            computer.tell(asked::stop(computer, &named(computer, &id)?, "the person stopped it")?);
        }
    }
    Ok(true)
}

fn named(computer: &Computer, id: &str) -> Result<Job> {
    store::read(computer, id)?.ok_or_else(|| Fault::new(format!("no job `{id}` here: `pulsar job list` shows them")))
}

fn start(computer: &Computer, session: &Session, wanted: &Start) -> Result<bool> {
    #[derive(Deserialize)]
    struct Said {
        id: String,
        text: String,
    }
    let said = session.ask(
        "job",
        json!({
            "sha": git(".".as_ref(), &["rev-parse", "HEAD"]).text(), "issue": wanted.issue, "name": wanted.name, "run": wanted.run,
            "hours": wanted.hours, "gpus": wanted.gpus, "gpu_gb": wanted.gpu_gb, "cpus": wanted.cpus, "memory_gb": wanted.memory_gb,
            "image": wanted.image, "data": wanted.data, "results": wanted.results, "progress": wanted.progress,
            "wanted": wanted.place, "short": wanted.wait,
        }),
    )?;
    let Said { id, text } = serde_json::from_str(&said).map_err(|_| Fault::new("the runner did not say which job it started"))?;
    computer.tell(text);
    if !wanted.wait {
        return Ok(true);
    }
    let (end, [mut pause, longest]) = (Instant::now() + WAIT, ASKS);
    let state = loop {
        let state = session.ask("jobs", json!({"act": "state", "id": id}))?;
        if !["queued", "sending", "running"].contains(&state.as_str()) {
            break state;
        }
        if Instant::now() > end {
            let minutes = WAIT.as_secs() / 60;
            return fail(format!("{id} is still {state} after {minutes} minutes, and goes on: `pulsar job show {id}`"));
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(longest);
    };
    computer.tell(session.ask("jobs", json!({"act": "show", "id": id}))?);
    Ok(state == "done")
}
