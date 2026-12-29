//! The program `pulsar`: its commands. What they do is in the crates below, and what they show is in `show.rs`.
mod accept;
mod agents;
mod app;
mod doctor;
mod guards;
mod hook;
mod job;
mod local;
mod login_test;
mod on_github;
mod order;
mod page;
mod paint;
mod phones;
mod place;
mod repositories;
mod setup;
mod show;
mod sign_in;
mod team;
mod tell;
mod terminal;
mod update;
mod verify;
mod window;

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use base::constellations::{self, Action};
use base::programs::{end_of, find};
use base::runs::After;
use base::set::{self, Change};
use base::text::quoted;
use base::{Computer, Result, fail, install, pause, release, routines, sync};
use clap::{Parser, Subcommand};
use github::download;
use run::restless::{Asked, GoingOn};
use run::{passes, preflight, restless, review, stop};
use serde_json::json;
use session::take_in;

/// Local routines for coding agents.
#[derive(Parser)]
#[command(name = "pulsar", version, infer_long_args = true)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Make this program the one that the timers and a terminal start
    Install,
    /// The newest pulsar on this computer: the plugin, then the program
    Update {
        /// Return to the version that was installed before this one
        #[arg(long)]
        back: bool,
        /// What `update` starts the new program for, once it is installed
        #[arg(long, hide = true, conflicts_with = "back")]
        after: bool,
    },
    /// Make a repository's timers match your team and the settings on its default branch
    Sync {
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Run a constellation now, or one agent alone: what its timer starts
    Run {
        id: String,
        /// The number of a start that a supervisor asked for: the runner gives it
        #[arg(long, hide = true)]
        again: Option<u64>,
    },
    /// Run a constellation pass after pass, until its time is over or nothing is left to do
    #[command(group = clap::ArgGroup::new("alone").multiple(false))]
    Restless {
        #[arg(required_unless_present = "team")]
        constellation: Option<String>,
        /// In place of a constellation: agents of this repository that work together on one task, in this order
        #[arg(
            long,
            value_name = "AGENTS",
            value_delimiter = ',',
            allow_hyphen_values = true,
            requires = "alone",
            conflicts_with_all = ["constellation", "another"]
        )]
        team: Vec<String>,
        #[arg(long)]
        hours: Option<f64>,
        /// Start one more copy beside the one that runs, with a letter of its own
        #[arg(long)]
        another: bool,
        /// Do not end when there is nothing to do or all waits for you: wait, and go on until the time is over
        #[arg(long)]
        stay: bool,
        /// The number of a team that a supervisor sent: the runner gives it
        #[arg(long, hide = true)]
        sent: Option<u64>,
        #[arg(long, default_value = "")]
        repo: String,
        /// What this run is for, in words for its agents
        #[arg(long, default_value = "", allow_hyphen_values = true)]
        goal: String,
        /// A milestone to move first in this run; repeat for more. A preference, not a rule. Or *fast, *even or *any: what to go
        /// for in place of the ranking
        #[arg(long, value_name = "MILESTONE", allow_hyphen_values = true)]
        prefer: Vec<String>,
        /// One task alone, by the number of its issue: the run takes no other, and ends with it
        #[arg(long, value_name = "NUMBER", group = "alone", conflicts_with_all = ["prefer", "goal"])]
        task: Option<u64>,
        /// One goal alone, by the number or title of its milestone: the run takes no task of another one
        #[arg(long, value_name = "MILESTONE", group = "alone", allow_hyphen_values = true, conflicts_with_all = ["prefer", "goal"])]
        only_goal: Option<String>,
        /// The control page sets this: an end by a time of day, in place of `--hours`
        #[arg(long, hide = true, default_value = "", conflicts_with = "hours")]
        ends: String,
        /// The program itself sets these two when it goes on as an updated one
        #[arg(long, hide = true, default_value = "")]
        until: String,
        #[arg(long, hide = true, default_value_t = 0)]
        cycle: u32,
    },
    /// Switch the supervisor of a repository on or off: one session that watches it and may file a task
    Supervisor {
        #[command(subcommand)]
        action: Supervisor,
    },
    /// Start the reviewer on one pull request, and on nothing else
    Review {
        pr: u64,
        #[arg(default_value = "")]
        repo: String,
    },
    /// Open pulsar's window on this computer, or the local app in its browser
    Open {
        /// The local app in the browser, also where the window can open
        #[arg(long)]
        browser: bool,
        /// What `open` starts in the background
        #[arg(long, hide = true)]
        serve: bool,
        /// What the window of the Pulsar client starts: questions come in and answers go out, one on each line
        #[arg(long, hide = true, conflicts_with = "serve")]
        pipe: bool,
    },
    /// Show the routines, their time and their last result
    List,
    /// Show the run history of a routine
    Logs {
        id: String,
        /// How many runs, the last ones
        #[arg(short, default_value_t = 5)]
        n: usize,
    },
    /// The settings in use, and those that wait in an open pull request
    Status {
        #[arg(default_value = "")]
        repo: String,
        /// What needs you now, in all repositories of this computer
        #[arg(long, conflicts_with = "repo")]
        all: bool,
        /// What `--all` starts for each repository whose questions are old
        #[arg(long, hide = true, requires = "all", default_value = "")]
        refresh: String,
    },
    /// Stop every run for a repository
    Pause {
        #[arg(default_value = "")]
        repo: String,
    },
    /// Allow the runs again
    Resume {
        #[arg(default_value = "")]
        repo: String,
    },
    /// End a run after its present session
    Stop {
        constellation: String,
        /// Let the agents of this round finish first; a restless run then starts no new one
        #[arg(long, conflicts_with = "undo")]
        round: bool,
        /// The run goes on, as long as it has not ended
        #[arg(long)]
        undo: bool,
        #[arg(long, default_value = "")]
        repo: String,
    },
    /// Say which of two tasks goes first: the other one waits, with its open change
    Order {
        /// The number of the task that waits
        task: u64,
        /// The number of the task that goes first
        first: u64,
        /// Take this order back
        #[arg(long)]
        undo: bool,
        #[arg(long, default_value = "")]
        repo: String,
    },
    /// Tell a squad one thing about a task: it hears it before its next step
    Tell {
        /// The name of the constellation, such as `dev-squad`, or `dev-squad-b` for a copy
        squad: String,
        /// The number of its issue
        task: u64,
        #[arg(allow_hyphen_values = true)]
        text: String,
        #[arg(long, default_value = "")]
        repo: String,
    },
    /// What you told the squads and still holds, or take one back
    Told {
        /// The id of the text to take back
        #[arg(long, value_name = "ID")]
        back: Option<String>,
        #[arg(long, default_value = "")]
        repo: String,
    },
    /// Change a setting on this machine only
    Set {
        /// <constellation>.<key>, <constellation>.<agent>.<key> (there only), <agent>.<key>, or questions (on, off)
        #[arg(default_value = "", value_name = "<name>.<key>")]
        setting: String,
        value: Option<String>,
        /// Back to the usual value
        #[arg(long)]
        unset: bool,
        /// Answer with one JSON object, for another program
        #[arg(long)]
        json: bool,
        #[arg(long, default_value = "")]
        repo: String,
    },
    /// Look at the settings that somebody changed in the repository, and let this computer use them
    Accept {
        #[arg(default_value = "")]
        repo: String,
    },
    /// The account of a repository's sessions
    Account {
        /// Its configuration folder
        folder: Option<PathBuf>,
        #[arg(long, default_value = "")]
        repo: String,
        /// The coding agent, when it is not the usual one
        #[arg(long, default_value = "")]
        harness: String,
    },
    /// The coding agents and timers that are installed and configured on this computer
    Available {
        /// For another program: what the control page reads
        #[arg(long)]
        json: bool,
        /// With --json: also what is installed, its version, and what was not checked
        #[arg(long)]
        details: bool,
        #[arg(long, default_value = "")]
        repo: String,
    },
    /// The agents' own GitHub identity: make their app with two buttons on GitHub, then check it
    App {
        #[arg(default_value = "")]
        repo: String,
        /// A new key of the app that exists already: the .pem file from the app's page
        #[arg(long)]
        key: Option<PathBuf>,
    },
    /// What is wrong with an agent's file, before it is used
    Agent { file: PathBuf },
    /// Your own agents, constellations and methods in one file, for a colleague
    Team {
        #[command(subcommand)]
        action: Team,
    },
    /// Run the checks of a checkout as an agent would: in a copy, with the setup and the sandbox of a run
    Verify {
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Test only the GitHub login inside a session
        #[arg(long)]
        login: bool,
        /// What `pulsar setup` adds: the number of the plan whose yes it carries out
        #[arg(long, default_value = "", hide = true)]
        plan: String,
    },
    /// Check the install of a repository, item by item: `pass`, `FAIL` with the repair, or `note`
    Doctor {
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The program of the plugin, which the installed one must be
        #[arg(long)]
        plugin: Option<PathBuf>,
        /// Do each repair that needs no decision of yours: missing labels and milestone, the page's state and timer
        #[arg(long)]
        repair: bool,
    },
    /// Compare what a repository has of pulsar with this version. Changes nothing unless asked
    Compare(update::Compare),
    /// Show a person a picture, a video or a chart with a task (for an agent session)
    Show(page::Show),
    /// Set up the control page for a repository, and sign your phone in
    Page(page::Setup),
    /// One look of the control page's loop: what its timer starts
    #[command(hide = true)]
    PageLook,
    /// Write what the control page shows, now
    Publish {
        #[arg(default_value = "")]
        repo: String,
    },
    /// Link a repository. With no step: show the plan, ask for one yes, and do it to the end
    Setup {
        #[command(subcommand)]
        step: Option<Setup>,
        #[arg(long, global = true, default_value = ".")]
        path: PathBuf,
    },
    /// The hooks of the plugin
    #[command(hide = true)]
    Hook {
        #[command(subcommand)]
        hook: hook::Hook,
    },
    /// Add or remove a constellation on this machine only, from the agents that are here
    Constellation {
        #[command(subcommand)]
        action: Constellation,
    },
    /// For a person: connect a computer or a cluster where agents may run jobs
    Place {
        #[command(subcommand)]
        action: place::Action,
    },
    /// Merge a branch into what is checked out, and leave each file that the sandbox holds (for an agent session)
    TakeIn {
        #[arg(required_unless_present = "abort")]
        branch: Option<String>,
        /// Take back a merge that is not finished
        #[arg(long, conflicts_with = "branch")]
        abort: bool,
    },
    /// Check out a branch, and leave each file that the sandbox holds (for an agent session)
    Switch { branch: String },
    /// Where this project's jobs can run, and how to start one (for an agent session)
    Places,
    /// A long command in a closed box, at a place that the person connected
    Job {
        #[command(subcommand)]
        action: job::Action,
    },
    /// One pass over all jobs: what their timer starts
    #[command(hide = true)]
    JobLook,
    #[command(flatten)]
    OnGithub(on_github::Command),
    /// Checks each tool call of a session against its role; the coding agent runs it
    RoleGuard { work: PathBuf },
    /// Keeps a session's tools off its GitHub login; the coding agent runs it
    LoginGuard { work: PathBuf },
    /// Checks each command of a session; the coding agent runs it
    SessionGuard { work: PathBuf },
    /// Holds a talk's session to the files of its own folder; the coding agent runs it
    TalkGuard { work: PathBuf },
}

#[derive(Subcommand)]
enum Supervisor {
    /// Start one session for 4, 8, 12 or 24 hours
    On {
        #[arg(long)]
        hours: u32,
        #[arg(long, default_value = "")]
        repo: String,
    },
    /// End it
    Off {
        #[arg(long, default_value = "")]
        repo: String,
    },
}

#[derive(Subcommand)]
enum Team {
    /// Write them to a file
    Save {
        file: String,
        #[arg(long, default_value = "")]
        repo: String,
    },
    /// Read the team in a file, and use it after your yes
    Take { file: String },
}

#[derive(Subcommand)]
enum Setup {
    /// Show the exact changes, and the number of the plan. Nothing starts
    Plan(setup::Plan),
    /// Do the plan that was shown, after your yes; without a number, go on where it stopped
    Apply(setup::Apply),
    /// Measure every gate; changes nothing in the repository or on GitHub
    Status,
    /// Open a pull request that takes the files of an older pulsar out of the repository
    Clean,
    /// Take one repository off this computer: its timers, its page entry and what you accepted, after your yes
    Remove {
        /// Its name here; without one, the repository of the checkout
        name: Option<String>,
    },
}

#[derive(Subcommand)]
enum Constellation {
    /// A new one
    Add {
        name: String,
        /// In the order in which they run
        #[arg(required = true)]
        agents: Vec<String>,
        #[arg(long, default_value = "")]
        description: String,
        /// A calendar expression, such as "Mon..Fri *-*-* 22:00:00"; without it, it starts by hand only
        #[arg(long, default_value = "")]
        schedule: String,
        #[arg(long, default_value = "")]
        repo: String,
    },
    /// Other agents, or another order; without a name, the usual ones again
    Agents {
        name: String,
        agents: Vec<String>,
        #[arg(long, default_value = "")]
        repo: String,
    },
    /// Leave one out; its history stays
    Remove {
        name: String,
        #[arg(long, default_value = "")]
        repo: String,
    },
    /// Bring back one that was removed
    Back {
        name: String,
        #[arg(long, default_value = "")]
        repo: String,
    },
}

fn main() -> ExitCode {
    let command = match Args::parse().command {
        Command::RoleGuard { work } => return guards::answer(guards::Which::Role, &work),
        Command::LoginGuard { work } => return guards::answer(guards::Which::Login, &work),
        Command::SessionGuard { work } => return guards::answer(guards::Which::Session, &work),
        Command::TalkGuard { work } => return guards::answer(guards::Which::Talk, &work),
        Command::Hook { hook } => return hook::run(&hook), // before all that can fail
        command => command,
    };
    let looks = paint::start(at_terminal() && !gives_data(&command));
    let done = Computer::here().map(Arc::new).and_then(|computer| {
        if looks {
            computer.dress(paint::text);
        }
        run(&computer, command)
    });
    match done {
        Ok(code) => code,
        Err(fault) => {
            let fault = format!("pulsar: {fault}");
            let _ = writeln!(std::io::stderr(), "{}", if std::io::stderr().is_terminal() { paint::text(&fault) } else { fault });
            ExitCode::FAILURE
        }
    }
}

/// Whether a person sits at this program, and not a coding agent.
fn at_terminal() -> bool {
    std::io::stdin().is_terminal() && base::computer::variable("CLAUDECODE").is_none()
}

/// Whether the output is data and not words: each `--json`, and a comparison, whose lines are those of files.
fn gives_data(command: &Command) -> bool {
    match command {
        Command::Set { json, .. } | Command::Available { json, .. } => *json,
        Command::Compare(_) => true,
        _ => false,
    }
}

fn run(computer: &Arc<Computer>, command: Command) -> Result<ExitCode> {
    // The files of a checkout get the rights that the person's shell gives them.
    if !matches!(command, Command::Compare(_)) {
        computer.keep_private();
    }
    Ok(match command {
        // What a session downloaded or copied must not become the program of the timers and the hooks.
        Command::Install | Command::Update { .. } if base::computer::in_session_of_an_agent() => {
            return fail("`pulsar install` and `pulsar update` are the owner's; an agent session does not run them");
        }
        Command::Install => {
            let icon = install::install(computer)?;
            next_step(computer, icon);
            ExitCode::SUCCESS
        }
        Command::Update { back: true, .. } => install::back(computer)?.ends(),
        Command::Update { after: true, .. } => update::after(computer)?.ends(),
        Command::Update { .. } => install::update(computer, &download::file, release::KEYS)?.ends(),
        Command::Open { .. } if base::computer::in_session_of_an_agent() => {
            return fail("`pulsar open` is the owner's; an agent session does not run it");
        }
        Command::Open { pipe: true, .. } => local::pipe(computer)?.ends(),
        Command::Open { serve: true, .. } => local::serve(computer)?.ends(),
        Command::Open { browser, .. } => local::open(computer, browser)?.ends(),
        Command::Team { action: Team::Save { file, repo } } => team::save(computer, &file, &repo)?.ends(),
        Command::Team { action: Team::Take { file } } => team::take(computer, &file)?.ends(),
        Command::Compare(compare) => update::compare(computer, &compare)?.ends(),
        Command::Show(asked) => page::show(computer, &asked)?.ends(),
        Command::Setup { step: Some(Setup::Plan(asked)), path } => setup::plan(computer, &path, asked.answers.as_deref())?.ends(),
        Command::Page(asked) => page::page(computer, &asked)?.ends(),
        Command::PageLook => requests::page_look(computer)?.ends(),
        Command::Publish { repo } => page::publish(computer, &routines::named_or_here(computer, &repo)?).ends(),
        Command::Setup { step: Some(Setup::Clean), path } => update::clean(computer, &path)?.ends(),
        Command::Setup { step: Some(Setup::Status), path } => setup::status(computer, &path)?,
        Command::Setup { step: Some(Setup::Remove { name }), path } => setup::remove(computer, name.as_deref(), &path)?,
        Command::Setup { step: Some(Setup::Apply(asked)), path } => setup::apply(computer, &path, Some(&asked))?,
        Command::Setup { step: None, path } => setup::apply(computer, &path, None)?,
        Command::Verify { path, login, plan } => verify::verify(computer, &path, login, &plan)?.ends(),
        Command::Doctor { path, plugin, repair } => doctor::doctor(computer, &path, plugin.as_deref(), repair)?.ends(),
        Command::Sync { path } => sync::in_checkout(computer, &path)?.ends(),
        Command::Run { id, again } => passes::run(computer, &id, again)?.ends(),
        Command::Restless { constellation, team, hours, another, stay, repo, goal, prefer, task, only_goal, ends, until, cycle, sent } => {
            let repo = routines::named_or_here(computer, &repo)?;
            let going_on = (!until.is_empty()).then_some(GoingOn { until, passes: cycle });
            let constellation = constellation.unwrap_or_default();
            restless::restless(
                computer,
                &Asked { repo, constellation, hours, ends, goal, prefer, task, only_goal, going_on, another, team, stay, sent },
            )?
            .ends()
        }
        Command::Supervisor { .. } if base::computer::in_session_of_an_agent() => {
            return fail("`pulsar supervisor` is the owner's; an agent session does not run it");
        }
        Command::Supervisor { action: Supervisor::On { hours, repo } } => {
            restless::supervisor::on(computer, &routines::named_or_here(computer, &repo)?, hours)?.ends()
        }
        Command::Supervisor { action: Supervisor::Off { repo } } => {
            restless::supervisor::off(computer, &routines::named_or_here(computer, &repo)?)?;
            ExitCode::SUCCESS
        }
        Command::Review { pr, repo } => review::review(computer, &routines::named_or_here(computer, &repo)?, pr)?.ends(),
        Command::List => show::list(computer)?.ends(),
        Command::Logs { id, n } => show::logs(computer, &id, n)?.ends(),
        // The other repositories are no business of a session.
        Command::Status { all: true, .. } if base::computer::in_session_of_an_agent() => {
            return fail("`pulsar status --all` is the owner's; an agent session reads `pulsar status` of its own repository");
        }
        Command::Status { all: true, refresh, .. } if !refresh.is_empty() => ::page::overview::refresh(computer, &refresh)?.ends(),
        Command::Status { all: true, .. } => show::all(computer)?.ends(),
        Command::Status { repo, .. } => show::status(computer, &routines::named_or_here(computer, &repo)?)?.ends(),
        Command::Pause { repo } => {
            let repo = pause::known(computer, &repo)?;
            pause::put(computer, &repo)?;
            computer.tell(format!("{repo}: paused"));
            if let Some(jobs) = jobs::view::going_on(computer, &repo) {
                computer.tell(jobs);
            }
            ExitCode::SUCCESS
        }
        Command::Resume { repo } => {
            let repo = pause::known(computer, &repo)?;
            let person = at_terminal();
            pause::lift(computer, &repo, person)?;
            computer.tell(format!("{repo}: resumed"));
            // The person can have bought more. A session or the page does not end the wait.
            if person && ::setup::account::end_wait(computer, &repo, "")? {
                computer.tell("its account waits for its usage limit no more");
            }
            ExitCode::SUCCESS
        }
        Command::Stop { constellation, round, undo, repo } => {
            let repo = routines::named_or_here(computer, &repo)?;
            let routine = routines::load(computer, &format!("{repo}-{}", base::text::slug(&constellation)))?;
            if routine.constellation().is_none() {
                return fail(format!("'{constellation}' is not a constellation of '{repo}'"));
            }
            let after = if round { After::Round } else { After::Session };
            computer.tell(if undo { stop::undo(computer, &routine)? } else { stop::plan(computer, &routine, after)? });
            preflight::show_on_the_page(computer, &repo);
            ExitCode::SUCCESS
        }
        Command::Set { setting, value, unset, json, repo } => {
            let change = Change { repo: &repo, setting: &setting, value: value.as_deref(), unset };
            if json {
                return Ok(answer(computer, &change));
            }
            set::set(computer, &change, &agents::Asked(computer))?;
            if setting == "messages" && value.as_deref().is_some_and(|value| value.eq_ignore_ascii_case("on")) {
                ::page::connect::keep_looking(computer)?; // what looks for something to tell
            }
            ExitCode::SUCCESS
        }
        Command::Order { .. } if base::computer::in_session_of_an_agent() => {
            return fail("`pulsar order` is the owner's; an agent session does not run it");
        }
        Command::Order { task, first, undo, repo } => order::order(computer, &repo, task, first, undo)?.ends(),
        Command::Tell { .. } | Command::Told { .. } if base::computer::in_session_of_an_agent() => {
            return fail("`pulsar tell` and `pulsar told` are the owner's; an agent session does not run them");
        }
        Command::Tell { squad, task, text, repo } => tell::tell(computer, &repo, &squad, task, &text)?.ends(),
        Command::Told { back, repo } => tell::told(computer, &repo, back.as_deref())?.ends(),
        Command::Accept { repo } => accept::accept(computer, &repo)?.ends(),
        Command::Account { folder, repo, harness } => agents::account(computer, folder.as_deref(), &repo, &harness)?.ends(),
        Command::Available { json, details, repo } => agents::available(computer, &repo, json, details)?.ends(),
        Command::App { repo, key } => app::app(computer, &repo, key.as_deref())?.ends(),
        Command::Agent { file } => {
            let problems = constellations::agent_problems(&file)?;
            if problems.is_empty() {
                computer.tell("the agent's file is complete");
            } else {
                computer.tell(problems.iter().map(|problem| format!("- {problem}")).collect::<Vec<_>>().join("\n"));
            }
            problems.is_empty().ends()
        }
        Command::Constellation { action } => constellation(computer, &action)?.ends(),
        Command::Place { action } => place::place(computer, action)?.ends(),
        // Without a branch there is `--abort`: the parser asks for one of the two.
        Command::TakeIn { branch, abort: _ } => said(
            computer,
            match branch {
                Some(branch) => take_in::take_in(Path::new("."), &branch)?,
                None => take_in::abort(Path::new("."))?,
            },
        ),
        Command::Switch { branch } => said(computer, take_in::switch(Path::new("."), &branch)?),
        Command::Places => job::places(computer)?.ends(),
        Command::Job { action } => job::job(computer, action)?.ends(),
        Command::JobLook => jobs::watcher::watch(computer)?.ends(),
        Command::OnGithub(command) => on_github::run(computer, command)?.ends(),
        Command::Hook { .. }
        | Command::RoleGuard { .. }
        | Command::LoginGuard { .. }
        | Command::SessionGuard { .. }
        | Command::TalkGuard { .. } => {
            unreachable!("main answers for a guard and a hook")
        }
    })
}

/// The last line of `pulsar install`: what the person does next. Inside a checkout there is none, because the installer
/// goes on with the setup there.
fn next_step(computer: &Computer, icon: bool) {
    let mut checkout = std::process::Command::new("git");
    checkout.args(["rev-parse", "--show-toplevel"]);
    if end_of(checkout, None).ok {
        return;
    }
    if icon && terminal::browser().is_some() {
        computer.tell("Open Pulsar from your app menu, and link your repository there.");
        return;
    }
    let installed = computer.installed();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let named = find("pulsar", &path).is_some_and(|found| base::claude_code::same(&found, &installed));
    let program = if named { "pulsar".into() } else { quoted(&installed.to_string_lossy()) };
    computer.tell(format!("Go to the folder of your repository and run: {program} setup"));
}

/// How a command that met no fault ends: `false` is a command that already said why it did not do its work.
trait Ends {
    fn ends(self) -> ExitCode;
}

impl Ends for () {
    fn ends(self) -> ExitCode {
        ExitCode::SUCCESS
    }
}

impl Ends for bool {
    fn ends(self) -> ExitCode {
        if self { ExitCode::SUCCESS } else { ExitCode::FAILURE }
    }
}

/// A command whose whole work is what it says.
fn said(computer: &Computer, text: String) -> ExitCode {
    computer.tell(text);
    ExitCode::SUCCESS
}

/// `pulsar set --json`: one JSON object on standard output, also for a fault.
fn answer(computer: &Computer, change: &Change) -> ExitCode {
    computer.talk_aside();
    let (answer, code) = match set::set(computer, change, &agents::Asked(computer)) {
        Ok(mut answer) => {
            answer["ok"] = json!(true);
            (answer, ExitCode::SUCCESS)
        }
        Err(fault) => (json!({"ok": false, "error": fault.to_string()}), ExitCode::FAILURE),
    };
    let _ = writeln!(std::io::stdout(), "{}", base::text::json(&answer));
    code
}

fn constellation(computer: &Computer, action: &Constellation) -> Result<()> {
    let (repo, name, change, done) = match action {
        Constellation::Add { name, agents, description, schedule, repo } => {
            (repo, name, Action::Add { agents, description, schedule }, "is there, on this machine only".to_string())
        }
        Constellation::Agents { name, agents, repo } => {
            let who = if agents.is_empty() { "its usual agents".to_string() } else { agents.join(", ") };
            (repo, name, Action::Agents(agents), format!("runs {who}, from its next pass"))
        }
        Constellation::Remove { name, repo } => (repo, name, Action::Remove, "is removed on this machine".to_string()),
        Constellation::Back { name, repo } => (repo, name, Action::Back, "is back".to_string()),
    };
    if name.is_empty() {
        return fail("name the constellation");
    }
    constellations::change(computer, &routines::named_or_here(computer, repo)?, name, &change)?;
    computer.tell(format!("{name} {done}"));
    Ok(())
}
