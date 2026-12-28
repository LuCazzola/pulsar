//! The commands with which a session and a person read and write GitHub.
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use base::computer::PersonsUmask;
use base::computer::variable;
use base::repository::Clone;
use base::{Computer, Fault, Result, consent, fail, files, programs, routines};
use clap::{ArgAction, ArgGroup, ArgMatches, Args, FromArgMatches, Subcommand, ValueEnum};
use desk::desk::handover::{Handover, hand_over};
use desk::{Hands, Project};
use github::api::Api;
use github::app::{App, Role};
use github::ask::{Draft, Kind};
use github::asking;
use github::board;
use github::branches;
use github::checks;
use github::labels::Labels;
use github::loops;
use github::milestones::{Due, Milestone};
use github::notebook::{self, Page};
use github::records::Record;
use github::struggles::Here;
use github::way::Ask;
use github::{Gh, Policy, Session, ask, milestones, pushing, reading, reply, reviews, unblock};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::json;

#[derive(Subcommand)]
pub enum Supervise {
    /// The overview of the repository
    Look,
    /// Return when something is new, or the time is over
    Wait,
    /// Advise the person on the open question of a task
    Advise {
        number: u64,
        /// The sum of the question, as `look` shows it
        #[arg(long)]
        sum: String,
        /// What you found, what you would choose, and what you do not know
        #[arg(long)]
        text: String,
    },
    /// Reply to a message that the person wrote to you
    Reply {
        id: u64,
        #[arg(long)]
        text: String,
    },
    /// File the cause of a trouble that repeats, as a task of a goal
    File {
        /// The number of an open goal
        #[arg(long, value_name = "number")]
        goal: u64,
        #[arg(long)]
        title: String,
        /// What you saw, and what would end it
        #[arg(long)]
        text: String,
        /// One line that names the cause
        #[arg(long)]
        cause: String,
    },
    /// Keep a text for the next session of the supervisor
    Note {
        #[arg(long)]
        text: String,
    },
    /// Send a team to one task or goal: a squad, or agents by name
    Send {
        #[arg(required_unless_present = "goal", conflicts_with = "goal")]
        task: Option<u64>,
        /// In place of a task: a goal, by the number of its milestone
        #[arg(long, value_name = "NUMBER")]
        goal: Option<u64>,
        #[arg(long, default_value = "", conflicts_with = "team", required_unless_present = "team")]
        squad: String,
        /// In place of a squad: agents of this repository
        #[arg(long, value_name = "AGENTS", value_delimiter = ',', allow_hyphen_values = true)]
        team: Vec<String>,
        /// Why, on one line
        #[arg(long)]
        why: String,
        /// What is done at the end, on one line
        #[arg(long)]
        done: String,
        #[arg(long)]
        hours: u32,
    },
    /// End a team that you sent, at its next safe point
    CallBack { id: u64 },
    /// Start a squad again whose reason to stop is gone
    Start { squad: String },
    /// Tell a squad one thing about a task
    Instruct {
        squad: String,
        task: u64,
        /// `first`, `leave` or `look`
        #[arg(long)]
        kind: String,
        /// Why, on one line
        #[arg(long)]
        why: String,
        /// One line of 500 signs at most
        text: String,
    },
    /// Make one task wait for another
    Order {
        task: u64,
        /// The task that goes first
        first: u64,
        /// Why, on one line
        #[arg(long)]
        why: String,
    },
    /// Tell the person, once for each time
    Report {
        #[arg(long)]
        decided: String,
        #[arg(long)]
        waiting: String,
        /// What went wrong
        #[arg(long)]
        wrong: String,
    },
}

/// Between two asks of a wait, in seconds: news is heard within 2 minutes, also when the answer of GitHub is slow.
const WAIT_EVERY: u64 = 60;

fn wait_every(given: Option<&str>) -> std::time::Duration {
    std::time::Duration::from_secs(given.and_then(|text| text.trim().parse().ok()).unwrap_or(WAIT_EVERY))
}

/// Ask the runner for this act. A wait asks again and again, so that the model has no turn while nothing is new.
fn supervise(computer: &Computer, act: Supervise) -> Result<()> {
    let session = Session::needed("supervise")?;
    let (what, given) = match act {
        Supervise::Look => ("look", json!({})),
        Supervise::Advise { number, sum, text } => ("advise", json!({"number": number, "sum": sum, "text": text})),
        Supervise::Reply { id, text } => ("reply", json!({"id": id, "text": text})),
        Supervise::File { goal, title, text, cause } => ("file", json!({"goal": goal, "title": title, "text": text, "cause": cause})),
        Supervise::Note { text } => ("note", json!({"text": text})),
        Supervise::Send { task, goal, squad, team, why, done, hours } => {
            let (task, goal) = (task.unwrap_or(0), goal.unwrap_or(0));
            ("send", json!({"task": task, "goal": goal, "squad": squad, "agents": team, "why": why, "done": done, "hours": hours}))
        }
        Supervise::CallBack { id } => ("call-back", json!({"id": id})),
        Supervise::Start { squad } => ("start", json!({"squad": squad})),
        Supervise::Instruct { squad, task, kind, why, text } => {
            ("instruct", json!({"squad": squad, "task": task, "kind": kind, "text": text, "why": why}))
        }
        Supervise::Order { task, first, why } => ("order", json!({"task": task, "first": first, "why": why})),
        Supervise::Report { decided, waiting, wrong } => ("report", json!({"decided": decided, "waiting": waiting, "wrong": wrong})),
        Supervise::Wait => {
            let every = wait_every(variable("PULSAR_LOOK").as_deref());
            loop {
                let news = session.ask("wait", json!({}))?;
                if !news.is_empty() {
                    computer.tell(news);
                    return Ok(());
                }
                std::thread::sleep(every);
            }
        }
    };
    computer.tell(session.ask(what, given)?);
    Ok(())
}

#[derive(Subcommand)]
pub enum Command {
    /// The acts of a supervisor (for a supervisor session)
    Supervise {
        #[command(subcommand)]
        act: Supervise,
    },
    /// An issue or pull request, with the text of trusted people only
    Issue { number: u64 },
    /// The open issues that trusted people opened
    Issues {
        /// Of this milestone only
        #[arg(long, value_name = "number")]
        milestone: Option<u64>,
        /// The closed ones
        #[arg(long)]
        closed: bool,
    },
    /// The open pull requests, and whose each one is
    Pulls,
    /// This repository at a look: goals, who works on what, what waits, and which open changes touch the same files
    Board {
        /// As typed data
        #[arg(long)]
        json: bool,
    },
    /// The runs of the CI, and what failed in one
    Runs {
        #[arg(long, default_value = "")]
        branch: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// The end of the log of each job that failed in this run (for an agent session)
        #[arg(long, value_name = "ID")]
        log: Option<u64>,
        /// Each line of the log of that run that holds these words, also when it passed
        #[arg(long, value_name = "WORDS", requires = "log", allow_hyphen_values = true)]
        find: Option<String>,
    },
    /// Post a session's comment on an issue or pull request
    Record {
        number: u64,
        #[arg(long, default_value = "")]
        done: String,
        #[arg(long, default_value = "")]
        left: String,
        #[arg(long, default_value = "")]
        blocked_by: String,
        /// Findings or another longer text, put first
        #[arg(long, value_name = "FILE")]
        text: Option<PathBuf>,
    },
    /// Put each blocked issue whose blockers are closed back into the queue
    Unblock,
    /// Ask a person one short question on an issue (for an agent session)
    Ask {
        number: u64,
        /// One question of 20 words at most
        #[arg(long, value_name = "QUESTION", required_unless_present = "one_more_round")]
        text: Option<String>,
        /// Ask for one more review round on this task. Pulsar writes the whole question from GitHub's facts
        #[arg(long, conflicts_with_all = ["text", "context", "best", "yes_no", "choice"])]
        one_more_round: bool,
        #[command(flatten)]
        answers: Answers,
        /// The answer you recommend, counted from 1 (for --yes-no: 1 is yes)
        #[arg(long, value_name = "N")]
        best: Option<usize>,
        /// 40 to 120 words: what you try to do, what you found or tried, what happens until the answer; - reads stdin
        #[arg(long, value_name = "FILE")]
        context: Option<PathBuf>,
    },
    /// Reply to a question that a person asked on the control page (for an agent session)
    Reply {
        /// The issue or the pull request with the question
        number: u64,
        /// One paragraph of 60 words at most
        #[arg(long)]
        text: String,
    },
    /// Write a milestone from a file: `# title`, `Short:`, `Plain:`, `Due: YYYY-MM-DD`, the description
    Milestone {
        #[command(subcommand)]
        action: MilestoneAction,
    },
    /// Write an entry in the notebook of an open question: the plan of an experiment, a try, or the answer (for a research session)
    #[command(group = ArgGroup::new("page").required(true).args(["plan", "tried", "answer"]))]
    Notebook {
        number: u64,
        /// An experiment, before its numbers are known. Headings: Question, Known, Experiment, Compared with, Yes when, No when
        #[arg(long, value_name = "FILE")]
        plan: Option<PathBuf>,
        /// What you did, the numbers, the commit, and what it means
        #[arg(long = "try", value_name = "FILE")]
        tried: Option<PathBuf>,
        /// With --text: closes the question
        #[arg(long, requires = "text")]
        answer: Option<Answer>,
        /// This try did not work
        #[arg(long, requires = "tried", conflicts_with = "worked")]
        failed: bool,
        /// This try did what the plan wants
        #[arg(long, requires = "tried")]
        worked: bool,
        #[arg(long, value_name = "FILE")]
        text: Option<PathBuf>,
    },
    /// Measure the number of a loop, and keep the change that makes it better (for a research session)
    #[command(group = ArgGroup::new("step").required(true).args(["start", "tried", "judge"]))]
    Loop {
        number: u64,
        /// Measure the number before any change
        #[arg(long)]
        start: bool,
        /// Measure the change that the files hold now, and keep it or take it back
        #[arg(long = "try", value_name = "WHAT CHANGED")]
        tried: Option<String>,
        /// After the job of a run ended: keep the try, take it back, or start its repeat
        #[arg(long)]
        judge: bool,
    },
    /// Write what speaks against a result, once for each question (for a challenge session)
    Challenge {
        number: u64,
        /// Each point with a number or a run
        #[arg(long, value_name = "FILE")]
        text: PathBuf,
    },
    /// Put a branch of this session on GitHub: the runner checks it and pushes it (for an agent session)
    Push {
        /// The one that is checked out, when left out
        branch: Option<String>,
        /// After a rebase of your own branch
        #[arg(long)]
        force: bool,
        /// Check everything, change nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Open the pull request of a pushed branch into the target branch, or give an open one a new text (for an agent session)
    Pull {
        /// The one that is checked out, when left out
        branch: Option<String>,
        #[arg(long)]
        title: String,
        /// Its text
        #[arg(long, value_name = "FILE")]
        body: PathBuf,
    },
    /// Decide a pull request: the comment, the status, and the merge or the way back (for a review session)
    #[command(group = ArgGroup::new("decision").required(true).args(["approve", "send_back"]))]
    Verdict {
        number: u64,
        #[arg(long)]
        approve: bool,
        #[arg(long)]
        send_back: bool,
        /// Why a send-back is no review round, `conflict` or `ci`: only when nothing else must change
        #[arg(long, value_name = "WORD", conflicts_with = "approve")]
        reason: Option<String>,
        /// What you checked, or the numbered list of what must change
        #[arg(long, value_name = "FILE")]
        text: PathBuf,
        /// The commit you read, when it is not the one checked out here
        #[arg(long, value_name = "SHA", default_value = "")]
        commit: String,
    },
    /// Merge a pull request that has the reviewer's approval (for a review session)
    Merge { number: u64 },
    /// Delete a work branch that is yours, finished or empty (for an agent session)
    Drop { branch: String },
    /// Give a stuck task to another squad, with its branch, its pull request and its review rounds (for you)
    Handover {
        task: u64,
        /// The squad whose builder goes on with it
        #[arg(long, value_name = "SQUAD")]
        to: String,
        /// Why, for the comment on the task
        #[arg(long, default_value = "you handed it over")]
        why: String,
    },
    /// The pull requests that only you or the reviewer can move
    Waiting {
        #[arg(default_value = "")]
        repo: String,
    },
    /// Approve a pull request yourself, as its owner
    Approve {
        #[arg(value_name = "PR")]
        number: u64,
        /// The commit that you read: another one is not approved
        commit: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum MilestoneAction {
    /// A new one
    Create {
        file: PathBuf,
        /// Only say what is missing
        #[arg(long)]
        check: bool,
    },
    /// The branch of a goal, where it goes next, and when you are asked. What you leave out stays
    Way {
        number: u64,
        /// `agents/pulsar/<name>`, or `usual`
        #[arg(long)]
        branch: Option<String>,
        /// `agents/pulsar/<name>`, or `usual`
        #[arg(long)]
        next: Option<String>,
        #[arg(long, value_parser = ["each change", "goal done", "never"])]
        ask: Option<String>,
    },
    /// Another text for one that is there
    Edit {
        number: u64,
        file: PathBuf,
        /// Only say what is missing
        #[arg(long)]
        check: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Answer {
    Yes,
    No,
    Unknown,
}

/// `--yes-no "<effect>" "<effect>"`, or `--choice "<option>" "<effect>"` for each option. Clap's own derive puts the texts of
/// all `--choice` in one list, and then nobody knows which effect is missing.
pub struct Answers {
    kind: Kind,
    options: Vec<(String, Vec<String>)>,
}

impl Args for Answers {
    fn augment_args(command: clap::Command) -> clap::Command {
        let yes_no = clap::Arg::new("yes_no").long("yes-no").value_name("EFFECT").num_args(0..).conflicts_with("choice");
        let choice = clap::Arg::new("choice").long("choice").value_names(["OPTION", "EFFECT"]).num_args(1..).action(ArgAction::Append);
        command
            .arg(yes_no.help("What follows from a yes, and what follows from a no"))
            .arg(choice.help("An option and what follows from it; 2 to 4 of them"))
    }

    fn augment_args_for_update(command: clap::Command) -> clap::Command {
        Answers::augment_args(command)
    }
}

impl FromArgMatches for Answers {
    fn from_arg_matches(found: &ArgMatches) -> Result<Answers, clap::Error> {
        let texts = |name: &str| -> Option<Vec<Vec<String>>> {
            Some(found.get_occurrences::<String>(name)?.map(|one| one.cloned().collect()).collect())
        };
        if let Some(effects) = texts("yes_no").map(|all| all.concat()) {
            // Whatever is too much belongs to No, whose check names it.
            let (yes, no) = effects.split_at(effects.len().min(1));
            return Ok(Answers { kind: Kind::YesNo, options: vec![("Yes".into(), yes.into()), ("No".into(), no.into())] });
        }
        let Some(choices) = texts("choice") else { return Ok(Answers { kind: Kind::Text, options: Vec::new() }) };
        let option = |mut texts: Vec<String>| (texts.remove(0), texts); // `num_args` lets none be empty
        Ok(Answers { kind: Kind::Choice, options: choices.into_iter().map(option).collect() })
    }

    fn update_from_arg_matches(&mut self, found: &ArgMatches) -> Result<(), clap::Error> {
        *self = Answers::from_arg_matches(found)?;
        Ok(())
    }
}

fn text_of(file: &Path) -> Result<String> {
    files::text(file)?.ok_or_else(|| Fault::at(file, "is not there"))
}

/// Who is trusted is read from pulsar's clone, else from the checkout. git notes the default branch in a checkout that has
/// none noted, and that file is the person's: it gets the rights that their shell gives.
fn note_default_branch(computer: &Computer, checkout: &Path) -> Result<()> {
    let Some(url) = routines::address_in(checkout) else { return Ok(()) };
    let clone = computer.state.join("repos").join(routines::short_name(computer, &url)?).join("base");
    if clone.is_dir() || programs::git(checkout, &["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"]).ok {
        return Ok(());
    }
    let note = || programs::git_far(checkout, &["remote", "set-head", "origin", "--auto"], programs::ASK);
    programs::must(PersonsUmask::of_this_start().lend(note), "git remote set-head origin --auto").map(drop)
}

/// Do the command. A session whose model reads the output then hears what the person told its squad since. No program reads
/// what these commands say, and a loop pushes by another way, so no text is lost in one.
pub fn run(computer: &Computer, command: Command) -> Result<()> {
    let read_by_the_model = matches!(
        command,
        Command::Issue { .. }
            | Command::Issues { .. }
            | Command::Push { .. }
            | Command::Pull { .. }
            | Command::Record { .. }
            | Command::Ask { .. }
            | Command::Reply { .. }
    );
    done(computer, command)?;
    if read_by_the_model
        && let Some(session) = Session::here()?
        && asking::is_served(&session.work().join(".."))
        // A runner that does not answer this costs the command nothing: its own work is done.
        && let Ok(told) = session.ask("heard", json!({}))
        && !told.is_empty()
    {
        // The runner notes it as heard, so it takes the error output: a `| head` or a `>` of the command does not cut it.
        let _ = writeln!(std::io::stderr(), "{told}");
    }
    Ok(())
}

fn done(computer: &Computer, command: Command) -> Result<()> {
    let here = Path::new(".");
    let gh = Gh::at(here);
    let after = |what: String| move |fault: Fault| fault.after(what);
    // Without GitHub's word on who is trusted, nothing is shown and nothing is done.
    let policy = |session: Option<&Session>| {
        if session.is_none() {
            note_default_branch(computer, here)?;
        }
        Policy::here(computer, &gh, session)
    };
    match command {
        Command::Supervise { act } => supervise(computer, act)?,
        Command::Issue { number } => {
            let shown = policy(Session::here()?.as_ref()).and_then(|policy| reading::issue(&gh, &policy, number));
            computer.tell(shown.map_err(after(format!("could not read #{number} and its authors, so nothing of it is shown")))?);
        }
        Command::Issues { milestone, closed } => {
            let session = Session::here()?;
            let lines = policy(session.as_ref()).and_then(|policy| reading::issues(&gh, &policy, session.as_ref(), milestone, closed));
            let mut lines = lines.map_err(after("could not read the issues and their authors".into()))?;
            // One milestone, or what is closed, is a question about the past or one goal: no order of work.
            if let Some(session) = session.as_ref().filter(|_| milestone.is_none() && !closed) {
                lines = milestones::preferred_first(lines, &session.first_milestones()?);
            }
            tell_all(computer, &lines);
        }
        Command::Pulls => {
            let session = Session::here()?;
            let lines = policy(session.as_ref()).and_then(|policy| reading::pulls(&gh, &policy, session.as_ref()));
            tell_all(computer, &lines.map_err(after("could not read the pull requests and their authors".into()))?);
        }
        Command::Board { json } => {
            let session = Session::here()?;
            if let Some(session) = &session {
                planner_only(session)?;
            }
            let repo = if session.is_none() { Some(routines::named_or_here(computer, "")?) } else { None };
            let board = board_of(computer, here, repo.as_deref(), session.as_ref())?;
            if json {
                let text = serde_json::to_string_pretty(&board).map_err(|error| Fault::new(format!("the board: {error}")))?;
                computer.tell(text);
            } else {
                tell_all(computer, &board.lines());
            }
        }
        Command::Runs { log: Some(run), find, .. } => computer.tell(reading::log(&Session::needed("runs --log")?, run, find.as_deref())?),
        Command::Runs { branch, limit, log: None, .. } => {
            let lines = policy(Session::here()?.as_ref()).and_then(|policy| reading::runs(&gh, &policy, &branch, limit));
            tell_all(computer, &lines.map_err(after("could not read the runs of the CI".into()))?);
        }
        Command::Record { number, done, left, blocked_by, text } => {
            let session = Session::needed("record")?;
            let text = text.map(|file| text_of(&file)).transpose()?.unwrap_or_default();
            Record { done, left, blocked: blocked_by, text }.post(&gh, &session, number)?;
            computer.tell(format!("commented on #{number}"));
        }
        Command::Unblock => {
            let done = policy(Session::here()?.as_ref()).and_then(|policy| unblock::unblock(computer, &gh, &policy));
            done.map_err(after("could not look at all blocked issues and who wrote their comments".into()))?;
        }
        Command::Ask { number, text, one_more_round, answers, best, context } => {
            let session = Session::needed("ask")?;
            let context = match context {
                None => String::new(),
                Some(file) if file == Path::new("-") => {
                    let mut text = String::new();
                    std::io::stdin().read_to_string(&mut text).map_err(|error| Fault::new(format!("standard input: {error}")))?;
                    text
                }
                Some(file) => text_of(&file)?,
            };
            match text.filter(|_| !one_more_round) {
                Some(title) => {
                    let draft = Draft { title, kind: answers.kind, options: answers.options, best, context };
                    ask::ask(&gh, &session, || policy(Some(&session)), number, draft)?;
                }
                None => ask::ask_for_a_round(&gh, &session, || policy(Some(&session)), number)?,
            }
            computer.tell(format!("asked on #{number}. It waits for the human: take other work"));
        }
        Command::Reply { number, text } => {
            let session = Session::needed("reply")?;
            reply::reply(&gh, &session, || policy(Some(&session)), number, &text)?;
            computer.tell(format!("replied on #{number}"));
        }
        Command::Milestone { action } => milestone(computer, &gh, action)?,
        Command::Notebook { number, plan, tried, answer, failed, worked, text } => {
            let session = Session::needed("notebook")?;
            let file = plan.as_ref().or(tried.as_ref()).or(text.as_ref()).ok_or_else(|| Fault::new("name the file with the text"))?;
            let text = text_of(file)?;
            let page = match answer {
                Some(Answer::Yes) => Page::Answer("yes", text),
                Some(Answer::No) => Page::Answer("no", text),
                Some(Answer::Unknown) => Page::Answer("not known", text),
                None if plan.is_some() => Page::Plan(text),
                None if failed == worked => return fail("say how the try went: `--failed` or `--worked`. The failed ones count"),
                None => Page::Try { failed, text },
            };
            let done = policy(Some(&session)).and_then(|policy| notebook::write(&gh, &session, &policy, number, &page));
            computer.tell(done.map_err(after(format!("the notebook of #{number} was not written")))?);
        }
        Command::Loop { number, start: _, tried, judge } => {
            let session = Session::needed("loop")?;
            #[derive(serde::Deserialize)]
            struct Can {
                can: String,
            }
            if session.read::<Can>()?.can != "research" {
                return fail("only a research session runs a loop");
            }
            let policy = policy(Some(&session))?;
            let book = loops::Hosted { gh: &gh, session: &session, policy: &policy, number };
            let work = session.work();
            let this = loops::Loop { work: &work, number, book: &book };
            let done = match tried {
                Some(note) => this.attempt(&note),
                None if judge => this.judge(),
                None => this.start(),
            };
            computer.tell(done.map_err(after(format!("the loop of #{number}")))?);
        }
        Command::Challenge { number, text } => {
            let session = Session::needed("challenge")?;
            let given = json!({"number": number, "body": text_of(&text)?.trim()});
            computer.tell(session.ask("challenge", given)?);
        }
        Command::Push { branch, force, dry_run } => {
            let session = Session::needed("push")?;
            let branch = pushing::branch_or_here(here, branch, "push")?;
            computer.tell(pushing::push(&session, here, &branch, force, dry_run)?);
        }
        Command::Pull { branch, title, body } => {
            let session = Session::needed("pull")?;
            let branch = pushing::branch_or_here(here, branch, "pull")?;
            computer.tell(session.ask("pull", json!({"branch": branch, "title": title, "body": text_of(&body)?.trim()}))?);
        }
        Command::Verdict { number, approve, send_back: _, reason, text, commit } => {
            let session = Session::needed("verdict")?;
            let given = json!({"number": number, "sha": commit, "approve": approve, "reason": reason, "body": text_of(&text)?.trim()});
            computer.tell(session.ask("verdict", given)?);
        }
        Command::Merge { number } => computer.tell(Session::needed("merge")?.ask("merge", json!({"number": number}))?),
        Command::Drop { branch } => computer.tell(Session::needed("drop")?.ask("drop", json!({"branch": branch}))?),
        Command::Handover { task, to, why } => tell_all(computer, &handover(computer, "", task, &to, &why)?),
        Command::Waiting { repo } => {
            let repo = routines::named_or_here(computer, &repo)?;
            let all = routines::of(computer, &repo);
            let Some(routine) = all.first() else { return fail(format!("no routines for '{repo}'")) };
            tell_all(computer, &reviews::waiting(computer, &Clone::open(computer, &repo, routine.text("url"))?)?);
        }
        Command::Approve { number, commit } => computer.tell(reviews::approve(&gh, number, commit.as_deref())?),
    }
    Ok(())
}

/// The person's own act, by the command or by the app. The runner does it with the login of the agents' app, and no session
/// gets a right from it. `repo`: the name here, or "" for that of the folder.
pub fn handover(computer: &Computer, repo: &str, issue: u64, squad: &str, why: &str) -> Result<Vec<String>> {
    if base::computer::in_session_of_an_agent() {
        return fail("who works on a task is the owner's to change; an agent session hands none over");
    }
    let repo = routines::named_or_here(computer, repo)?;
    let constellation = routines::load(computer, &format!("{repo}-{}", base::text::slug(squad)))?;
    if constellation.constellation().is_none() {
        return fail(format!("`{squad}` is no squad: name a constellation (see `pulsar list`)"));
    }
    let members = routines::members(computer, &constellation)?;
    let Some(builder) = members.iter().find(|member| member.text("can") == "code") else {
        return fail(format!("the squad `{squad}` has no builder, which is an agent with `can: code`"));
    };
    let url = builder.text("url");
    let clone = Clone::open(computer, &repo, url)?;
    let settings = consent::accepted_config(computer, &clone)?;
    let app = App::of(computer, &repo)?;
    let bot = app.bot(computer, &repo, &app.token(Api::here(), url, Role::Code)?)?;
    let project = Project {
        computer,
        routine: builder,
        settings: &settings,
        protected: &[],
        bot,
        me: base::github::me(&clone.folder),
        hands: Box::new(|| Hands::open(computer, &repo, url)),
    };
    hand_over(&project, &Handover { issue, squad, why })
}

/// A session that does the work, or judges it, has its own task and its own list. The planner alone looks at the whole.
fn planner_only(session: &Session) -> Result<()> {
    #[derive(Deserialize)]
    struct Role {
        can: String,
    }
    if session.read::<Role>()?.can == "plan" {
        return Ok(());
    }
    fail("`pulsar board` is for a person and for a planner session. Your work is in `pulsar issues` and `pulsar pulls`")
}

/// What `pulsar board` shows, for the command and for the app. `checkout` is a folder of the repository. `repo` is its name
/// here, for what this computer knows: a session has none, and is told nothing of it.
pub fn board_of(computer: &Computer, checkout: &Path, repo: Option<&str>, session: Option<&Session>) -> Result<board::Board> {
    let gh = Gh::at(checkout);
    let squads = repo.map(|repo| squads(computer, repo)).unwrap_or_default();
    let this = repo.map(|repo| Here::of(computer, repo));
    // Without GitHub's word on who is trusted, nothing is shown.
    let policy = || match session {
        Some(_) => Policy::here(computer, &gh, session),
        None => {
            note_default_branch(computer, checkout)?;
            Policy::accepted(computer, &gh, &Clone::of_checkout(computer, checkout)?)
        }
    };
    policy()
        .and_then(|policy| {
            let mut board = board::read(&gh, &policy, &Labels::of(checkout)?, &squads, this.as_ref(), Timestamp::now())?;
            if let Some(repo) = repo {
                board.read_checks(&gh, &policy, &checks::targets(&routines::of(computer, repo)));
            }
            Ok(board)
        })
        .map_err(|fault| fault.after("could not read the board and who wrote its texts"))
}

/// The constellations of this computer that have each agent. They are the person's settings, so no session is told.
fn squads(computer: &Computer, repo: &str) -> BTreeMap<String, Vec<String>> {
    let mut squads = BTreeMap::<String, Vec<String>>::new();
    for routine in routines::of(computer, repo) {
        let Some(constellation) = routine.constellation() else { continue };
        for member in routine.names("agents") {
            let of_it = squads.entry(routines::agent_in(&member).to_string()).or_default();
            if !of_it.iter().any(|one| one == constellation) {
                of_it.push(constellation.to_string());
            }
        }
    }
    squads
}

fn tell_all(computer: &Computer, lines: &[String]) {
    lines.iter().for_each(|line| computer.tell(line));
}

fn way_of(computer: &Computer, gh: &Gh, number: u64, branches: [Option<String>; 2], ask: Option<String>) -> Result<()> {
    if branches.iter().all(Option::is_none) && ask.is_none() {
        return fail("nothing was written: name `--branch`, `--next` or `--ask`");
    }
    let [branch, next] = branches.map(|one| one.map(|name| if name == "usual" { String::new() } else { name }));
    let choices = milestones::Choices { branch, next, ask: ask.as_deref().and_then(Ask::of_word) };
    let repository: serde_json::Value = gh.get("")?;
    let default = repository["default_branch"].as_str().unwrap_or("");
    let targets = routines::of(computer, &routines::named_or_here(computer, "")?);
    let usual = branches::usual(targets.iter().map(|routine| routine.text("target")));
    milestones::set_way(computer, gh, number, &choices, default, &usual)?;
    computer.tell(format!("milestone {number}: saved. Tasks at work keep their branch."));
    Ok(())
}

fn milestone(computer: &Computer, gh: &Gh, action: MilestoneAction) -> Result<()> {
    if base::computer::in_session_of_an_agent() {
        return fail("milestones are the owner's; an agent session writes none");
    }
    let (file, check, number) = match action {
        MilestoneAction::Create { file, check } => (file, check, None),
        MilestoneAction::Edit { number, file, check } => (file, check, Some(number)),
        MilestoneAction::Way { number, branch, next, ask } => return way_of(computer, gh, number, [branch, next], ask),
    };
    let milestone = Milestone::read(&text_of(&file)?, milestones::today())?;
    if milestone.names_next() {
        let targets = routines::of(computer, &routines::named_or_here(computer, "")?);
        milestone.next_takes_effect(&branches::usual(targets.iter().map(|routine| routine.text("target"))))?;
    }
    if check {
        let due = if let Due::On(day) = milestone.due { format!("due {day}") } else { "no due date".into() };
        computer.tell(format!("complete: \"{}\", {due}", milestone.title));
        return Ok(());
    }
    let address = milestones::write(computer, gh, &milestone, number)?;
    computer.tell(format!("{} \"{}\": {address}", if number.is_some() { "edited" } else { "created" }, milestone.title));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_asks_once_a_minute() {
        assert_eq!(wait_every(None), std::time::Duration::from_secs(60));
        assert_eq!(wait_every(Some("1")), std::time::Duration::from_secs(1));
    }
}
