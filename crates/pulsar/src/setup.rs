//! `pulsar setup`: the plan, the person's yes, the walk through the gates, and the hook of the plugin that asks the person about the plan before it starts.
use std::cell::RefCell;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::sync::LazyLock;

use ::setup::accept::{self, Asked};
use ::setup::gates::{self, Person, Setup, State};
use ::setup::plan::{self, Number};
use ::setup::project::Project;
use ::setup::yes::{self, Question};
use base::computer::{in_session_of_an_agent, variable};
use base::ordered::{Json, Ordered};
use base::programs::{command, end_of};
use base::text::{pattern, plain_line, quoted};
use base::{Computer, Fault, Result, claude_code, fail, files, trouble};
use page::connect;
use regex::Regex;
use rustix::fs::Mode;
use rustix::process::umask;
use serde_json::{Value, json};
use session::agent;

use crate::terminal::{self, says_yes};

const OWNERS: &str = "`pulsar setup` is the owner's; an agent session does not run it";

/// Shows what a setup would change. Only the plan's own file is written, on this computer.
pub fn plan(computer: &Computer, folder: &Path, answers: Option<&Path>) -> Result<()> {
    if in_session_of_an_agent() {
        return fail(OWNERS);
    }
    let given = answers.map_or_else(|| Ok(Json::Object(Ordered::default())), read)?;
    let plan = plan::make(&Project::of(computer, folder)?, &given)?;
    computer.tell(format!("{}\n\nTo start: pulsar setup apply --plan {}", plan.text, plan.number));
    Ok(())
}

fn read(file: &Path) -> Result<Json> {
    let unread = |error: String| Fault::new(format!("{} cannot be read as JSON: {error}", file.display()));
    let text = std::fs::read_to_string(file).map_err(|error| unread(error.to_string()))?;
    serde_json::from_str(&text).map_err(|error| unread(error.to_string()))
}

enum Answer {
    /// A command that is not the start of a setup.
    Silent,
    Deny(String),
    /// The person sees the text. Their yes runs this input in place of the session's.
    Ask {
        text: String,
        input: Value,
    },
    /// The same without a question: the person started the session so.
    Allow {
        text: String,
        input: Value,
    },
}

/// Before a session's command: the start of a setup shows its plan first, and needs the person's yes. It stands apart from the
/// other hooks, because on a doubt it refuses.
pub fn consent() -> Option<Value> {
    let mut input = Vec::new();
    let read = std::io::stdin().read_to_end(&mut input);
    let (decision, reason, input) = match read.map_or_else(|error| deny(format!("the command cannot be read: {error}")), |_| judge(&input))
    {
        Answer::Silent => return None,
        Answer::Deny(why) => ("deny", why, None),
        Answer::Ask { text, input } => ("ask", text, Some(input)),
        Answer::Allow { text, input } => ("allow", text, Some(input)),
    };
    let mut answer = json!({"hookEventName": "PreToolUse", "permissionDecision": decision, "permissionDecisionReason": reason});
    if let Some(input) = input {
        answer["updatedInput"] = input;
    }
    Some(json!({ "hookSpecificOutput": answer }))
}

fn deny(why: impl AsRef<str>) -> Answer {
    Answer::Deny(format!("pulsar setup: {}", why.as_ref()))
}

fn judge(input: &[u8]) -> Answer {
    static START: LazyLock<Regex> = LazyLock::new(|| pattern(r"\bsetup\s+apply\b"));
    static ALONE: LazyLock<Regex> = LazyLock::new(|| {
        let places = [
            r#""[^"$`\\\n]*/pulsar""#,
            r#"(?:\$\{?CLAUDE_PLUGIN_ROOT\}?|"\$\{?CLAUDE_PLUGIN_ROOT\}?")/bin/pulsar"#,
            r"(?:[\w.~+/-]*/)?pulsar",
        ];
        pattern(&format!(r"^\s*(?:python3 )?(?:{}) setup apply (--plan)[ =]([0-9a-f]{{10}})\s*$", places.join("|")))
    });
    let starts = |text: &str| START.is_match(text) && text.contains("--plan");
    let event: Value = serde_json::from_slice(input).unwrap_or_default();
    let Some(command) = event["tool_input"]["command"].as_str() else {
        // Another tool has no command. One that names a setup, in a form that this hook does not know, does not pass.
        let names_one = starts(&String::from_utf8_lossy(input));
        return if names_one { deny("this call cannot be read, so the person cannot be asked about it.") } else { Answer::Silent };
    };
    if !starts(command) {
        return Answer::Silent;
    }
    if command.contains("--yes") {
        return deny("only the person's answer adds `--yes`. Leave it out.");
    }
    let alone = ALONE.captures(command).and_then(|found| Some((found.get(1)?.start(), Number::of(&found[2])?)));
    let Some((at, number)) = alone else {
        return deny(
            "write `pulsar setup apply --plan <number>` as a command of its own, with the number that `pulsar setup plan` prints, \
             and nothing beside it.",
        );
    };
    if in_session_of_an_agent() {
        return Answer::Deny(format!("{OWNERS}."));
    }
    let by_word = variable("PULSAR_HUMAN").is_some_and(|word| word == "1");
    if !by_word && ["bypassPermissions", "dontAsk"].iter().any(|mode| event["permission_mode"] == *mode) {
        return deny(format!("it needs the person's yes, and this session shows no question. The person runs in a terminal: {command}"));
    }
    let asked = Computer::here().and_then(|computer| {
        computer.keep_private();
        yes::ask(&computer, &number)
    });
    let Question { text, word } = match asked {
        Ok(Some(question)) => question,
        Ok(None) => return deny(format!("there is no plan {number}. Run `pulsar setup plan` first.")),
        Err(fault) => return deny(format!("the question cannot be shown: {fault}")),
    };
    let mut input = event["tool_input"].clone();
    input["command"] = json!(format!("{}--yes {word} {}", &command[..at], &command[at..]));
    let text = format!("{text}\n\nSay yes to start this setup.");
    if by_word { Answer::Allow { text, input } } else { Answer::Ask { text, input } }
}

/// The arguments of `pulsar setup plan`.
#[derive(clap::Args)]
pub struct Plan {
    /// A JSON file with what differs from the proposal
    #[arg(long)]
    pub answers: Option<PathBuf>,
}

/// The arguments of `pulsar setup apply`.
#[derive(clap::Args)]
pub struct Apply {
    /// The number of the plan that you saw
    #[arg(long, default_value = "")]
    plan: String,
    /// What the plugin's hook adds when the person said yes
    #[arg(long, default_value = "", hide = true)]
    yes: String,
}

/// An installer that a gate offers puts its program in `~/.local/bin`, which the PATH of the person can lack until their
/// next terminal. So the setup starts itself once more with that folder last on the PATH, where it hides no other program.
/// A program cannot change its own PATH: all that it starts and each timer that it makes need the folder too.
fn look_where_installers_put() -> Result<()> {
    let Some(folder) = std::env::home_dir().filter(|home| home.is_absolute()).map(|home| home.join(".local/bin")) else {
        return Ok(());
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    if std::env::split_paths(&path).any(|entry| entry == folder) {
        return Ok(()); // so the second start goes on
    }
    let longer = std::env::join_paths(std::env::split_paths(&path).chain([folder]))
        .map_err(|error| Fault::new(format!("`~/.local/bin` cannot stand on the PATH: {error}")))?;
    let this = std::env::current_exe().map_err(|error| Fault::new(format!("this program has no path: {error}")))?;
    let fault = std::process::Command::new(&this).args(std::env::args_os().skip(1)).env("PATH", longer).exec();
    Err(Fault::at(&this, fault))
}

/// The person at this terminal, as the gates need them.
struct AtTerminal<'a> {
    computer: &'a Computer,
    folder: &'a Path,
    /// The commands that they said no to: none of them is offered again, by no gate of this setup.
    declined: RefCell<Vec<Vec<String>>>,
}

impl Person for AtTerminal<'_> {
    fn offer(&self, why: &str, command: &[String]) -> bool {
        let Some((program, words)) = command.split_first().filter(|_| crate::at_terminal()) else { return false };
        if self.declined.borrow().iter().any(|no| no.as_slice() == command) {
            return false;
        }
        let mut why = why.chars();
        let why = why.next().map_or_else(String::new, |first| first.to_uppercase().chain(why).collect());
        self.computer.tell(format!("\n{why}:\n\n{}\n", gates::shown(command)));
        if !says_yes("Run it now?") {
            self.declined.borrow_mut().push(command.to_vec());
            return false;
        }
        // The gate is measured again, so how it ends does not matter here.
        let _ = std::process::Command::new(program).args(words).status();
        true
    }

    fn make_app(&self, repo: &str) -> Result<()> {
        // With nobody to press the buttons, the gate says that it is theirs.
        if crate::at_terminal() || terminal::browser().is_some() {
            crate::app::app(self.computer, repo, None)?;
        }
        Ok(())
    }

    fn open_page(&self, address: &str) {
        terminal::open_here(address);
    }

    fn last_question(&self) -> Option<bool> {
        // A person who has the page was asked before: the repository just goes on it.
        if !state_repo(self.computer).is_empty() || !crate::at_terminal() {
            return None;
        }
        let full = new_state_repo(self.folder)?;
        let question = format!(
            "\nThe control page shows what the agents do, and takes your answers, on your phone too.\nWhat it shows is in a \
             PRIVATE repository on GitHub, {full}. Set it up now?"
        );
        Some(says_yes(&question))
    }
}

/// The state repository of the control page of this computer, "" when it has no page.
fn state_repo(computer: &Computer) -> String {
    connect::after_connect(computer).map(|setup| setup.state_repo().to_string()).unwrap_or_default()
}

fn new_state_repo(folder: &Path) -> Option<String> {
    let me = base::github::ask(folder, "user").ok()?;
    Some(format!("{}/pulsar-state", me["login"].as_str()?))
}

fn page_on(computer: &Computer, repo: &str) -> bool {
    connect::after_connect(computer).is_ok_and(|setup| setup.shows(repo))
}

/// Put the repository on the control page, after the timers are made or the checks failed. It asks nothing: the person
/// may be gone.
fn connect_page(person: &AtTerminal, repo: &str, wants_page: bool) {
    let computer = person.computer;
    let there = Some(state_repo(computer)).filter(|full| !full.is_empty());
    let wanted = if wants_page { new_state_repo(person.folder) } else { None };
    let Some(full) = there.or(wanted).filter(|_| !page_on(computer, repo)) else { return };
    let program = computer.installed().display().to_string();
    let _ = command(&program, &["page", "--repo", repo, "--create", &full], Some(person.folder)).stdin(Stdio::null()).status();
}

/// The exit code: 0 all pass, 3 the person's turn, 1 a fault.
fn finish(computer: &Computer, states: &[(&str, State)]) -> ExitCode {
    let passed = states.iter().filter(|(_, state)| *state == State::Pass).count();
    if passed == states.len() {
        computer.tell("\nAll gates pass. The agents start at their next scheduled time.");
        return ExitCode::SUCCESS;
    }
    let yours: Vec<&str> = states.iter().filter(|(_, state)| *state == State::You).map(|(name, _)| *name).collect();
    let yours = if yours.is_empty() { String::new() } else { format!("Waiting for you: {}. ", yours.join(", ")) };
    computer.tell(format!("\n{passed} of {} gates pass. {yours}Go on with: pulsar setup apply", states.len()));
    if states.iter().any(|(_, state)| *state == State::Fail) { ExitCode::FAILURE } else { ExitCode::from(3) }
}

/// The rights that the person's shell gives a new file, taken before the program closes them for its own.
fn persons_umask() -> Mode {
    let persons = umask(Mode::from_raw_mode(0o077));
    umask(persons);
    persons
}

/// `pulsar setup status`: it looks, and changes nothing.
pub fn status(computer: &Computer, folder: &Path) -> Result<ExitCode> {
    if in_session_of_an_agent() {
        return fail(OWNERS);
    }
    let persons = persons_umask();
    computer.keep_private();
    let project = Project::of(computer, folder)?;
    if !accept::started(computer, &project.repo)? {
        return fail("no setup was started here: run `pulsar setup plan`");
    }
    let states = gates::walk(&mut Setup::new(project, persons)?, None);
    Ok(finish(computer, &states))
}

/// `pulsar setup apply`, and `pulsar setup`, where `asked` is None.
pub fn apply(computer: &Computer, folder: &Path, asked: Option<&Apply>) -> Result<ExitCode> {
    if in_session_of_an_agent() {
        return fail(OWNERS);
    }
    if crate::at_terminal() {
        look_where_installers_put()?;
    }
    let persons = persons_umask();
    computer.keep_private();
    let person = AtTerminal { computer, folder, declined: RefCell::default() };
    if asked.is_none() {
        gates::prepare(&person);
    }
    let mut project = Project::of(computer, folder)?;
    let Some(_lock) = files::lock(computer, &format!("setup-{}", project.repo), false)? else {
        return fail("another `pulsar setup` runs for this repository now");
    };
    let in_agent = variable("CLAUDECODE").is_some();
    match asked.filter(|asked| !asked.plan.is_empty()) {
        Some(asked) => {
            let Some(number) = Number::of(&asked.plan) else {
                return fail(format!("there is no plan {} here: run `pulsar setup plan`", plain_line(&asked.plan)));
            };
            accept::accept(&project, &number, |plan| says_the_person(computer, &project, &number, plan, &asked.yes))?;
        }
        None if !accept::accepted(computer, &project.repo)? => {
            if asked.is_some() || in_agent || !crate::at_terminal() {
                return fail("no plan was accepted here. Run `pulsar setup plan`: it prints the changes and the next command");
            }
            let number = plan::make(&project, &Json::Object(Ordered::default()))?.number;
            accept::accept(&project, &number, |plan| says_the_person(computer, &project, &number, plan, ""))?;
        }
        None => {}
    }
    if accept::first_commit(&project)? {
        project = Project::of(computer, folder)?;
    }
    project.refuse_what_it_cannot_hold()?;
    let repo = project.repo.clone();
    let mut setup = Setup::new(project, persons)?;
    let states = gates::walk(&mut setup, Some(&person));
    let passed = states.iter().all(|(_, state)| *state == State::Pass);
    // Passed also with no session, such as when the settings are those of an earlier proof again.
    if states.iter().any(|(name, state)| *name == "verify" && *state == State::Pass) {
        trouble::note(computer, &repo, gates::TROUBLE, "", None)?;
    }
    // Asked here when no gate had to ask: nobody was told that they can go.
    let wants_page = if passed { setup.ask_last(&person)? } else { setup.wants_page() };
    if passed || !trouble::under(computer, &repo, gates::TROUBLE).is_empty() {
        connect_page(&person, &repo, wants_page);
    }
    if passed {
        let code = finish(computer, &states);
        last_steps(computer, &repo)?;
        return Ok(code);
    }
    Ok(finish(computer, &states))
}

/// `pulsar setup remove`. The yes is the person's alone, at a terminal.
pub fn remove(computer: &Computer, name: Option<&str>, folder: &Path) -> Result<ExitCode> {
    computer.keep_private();
    let hears = |words: &str| computer.tell(words);
    let yes = || {
        if !crate::at_terminal() {
            return fail("a person must say yes to this: run the command in a terminal. Nothing changed");
        }
        Ok(terminal::ask("\nRemove it? [y/N] ").is_some_and(|said| ["y", "yes"].contains(&said.to_lowercase().as_str())))
    };
    if ::setup::remove::remove(computer, name.unwrap_or_default(), folder, &hears, &yes)? {
        return Ok(ExitCode::SUCCESS);
    }
    computer.tell("nothing changed");
    Ok(ExitCode::FAILURE)
}

/// The person's yes to a plan. In a coding agent's session it is the answer to the question that the plugin's hook shows; in
/// a terminal the program asks. A caller with neither is refused.
fn says_the_person(computer: &Computer, project: &Project, number: &Number, plan: &Asked, word: &str) -> Result<()> {
    if variable("CLAUDECODE").is_some() {
        if !word.is_empty() && yes::answered(computer, number, word, &plan.text) {
            return Ok(());
        }
        let program = computer.installed();
        let program = if program.is_file() { program } else { computer.program()? };
        return fail(format!(
            "the person was not asked about this plan as it is now, or did not say yes, so nothing changed. The plugin's hook \
             shows it when this command runs by itself. Or the person runs, in a terminal:\ncd {} && {} setup apply --plan {number}",
            quoted(&project.root().display().to_string()),
            program.display()
        ));
    }
    if !crate::at_terminal() {
        return fail("a person must say yes to this plan: run this command in a terminal");
    }
    computer.tell(format!("\n{}", plan.short));
    // They run here after the yes, so they are not behind the word `details`.
    if !plan.unaccepted.is_empty() {
        let lines: Vec<String> = plan.unaccepted.iter().map(|line| format!("  {line}")).collect();
        computer.tell(format!("\nIn the repository already, and not accepted on this computer yet:\n{}", lines.join("\n")));
    }
    let more = if plan.notes > 0 { format!("details ({} to read)", plan.notes) } else { "details".into() };
    loop {
        match terminal::ask(&format!("\nStart? [Y/n], or {more}: ")).map(|said| said.to_lowercase()).as_deref() {
            Some("details") => computer.tell(format!("\n{}", plan.text)),
            Some("" | "y" | "yes") => return Ok(()),
            _ => return fail("nothing changed"),
        }
    }
}

/// After the last gate, in a terminal: the skills, and where the first milestone is written. Neither holds the agents up.
fn last_steps(computer: &Computer, repo: &str) -> Result<()> {
    let agent = agent::named("")?;
    let commands = agent.skill_commands();
    if !commands.is_empty() && claude_code::plugin_folders(computer).is_empty() {
        let mut taken = false;
        for words in commands {
            let Some((program, words)) = words.split_first() else { continue };
            taken = end_of(command(program, words, None), None).ok;
        }
        computer.tell(if taken {
            format!("pass  {} has pulsar's skills", agent.name())
        } else {
            let all: Vec<String> = commands.iter().map(|words| words.join(" ")).collect();
            format!("note  {} did not take pulsar's skills. Run: {}", agent.name(), all.join(" && "))
        });
    }
    let first = if page_on(computer, repo) { "on the page, at Work, then New. Or" } else { "`pulsar page` sets up the page for it. Or" };
    computer.tell(format!("\nThe agents work on milestones only. Write the first one: {first} in {}: `/pulsar:milestone`", agent.name()));
    Ok(())
}
