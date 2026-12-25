//! One session of an agent, from the fresh copy of the repository to its record.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base::repository::{COLLECT, Clone};
use base::routines::{self, agent_in};
use base::runs::{self, Alone, How, Told};
use base::{Computer, Fault, Result, Routine, consent, files, pause, places, tables};
use github::Gh;
use github::api::Api;
use github::app::Role;
use github::data::Milestone;
use github::login::{self, Login};
use github::milestones::{Preference, ranking};
use github::session::{ANSWERS, new_name};
use guard::role::PROTECTED;
use jiff::{SignedDuration, Zoned};
use serde_json::Value;
use session::agent::{Answer, Conversation, End, Fit};
use session::briefing::{Briefing, project_words};
use session::checks::command_minutes;
use session::copy::REPORT;
use session::reach::{self, Reach};
use session::setup::Setup;
use session::{Environment, Session, WorkingCopy};

use crate::beside::{RENEWAL, while_it_works};
use crate::preflight;
use crate::prompt::Prompt;

/// How long a session may work without a setting, in minutes, and how much later it is stopped.
const USUAL: u64 = 120;
const GRACE: u64 = 5;
/// The least that one shell command gets, in minutes.
const COMMAND: u64 = 10;
/// How many runs of an agent keep their working copy.
const KEPT: usize = 3;
/// The most of a report that its record has, in signs, and the most bytes that are read of it.
const SUMMARY: usize = 500;
const LONGEST: u64 = 5_000_000;

/// A start of one agent.
pub struct Start<'a> {
    pub routine: &'a Routine,
    /// The id of the constellation whose run starts it, and in words which session of that run it is. None by hand.
    pub of: Option<(&'a str, String)>,
    pub preference: &'a Preference,
}

/// Run one session to its end. Its record is written, but for one that a pause or another start of the same agent held back.
pub fn session(computer: &Computer, start: &Start) -> Result<Alone> {
    let (id, started) = (start.routine.id(), Zoned::now());
    let (by, tag) = match &start.of {
        Some((by, tag)) => (Some(by.to_string()), tag.clone()),
        None => (None, started.strftime("by hand %Y-%m-%d %H:%M").to_string()),
    };
    let time = runs::time(&started);
    let held = |how: How| Alone {
        id: id.into(),
        started: time.clone(),
        ended: time.clone(),
        how,
        tag: tag.clone(),
        by: by.clone(),
        summary: String::new(),
        told: None,
        limit: false,
    };
    if pause::on(computer, start.routine.repo()) {
        return Ok(held(How::Paused));
    }
    let Some(_alone) = files::lock(computer, &format!("{id}.lock"), false)? else { return Ok(held(How::Busy)) };
    let folder = runs::new_folder(computer, id, &started)?;
    let folder = folder.canonicalize().map_err(|error| Fault::at(&folder, error))?;
    // A run that was killed left its login, and no other session of this agent runs now.
    for old in runs::of(computer, id) {
        let _ = fs::remove_dir_all(old.join(reach::LOGIN));
    }
    let attempt =
        Attempt { computer, routine: with_target(computer, start.routine), tag: &tag, preference: start.preference, folder: &folder };
    let end = attempt.run().unwrap_or_else(|fault| Closing::of(How::PreflightFailed, fault.to_string()));
    let _ = fs::remove_dir_all(folder.join(reach::CACHE));
    let record =
        Alone { ended: runs::time(&Zoned::now()), summary: start_of(&end.summary), told: end.told, limit: end.limit, ..held(end.how) };
    runs::write_alone(&folder, &record)?;
    let all = runs::of(computer, id);
    for old in &all[..all.len().saturating_sub(KEPT)] {
        let _ = fs::remove_dir_all(old.join("work")); // its record stays
    }
    Ok(record)
}

fn start_of(text: &str) -> String {
    text.chars().take(SUMMARY).collect()
}

/// An agent that no constellation started works for the branch of one that it belongs to: the usual one, else the first by name.
fn with_target(computer: &Computer, routine: &Routine) -> Routine {
    let mut routine = routine.clone();
    if !routine.text("target").is_empty() {
        return routine;
    }
    let is_in = |one: &Routine| one.names("agents").iter().any(|member| Some(agent_in(member)) == routine.agent());
    let all = routines::of(computer, routine.repo());
    let mut targets: Vec<&str> =
        all.iter().filter(|one| one.constellation().is_some() && is_in(one)).map(|one| one.text("target")).collect();
    targets.retain(|target| !target.is_empty());
    targets.sort_unstable();
    let target = targets.iter().find(|target| **target == COLLECT).or(targets.first()).map(ToString::to_string);
    routine.0.insert("target".into(), target.unwrap_or_default().into());
    routine
}

/// How a session ended, for its record.
struct Closing {
    how: How,
    summary: String,
    told: Option<Told>,
    limit: bool,
}

impl Closing {
    fn of(how: How, summary: String) -> Closing {
        Closing { how, summary, told: None, limit: false }
    }
}

struct Attempt<'a> {
    computer: &'a Computer,
    routine: Routine,
    tag: &'a str,
    preference: &'a Preference,
    /// Of this run. The working copy is in it, and beside that all that belongs to the session and that it cannot write.
    folder: &'a Path,
}

impl Attempt<'_> {
    /// A fault says why no session started.
    fn run(&self) -> Result<Closing> {
        let (computer, routine) = (self.computer, &self.routine);
        let (repo, url) = (routine.repo(), routine.text("url"));
        let agent = preflight::fit(routine)?;
        // The sync of the run can be hours ago, and the branch can move at any moment. All that follows is of one accepted commit.
        let clone = Clone::open(computer, repo, url)?;
        preflight::is_new_enough(&clone.config()?.unwrap_or_default())?;
        consent::check(computer, &clone)?;
        let (commit, settings) = consent::accepted_state(computer, &clone)?;
        let protected = reach::protected(&settings, &PROTECTED)?;
        let (app, bot) = preflight::app(computer, repo, url)?; // before the setup, which can take long

        let work = WorkingCopy::fresh(&clone, url, &commit, &self.folder.join("work"))?;
        let briefing = Briefing::write(computer, &clone, routine, &commit, self.folder)?;
        let mut env = Environment::here().for_session(routine).without(login::is_the_persons);
        let role = Role::named(env.role())?;
        let setup = Setup { repo, settings: &settings, protected: &protected, log: &self.folder.join("setup.log") };
        if let Err(fault) = setup.run(computer, &work, &env) {
            return Ok(Closing::of(How::SetupFailed, fault.to_string()));
        }

        let program = computer.program()?;
        let answers = self.folder.join(ANSWERS);
        fs::create_dir(&answers).map_err(|error| Fault::at(&answers, error))?;
        let policy = Reach {
            agent: agent.as_ref(),
            settings: &settings,
            protected: &protected,
            program: &program,
            routine,
            tag: self.tag,
            me: base::github::ask(&clone.folder, "user").ok().and_then(|user| user["id"].as_u64()).unwrap_or(0),
            questions: &[],
        }
        .grant(computer, &work)?;
        login::act_as_the_app(work.folder(), url)?;
        self.name_the_session(&mut env, &program, &bot.email)?;

        let given = routine.0.get("max_minutes").and_then(Value::as_u64).filter(|minutes| *minutes > 0).unwrap_or(USUAL);
        let minutes = given.min(60 * 24 * 7);
        let ends = Zoned::now().checked_add(SignedDuration::from_mins(minutes as i64));
        let command_minutes = command_minutes(&settings, COMMAND);
        let prompt = Prompt {
            routine,
            briefing: &briefing,
            extra: &self.preference.words,
            project: &project_words(&clone, &commit, agent.as_ref())?,
            identity: &bot.login,
            tag: self.tag,
            program: &program,
            settings: &settings,
            command_minutes,
            ends: &ends.map_err(|error| Fault::new(format!("this computer's clock: {error}")))?,
            ranking: &self.ranking(&clone),
        };
        let fit = Fit::of(agent.as_ref())?;
        // The token comes last, so a start that is refused above has none.
        let mut login = Login::write(app.token(Api::here(), url, role)?, &bot.login, &self.folder.join(reach::LOGIN))?;
        let session = Session {
            prompt: prompt.text(computer),
            work: &work,
            env,
            account: agent.account(computer, repo)?,
            login: self.folder.join(reach::LOGIN),
            conversation: Conversation::New(new_name()?),
            name: format!("pulsar/{}", routine.id()),
            model: routine.text("model").into(),
            effort: routine.text("effort").into(),
            policy,
            limit: Duration::from_secs((minutes + GRACE) * 60),
            command_minutes,
            record: self.folder.into(),
        };
        if pause::on(computer, repo) {
            return Ok(Closing::of(How::Paused, "a pause came before the session started".into()));
        }
        let end = while_it_works(&mut login, RENEWAL, || app.token(Api::here(), url, role), &work, || fit.run(computer, &session));
        drop(login);
        Ok(match end {
            // Nobody knows how far it came, so it is no start that was refused.
            Err(fault) => Closing::of(How::Error, fault.to_string()),
            Ok(End::NotStarted { why, spent, .. }) => Closing { limit: spent, ..Closing::of(How::Error, why) },
            Ok(End::TimedOut) => Closing::of(How::Timeout, late(routine, minutes, prompt.settings)),
            Ok(End::Ended(answer)) => self.closed(&work, answer)?,
        })
    }

    /// Its caches, and the names on its commits: on GitHub a commit leads back to the run and to its records here.
    fn name_the_session(&self, env: &mut Environment, program: &Path, email: &str) -> Result<()> {
        places::caches_in(&self.folder.join(reach::CACHE)).into_iter().for_each(|(name, value)| env.set(name, value));
        env.set("PULSAR_SESSION", self.folder.join(reach::NOTE));
        let name = format!("pulsar-{} ({})", self.routine.agent().unwrap_or(self.routine.id()), self.tag);
        for who in ["AUTHOR", "COMMITTER"] {
            env.set(&format!("GIT_{who}_NAME"), &name);
            env.set(&format!("GIT_{who}_EMAIL"), email);
        }
        let own = program.parent().map(PathBuf::from);
        let path = std::env::join_paths(own.into_iter().chain(std::env::split_paths(env.path())));
        env.set("PATH", path.map_err(|error| Fault::new(format!("the PATH of the session: {error}")))?);
        Ok(())
    }

    /// GitHub's silence costs the session the owner's order, and nothing else.
    fn ranking(&self, clone: &Clone) -> String {
        if self.preference.instead {
            return String::new();
        }
        Gh::at(&clone.folder).all::<Milestone>("/milestones?state=open").map(|all| ranking(&all)).unwrap_or_default()
    }

    /// The report is the file that the session wrote: a hook that speaks last would replace the last message.
    fn closed(&self, work: &WorkingCopy, answer: Answer) -> Result<Closing> {
        let written = work.read(REPORT, LONGEST).map(|bytes| String::from_utf8_lossy(&bytes).trim().to_string());
        let report = written.filter(|text| !text.is_empty()).unwrap_or(answer.text);
        files::write_whole(&self.folder.join("report.md"), &format!("{report}\n"))?;
        let blocked = report.to_lowercase().starts_with("blocked:");
        let (how, summary) = match answer.cut {
            Some(why) => (How::Cut, format!("cut: {why}")),
            None if answer.failed => (How::Error, report),
            None if blocked => (How::Blocked, report),
            None => (How::Success, report),
        };
        let told = Told { exit_code: answer.code, session_id: answer.conversation, cost_usd: answer.cost_usd };
        Ok(Closing { how, summary, told: Some(told), limit: answer.spent })
    }
}

fn late(routine: &Routine, minutes: u64, settings: &base::Table) -> String {
    let checks = tables::table(settings, "ci").get("check_minutes").and_then(Value::as_f64).filter(|minutes| *minutes > 0.0);
    let agent = routine.agent().unwrap_or(routine.id());
    let why = checks.map_or_else(
        || "when the checks are slow, `pulsar verify` measures them for `[ci] check_minutes`".to_string(),
        |checks| {
            format!(
                "the full checks take about {checks} min: give the agent more `max_minutes`, or fewer `max_tasks`: `pulsar set \
                 {agent}.max_minutes <n>`"
            )
        },
    );
    format!("stopped at its limit of {minutes} min; {why}")
}
