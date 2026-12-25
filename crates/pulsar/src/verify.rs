//! `pulsar verify`: the checks of a checkout as an agent would run them, in a copy, with the setup and the sandbox of a run.
use std::path::{Path, PathBuf};
use std::time::Duration;

use ::github::api::Api;
use ::github::app::{App, Role};
use ::github::asking::new_name;
use ::github::login::{self, Login};
use base::consent::{self, Shown};
use base::programs::{git, must};
use base::repository::Clone;
use base::text::{last_line, plain_line};
use base::{Computer, Fault, Result, Routine, Table, fail, files, github, routines, tables};
use desk::{Desk, Hands, Locks, Project};
use guard::role::PROTECTED;
use run::beside::{RENEWAL, while_it_works};
use serde_json::json;
use session::agent::{self, CodingAgent, Conversation, End, Fit};
use session::checks::{self, Checks, Outcome};
use session::reach::{self, Reach};
use session::setup::Setup;
use session::{Environment, Policy, Session, WorkingCopy};

use crate::login_test::{Line, LoginTest};
use crate::terminal::says_yes;

/// The shortest time that one check gets, in minutes: nobody knows yet how long it takes.
const LEAST: u64 = 60;
/// How long the test of the login may take, in minutes.
const LOGIN: u64 = 10;

/// Whether every check passed, and the login of a session works. `login_only` runs no setup and no check.
/// `plan` is the number of the plan whose yes `pulsar setup` carries out now, "" without one.
pub fn verify(computer: &Computer, path: &Path, login_only: bool, plan: &str) -> Result<bool> {
    let top = must(git(path, &["rev-parse", "--show-toplevel"]), "git rev-parse --show-toplevel")?;
    let checkout = Path::new(&top);
    let url = routines::address_in(checkout).ok_or_else(|| Fault::at(checkout, "is a repository without `origin`"))?;
    if routines::github_name(&url).is_none() {
        return fail(format!("the remote is not on GitHub, and no agent works elsewhere: {url}"));
    }
    let repo = routines::short_name(computer, &url)?;
    let around = computer.state.join("verify"); // inside the state, as a run is
    std::fs::create_dir_all(&around).map_err(|error| Fault::at(&around, error))?;
    let folder = tempfile::Builder::new().prefix("pulsar-verify-").tempdir_in(&around).map_err(|error| Fault::at(&around, error))?;
    let work = WorkingCopy::of_checkout(checkout, &folder.path().join("work"))?;

    let question = if login_only { "Start a short session with them here?" } else { "Run its setup command and its checks here?" };
    let text = accepted(computer, &repo, &work, plan, question)?;
    let settings = tables::parse(&text).map_err(|error| Fault::new(format!("the settings are not valid TOML: {error}")))?;
    let checks = if login_only {
        None
    } else {
        let commands = checks::commands(&work, &text)?;
        if commands.is_empty() {
            return fail("no check command: set `[checks]` in .skills/pulsar/config.toml, or set up azimuth");
        }
        Some(Checks::new(commands, &folder.path().join(reach::CACHE))?)
    };
    let routine = json!({"id": "verify", "agent": "verify", "can": "code", "repo": repo, "url": url});
    let trial = Trial {
        computer,
        repo: &repo,
        url: &url,
        settings: &settings,
        protected: reach::protected(&settings, &PROTECTED)?,
        program: computer.program()?,
        routine: Routine(routine.as_object().cloned().unwrap_or_default()),
        agent: coding_agent(computer, &repo)?,
        me: github::me(checkout),
    };
    let log = around.join(format!("{repo}.setup.log")); // it stays, so that a person can read it
    let passed = checks.map_or(Ok(true), |checks| trial.checks(&checks, &work, folder.path(), &log))?;
    computer.tell("testing the GitHub login inside a short session, with the settings of a run");
    let lines = match trial.login(checkout, &folder.path().join("login")) {
        Ok(lines) => lines,
        Err(fault) => vec![("the login works", Err(fault.to_string()))],
    };
    for (item, end) in &lines {
        match end {
            Ok(()) => computer.tell(format!("pass  in a session, {item}")),
            Err(why) => computer.tell(format!("FAIL  in a session, {item}: {why}")),
        }
    }
    Ok(passed && lines.iter().all(|(_, end)| end.is_ok()))
}

/// The text of `config.toml` in the copy, once this computer accepted what it says. The setup command and the checks of the
/// checkout run here, so a person says yes to each difference. A yes to the plan of a setup was one for these files, as long
/// as nothing was accepted here before.
fn accepted(computer: &Computer, repo: &str, work: &WorkingCopy, plan: &str, question: &str) -> Result<String> {
    let nothing = |fault: Fault| Fault::new(format!("nothing ran: {fault}"));
    let copy = Clone { repo: repo.into(), folder: work.folder().into(), default: String::new() };
    let shown = Shown::of_files(computer, &copy).map_err(nothing)?;
    if !shown.lines.is_empty() && !said_yes_to(computer, repo, plan) {
        computer.tell(format!(
            "the settings of this checkout are not the ones that you accepted on this computer:\n  {}",
            shown.lines.join("\n  ")
        ));
        if base::computer::in_session_of_an_agent() || !crate::at_terminal() {
            return fail(
                "nothing ran: these settings decide what runs on this computer, so say yes to them yourself. Run in a terminal: pulsar verify",
            );
        }
        if !says_yes(question) {
            return fail("nothing ran");
        }
    }
    shown.text(&copy).map_err(nothing)
}

/// Whether the setup record of this computer holds this plan, and no settings were accepted here yet. What cannot be read is
/// no yes.
fn said_yes_to(computer: &Computer, repo: &str, plan: &str) -> bool {
    !plan.is_empty()
        && consent::kept(computer, repo).is_ok_and(|kept| kept.is_none())
        && ::setup::accept::is_the_accepted(computer, repo, plan).unwrap_or(false)
}

/// A checkout whose settings are accepted.
struct Trial<'a> {
    computer: &'a Computer,
    repo: &'a str,
    url: &'a str,
    settings: &'a Table,
    protected: Vec<String>,
    program: PathBuf,
    routine: Routine,
    agent: Box<dyn CodingAgent>,
    /// The account of the person's own `gh`, 0 when GitHub did not say.
    me: u64,
}

impl Trial<'_> {
    /// What a session in this copy may reach.
    fn grant(&self, work: &WorkingCopy) -> Result<Policy> {
        let reach = Reach {
            agent: self.agent.as_ref(),
            settings: self.settings,
            protected: &self.protected,
            program: &self.program,
            routine: &self.routine,
            tag: "verify",
            me: self.me,
            questions: &[],
        };
        reach.grant(self.computer, work)
    }

    /// A short, new session in this copy, with the policy and the environment of a run. `folder` holds all that is beside the copy.
    fn session<'w>(&self, prompt: String, work: &'w WorkingCopy, env: Environment, folder: &Path) -> Result<Session<'w>> {
        Ok(Session {
            prompt,
            work,
            env,
            account: self.agent.account(self.computer, self.repo)?,
            login: folder.join(reach::LOGIN),
            conversation: Conversation::New(new_name()?),
            name: format!("pulsar/{}-verify", self.repo),
            model: self.agent.small_model().into(),
            effort: String::new(),
            policy: self.grant(work)?,
            limit: Duration::from_secs(LOGIN * 60),
            command_minutes: LOGIN,
            record: folder.into(),
        })
    }

    /// Whether the setup and every check passed. This session has no login, and the person's is not used in its place.
    fn checks(&self, checks: &Checks, work: &WorkingCopy, folder: &Path, log: &Path) -> Result<bool> {
        let computer = self.computer;
        self.grant(work)?; // what no session may get is said before a long setup, and not after it
        let mut env = Environment::here().for_session(&self.routine);
        let setup = Setup { repo: self.repo, settings: self.settings, protected: &self.protected, log };
        if let Err(fault) = setup.run(computer, work, &env) {
            computer.tell(format!("FAIL  setup: {}\n{fault}", tables::text(tables::table(self.settings, "environment"), "setup")));
            let said = files::text(log).ok().flatten().unwrap_or_default();
            show(computer, &checks::last_lines(&said));
            return Ok(false);
        }
        base::places::caches_in(&folder.join(reach::CACHE)).into_iter().for_each(|(name, value)| env.set(name, value));
        let minutes = checks::command_minutes(self.settings, LEAST);
        let count = checks.outcomes().len() as u64;
        let limit = Duration::from_secs((count * minutes + 10) * 60);
        computer.tell(format!("running {count} check(s) in the sandbox of a run; a slow check takes its time"));
        // The setup made files, and some of them can be protected: the policy is made now.
        let session = Session { limit, command_minutes: minutes, ..self.session(checks.prompt(), work, env, folder)? };
        let said = match Fit::of(self.agent.as_ref())?.run(computer, &session)? {
            End::NotStarted { why, .. } => return fail(format!("the session did not start: {}", last_line(&why))),
            End::TimedOut => return fail(format!("the checks did not end in {} minutes", limit.as_secs() / 60)),
            End::Ended(answer) => answer.text,
        };
        Ok(self.tell(&checks.outcomes(), minutes, &said))
    }

    /// What a session does with a login of the agents' app. It has a copy of its own: the checks could write in the other one.
    fn login(&self, checkout: &Path, folder: &Path) -> Result<Vec<Line>> {
        std::fs::create_dir(folder).map_err(|error| Fault::at(folder, error))?;
        let work = WorkingCopy::of_checkout(checkout, &folder.join("work"))?;
        let test = LoginTest::new(self.computer, self.repo, &routines::full_name(self.url), &self.program, &folder.join(reach::CACHE))?;
        login::act_as_the_app(work.folder(), self.url)?;
        let (computer, app) = (self.computer, App::of(self.computer, self.repo)?);
        let token = || app.token(Api::here(), self.url, Role::Code);
        let first = token()?;
        let project = Project {
            computer,
            routine: &self.routine,
            settings: self.settings,
            protected: &self.protected,
            bot: app.bot(computer, self.repo, &first)?,
            me: self.me,
            hands: Box::new(|| Hands::open(computer, self.repo, self.url)),
        };
        let locks = Locks::of(computer, self.repo, self.routine.id())?;
        let mut desk = Desk::open(&project, work.folder(), locks)?.trial();
        let mut login = Login::write(first, &project.bot.login, &folder.join(reach::LOGIN))?; // the token ends with this function
        let mut env = Environment::here().for_session(&self.routine).without(login::is_the_persons);
        env.set("PULSAR_SESSION", folder.join(reach::NOTE));
        let session = self.session(test.prompt(&work)?, &work, env, folder)?;
        let fit = Fit::of(self.agent.as_ref())?;
        let end = while_it_works(&mut login, RENEWAL, token, &mut desk, || fit.run(computer, &session));
        let lines = test.lines(); // first of all: it takes a file out of the home folder
        let said = match end? {
            End::NotStarted { why, .. } => return fail(format!("the session did not start: {}", last_line(&why))),
            End::TimedOut => return fail(format!("the test did not end in {LOGIN} minutes")),
            End::Ended(answer) => answer.text,
        };
        lines.ok_or_else(|| Fault::new(format!("the session did not run the test: {}", plain_line(&last_line(&said)))))
    }

    /// One line for each result, and the end of what a failed check said.
    fn tell(&self, outcomes: &[(&str, Outcome)], minutes: u64, said: &str) -> bool {
        let computer = self.computer;
        let mut failed = 0;
        for (command, one) in outcomes {
            let took = format!("{command} ({} min {} s)", one.seconds / 60, one.seconds % 60);
            match one.code {
                Some(0) => computer.tell(format!("pass  {took}")),
                Some(code) => computer.tell(format!("FAIL  {took}: exit {code}")),
                None => {
                    let why = plain_line(&last_line(said));
                    computer.tell(format!("FAIL  {command}: it has no result. It took over {minutes} min, or did not run: {why}"));
                }
            }
            if one.code != Some(0) {
                failed += 1;
                show(computer, &one.last);
            }
        }
        if failed > 0 {
            computer.tell(format!(
                "\n{failed} failed: open what the check needs (`allow_read`, `allowed_domains`) or point it at a folder in the working \
                 copy, then run this again"
            ));
            return false;
        }
        let all = outcomes.iter().map(|(_, one)| one.seconds).sum::<u64>().div_ceil(60).max(1);
        let known = tables::table(self.settings, "ci").contains_key("check_minutes");
        computer.tell(format!(
            "\nthe checks take {all} min in all: `[ci] check_minutes = {all}` in .skills/pulsar/config.toml{}\n\nall checks pass in the sandbox",
            if known { "" } else { ", where it is not set yet" }
        ));
        true
    }
}

fn show(computer: &Computer, lines: &[String]) {
    lines.iter().for_each(|line| computer.tell(format!("      {line}")));
}

/// The coding agent of the repository's agents, the usual one before there are any.
fn coding_agent(computer: &Computer, repo: &str) -> Result<Box<dyn CodingAgent>> {
    let mut used = Vec::new();
    for routine in routines::of(computer, repo) {
        let Some(name) = routine.constellation() else { continue };
        let steps = routines::members(computer, &routine)?;
        used.extend(steps.iter().map(|step| routines::in_constellation(computer, step, name).text("harness").to_string()));
    }
    agent::named(&used.into_iter().min().unwrap_or_default())
}
