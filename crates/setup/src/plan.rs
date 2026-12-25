//! The plan of a setup: the exact changes under a number, and what the person reads of them.
use std::fs;
use std::path::{Path, PathBuf};

use base::lines::WORK_STATES;
use base::ordered::{Json, Ordered};
use base::repository::COLLECT;
use base::team::{self, AGENTS};
use base::text::{ascii_json, line_of, mark_of, plain_line, sha256};
use base::{Computer, Fault, Result, Table, claude_code, fail, files, tables};
use github::app;
use github::milestones::BUCKET;
use serde::Serialize;
use serde_json::{Value, json};

use crate::answers::{Answers, Sources, propose};
use crate::project::{BRANCH, Project, Protection};
use crate::protection::{App, EVENT, OWNERS, needs_policy, policy};
use crate::{facts, files as own_files};

/// The program that runs, also after its file was replaced.
const MYSELF: &str = "/proc/self/exe";
const DIGITS: usize = 10;

/// The number of a plan: the first digits of the mark of all that the plan says. It is part of a path, so it is nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Number(String);

impl Number {
    pub fn of(text: &str) -> Option<Number> {
        let digit = |c: u8| matches!(c, b'0'..=b'9' | b'a'..=b'f');
        (text.len() == DIGITS && text.bytes().all(digit)).then(|| Number(text.into()))
    }

    /// A file of the plan with this number.
    pub(crate) fn file(&self, computer: &Computer, ending: &str) -> PathBuf {
        computer.state.join("setup/plans").join(format!("{self}.{ending}"))
    }
}

impl std::fmt::Display for Number {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(&self.0)
    }
}

/// A plan as it was just made. A yes is for these values, so nothing reads them back from its file, which others can write.
pub struct Plan {
    pub number: Number,
    /// All that the setup changes, as the person reads it.
    pub text: String,
    /// What the yes is for, in a few lines.
    pub(crate) short: String,
    /// How many things the plan asks the person to read.
    pub(crate) notes: usize,
    pub(crate) answers: Answers,
    /// Branch to the mark of its protection after the setup.
    pub(crate) protect: Ordered<String>,
    pub(crate) events: bool,
}

/// The file of a plan. Python reads it too.
#[derive(Serialize)]
struct Kept<'a> {
    given: &'a Json,
    answers: &'a Answers,
    text: &'a str,
    short: String,
    unaccepted: &'a [String],
    notes: usize,
    events: bool,
    protect: Ordered<String>,
}

/// Checks the answers and writes the plan. Nothing else changes, here or on GitHub.
pub fn make(project: &Project, given: &Json) -> Result<Plan> {
    let about = project.ask("").map_err(|fault| {
        let fault = fault.to_string();
        let first = fault.lines().next().unwrap_or("");
        Fault::new(format!("GitHub cannot be read: {}. Run `gh auth login`", line_of(first, 300)))
    })?;
    if about["default_branch"].as_str().unwrap_or("").is_empty() {
        return fail("GitHub gives no default branch for this repository");
    }
    project.refuse_other_version()?;
    let proposal = propose(project, &about)?;
    let answers = proposal.answers.with(given, project)?;
    let mut sources = proposal.sources;
    sources.retain(|part, _| given.get(part).is_none());
    let protect = project.protections(App::Planned, answers.second_person)?;
    let events = answers.review.scope == "agents" && needs_policy(&about, |path| project.ask(path))?;
    let program = fs::read(MYSELF).map_err(|error| Fault::at(Path::new(MYSELF), error))?;
    let environment = project.environment()?;
    let mut draft = Draft {
        project,
        no_checks: proposal.no_checks && sources.contains_key("checks"),
        answers: &answers,
        sources,
        protect,
        events,
        issues: about["open_issues_count"].as_u64().unwrap_or(0),
        boxed: environment.get("setup_sandbox") != Some(&Value::Bool(false)),
        environment,
        program: sha256(&program),
        notes: Vec::new(),
    };
    draft.notes = draft.notes_to_read()?;
    let number = draft.number();
    let text = draft.text(&number)?;
    let marks = draft.protect.iter().flatten().map(|one| (one.branch.clone(), mark_of(&one.then))).collect();
    let (short, notes, protect) = (draft.short(), draft.notes.len(), Ordered(marks));
    let kept = Kept {
        given,
        answers: &answers,
        text: &text,
        short: short.clone(),
        unaccepted: project.unaccepted(),
        notes,
        events,
        protect: protect.clone(),
    };
    let kept = serde_json::to_string_pretty(&kept).expect("a plan is JSON");
    files::write_whole(&number.file(project.computer, "json"), &kept)?;
    Ok(Plan { number, text, short, notes, answers, protect, events })
}

/// All that a plan is made of.
struct Draft<'a> {
    project: &'a Project<'a>,
    answers: &'a Answers,
    sources: Sources,
    /// No check was found, and the person named none.
    no_checks: bool,
    /// None when GitHub protects no branch here.
    protect: Option<Vec<Protection>>,
    /// Whether GitHub needs a policy to start the owner's workflow.
    events: bool,
    issues: u64,
    /// Whether the setup command runs in its sandbox. No answer switches that off, only the repository's own settings.
    boxed: bool,
    environment: Table,
    program: String,
    notes: Vec<String>,
}

/// The texts of a list, or a word for an empty one.
fn listed(all: &[String], none: &str) -> String {
    if all.is_empty() { none.into() } else { all.join(", ") }
}

fn after_comma(all: &[String]) -> String {
    all.iter().map(|one| format!(", {one}")).collect()
}

impl Draft<'_> {
    /// A yes is for exactly this program and exactly these settings, so both are part of the number.
    fn number(&self) -> Number {
        let then: Vec<_> = self.protect.iter().flatten().map(|one| (&one.branch, &one.then)).collect();
        let version = env!("CARGO_PKG_VERSION");
        let mut all =
            vec![json!(version), json!(self.program), json!(self.project.url), json!(self.answers), json!(self.project.settings())];
        all.extend([json!(then), json!(self.labels())]);
        all.extend(self.events.then(policy));
        Number(mark_of(&all)[..DIGITS].into())
    }

    fn labels(&self) -> Vec<&'static str> {
        let states: &[&str] = if self.project.has_azimuth() { &[] } else { &WORK_STATES };
        std::iter::once("ci").chain(states.iter().copied()).collect()
    }

    fn installed(&self) -> bool {
        self.project.installed().is_some()
    }

    /// How many constellations start by themselves.
    fn timers(&self) -> usize {
        self.answers.schedules.0.iter().filter(|(_, time)| !time.is_empty()).count()
    }

    /// What the person should read before the yes.
    fn notes_to_read(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        if self.no_checks {
            out.push(
                "No test command was found: the agents check only spaces at the end of a line until you name one in `[checks]`.".into(),
            );
        }
        if self.issues > 0 {
            out.push(format!(
                "Open issues and pull requests: {}. The planner puts your issues with no milestone in {BUCKET}. \
                 It closes an issue that the code has overtaken, with its evidence.",
                self.issues
            ));
        }
        let hidden = facts::hidden_tools(self.project.computer, &self.answers.checks, &self.answers.sandbox.deny_read);
        if !hidden.is_empty() {
            out.push(format!("The sandbox hides {}: the setup will tell you what to run.", hidden.join(", ")));
        }
        if self.installed() && self.project.has_older_files()? {
            out.push(
                "The repository still has agents or a guard of an older pulsar. They are not used here. \
                 `pulsar setup clean` opens a pull request that takes them out."
                    .into(),
            );
        }
        Ok(out)
    }

    fn persons_part(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if !app::is_here(self.project.computer, &self.project.repo) {
            out.push("press \"Create\" and \"Install\" on GitHub, for the agents' app");
        }
        if !self.installed() {
            out.push("merge the pull request");
        }
        if out.is_empty() { vec!["nothing"] } else { out }
    }

    /// What the yes is for, in a few lines. A terminal shows them first, and the plan itself on demand.
    fn short(&self) -> String {
        let (answers, branch, issues) = (self.answers, &self.project.default, self.issues);
        let commands: Vec<&str> = answers.checks.0.iter().map(|(_, command)| command.as_str()).collect();
        let checks = if commands.is_empty() { "azimuth's checks".into() } else { commands.join(", ") };
        let (setup, sandbox) = (&answers.environment.setup, &answers.sandbox);
        let mut out = vec![
            format!(
                "Pulsar for {}/{}: agents work here on a timer, and you merge what they make.\n",
                self.project.owner, self.project.name
            ),
            format!("- Checks that must pass: {}", line_of(&checks, 80)),
        ];
        if !setup.is_empty() {
            let place = if self.boxed { "" } else { " outside any sandbox" };
            out.push(format!("- Before each session, this runs{place}: {}", line_of(setup, 160)));
        }
        let (reads, writes) = (listed(&sandbox.allow_read, "nothing"), listed(&sandbox.allow_write, "nothing"));
        out.push(format!("- The sandbox opens to read: {}. To write: {}", line_of(&reads, 160), line_of(&writes, 120)));
        if !self.project.unaccepted().is_empty() {
            out.push(
                "- READ FIRST: the repository holds settings that this computer did not accept yet, and they decide what runs here. \
                 They stand below, and in `details`"
                    .into(),
            );
        }
        let (starts, agent) = (self.timers(), claude_code::NAME);
        out.push(format!("- This computer: the runner and {starts} timers. They run while you are logged out, on your {agent} plan"));
        out.push(if self.installed() {
            "- GitHub: what is missing of the labels, the agents' branch and the protection".into()
        } else {
            let first = if self.project.is_empty() { format!(", a first commit on `{branch}`") } else { String::new() };
            format!("- GitHub: labels, the branch `{BRANCH}`{first} and a pull request")
        });
        out.push(if self.protect.is_some() {
            let other = if answers.second_person { ", which another person approves" } else { "" };
            format!("- After your merge: you change `{branch}` only through pull requests{other}")
        } else {
            format!("- After your merge: pulsar holds `{branch}`. GitHub protects no branch of a private repository on a free plan")
        });
        out.push(format!("- You: {}", self.persons_part().join(", then ")));
        if issues > 0 {
            out.push(format!(
                "- Your open issues, {issues} with the pull requests: the planner sorts them, and closes what the code has overtaken"
            ));
        }
        out.join("\n")
    }

    fn text(&self, number: &Number) -> Result<String> {
        let project = self.project;
        let mut out = vec![
            format!("Pulsar setup for {}/{}, plan {number}\n", project.owner, project.name),
            "Scheduled agents will work on this repository. Their work waits on `agents/pulsar/main` until you take it.\n".into(),
        ];
        self.agents_get(&mut out)?;
        self.on_this_computer(&mut out);
        self.in_the_repository(&mut out);
        self.on_github(&mut out);
        if !self.notes.is_empty() {
            out.push("\nRead this".into());
            out.extend(self.notes.iter().map(|note| format!("- {note}")));
        }
        out.push("\nYour part after the yes".into());
        out.extend(self.persons_part().iter().map(|part| format!("- {part}")));
        if !self.installed() {
            out.push("The setup waits for your merge and goes on by itself".into());
        }
        // The repository chose some of these words, and a terminal obeys signs that a person does not see.
        Ok(out.join("\n").split('\n').map(plain_line).collect::<Vec<_>>().join("\n"))
    }

    fn source(&self, part: &str) -> String {
        self.sources.get(part).map(|from| format!("   (from: {})", line_of(from, 160))).unwrap_or_default()
    }

    fn agents_get(&self, out: &mut Vec<String>) -> Result<()> {
        let (project, answers) = (self.project, self.answers);
        out.push("What the agents get".into());
        let from = self.source("checks");
        if answers.checks.0.is_empty() {
            out.push(format!("- check checks: azimuth's{from}"));
        }
        out.extend(answers.checks.0.iter().map(|(name, command)| format!("- check {name}: {command}{from}")));
        let setup = &answers.environment.setup;
        out.push(format!("- setup of a fresh copy: {}{}", if setup.is_empty() { "none" } else { setup }, self.source("environment")));
        if !setup.is_empty() && !self.boxed {
            out.push("    It runs before each session, outside any sandbox and with your logins (`setup_sandbox = false`)".into());
        } else if !setup.is_empty() {
            out.push("    It runs before each session, in a sandbox of its own: it writes in the copy, and sees no login".into());
            for (key, does) in [("setup_reads", "reads"), ("setup_writes", "writes in")] {
                let all = self.environment.get(key).and_then(Value::as_array).into_iter().flatten();
                let opened: Vec<&str> = all.filter_map(Value::as_str).filter(|path| !path.is_empty()).collect();
                if !opened.is_empty() {
                    out.push(format!("    It also {does}: {}", opened.join(", ")));
                }
            }
        }
        let sandbox = &answers.sandbox;
        out.push(format!("- network: only {}", sandbox.allowed_domains.join(", ")));
        let hidden = listed(&sandbox.deny_read, "only your logins and keys");
        out.push(format!("- hidden files: {hidden}; open to read: {}", listed(&sandbox.allow_read, "nothing")));
        out.push(format!("- writes outside their copy: {}", listed(&sandbox.allow_write, "none")));
        out.push(format!("- files only you change: pulsar's own{}", after_comma(&answers.protect.paths)));
        out.push(format!("- people they listen to: you{}", after_comma(&answers.trust.people)));
        if !answers.trust.control.is_empty() {
            out.push(format!("- people who start and set them from the page: you{}", after_comma(&answers.trust.control)));
        }
        if !project.unaccepted().is_empty() {
            out.push(
                "\nThis is in the repository already, and this computer did not accept it yet. It decides what runs here. Your yes accepts it:"
                    .into(),
            );
            out.extend(project.unaccepted().iter().map(|line| format!("    {line}")));
            out.push(String::new());
        }
        let can = |text: &str| team::parse_agent(text).0.remove("can").unwrap_or_else(|| "code".into());
        let agents = team::files_of(project.computer, &project.repo, AGENTS)?;
        let roles: Vec<String> = agents.iter().map(|(name, source)| plain_line(&format!("{name} {}", can(&source.text)))).collect();
        out.push(format!("- your agents, and what each may do: {}", roles.join(", ")));
        let review = if answers.review.scope == "agents" {
            "no review; a small workflow passes them"
        } else {
            "the reviewer decides them too; a pause stops them"
        };
        out.push(format!("- your own pull requests: {review}"));
        let (by_hand, timed): (Vec<_>, Vec<_>) = answers.schedules.0.iter().partition(|(_, time)| time.is_empty());
        let starts: Vec<String> = timed.iter().map(|(name, time)| format!("{name} {time}")).collect();
        out.push(format!("- starts, {}: {}", answers.timezone, if starts.is_empty() { "none".into() } else { starts.join("; ") }));
        let by_hand: Vec<String> = by_hand.iter().map(|(name, _)| name.clone()).collect();
        out.push(format!("- by hand only: {}", listed(&by_hand, "none")));
        out.push(format!("- {}: {}{}", claude_code::ACCOUNT_WORD, answers.account, self.source("account")));
        out.push("- GitHub identity: their own GitHub App".into());
        Ok(())
    }

    fn on_this_computer(&self, out: &mut Vec<String>) {
        let (computer, agent, timers) = (self.project.computer, claude_code::NAME, self.timers());
        out.push("\nOn this computer".into());
        let (version, place) = (env!("CARGO_PKG_VERSION"), computer.installed());
        out.push(format!("- install the runner {version} in {}. The SHA-256 of its files: {}", place.display(), self.program));
        out.push(format!("- run the checks once in the sandbox, on your {agent} plan; then make {timers} timers"));
        out.push("- let the timers run while you are logged out (linger)".into());
        if claude_code::plugin_folders(computer).is_empty() {
            out.push(format!("- add pulsar's skills to {agent}"));
        }
    }

    fn in_the_repository(&self, out: &mut Vec<String>) {
        if self.installed() {
            out.push("\nNothing changes in the repository: it has pulsar already".into());
            return;
        }
        out.push(format!("\nIn the repository, on the new branch `{BRANCH}`"));
        out.push(format!("- add {}", own_files::own().collect::<Vec<_>>().join(", ")));
        out.push("- add a section to CLAUDE.md; everything else in it stays".into());
    }

    fn on_github(&self, out: &mut Vec<String>) {
        let branch = &self.project.default;
        out.push("\nOn GitHub".into());
        if self.project.is_empty() {
            out.push(format!("- push: the first commit of `{branch}`, with no file in it"));
        }
        out.push(format!("- labels: create the labels {}, and the milestone {BUCKET}", self.labels().join(", ")));
        if self.installed() {
            out.push(format!("- push: make the branch `{COLLECT}` when it is missing"));
        } else {
            out.push(format!("- push: push `{BRANCH}`, and after your merge make the branch `{COLLECT}`"));
            out.push(format!("- pr: open a pull request from `{BRANCH}` into `{branch}`"));
        }
        match &self.protect {
            None => out.push(format!(
                "- protect: nothing. GitHub protects no branch of a private repository on a free plan, so pulsar holds the lock:\n    \
                 the agents' login reads code and writes none, and the runner checks each push and merge.\n    \
                 Only you merge into `{branch}`. Nothing on GitHub stops a mistake of your own there"
            )),
            Some(all) => {
                out.push(format!(
                    "- protect: set branch protection, after your merge. You then change `{branch}` only through pull requests, \
                     administrators too"
                ));
                if self.answers.second_person {
                    out.push(format!(
                        "    More than one person can push here, so another person approves each pull request into `{branch}`,\n    \
                         and a new commit takes the approval back. Who pushed the last commit cannot approve it. \
                         `\"second_person\": false` in the answers leaves this out"
                    ));
                }
                for Protection { branch, now, then } in all {
                    let now = if now.is_empty() { "no protection".into() } else { ascii_json(now) };
                    out.push(format!("    now  {branch}: {now}"));
                    out.push(format!("    then {branch}: {}", ascii_json(then)));
                }
            }
        }
        if self.events {
            out.push(format!(
                "- policy: let GitHub start {OWNERS} on `{EVENT}`. GitHub blocks that event in a public repository,\n    \
                 and without it your own pull requests cannot merge. The workflow runs no code of a pull request"
            ));
        }
    }
}

/// The text of a plan that this computer keeps, None without such a plan.
pub(crate) fn text_of(computer: &Computer, number: &Number) -> Result<Option<String>> {
    let kept = files::object(&number.file(computer, "json"))?;
    Ok(kept.map(|kept| tables::text(&kept, "text").to_string()).filter(|text| !text.is_empty()))
}
