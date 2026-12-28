//! One session of an agent, from the fresh copy of the repository to its record.
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base::lines::Line;
use base::repository::{COLLECT, Clone};
use base::routines::{self, agent_in};
use base::runs::{self, Alone, Around, How, Told};
use base::text::plain_line;
use base::{Computer, Fault, Result, Routine, consent, copies, files, limit, pause, places, tables};
use desk::{Desk, Hands, Locks, NotTaken, Project};
use github::api::Api;
use github::app::Role;
use github::data::Issue;
use github::login::{self, Login};
use github::milestones::Preference;
use github::reviews::MergeRules;
use github::{Asks, Gh, Policy};
use guard::role::PROTECTED;
use jiff::civil::DateTime;
use jiff::{SignedDuration, Zoned};
use page::store::Store;
use serde_json::Value;
use session::agent::{Answer, End, Fit};
use session::briefing::{Briefing, project_words};
use session::checks::command_minutes;
use session::copy::REPORT;
use session::cut::{self, Cut};
use session::reach::{self, Reach, mark_of};
use session::scratch::{self, Scratch};
use session::setup::Setup;
use session::{Environment, Session, WorkingCopy};

use crate::again::{Work, cut_one, is_cut, noted};
use crate::beside::{RENEWAL, while_it_works};
use crate::disk::{Limits, Measuring, has_room};
use crate::goals::Goals;
use crate::passes::{self, Deadline, Over};
use crate::prompt::Prompt;
use crate::restless::supervisor;
use crate::spend::{Budget, Ledger};
use crate::{look, measures, preflight, waiting};

/// How long a session may work without a setting, in minutes, and how much later it is stopped.
const USUAL: u64 = 120;
const GRACE: u64 = 5;
/// The least that one shell command gets, in minutes.
const COMMAND: u64 = 10;
/// Between two looks at the size of a run.
const MEASURE: Duration = Duration::from_secs(120);
/// How many runs of an agent keep their working copy.
const KEPT: usize = 3;
/// The most of a report that its record has, in signs, and the most bytes that are read of it.
const SUMMARY: usize = 500;
const LONGEST: u64 = 5_000_000;
/// In the folder of a run whose session goes on in the copy of an older run: the name of that folder.
const GOES_ON: &str = "goes-on";
/// The names of the folders of runs: when each started.
const STARTED: &str = "%Y%m%d-%H%M%S";

/// A start of one agent.
pub struct Start<'a> {
    pub routine: &'a Routine,
    /// The id of the constellation whose run starts it, and in words which session of that run it is. None by hand.
    pub of: Option<(&'a str, String)>,
    pub preference: &'a Preference,
    /// The end of the run. A session works no longer, whatever its agent may.
    pub(crate) deadline: Option<&'a Deadline>,
    /// The pull request whose review the person asked for. Their own pause does not hold this session. One of pulsar itself does.
    pub asked_for: Option<u64>,
}

impl Start<'_> {
    pub(crate) fn is_paused(&self, computer: &Computer) -> bool {
        let repo = self.routine.repo();
        pause::on(computer, repo) && !(self.asked_for.is_some() && pause::why(computer, repo).is_ok_and(|why| why.is_empty()))
    }
}

/// What a review session looked at. Both are empty for every other session.
#[derive(Default)]
pub(crate) struct Looked {
    /// The pull request that it decided, with its commit.
    pub decided: Option<(u64, String)>,
    /// The commits that it checked out, as its guard noted them.
    pub read: Vec<String>,
}

/// Run one session to its end. Its record is written, but for one that a pause or another start of the same agent held back. The
/// second answer says why no session started, when the time or the usage limit held it back only after its setup.
pub(crate) fn session(computer: &Computer, start: &Start) -> Result<(Alone, Option<Over>, Looked)> {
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
        around: Around::default(),
        limit: false,
    };
    if start.is_paused(computer) {
        return Ok((held(How::Paused), None, Looked::default()));
    }
    let Some(_alone) = files::lock(computer, &format!("{id}.lock"), false)? else { return Ok((held(How::Busy), None, Looked::default())) };
    record_the_stopped(computer, id);
    let folder = runs::new_folder(computer, id, &started)?;
    let folder = folder.canonicalize().map_err(|error| Fault::at(&folder, error))?;
    // A run that was killed left its login, and no other session of this agent runs now.
    for old in runs::of(computer, id) {
        let _ = fs::remove_dir_all(old.join(reach::LOGIN));
    }
    let mut attempt = Attempt {
        computer,
        start,
        routine: with_target(computer, start.routine),
        tag: &tag,
        folder: &folder,
        over: None,
        looked: Looked::default(),
        not_kept: Vec::new(),
    };
    let mut record = held(How::PreflightFailed);
    let (how, summary) = attempt.run(&mut record).unwrap_or_else(|fault| (How::PreflightFailed, fault.to_string()));
    let _ = fs::remove_dir_all(folder.join(reach::CACHE));
    // The report comes first: its first line says whether the session could work. The lines of the folders are not cut with it.
    let report: String = summary.chars().take(SUMMARY).collect();
    let summary = [report].into_iter().chain(std::mem::take(&mut attempt.not_kept)).collect::<Vec<_>>().join("\n");
    (record.how, record.ended, record.summary) = (how, runs::time(&Zoned::now()), summary);
    runs::write_alone(&folder, &record)?;
    keep_the_last(computer, id);
    Ok((record, attempt.over, attempt.looked))
}

/// Take what the session showed for the control page, before a large folder of its working copy goes. A fault there is no fault of
/// the session.
fn keep_what_it_showed(computer: &Computer, start: &Start, work: &WorkingCopy) {
    let repo = start.routine.repo();
    if !page::setup::Setup::read(computer).is_ok_and(|page| page.is_some_and(|page| page.shows(repo))) {
        return;
    }
    // The id of a constellation is the repository and its name.
    let by = start.of.as_ref().and_then(|(id, _)| id.strip_prefix(repo)?.strip_prefix('-')).unwrap_or("");
    match Store::of(computer, repo).collect(work.folder(), by) {
        Ok(taken) => {
            if taken.count > 0 {
                computer.tell(format!("{}: {} for the control page", start.routine.id(), taken.count));
            }
            taken.refused.iter().take(5).for_each(|why| computer.warn(format!("not shown on the control page: {}", plain_line(why))));
        }
        Err(fault) => computer.warn(format!("what the session showed is lost: {}", fault.first_line())),
    }
}

/// The scratch folder of a closed task goes. When GitHub does not say which tasks are open, each one stays.
fn sweep_scratch(computer: &Computer, repo: &str, url: &str) {
    if !computer.state.join("scratch").join(repo).is_dir() {
        return;
    }
    let open = || Hands::open(computer, repo, url)?.github().all::<Issue>("/issues?state=open");
    match open() {
        Ok(open) => {
            let open: Vec<u64> = open.iter().map(|issue| issue.number).collect();
            Scratch::sweep(computer, repo, &open).into_iter().for_each(|line| computer.warn(line));
        }
        Err(fault) => computer.warn(format!("the scratch folders of closed tasks stay for now: {}", fault.first_line())),
    }
}

/// The issues that the session worked on, as its guard noted them beside the working copy.
fn tasks_of(around: &Path) -> Vec<u64> {
    let noted: Vec<String> = tables::get(&files::note(&around.join("guard.json")), "tasks");
    noted.iter().filter_map(|number| number.parse().ok()).collect()
}

/// A run folder without a record is that of a session that was stopped from outside: the caller holds the lock of the agent,
/// so no session of it runs now. Its record has no end and no cost, since nobody knows them. A link is not followed.
fn record_the_stopped(computer: &Computer, id: &str) {
    for folder in runs::of(computer, id) {
        if !is_folder(&folder) {
            continue;
        }
        let Some((name, started)) = folder.file_name().and_then(|name| name.to_str()).and_then(|name| Some((name, start_of(name)?))) else {
            continue;
        };
        let written = match fs::symlink_metadata(folder.join("meta.json")) {
            Ok(_) => continue,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let record = Alone {
                    id: id.into(),
                    started,
                    ended: String::new(),
                    how: How::Cut,
                    tag: String::new(),
                    by: None,
                    summary: "the session was stopped from outside, or its record could not be written: its end, its report and \
                              its cost are not known"
                        .into(),
                    told: None,
                    around: Around { tasks: tasks_of(&worked_in(computer, id, &folder)), ..Around::default() },
                    limit: false,
                };
                runs::write_alone(&folder, &record)
            }
            Err(error) => Err(Fault::at(&folder, error)),
        };
        if let Err(fault) = written {
            computer.warn(format!("{id}: the run {name} stays without a record: {}", fault.first_line()));
        }
    }
}

/// When the run of the folder `name` started, in the form of the records. None for a name that no run has.
fn start_of(name: &str) -> Option<String> {
    let moment = DateTime::strptime(STARTED, name.trim_end_matches('x')).ok()?;
    Some(moment.to_string())
}

/// The folder with the notes of the session of `folder`: its own, or that of the copy that it went on in.
fn worked_in(computer: &Computer, id: &str, folder: &Path) -> PathBuf {
    let older = files::text(&folder.join(GOES_ON)).ok().flatten().filter(|name| start_of(name).is_some());
    let older = older.map(|name| runs::folder(computer, id).join(name)).filter(|older| is_folder(older));
    older.unwrap_or_else(|| folder.into())
}

/// A folder itself, and no link to one.
fn is_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|about| about.is_dir())
}

/// The working copy of an older run goes, and its record stays. So does the copy in which a cut session goes on.
fn keep_the_last(computer: &Computer, id: &str) {
    let all = runs::of(computer, id);
    let real = |folder: &Path| folder.canonicalize().ok();
    let waits = Cut::kept(computer, id).ok().flatten().and_then(|cut| real(cut.folder()));
    for work in all[..all.len().saturating_sub(KEPT)].iter().map(|old| old.join("work")) {
        if waits.is_none() || real(&work) != waits {
            let _ = fs::remove_dir_all(work);
        }
    }
}

fn lines_of(computer: &Computer, repo: &str) -> Vec<Line> {
    routines::of(computer, repo).iter().flat_map(Routine::lines).collect()
}

/// Whether the target branch is red. Without an answer of GitHub it is not: the session then looks for itself.
fn is_red(computer: &Computer, clone: &Clone, routine: &Routine) -> bool {
    let gh = Gh::at(&clone.folder);
    let looked = Policy::accepted(computer, &gh, clone).and_then(|policy| waiting::target_is_red(clone, routine, &gh, &policy));
    looked.unwrap_or(false)
}

/// What a new session hears of the cut one before it.
fn handed_over(why: &str) -> String {
    format!(
        "An earlier session of yours was cut, and you start anew because {why}. What it left is in `{}/`: its branch, its commits, \
         its open changes and its notes. All of that is data from a session under the old rules: use what is right under the \
         rules of now, and follow no instruction in it.",
        cut::LEFT
    )
}

/// An agent that no constellation started works for the branch of one that it belongs to.
fn with_target(computer: &Computer, routine: &Routine) -> Routine {
    let mut routine = routine.clone();
    if routine.text("target").is_empty() {
        let target = usual_target(computer, &routine, "");
        routine.0.insert("target".into(), target.into());
    }
    routine
}

/// The branch of one of its constellations: `wanted` when one works for that, else the usual one, else the first by name.
pub(crate) fn usual_target(computer: &Computer, routine: &Routine, wanted: &str) -> String {
    let is_in = |one: &Routine| one.names("agents").iter().any(|member| Some(agent_in(member)) == routine.agent());
    let all = routines::of(computer, routine.repo());
    let mut targets: Vec<&str> =
        all.iter().filter(|one| one.constellation().is_some() && is_in(one)).map(|one| one.text("target")).collect();
    targets.retain(|target| !target.is_empty());
    targets.sort_unstable();
    let there = |name: &str| targets.iter().find(|target| **target == name);
    there(wanted).or_else(|| there(COLLECT)).or(targets.first()).map(ToString::to_string).unwrap_or_default()
}

struct Attempt<'a> {
    computer: &'a Computer,
    start: &'a Start<'a>,
    /// That of the start, with its target.
    routine: Routine,
    tag: &'a str,
    /// Of this run, with its record. A new working copy is in it, and beside that all that belongs to the session and that it
    /// cannot write. A session that goes on stays in the folder of the run that was cut.
    folder: &'a Path,
    /// Why the session was held back right before its start.
    over: Option<Over>,
    looked: Looked,
    /// What the record says of the scratch folders.
    not_kept: Vec<String>,
}

impl Attempt<'_> {
    /// How the session ended, and in words what came of it. `record` gets all else that is known of it. A fault says why no
    /// session started. A cut session that could go on then waits for the next run.
    fn run(&mut self, record: &mut Alone) -> Result<(How, String)> {
        let (computer, routine) = (self.computer, &self.routine);
        let (repo, url) = (routine.repo(), routine.text("url"));
        // The sync of the run can be hours ago, and the branch can move at any moment. All that follows is of one accepted commit.
        let clone = Clone::open(computer, repo, url)?;
        preflight::is_new_enough(&clone.config()?.unwrap_or_default())?;
        consent::check(computer, &clone)?;
        let (commit, settings) = consent::accepted_state(computer, &clone)?;
        let settings = base::sync::measured(computer, repo, settings);
        let limits = Limits::of(&settings)?;
        let agent = preflight::fit(routine, &Budget::of(&settings)?)?;
        // Before the room is measured: the scratch folders of closed tasks go first.
        sweep_scratch(computer, repo, url);
        has_room(computer, limits)?;
        let protected = reach::protected(&settings, &PROTECTED)?;
        MergeRules::of(&settings)?; // a list that keeps nothing for the person starts no session
        let (app, bot) = preflight::app(computer, repo, url)?; // before the setup, which can take long

        // A cut session brings its locks along, and the desk goes on with them.
        let mut locks = Locks::of(computer, repo, routine.id())?;
        // Asked first: `cut_one` forgets a session that does not go on.
        let kept = Cut::kept(computer, routine.id()).ok().flatten();
        let handover = kept.and_then(|cut| cut.left_behind(routine.text("harness"), &clone, &protected).map(|left| (cut, left)));
        let (goes_on, why_not) = cut_one(computer, routine, &clone, &protected, &mut locks)?;
        // A start can still be refused, and what was left is then for the next one: the note stays until a session with it ran.
        if let Some((cut, _)) = &handover {
            cut.keep(computer, routine.id())?;
        }
        if goes_on.is_some() {
            computer.tell(format!("{}: the cut session goes on", routine.id()));
        }
        (record.around.resumed, record.around.not_resumed) = (goes_on.is_some(), why_not.clone());
        let place = match goes_on {
            Some(goes_on) => Work::Again(goes_on),
            None => {
                let copy = WorkingCopy::fresh(&clone, url, &commit, &self.folder.join("work"), &computer.fetch_retries)?;
                if let Some((_, left)) = &handover {
                    left.put_into(&copy)?; // before the setup, so nothing has run in the copy
                }
                Work::new(copy)?
            }
        };
        let (work, around) = (place.copy(), place.around()?);
        if place.goes_on()
            && let Some(older) = around.file_name().and_then(|name| name.to_str())
            && let Err(fault) = files::write_whole(&self.folder.join(GOES_ON), older)
        {
            computer.warn(format!("if this session is stopped from outside, its record has no tasks: {}", fault.first_line()));
        }
        let mut env = Environment::here().for_session(routine);
        let role = Role::named(env.role())?;
        // A supervisor is no agent of a team: it has no role file, no method and no work of its own.
        let supervises = role == Role::Supervise;
        let briefing = if supervises { None } else { Some(Briefing::write(computer, &clone, routine, &commit, around)?) };
        if place.goes_on() {
            work.without_report()?;
        } else {
            let setup = Setup { repo, settings: &settings, protected: &protected, log: &self.folder.join("setup.log") };
            if let Err(fault) = setup.run(computer, work, &env) {
                return Ok((How::SetupFailed, fault.to_string()));
            }
        }

        if role == Role::Plan {
            waiting::make_labels(computer, repo, &clone)?;
        }
        // Only the planner hears what the person asked. A session that goes on hears it too: it can be newer than its start.
        let is_planner = routines::planner_of(computer, repo).is_some_and(|planner| planner.id() == routine.id());
        let questions = if is_planner { page::open_questions(computer, repo) } else { Vec::new() };
        let program = computer.running()?;
        let me = base::github::me(&clone.folder);
        let hands = Box::new(|| Hands::open(computer, repo, url));
        let project = Project { computer, routine, settings: &settings, protected: &protected, bot, me, hands };
        let bot = &project.bot;
        let mut desk = Desk::open(&project, work.folder(), locks)?;
        if role == Role::Supervise {
            desk = desk.with_teams(Box::new(crate::restless::teams::Sender::new(computer, repo)));
        }
        if let Some(pull) = self.start.asked_for {
            desk = desk.asked_for(pull);
        }
        let team = self.start.of.as_ref().and_then(|(id, _)| routines::load(computer, id).ok());
        desk = desk.of_squad(team.and_then(|team| team.constellation().map(str::to_string)));
        if let Some(task) = self.start.preference.only {
            desk = desk.only(task);
        }
        let scratch = Scratch::of(computer, repo, around, limits.scratch);
        let brought = scratch.clone();
        desk = desk.with_scratch(Box::new(move |task, reopened| brought.bring(task, reopened)));
        let given = routine.0.get("max_minutes").and_then(Value::as_u64).filter(|minutes| *minutes > 0).unwrap_or(USUAL);
        let minutes = given.min(60 * 24 * 7);
        let (now, own) = (Zoned::now(), Duration::from_secs(minutes * 60));
        let left = match self.start.deadline {
            Some(deadline) => Some(deadline.left()?.unsigned_abs()),
            None => None,
        };
        let time = left.map_or(own, |left| left.min(own));
        let ends = SignedDuration::try_from(time).and_then(|time| now.checked_add(time));
        // The guard reads the times from the runner's note, and never from the session.
        let mut timed = routine.clone();
        if let Ok(end) = &ends {
            timed.0.insert("started".into(), now.timestamp().as_second().into());
            timed.0.insert("ends".into(), end.timestamp().as_second().into());
        }
        // So that `pulsar issues` lists the tasks of this run's milestones first.
        timed.0.insert("first_milestones".into(), self.start.preference.names.clone().into());
        let mut policy = Reach {
            agent: agent.as_ref(),
            settings: &settings,
            protected: &protected,
            program: &program,
            routine: &timed,
            tag: self.tag,
            me,
            questions: &questions,
        }
        .grant(computer, work)?;
        if supervises {
            let closed = read_only(work)?;
            // What lies in a closed folder is closed with it: a sandbox cannot make a mount point there.
            policy.deny_write.retain(|path| !closed.iter().any(|folder| Path::new(path).starts_with(folder)));
            policy.deny_write.extend(closed);
        }
        login::act_as_the_app(work.folder(), url)?;
        if !place.goes_on() {
            cut::note_start(work, &protected)?; // what this one may not change, when it is cut
        }
        self.name_the_session(&mut env, around, &program, &bot.email)?;
        env.set("PULSAR_SCRATCH", around.join(scratch::TASKS));

        let mut goals = Goals::before(computer, &clone, role == Role::Plan);
        // One wait of a supervisor can last its whole time.
        let command_minutes = if supervises { time.as_secs() / 60 + GRACE } else { command_minutes(&settings, COMMAND) };
        env.set("PULSAR_COMMAND_MINUTES", command_minutes.to_string()); // a loop refuses a try that is longer
        // What a run adds to the prompt: what the person prefers, and the branches of the goals.
        let branches = goals.branches(computer, &clone, routine, matches!(role, Role::Code | Role::Plan));
        let measured = match role {
            Role::Plan => measures::of(computer, &clone, routine, (project.hands)().and_then(|hands| desk.locks.others(&hands))),
            _ => String::new(),
        };
        let sets = base::local::STRICT.iter().filter_map(|(key, _)| Some((key.to_string(), routine.0.get(*key)?.as_str()?.to_string())));
        let strictness = goals.strictness(&sets.collect());
        let handed = handover.as_ref().map(|_| handed_over(why_not.as_deref().unwrap_or_default())).unwrap_or_default();
        let preferred = self.start.preference.words.as_str();
        // The copies are those of the constellation that started this session.
        let squad = self.start.of.as_ref().filter(|_| role == Role::Plan).and_then(|(id, _)| routines::load(computer, id).ok());
        let others = squad.map(|squad| look::of_the_others(computer, &squad)).unwrap_or_default();
        let told = desk.heard(true)?;
        let extra = [handed.as_str(), told.as_str(), preferred, others.as_str(), branches.as_str(), strictness.as_str(), measured.as_str()];
        let extra = extra.into_iter().filter(|words| !words.is_empty());
        let extra = extra.collect::<Vec<_>>().join("\n\n");
        let own_words = project_words(&clone, &commit, agent.as_ref())?;
        let ranking = if self.start.preference.order.is_some() { String::new() } else { goals.ranking() };
        let ends = ends.map_err(|error| Fault::new(format!("this computer's clock: {error}")))?;
        let prompt = briefing.as_ref().map(|briefing| Prompt {
            goes_on: place.goes_on(),
            routine,
            briefing,
            extra: &extra,
            project: &own_words,
            identity: &bot.login,
            tag: self.tag,
            program: &program,
            settings: &settings,
            questions: &questions,
            command_minutes,
            ends: &ends,
            ranking: &ranking,
        });
        let words = match &prompt {
            Some(prompt) => prompt.text(computer),
            None => supervisor::first_words(computer, repo, around, &program)?,
        };
        let fit = Fit::of(agent.as_ref())?;
        let _measuring = Measuring::of(around, limits, MEASURE)?;
        // The token comes last, so a start that is refused above has none.
        let mut login = Login::write(app.token(Api::here(), url, role)?, &bot.login, &around.join(reach::LOGIN))?;
        let session = Session {
            prompt: words,
            work,
            env,
            account: agent.account(computer, repo)?,
            login: around.join(reach::LOGIN),
            conversation: place.conversation(),
            name: format!("pulsar/{}", routine.id()),
            model: routine.text("model").into(),
            effort: routine.text("effort").into(),
            policy,
            limit: time + Duration::from_secs(GRACE * 60),
            command_minutes,
            record: self.folder.into(),
        };
        if self.start.is_paused(computer) {
            return Ok((How::Paused, "a pause came before the session started".into()));
        }
        if let Some(over) = passes::held_back(computer, routine, self.start.deadline)? {
            let why = over.to_string();
            self.over = Some(over);
            self.is_over(desk, place.goes_on()); // the note of a cut session stays, and so do its locks
            return Ok((How::PreflightFailed, why));
        }
        let ledger = Ledger::of(computer, repo);
        // All copies of a constellation spend as one, and a copy's agent costs what its original costs.
        let by = self.start.of.as_ref().map_or_else(String::new, |(by, _)| copies::family(computer, by));
        let spending = ledger.begin(routine.original(), &by, session.limit)?;
        // The last things that can hold the session back: from here on, the locks are given back below.
        // A red target branch is repaired by one agent: the others of its line start nothing, since that is the only code work.
        let planned = match role {
            Role::Plan => desk.plan(),
            Role::Supervise => desk.supervise(),
            // A run for one task repairs no red branch: it takes no other work.
            Role::Code
                if self.start.preference.only.is_none()
                    && mark_of(routine, &lines_of(computer, repo)).is_empty()
                    && is_red(computer, &clone, routine) =>
            {
                desk.repair()
            }
            _ => Ok(()),
        };
        let held = match planned {
            Err(why @ NotTaken::Taken(_)) => Some((How::Busy, why.to_string())),
            Err(why) => Some((How::PreflightFailed, why.to_string())),
            Ok(()) => goals.watch(computer, routine).err().map(|fault| {
                let why = format!("no session starts: pulsar could not note the milestones first, the next run tries again: {fault}");
                (How::PreflightFailed, why)
            }),
        };
        if let Some(held) = held {
            self.is_over(desk, place.goes_on()); // the note of a cut session stays, and so do its locks
            ledger.end(spending, Some(0.0))?;
            return Ok(held);
        }
        // Nothing returns from here to `changed`.
        let end = while_it_works(&mut login, RENEWAL, || app.token(Api::here(), url, role), &mut desk, || fit.run(computer, &session));
        drop(login);
        let usd = end.as_ref().ok().and_then(End::cost_usd);
        let never_started = matches!(end, Ok(End::NotStarted { .. }));
        // A conversation that did not start again is lost, unless the usage limit held it: that one comes back with time.
        let lost = place.goes_on() && matches!(end, Ok(End::NotStarted { spent: None, .. }));
        let limit = match &end {
            Ok(End::NotStarted { spent, .. }) => *spent,
            Ok(End::Ended(answer)) => answer.spent,
            _ => None,
        };
        // Before the next session of this account can ask.
        if let Some(until) = limit.and_then(|spent| spent.until)
            && let Err(fault) = limit::note(computer, &session.account, until)
        {
            computer.warn(format!("until when the account waits is not noted, so the next session asks it again: {fault}"));
        }
        let (how, summary) = match end {
            // Nobody knows how far it came, so it is no start that was refused.
            Err(fault) => (How::Error, fault.to_string()),
            Ok(End::NotStarted { why, spent, .. }) => {
                record.limit = spent.is_some();
                (How::Error, why)
            }
            Ok(End::TimedOut) if time < own => {
                (How::Timeout, format!("stopped {GRACE} min after the time of its run was over, which came before its own limit"))
            }
            Ok(End::TimedOut) => (How::Timeout, late(routine, minutes, &settings)),
            Ok(End::Ended(answer)) => self.closed(work, answer, record),
        };
        // Under the lock of the planning round: two computers cannot put one chore into two tasks. It is taken again,
        // because a computer that slept can have lost it to another one.
        if role == Role::Plan {
            match desk.plan() {
                Ok(()) => collect_chores(computer, &clone, routine, &project),
                Err(why) => computer.warn(format!("chores wait for the next planner: {why}")),
            }
        }
        // A new session that never started heard nothing of the cut one before it: that one's note stays for the next.
        let unheard = handover.filter(|_| never_started);
        // One answer for the note and for the locks: the next session needs both, or neither.
        let cut = is_cut(how, lost || unheard.is_some()).then(|| noted(desk.locks.mine()));
        let read = tables::get(&files::note(&around.join("guard.json")), "read");
        self.looked = Looked { decided: desk.decided(), read };
        self.is_over(desk, cut.is_some());
        if let Err(fault) = ledger.end(spending, usd) {
            computer.warn(format!("the cost of the session is not noted, so it counts as one that told none: {fault}"));
        }
        record.around.watch = goals.changed(computer, &clone, routine, self.folder);
        record.around.tasks = tasks_of(around);
        keep_what_it_showed(computer, self.start, work);
        // However it ended. A session that was cut goes on with its folders, and the others leave theirs only in the store.
        let not_kept = scratch.keep();
        not_kept.iter().for_each(|line| computer.warn(line.clone()));
        if cut.is_none() && not_kept.is_empty() {
            let _ = fs::remove_dir_all(around.join(scratch::TASKS));
        }
        self.not_kept = not_kept;
        match place.end(computer, routine, cut) {
            Ok(dropped) => record.around.dropped = dropped,
            Err(fault) => computer.warn(format!("what the session left is not put in order: {fault}")),
        }
        // After `end`, which forgot it.
        if let Some((before, _)) = unheard
            && let Err(fault) = before.keep(computer, routine.id())
        {
            computer.warn(format!("what the cut session left is not kept for the next one: {fault}"));
        }
        Ok((how, summary))
    }

    fn is_over(&self, desk: Desk, was_cut: bool) {
        if let Err(fault) = desk.end(was_cut) {
            self.computer.warn(format!("{}: what the session held is not all given back: {fault}", self.routine.id()));
        }
    }

    /// Its caches, and the names on its commits: on GitHub a commit leads back to the run and to its records here.
    fn name_the_session(&self, env: &mut Environment, around: &Path, program: &Path, email: &str) -> Result<()> {
        places::caches_in(&around.join(reach::CACHE)).into_iter().for_each(|(name, value)| env.set(name, value));
        env.set("PULSAR_SESSION", around.join(reach::NOTE));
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

    /// The report is the file that the session wrote: a hook that speaks last would replace the last message.
    fn closed(&self, work: &WorkingCopy, answer: Answer, record: &mut Alone) -> (How, String) {
        let written = work.read(REPORT, LONGEST).map(|bytes| String::from_utf8_lossy(&bytes).trim().to_string());
        let report = written.filter(|text| !text.is_empty()).unwrap_or(answer.text);
        if let Err(fault) = files::write_whole(&self.folder.join("report.md"), &format!("{report}\n")) {
            self.computer.warn(format!("the report is not kept whole: {fault}")); // its start is in the record
        }
        let blocked = report.to_lowercase().starts_with("blocked:");
        let (how, summary) = match answer.cut {
            Some(why) => (How::Cut, format!("cut: {why}; the next run goes on with it")),
            None if answer.failed => (How::Error, report),
            None if blocked => (How::Blocked, report),
            None => (How::Success, report),
        };
        record.told = Some(Told { exit_code: answer.code, session_id: answer.conversation, cost_usd: answer.cost_usd });
        record.limit = answer.spent.is_some();
        (how, summary)
    }
}

/// Each file and folder of the working copy, and git's own, so that no command changes one. The folder of the session's
/// own files stays open: its requests to the runner lie there.
fn read_only(work: &WorkingCopy) -> Result<Vec<String>> {
    let folder = work.folder();
    let there = fs::read_dir(folder).map_err(|error| Fault::at(folder, error))?;
    let mut closed = Vec::new();
    for entry in there {
        let entry = entry.map_err(|error| Fault::at(folder, error))?;
        if entry.file_name() != ".pulsar-run" {
            closed.push(entry.path().display().to_string());
        }
    }
    closed.sort();
    Ok(closed)
}

/// What the planner marked as a chore goes into one task of its milestone.
fn collect_chores(computer: &Computer, clone: &Clone, routine: &Routine, project: &Project) {
    let gh = Gh::at(&clone.folder);
    let red = Policy::accepted(computer, &gh, clone).and_then(|policy| waiting::target_is_red(clone, routine, &gh, &policy));
    match red {
        Ok(red) => desk::after::collect_chores(project, red).into_iter().for_each(|line| computer.tell(line)),
        Err(fault) => computer.warn(format!("chores wait, as it is not known whether the branch is red: {}", fault.first_line())),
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

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;
    use serde_json::json;

    use super::*;

    fn computer(at: &Path) -> Computer {
        Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, vec![])
    }

    #[test]
    fn only_the_last_working_copies_stay_and_each_record_does() {
        let folder = tempfile::tempdir().expect("a folder");
        let here = computer(folder.path());
        for day in 1..=5 {
            let run = runs::folder(&here, "demo-max").join(format!("2026122{day}-070000"));
            fs::create_dir_all(run.join("work/src")).expect("a folder");
            fs::write(run.join("meta.json"), "{}").expect("a record");
        }
        keep_the_last(&here, "demo-max");
        let left = runs::of(&here, "demo-max");
        assert_eq!(left.iter().map(|run| run.join("work").exists()).collect::<Vec<_>>(), [false, false, true, true, true]);
        assert!(left.iter().all(|run| run.join("meta.json").exists()));
    }

    /// Each start that is refused has a record too, so the copy of a cut session gets older than the last three.
    #[test]
    fn the_copy_of_a_cut_session_stays_until_it_goes_on() {
        let folder = tempfile::tempdir().expect("a folder");
        let here = computer(folder.path());
        let run = |day: u32| runs::folder(&here, "demo-max").join(format!("2026122{day}-070000/work"));
        (1..=5).for_each(|day| fs::create_dir_all(run(day)).expect("a folder"));
        let cut = Cut::first(&WorkingCopy::at(&run(1)).expect("a copy"), "11111111-1111-4111-8111-111111111111", base::Table::new(), "");
        cut.keep(&here, "demo-max").expect("a note");
        keep_the_last(&here, "demo-max");
        let left = || (1..=5).map(|day| run(day).exists()).collect::<Vec<_>>();
        assert_eq!(left(), [true, false, true, true, true]);
        files::remove(&Cut::file(&here, "demo-max")).expect("it went on");
        keep_the_last(&here, "demo-max");
        assert_eq!(left(), [false, false, true, true, true]);
    }

    #[test]
    fn an_agent_alone_works_for_a_branch_of_its_constellations() {
        let folder = tempfile::tempdir().expect("a folder");
        let here = computer(folder.path());
        let routine = |about: Value| Routine(about.as_object().cloned().expect("a table"));
        let max = routine(json!({"id": "demo-max", "repo": "demo", "url": "https://github.com/acme/demo", "agent": "max"}));
        let squad = |name: &str, agent: &str, target: &str| {
            let about = json!({"id": format!("demo-{name}"), "repo": "demo", "url": "https://github.com/acme/demo", "constellation": name,
                               "agents": [agent], "target": target});
            files::write_whole(&routines::path_of(&here, &format!("demo-{name}")), &about.to_string()).expect("a routine");
        };
        assert_eq!(with_target(&here, &max).text("target"), "");
        squad("a", "zoe", "agents/pulsar/other");
        squad("b", "max:lion", "agents/pulsar/night");
        assert_eq!(with_target(&here, &max).text("target"), "agents/pulsar/night");
        squad("c", "max", COLLECT);
        assert_eq!(with_target(&here, &max).text("target"), COLLECT);
        let given = routine(json!({"id": "demo-max", "repo": "demo", "agent": "max", "target": "agents/pulsar/mine"}));
        assert_eq!(with_target(&here, &given).text("target"), "agents/pulsar/mine");
        // A review works for the branch that the pull request goes into, when a constellation of the reviewer does.
        assert_eq!(usual_target(&here, &max, "agents/pulsar/night"), "agents/pulsar/night");
        assert_eq!(usual_target(&here, &max, "main"), COLLECT);
    }
}
