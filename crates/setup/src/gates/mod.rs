//! The gates of a setup. A gate is one thing that must be true. Its check measures the real state at each run, so it passes
//! because it is so, and never because somebody said it. [`walk`] goes through them in order, does what is missing, and
//! leaves what needs a gate that does not pass.
//!
//! - [`computer`] is this computer: the tools, the logins, the sandbox, the program, the account, the timers after a logout.
//! - [`files`] is pulsar's files in the checkout, on the branch of the setup.
//! - [`hosted`] is GitHub: the labels, the agents' app, the pull request, its merge, the agents' branch and the protection.
//! - [`last`] is what comes after all of these: the checks in a real session, the settings, the timers, the doctor.
mod computer;
mod files;
pub(crate) mod hosted;
mod last;

pub use last::TROUBLE;

use base::computer::PersonsUmask;
use base::ordered::Json;
use base::programs::{command, end_of};
use base::repository::{CONFIG, Clone};
use base::sync::is_linked;
use base::text::{plain_line, quoted};
use base::{Computer, Fault, Result, Table, fail, tables};
use serde_json::Value;

use crate::accept::Asked;
use crate::link::{new_state_repo, state_repo};
use crate::plan::Number;
use crate::project::{BRANCH, Project};
use crate::record::Record;

/// Who can go on where a gate does not pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    Program,
    You,
}

/// How the command of a gate can run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runs {
    /// By itself: it asks nothing, and shows nothing that the person must read.
    Here,
    /// Only in the person's terminal: it asks for a password or a login. Each command is one, unless its gate says more.
    Terminal,
    /// It asks for the yes to the settings of this repository. A caller that can show them takes that yes itself.
    Settings { repo: String },
}

/// Why a gate does not pass now.
#[derive(Debug)]
pub struct Stop {
    who: Who,
    why: String,
    /// What the person can run to go on. A terminal offers it.
    command: Vec<String>,
    /// How a caller with no terminal can go on with the command.
    runs: Runs,
    /// Whether the gate measured it. After a fault on the way, nothing is offered and nothing is made.
    measured: bool,
}

impl Stop {
    /// Something is missing, and the program may make it.
    fn missing(why: impl Into<String>) -> Stop {
        Stop { who: Who::Program, why: why.into(), command: Vec::new(), runs: Runs::Terminal, measured: true }
    }

    /// Only the person can go on.
    fn yours(why: impl Into<String>) -> Stop {
        Stop { who: Who::You, ..Stop::missing(why) }
    }

    fn run(mut self, command: &[&str]) -> Stop {
        self.command = command.iter().map(ToString::to_string).collect();
        self
    }

    /// A command that needs no terminal.
    fn run_here(self, command: &[&str]) -> Stop {
        Stop { runs: Runs::Here, ..self.run(command) }
    }

    /// The command that asks for the yes to the settings of `repo`.
    fn run_accept(self, command: &[&str], repo: &str) -> Stop {
        Stop { runs: Runs::Settings { repo: repo.to_string() }, ..self.run(command) }
    }

    /// As the person reads it.
    fn said(&self) -> String {
        if self.command.is_empty() {
            return self.why.clone();
        }
        let text = shown(&self.command);
        format!("{}. Run in a terminal:{}{text}", self.why, if text.contains('\n') { "\n" } else { " " })
    }
}

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Stop {
        Stop { measured: false, ..Stop::missing(fault.to_string()) }
    }
}

/// A command as the person types it.
pub fn shown(command: &[String]) -> String {
    match command {
        [bash, option, script] if bash == "bash" && option == "-c" => script.clone(),
        words => words.iter().map(|word| quoted(word)).collect::<Vec<_>>().join(" "),
    }
}

/// The end of a check: what was found, or why not.
type Gate = std::result::Result<String, Stop>;
type Make = fn(&mut Setup, &dyn Person) -> std::result::Result<(), Stop>;

/// What the link asks its caller. The list is closed: a new one does not compile until each caller answers it.
pub enum Question<'a> {
    /// The yes to this plan, before anything changes.
    Plan { number: &'a Number, plan: &'a Asked },
    /// Run this command for the person, after their yes. [`Reply::Yes`]: it ran.
    Command { why: &'a str, command: &'a [String], runs: &'a Runs },
    /// Make the agents' app with them, when there is a way to do that.
    App { repo: &'a str },
    /// Open a page where they see it, when they can see one.
    Page { address: &'a str },
    /// Whether they want the control page, in this private repository. It comes before the wait for their merge, and before
    /// they hear that they can go: after that, nothing asks. [`Reply::Unasked`]: nobody is there to ask.
    ControlPage { full: &'a str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    Yes,
    No,
    /// The question was not put to anybody.
    Unasked,
}

/// What happens during a link, as data. Words of a repository or of GitHub in it are plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A gate was looked at. `command`: what the person can run to go on, empty without one.
    Gate { name: &'static str, state: State, words: String, command: Vec<String> },
    /// The pull request of the setup waits for their merge, and the link goes on by itself after it.
    WaitsForMerge { address: String },
    /// Nothing more is asked: the checks run, and the timers are made.
    CanGo,
    /// What putting the repository on the control page said.
    ControlPage { said: Vec<String>, faults: Vec<String> },
    /// A line that a part under the link has for the person, such as which settings this computer took. `fault`: it tells
    /// of something that is wrong.
    Said { line: String, fault: bool },
    /// The gates are done. `yours`: those that wait for the person.
    End { passed: usize, of: usize, yours: Vec<&'static str>, failed: bool },
    /// The coding agent's skills. `by_hand`: the commands for the person when it did not take them.
    Skills { agent: String, by_hand: Vec<String> },
    /// Where the first milestone is written.
    FirstMilestone { agent: String, on_page: bool },
}

/// The caller of a link: whoever can ask the person and show them the steps.
pub trait Person {
    fn ask(&self, question: Question) -> Result<Reply>;
    fn tell(&self, step: &Step);
    /// Whether to wait on for the merge. False ends the wait, and a second link goes on from there.
    fn waits(&self) -> bool;
}

/// What a gate needs before it can be looked at.
enum Needs {
    These(&'static [&'static str]),
    /// All before it.
    All,
}

struct Gated {
    name: &'static str,
    check: fn(&mut Setup) -> Gate,
    make: Option<Make>,
    needs: Needs,
}

const fn step(name: &'static str, check: fn(&mut Setup) -> Gate, make: Option<Make>, needs: &'static [&'static str]) -> Gated {
    Gated { name, check, make, needs: Needs::These(needs) }
}

const fn after_all(name: &'static str, check: fn(&mut Setup) -> Gate, make: Option<Make>) -> Gated {
    Gated { name, check, make, needs: Needs::All }
}

const GATES: [Gated; 20] = [
    step("tools", computer::tools, None, &[]),
    step("github", computer::github, None, &[]),
    step("sandbox", computer::sandbox, None, &["tools"]),
    step("runner", computer::runner, Some(computer::install), &[]),
    step("account", computer::account, Some(computer::set_account), &["tools"]),
    step("linger", computer::linger, Some(computer::outlive_login), &[]),
    step("branch", files::branch, Some(files::go_to_branch), &["github"]),
    step("files", files::files, Some(files::write), &["branch"]),
    step("labels", hosted::labels, Some(hosted::make_labels), &["github"]),
    step("identity", hosted::identity, Some(hosted::make_identity), &["files"]),
    step("workflows", last::workflows, None, &["github"]),
    after_all("pull request", hosted::pull_request, Some(hosted::open_pull_request)),
    after_all("merge", hosted::merged, Some(hosted::wait_for_merge)),
    after_all("settings", last::settings, Some(last::keep_settings)),
    after_all("collection", hosted::collection, Some(hosted::make_collection)),
    after_all("protection", hosted::protection, Some(hosted::protect)),
    after_all("own pull requests", hosted::events, Some(hosted::allow_events)),
    after_all("verify", last::verify, Some(last::run_verify)),
    after_all("timers", last::timers, Some(last::make_timers)),
    after_all("health", last::health, None),
];

/// Whether the person had the command of this stop run.
fn offer(person: &dyn Person, stop: &Stop) -> bool {
    matches!(person.ask(Question::Command { why: &plain_line(&stop.why), command: &stop.command, runs: &stop.runs }), Ok(Reply::Yes))
}

/// Before the plan: offer the tools and the GitHub login without which there is none.
pub fn prepare(person: &dyn Person) {
    for stop in [computer::lacks_packages(), computer::lacks_login()].into_iter().flatten() {
        if !stop.command.is_empty() {
            offer(person, &stop);
        }
    }
}

/// The command that logs this computer in to GitHub, None when its `gh` is logged in.
pub fn login_command() -> Option<Vec<String>> {
    computer::lacks_login().map(|stop| stop.command)
}

/// How a gate ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Pass,
    /// Something is missing that `apply` makes.
    Todo,
    You,
    Fail,
    /// It needs a gate that does not pass.
    Wait,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            State::Pass => "pass",
            State::Todo => "todo",
            State::You => "you",
            State::Fail => "FAIL",
            State::Wait => "wait",
        }
    }
}

/// Check one gate. With a person, offer them their command and make what is missing, each once, and check again.
fn settle(setup: &mut Setup, step: &Gated, person: Option<&dyn Person>) -> (State, String, Vec<String>) {
    let state = |who| if who == Who::You { State::You } else { State::Fail };
    let (mut offered, mut make) = (Vec::new(), step.make);
    loop {
        let stop = match (step.check)(setup) {
            Ok(found) => return (State::Pass, found, Vec::new()),
            Err(stop) => stop,
        };
        if let Some(person) = person.filter(|_| stop.measured) {
            if !stop.command.is_empty() && !offered.contains(&stop.command) && offer(person, &stop) {
                offered.push(stop.command);
                continue;
            }
            if let Some(make) = make.take() {
                match make(setup, person) {
                    Ok(()) => continue,
                    Err(failed) => return (state(failed.who), failed.said(), failed.command),
                }
            }
        }
        let todo = stop.measured && stop.who == Who::Program && make.is_some();
        return (if todo { State::Todo } else { state(stop.who) }, stop.said(), stop.command);
    }
}

/// Some words of a gate come from the repository and from GitHub.
pub fn plain(text: &str) -> String {
    text.lines().map(plain_line).collect::<Vec<_>>().join("\n")
}

/// Go through the gates, and tell each. With `change`, ask and make what is missing; without it, only look.
pub fn walk(setup: &mut Setup, person: &dyn Person, change: bool) -> Vec<(&'static str, State)> {
    let mut states: Vec<(&'static str, State)> = Vec::new();
    for step in &GATES {
        let needed = |name: &str| match step.needs {
            Needs::These(all) => all.contains(&name),
            Needs::All => true,
        };
        let waits = states.iter().find(|(name, state)| *state != State::Pass && needed(name));
        let (state, found, command) = match waits {
            Some((first, _)) => (State::Wait, format!("after {first}"), Vec::new()),
            None => settle(setup, step, change.then_some(person)),
        };
        states.push((step.name, state));
        let command = command.iter().map(|word| plain(word)).collect();
        person.tell(&Step::Gate { name: step.name, state, words: plain(&found), command });
    }
    states
}

/// The setup of one repository, as its gates see it.
pub struct Setup<'a> {
    computer: &'a Computer,
    project: Project<'a>,
    record: Record,
    /// The runner's own clone, fetched when a gate first asks.
    clone: Option<Clone>,
    /// The rights that the person's own programs give a file: what is written in their checkout has them.
    umask: PersonsUmask,
}

impl<'a> Setup<'a> {
    pub fn new(project: Project<'a>, umask: PersonsUmask) -> Result<Setup<'a>> {
        let computer = project.computer;
        let record = Record::of(computer, &project.repo)?;
        Ok(Setup { computer, project, record, clone: None, umask })
    }

    /// Ask the last question, once for each setup: the record keeps the answer, so a run after a closed terminal asks
    /// nothing again. The answer, false before one.
    pub fn ask_last(&mut self, person: &dyn Person) -> Result<bool> {
        // A person who has the page was asked before: the repository just goes on it.
        if !self.record.get("page").is_boolean()
            && state_repo(self.computer).is_empty()
            && let Some(full) = new_state_repo(self.project.root())
        {
            match person.ask(Question::ControlPage { full: &plain_line(&full) })? {
                Reply::Unasked => {}
                reply => self.record.save([("page", Json::Switch(reply == Reply::Yes))])?,
            }
        }
        Ok(self.wants_page())
    }

    pub fn wants_page(&self) -> bool {
        self.record.get("page") == true
    }

    fn clone(&mut self) -> Result<&Clone> {
        if self.clone.is_none() {
            self.clone = Some(Clone::open(self.computer, &self.project.repo, &self.project.url)?);
        }
        self.clone.as_ref().map_or_else(|| fail("the repository has no clone"), Ok)
    }

    /// `config.toml` of the default branch, empty without one.
    fn merged_config(&mut self) -> Result<Table> {
        if self.project.is_empty() {
            return Ok(Table::new());
        }
        Ok(self.clone()?.config()?.unwrap_or_default())
    }

    /// Whether the setup's files are on the default branch: then nothing in the repository is left to do.
    fn installed(&mut self) -> Result<bool> {
        Ok(is_linked(&self.merged_config()?))
    }

    /// Git in the person's checkout. A command that reads writes nothing there: `git status` would else note in the index
    /// what it saw, with the rights of a file of pulsar. A command that writes runs in `files::as_the_person`.
    fn git(&self, args: &[&str]) -> base::programs::Said {
        let mut git = command("git", args, Some(self.project.root()));
        git.env("GIT_OPTIONAL_LOCKS", "0");
        end_of(git, None)
    }

    /// The branch that the checkout is on, "" for none.
    fn branch(&self) -> String {
        self.git(&["symbolic-ref", "--short", "-q", "HEAD"]).text()
    }

    /// A file as committed on the branch of the setup.
    fn on_branch(&self, path: &str) -> Option<String> {
        let shown = self.git(&["show", &format!("refs/heads/{BRANCH}:{path}")]);
        shown.ok.then(|| String::from_utf8_lossy(&shown.out).into_owned())
    }

    /// The text of `config.toml` where it now lives: the default branch, the checkout on the branch of the setup, or that
    /// branch's last commit when the person works on another one.
    fn config_text(&mut self) -> Result<String> {
        if self.installed()? {
            return Ok(self.clone()?.text(CONFIG)?.unwrap_or_default());
        }
        if self.branch() == BRANCH {
            return Ok(base::files::text(&self.project.root().join(CONFIG))?.unwrap_or_default());
        }
        Ok(self.on_branch(CONFIG).unwrap_or_default())
    }

    fn config(&mut self) -> std::result::Result<Table, Stop> {
        let text = self.config_text()?;
        tables::parse(&text)
            .map_err(|error| Stop::missing(format!("{CONFIG} is not valid TOML: {error}. Correct it, or delete it and run this again")))
    }

    fn answer(&self, part: &str) -> Value {
        self.record.get("answers")[part].clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pull_request_and_its_merge_come_before_the_checks_and_each_need_is_before() {
        let names: Vec<&str> = GATES.iter().map(|step| step.name).collect();
        let order = "tools github sandbox runner account linger branch files labels identity workflows pull_request merge settings \
                     collection protection own_pull_requests verify timers health";
        assert_eq!(names, order.split_whitespace().map(|name| name.replace('_', " ")).collect::<Vec<_>>());
        for (at, step) in GATES.iter().enumerate() {
            let Needs::These(needs) = step.needs else {
                assert!(at >= 11, "{} waits for all, and comes early", step.name);
                continue;
            };
            assert!(needs.iter().all(|need| names[..at].contains(need)), "{} needs a gate that comes later", step.name);
        }
    }

    #[test]
    fn a_command_is_shown_as_the_person_types_it() {
        let words = |all: &[&str]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(shown(&words(&["gh", "auth", "refresh", "-s", "a b"])), "gh auth refresh -s 'a b'");
        assert_eq!(shown(&words(&["bash", "-c", "a | b"])), "a | b");
    }
}
