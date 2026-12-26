//! What pulsar asks of a coding agent. Each one is a module of this crate with a [`CodingAgent`], and nothing else here knows
//! more of it. docs/connectors.md says when a guarantee holds.
use std::path::{Path, PathBuf};
use std::time::Duration;

use base::{Computer, Result, State, fail};
use jiff::Timestamp;

use crate::claude_code::ClaudeCode;
use crate::{Environment, WorkingCopy};

/// What must hold before a session starts, on every session, with no way for the model to leave it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guarantee {
    Sandbox,
    Network,
    Guards,
    Subscription,
}

impl Guarantee {
    pub const ALL: [Guarantee; 4] = [Guarantee::Sandbox, Guarantee::Network, Guarantee::Guards, Guarantee::Subscription];

    fn words(self) -> &'static str {
        match self {
            Guarantee::Sandbox => "sandbox (commands run in a sandbox that hides and write-protects the paths it is given)",
            Guarantee::Network => "network (commands reach only the listed hosts, and no tool of a session goes around the list)",
            Guarantee::Guards => "guards (pulsar's guards see each tool call before it runs, and can refuse it)",
            Guarantee::Subscription => "subscription (sessions run on the person's subscription, never on API billing)",
        }
    }
}

/// The kinds of tool calls that a guard can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Read,
    Edit,
    Write,
    Search,
    Command,
    Subagent,
    /// Every call, also of a tool that the connector does not know.
    Other,
}

/// A command that gets each tool call of these kinds on standard input, before the call. Exit code 2 refuses it. One that
/// breaks, is gone or does not end stops the call too.
#[derive(Debug, Clone)]
pub struct Guard {
    pub command: Vec<String>,
    pub kinds: Vec<Kind>,
}

/// What a session may reach. A path is absolute or starts with `~/`, and one that ends in `/` is a folder.
#[derive(Debug, Clone, Default)]
pub struct Policy {
    /// The only hosts that commands reach.
    pub domains: Vec<String>,
    pub allow_write: Vec<String>,
    pub deny_read: Vec<String>,
    /// Opened again inside `deny_read`.
    pub allow_read: Vec<String>,
    pub deny_write: Vec<String>,
    /// No tool reads or edits these, in the sandbox or not.
    pub private: Vec<String>,
    pub guards: Vec<Guard>,
    /// It has the tools that read and search files, and no other. Nothing of the person's settings counts, and it reads nothing
    /// outside its folder.
    pub reads_only: bool,
}

/// The conversation of a session, by its id: a UUID.
#[derive(Debug, Clone)]
pub enum Conversation {
    New(String),
    /// One that was cut goes on.
    Again(String),
}

pub struct Session<'a> {
    pub prompt: String,
    pub work: &'a WorkingCopy,
    pub env: Environment,
    /// The configuration folder of the coding agent, which is the account that pays.
    pub account: PathBuf,
    /// The folder of the session's own login on GitHub. The person's is never used, also when this one is empty.
    pub login: PathBuf,
    pub conversation: Conversation,
    pub name: String,
    /// "" is the coding agent's own default, here and for the effort.
    pub model: String,
    pub effort: String,
    pub policy: Policy,
    pub limit: Duration,
    /// How long one shell command may take.
    pub command_minutes: u64,
    /// Where `result.json` and `stderr.log` go: what the program said, whole. The session cannot write there.
    pub record: PathBuf,
}

/// How a session ended.
#[derive(Debug)]
pub enum End {
    /// There was no session at all.
    NotStarted {
        why: String,
        /// The usage limit of the subscription is reached: waiting helps.
        spent: Option<Spent>,
        code: Option<i32>,
    },
    /// It reached its limit of time and was stopped.
    TimedOut,
    Ended(Answer),
}

impl End {
    /// What the session cost: nothing when it did not start, and None when nobody can tell.
    pub fn cost_usd(&self) -> Option<f64> {
        match self {
            End::NotStarted { .. } => Some(0.0),
            End::Ended(answer) => answer.cost_usd,
            End::TimedOut => None,
        }
    }
}

/// The usage limit of the subscription, as the coding agent told it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spent {
    /// When it ends, when the message says so. It is data from outside: `base::limit` keeps only one that can be true.
    pub until: Option<Timestamp>,
}

#[derive(Debug)]
pub struct Answer {
    /// The last message.
    pub text: String,
    pub failed: bool,
    /// Why a session that reports no fault did not end its work.
    pub cut: Option<&'static str>,
    pub spent: Option<Spent>,
    /// The conversation, to go on with it.
    pub conversation: String,
    /// None when the coding agent does not tell it.
    pub cost_usd: Option<f64>,
    pub code: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
}

pub trait CodingAgent {
    /// As in `harness = "<id>"`.
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    /// How the person calls its account.
    fn account_word(&self) -> &'static str;
    /// The guarantees that software holds, not a text.
    fn holds(&self) -> &'static [Guarantee];
    /// Whether it tells what each session cost, in [`Answer::cost_usd`]. A `[budget]` counts by that.
    fn tells_cost(&self) -> bool;

    /// What is here of it with this account. No call that costs.
    fn state(&self, computer: &Computer, env: &Environment, account: &Path) -> State;
    /// Those to choose from, and each of `used`.
    fn models(&self, computer: &Computer, env: &Environment, account: &Path, used: &[String]) -> Vec<Model>;
    /// Lowest first.
    fn efforts(&self) -> &'static [&'static str];

    fn default_account(&self, computer: &Computer) -> PathBuf;
    /// The account that the sessions of a repository use.
    fn account(&self, computer: &Computer, repo: &str) -> Result<PathBuf>;
    fn set_account(&self, computer: &Computer, repo: &str, folder: &Path) -> Result<()>;
    /// Every account on this computer that has a login.
    fn accounts(&self, computer: &Computer) -> Vec<PathBuf>;
    /// A short name with no path in it: it leaves this computer.
    fn account_name(&self, computer: &Computer, account: &Path) -> String;
    fn logged_in(&self, account: &Path) -> bool;
    /// The files of this computer that hold its logins.
    fn login_files(&self, computer: &Computer) -> Vec<PathBuf>;
    /// Where it keeps what a session in `work` reads again, such as a long result of a tool.
    fn own_files(&self, computer: &Computer, work: &Path) -> Vec<PathBuf>;
    /// The temporary folders of all its sessions, the person's too. One need not be there yet.
    fn shared_temp(&self) -> Vec<PathBuf>;
    /// The model for the runner's own short checks.
    fn small_model(&self) -> &'static str;
    /// How the person logs in, as one step.
    fn login_step(&self, computer: &Computer, account: &Path) -> String;

    /// The patterns of a repository's files with instructions, and of its skills. A session takes nothing from the repository
    /// by itself, so its prompt names them. A pattern has one `*` at most, for a part of a name.
    fn instruction_files(&self) -> &'static [&'static str];
    fn skill_files(&self) -> &'static [&'static str];

    /// The program that a person installs.
    fn program(&self) -> &'static str;
    /// The programs that its sandbox needs, with the package of each.
    fn sandbox_tools(&self) -> &'static [(&'static str, &'static str)];
    /// Why this computer can make no sandbox, None when it can.
    fn sandbox_problem(&self, env: &Environment) -> Option<String>;
    /// The command of a person that installs it.
    fn install_command(&self) -> &'static [&'static str];
    /// The command of a person that logs in this account.
    fn login_command(&self, computer: &Computer, account: &Path) -> Vec<String>;
    /// The commands that bring pulsar's skills into it.
    fn skill_commands(&self) -> &'static [&'static [&'static str]];
    /// Run one session to its end. Only a [`Fit`] can call it.
    fn run(&self, computer: &Computer, session: &Session, checked: Checked) -> Result<End>;
}

/// The proof that a coding agent holds each guarantee. Only [`Fit::run`] makes one.
pub struct Checked(());

/// A coding agent that holds all that pulsar needs, and so one that may run.
pub struct Fit<'a>(&'a dyn CodingAgent);

impl<'a> Fit<'a> {
    /// A fault that names each guarantee that is missing. There is no weaker mode.
    pub fn of(agent: &'a dyn CodingAgent) -> Result<Fit<'a>> {
        let lacks: Vec<&str> = Guarantee::ALL.iter().filter(|one| !agent.holds().contains(one)).map(|one| one.words()).collect();
        if lacks.is_empty() {
            Ok(Fit(agent))
        } else {
            fail(format!("{} does not hold what pulsar needs: {}", agent.name(), lacks.join("; ")))
        }
    }

    /// `budget`: whether a `[budget]` holds the sessions. An agent that tells no cost would never reach it, so it starts
    /// none under one.
    pub fn within(self, budget: bool) -> Result<Fit<'a>> {
        if budget && !self.0.tells_cost() {
            let name = self.0.name();
            return fail(format!("{name} does not tell what a session costs, so the repository's `[budget]` cannot hold"));
        }
        Ok(self)
    }

    pub fn run(&self, computer: &Computer, session: &Session) -> Result<End> {
        self.0.run(computer, session, Checked(()))
    }
}

/// The coding agents that this program knows, the usual one first.
pub fn all() -> Vec<Box<dyn CodingAgent>> {
    vec![Box::new(ClaudeCode::here())]
}

/// The one with this id, and the usual one for "".
pub fn named(id: &str) -> Result<Box<dyn CodingAgent>> {
    let mut known = all();
    let names: Vec<&str> = known.iter().map(|agent| agent.id()).collect();
    match names.iter().position(|name| id.is_empty() || *name == id) {
        Some(at) => Ok(known.swap_remove(at)),
        None => fail(format!("there is no connector for the coding agent '{id}', only {}", names.join(", "))),
    }
}
