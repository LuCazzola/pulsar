//! `pulsar verify`: the checks of a checkout as an agent would run them, in a copy, with the setup and the sandbox of a run.
use std::path::Path;
use std::time::Duration;

use base::consent::Shown;
use base::programs::{git, must};
use base::repository::Clone;
use base::text::{last_line, plain_line};
use base::{Computer, Fault, Result, Routine, Table, fail, files, github, routines, tables};
use guard::role::PROTECTED;
use serde_json::json;
use session::agent::{self, CodingAgent, Conversation, End, Fit};
use session::checks::{self, Checks, Outcome};
use session::reach::{self, Reach};
use session::setup::Setup;
use session::{Environment, Session, WorkingCopy};

use crate::terminal::says_yes;

/// The shortest time that one check gets, in minutes: nobody knows yet how long it takes.
const LEAST: u64 = 60;

/// Whether every check passed.
pub fn verify(computer: &Computer, path: &Path) -> Result<bool> {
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

    let text = accepted(computer, &repo, &work)?;
    let settings = tables::parse(&text).map_err(|error| Fault::new(format!("the settings are not valid TOML: {error}")))?;
    let commands = checks::commands(&work, &text)?;
    if commands.is_empty() {
        return fail("no check command: set `[checks]` in .skills/pulsar/config.toml, or set up azimuth");
    }
    let checks = Checks::new(commands, &folder.path().join(reach::CACHE))?;
    let log = around.join(format!("{repo}.setup.log")); // it stays, so that a person can read it
    let trial = Trial { computer, repo: &repo, url: &url, settings: &settings, folder: folder.path(), work: &work, log: &log };
    trial.run(&checks)
}

/// The text of `config.toml` in the copy, once this computer accepted what it says. The setup command and the checks of the
/// checkout run here, so a person says yes to each difference.
fn accepted(computer: &Computer, repo: &str, work: &WorkingCopy) -> Result<String> {
    let nothing = |fault: Fault| Fault::new(format!("nothing ran: {fault}"));
    let copy = Clone { repo: repo.into(), folder: work.folder().into(), default: String::new() };
    let shown = Shown::of_files(computer, &copy).map_err(nothing)?;
    if !shown.lines.is_empty() {
        computer.tell(format!(
            "the settings of this checkout are not the ones that you accepted on this computer:\n  {}",
            shown.lines.join("\n  ")
        ));
        if base::computer::in_session_of_an_agent() || !crate::at_terminal() {
            return fail(
                "nothing ran: these settings decide what runs on this computer, so say yes to them yourself. Run in a terminal: pulsar verify",
            );
        }
        if !says_yes("Run its setup command and its checks here?") {
            return fail("nothing ran");
        }
    }
    shown.text(&copy).map_err(nothing)
}

/// One copy of a checkout whose settings are accepted.
struct Trial<'a> {
    computer: &'a Computer,
    repo: &'a str,
    url: &'a str,
    settings: &'a Table,
    folder: &'a Path,
    work: &'a WorkingCopy,
    log: &'a Path,
}

impl Trial<'_> {
    fn run(&self, checks: &Checks) -> Result<bool> {
        let computer = self.computer;
        let routine = json!({"id": "verify", "agent": "verify", "can": "code", "repo": self.repo, "url": self.url});
        let routine = Routine(routine.as_object().cloned().unwrap_or_default());
        let agent = coding_agent(computer, self.repo)?;
        let protected = reach::protected(self.settings, &PROTECTED)?;
        let reach = Reach {
            agent: agent.as_ref(),
            settings: self.settings,
            protected: &protected,
            program: &computer.program()?,
            routine: &routine,
            tag: "verify",
            me: github::ask(self.work.folder(), "user").ok().and_then(|user| user["id"].as_u64()).unwrap_or(0),
            questions: &[],
        };
        reach.grant(computer, self.work)?; // what no session may get is said before a long setup, and not after it
        let mut env = Environment::here().for_session(&routine);
        let setup = Setup { repo: self.repo, settings: self.settings, protected: &protected, log: self.log };
        if let Err(fault) = setup.run(computer, self.work, &env) {
            computer.tell(format!("FAIL  setup: {}\n{fault}", tables::text(tables::table(self.settings, "environment"), "setup")));
            let said = files::text(self.log).ok().flatten().unwrap_or_default();
            show(computer, &checks::last_lines(&said));
            return Ok(false);
        }
        base::places::caches_in(&self.folder.join(reach::CACHE)).into_iter().for_each(|(name, value)| env.set(name, value));
        let minutes = checks::command_minutes(self.settings, LEAST);
        let count = checks.outcomes().len() as u64;
        let limit = Duration::from_secs((count * minutes + 10) * 60);
        computer.tell(format!("running {count} check(s) in the sandbox of a run; a slow check takes its time"));
        let session = Session {
            prompt: checks.prompt(),
            work: self.work,
            env,
            account: agent.account(computer, self.repo)?,
            login: self.folder.join(reach::LOGIN), // there is none, and the person's is not used in its place
            conversation: Conversation::New(crate::guards::name().map_err(|refused| Fault::new(refused.to_string()))?),
            name: format!("pulsar/{}-verify", self.repo),
            model: agent.small_model().into(),
            effort: String::new(),
            policy: reach.grant(computer, self.work)?, // the setup made files, and some of them can be protected
            limit,
            command_minutes: minutes,
            record: self.folder.into(),
        };
        let said = match Fit::of(agent.as_ref())?.run(computer, &session)? {
            End::NotStarted { why, .. } => return fail(format!("the session did not start: {}", last_line(&why))),
            End::TimedOut => return fail(format!("the checks did not end in {} minutes", limit.as_secs() / 60)),
            End::Ended(answer) => answer.text,
        };
        Ok(self.tell(&checks.outcomes(), minutes, &said))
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
