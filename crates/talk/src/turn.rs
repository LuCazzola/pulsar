//! One turn of a talk: a session of the planner's coding agent hears a message, and its last message is read as data.
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use base::repository::Clone;
use base::text::first_written;
use base::{Computer, Fault, Result, Routine, computer, consent, routines};
use github::asking::new_name;
use github::login::is_the_persons;
use run::preflight::fit;
use run::spend::Ledger;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use session::agent::{self, Answer, Conversation, End, Fit, Guard, Kind};
use session::{Environment, Policy, Session, WorkingCopy};

use crate::Talks;
use crate::record::Id;

/// What the runner puts into the copy of a project, beside the files of the repository.
pub const NOTES: &str = ".pulsar-talk";
/// How long one session may take, in seconds.
const LIMIT: u64 = 420;
/// The person waits for the next question, so the session thinks no harder than this.
const EFFORTS: [&str; 2] = ["low", "medium"];

/// Why a turn ended without an answer.
pub enum Stopped {
    /// The person reads this as it is.
    Said(String),
    Late,
    Broke(Fault),
}

impl From<Fault> for Stopped {
    fn from(fault: Fault) -> Stopped {
        Stopped::Broke(fault)
    }
}

/// The object in the last message of a session, or what is wrong with it. That goes back to the session, and never to the page:
/// it can hold words of a file.
pub fn read<T: DeserializeOwned>(message: &str) -> Result<T, Vec<String>> {
    let bare = message.trim();
    let bare = bare.strip_prefix("```").and_then(|rest| Some(rest.split_once('\n')?.1.rsplit_once("```")?.0)).unwrap_or(bare);
    match serde_json::from_str::<Value>(bare) {
        Ok(said) if said.is_object() => {
            serde_json::from_value(said).map_err(|error| vec![format!("the object has a form that pulsar does not know: {error}")])
        }
        _ => Err(vec!["the last message is not one JSON object alone".into()]),
    }
}

/// A folder with nothing in it. What stands there goes, and of a link only the link.
pub fn new_folder(path: &Path) -> Result<()> {
    let gone = match fs::symlink_metadata(path) {
        Ok(about) if about.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    };
    gone.and_then(|()| fs::create_dir_all(path)).map_err(|error| Fault::at(path, error))
}

impl Talks {
    /// The clone and its accepted commit. A talk starts the coding agent as the settings of the repository say, so it needs the
    /// person's yes to them, as a run does.
    pub(crate) fn accepted(&self) -> Result<(Clone, String), Stopped> {
        let clone = Clone::open(&self.computer, &self.repo, &self.url)?;
        consent::check(&self.computer, &clone).map_err(|why| Stopped::Said(first_written(&why.to_string(), 300)))?;
        let (commit, _) = consent::accepted_state(&self.computer, &clone)?;
        Ok((clone, commit))
    }

    /// Say something to the conversation `session`, or to a new one for "". The answer is what `read` takes from the last message,
    /// with the id of the conversation. A message in a wrong form goes back once: None when the second one is wrong too.
    pub(crate) fn hear<T>(
        &self,
        id: &Id,
        work: &WorkingCopy,
        say: &str,
        session: &str,
        read: impl Fn(&str) -> Result<T, Vec<String>>,
    ) -> Result<Option<(T, String)>, Stopped> {
        let first = if session.is_empty() { Conversation::New(new_name()?) } else { Conversation::Again(session.into()) };
        let answer = self.session(id, work, say, first)?;
        let faults = match read(&answer.text) {
            Ok(said) => return Ok(Some((said, answer.conversation))),
            Err(faults) => faults,
        };
        let faults: String = faults.iter().map(|fault| format!("- {fault}\n")).collect();
        let say = format!("Your last message was not accepted:\n{faults}Send it again, as one JSON object alone.");
        let answer = self.session(id, work, &say, Conversation::Again(answer.conversation))?;
        Ok(read(&answer.text).ok().map(|said| (said, answer.conversation)))
    }

    /// One session in `work`, which only reads there. Its cost is in the ledger.
    fn session(&self, id: &Id, work: &WorkingCopy, say: &str, conversation: Conversation) -> Result<Answer, Stopped> {
        let planner = self.planner();
        let agent = fit(&planner)?;
        self.may_pay().map_err(|why| Stopped::Said(why.to_string()))?;
        let around = self.store.around(id);
        let record = around.join("said");
        fs::create_dir_all(&record).map_err(|error| Fault::at(&record, error))?;
        let guard = [self.computer.program()?.display().to_string(), "talk-guard".into(), work.folder().display().to_string()];
        let effort = planner.text("effort");
        let limit = computer::variable("PULSAR_TALK_SECONDS").and_then(|seconds| seconds.parse().ok()).unwrap_or(LIMIT);
        let session = Session {
            // The coding agent itself opens a file that a prompt names after an `@`, and no guard sees that. This is the same sign
            // in JSON, and the planner reads it so.
            prompt: say.replace('@', "\\u0040"),
            work,
            env: environment(),
            account: agent.account(&self.computer, &self.repo)?,
            login: around.join("no-login"), // it is never made, so `gh` finds no login at all
            conversation,
            name: format!("pulsar/{}-talk", self.repo),
            model: planner.text("model").into(),
            effort: if EFFORTS.contains(&effort) { effort } else { "medium" }.into(),
            policy: Policy {
                private: private(&self.computer, work.folder())?,
                guards: vec![Guard { command: guard.into(), kinds: vec![Kind::Other] }],
                reads_only: true,
                ..Policy::default()
            },
            limit: Duration::from_secs(limit),
            command_minutes: 0,
            record,
        };
        let ledger = Ledger::of(&self.computer, &self.repo);
        let spending = ledger.begin(planner.agent().unwrap_or("planner"), "", session.limit)?;
        let end = Fit::of(agent.as_ref()).and_then(|fit| fit.run(&self.computer, &session));
        let usd = match &end {
            Ok(End::NotStarted { .. }) => Some(0.0),
            Ok(End::Ended(answer)) => answer.cost_usd,
            Ok(End::TimedOut) | Err(_) => None,
        };
        ledger.end(spending, usd)?;
        match end? {
            End::Ended(answer) if !answer.failed => Ok(answer),
            End::Ended(Answer { text: why, .. }) | End::NotStarted { why, .. } => Err(Fault::new(why).into()),
            End::TimedOut => Err(Stopped::Late),
        }
    }

    /// The planner of this repository: its model answers, and its account pays.
    fn planner(&self) -> Routine {
        let mut plans = routines::of(&self.computer, &self.repo);
        plans.retain(|one| one.agent().is_some() && one.text("can") == "plan");
        let usual = plans.iter().position(|one| one.agent() == Some("planner")).unwrap_or(0);
        if plans.is_empty() { routine(json!({"repo": self.repo, "agent": "planner"})) } else { plans.swap_remove(usual) }
    }
}

fn routine(of: Value) -> Routine {
    Routine(of.as_object().cloned().unwrap_or_default())
}

/// Nothing in it leads to GitHub or to a key. The session has the role that writes no code, and belongs to no agent.
fn environment() -> Environment {
    Environment::here().for_session(&routine(json!({"can": "plan"}))).without(is_the_persons)
}

/// What no tool of a talk reads: the logins, the person's own settings, and all of the runner's state but the folder `work`.
fn private(computer: &Computer, work: &Path) -> Result<Vec<String>> {
    let mut out: Vec<String> = ["~/.config/gh/", "~/.ssh/", "~/.git-credentials"].map(str::to_string).into();
    out.push(format!("{}/", computer.config.display()));
    out.extend(agent::all().iter().flat_map(|agent| agent.login_files(computer)).map(|file| file.display().to_string()));
    let mut at = computer.state.canonicalize().map_err(|error| Fault::at(&computer.state, error))?;
    let way = work.strip_prefix(&at).map_err(|_| Fault::at(work, "is not in the runner's state"))?.to_path_buf();
    for name in &way {
        for entry in fs::read_dir(&at).map_err(|error| Fault::at(&at, error))? {
            let entry = entry.map_err(|error| Fault::at(&at, error))?;
            if entry.file_name() != name {
                out.push(format!("{}{}", entry.path().display(), if entry.path().is_dir() { "/" } else { "" }));
            }
        }
        at.push(name);
    }
    Ok(out)
}
