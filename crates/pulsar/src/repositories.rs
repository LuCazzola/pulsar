//! What the screens Repositories and Link of the local app do: the same as `pulsar pause`, `resume`, `accept`,
//! `setup remove` and `setup`. What a person said yes to is checked here, and not in the browser.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ::setup::account;
use ::setup::find::{self, At};
use ::setup::gates::{self, Person, Question, Reply, Runs, Step};
use ::setup::link::{self, Start};
use ::setup::project::Project;
use app::Repos;
use base::computer::{PersonsUmask, Said as Line, in_session_of_an_agent};
use base::consent::{self, Look};
use base::door::secret;
use base::supervisor::{HOURS, Watch};
use base::text::{plain_line, sha256};
use base::{Computer, Fault, Result, fail, limit, pause, routines, trouble};
use jiff::Timestamp;
use run::restless::supervisor;
use serde_json::{Value, json};

use crate::terminal;

/// The program that runs, also after its file was replaced.
const MYSELF: &str = "/proc/self/exe";
/// How long a question of a link waits for the person. Then it counts as not asked.
const ANSWER_TIME: Duration = Duration::from_secs(30 * 60);

/// What these screens hold while the app runs.
pub struct Repositories {
    /// The looks at changed settings that the screen got, by a number that nobody can guess.
    looks: Mutex<HashMap<String, Looked>>,
    link: Arc<Link>,
    /// The repositories that the last search found here.
    found: Mutex<Vec<String>>,
    /// Those of the last list from GitHub: only one of them is cloned.
    offered: Mutex<HashSet<String>>,
}

struct Looked {
    look: Look,
    /// Which changes the person opened.
    opened: Vec<bool>,
}

/// The one link that runs, or the last one.
#[derive(Default)]
struct Link {
    said: Mutex<Said>,
    heard: Condvar,
}

#[derive(Default)]
struct Said {
    running: bool,
    /// The person ended the wait.
    stopped: bool,
    folder: String,
    steps: Vec<Value>,
    question: Option<Value>,
    /// The number of the question that waits, "" without one.
    number: String,
    reply: Option<bool>,
    fault: Option<String>,
    /// The repository whose settings the link asks about, "" before it does. It has no timers yet.
    settings: String,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Repositories {
    pub fn new() -> Repositories {
        Repositories { looks: Mutex::default(), link: Arc::default(), found: Mutex::default(), offered: Mutex::default() }
    }

    /// Whether a link runs. The app does not stop by itself then, also with its tab closed.
    pub fn busy(&self) -> bool {
        held(&self.link.said).running
    }

    pub fn answer(&self, computer: &Computer, asked: Repos) -> Result<Value> {
        if in_session_of_an_agent() {
            return fail("the app is the owner's; an agent session does not use it");
        }
        match asked {
            Repos::List => list(computer),
            Repos::Pause { repo } => {
                let repo = linked(computer, &repo)?;
                pause::put(computer, &repo)?;
                Ok(json!({"done": format!("{repo}: paused")}))
            }
            Repos::Resume { repo, reason } => {
                let repo = linked(computer, &repo)?;
                if plain_line(&pause::why(computer, &repo)?) != reason {
                    return fail("the reason of the pause is another one now, so nothing changed. Read it again");
                }
                pause::lift(computer, &repo, true)?;
                Ok(json!({"done": format!("{repo}: resumed")}))
            }
            Repos::Look { repo } => {
                let asked = held(&self.link.said).settings == repo && !repo.is_empty();
                self.look(computer, &if asked { repo } else { linked(computer, &repo)? })
            }
            Repos::Open { look, change } => self.open(&look, change),
            Repos::Accept { look, branch } => self.accept(computer, &look, &branch),
            Repos::Supervise { repo, hours } => supervise(computer, &linked(computer, &repo)?, hours),
            Repos::SuperviseOff { repo, started } => {
                let repo = linked(computer, &repo)?;
                supervisor::off_of(computer, &repo, &started)?;
                Ok(json!({"done": format!("{repo}: the supervisor ends now")}))
            }
            Repos::WhatGoes { repo } => {
                let (text, _) = remove(computer, &repo, None)?;
                Ok(json!({"text": text, "seen": sha256(text.as_bytes())}))
            }
            Repos::Remove { repo, seen } => {
                let (text, removed) = remove(computer, &repo, Some(&seen))?;
                if !removed {
                    return fail("what goes and what stays is another list now, so nothing changed. Look at it again");
                }
                Ok(json!({"done": text}))
            }
            Repos::Link { folder } => self.start(computer, &folder),
            Repos::Progress => Ok(self.progress()),
            Repos::Answer { question, yes } => {
                let mut said = held(&self.link.said);
                if said.number.is_empty() || said.number != question {
                    return fail("that question does not wait any more, so nothing changed");
                }
                said.reply = Some(yes);
                said.number.clear();
                said.question = None;
                self.link.heard.notify_all();
                Ok(json!({}))
            }
            Repos::StopLink => {
                held(&self.link.said).stopped = true;
                self.link.heard.notify_all();
                Ok(json!({}))
            }
            Repos::OpenMerge => {
                // The address is the link's own, never one that a screen sent.
                let said = held(&self.link.said);
                let address = said.steps.iter().rev().find(|step| step["kind"] == "merge").and_then(|step| step["address"].as_str());
                let Some(address) = address.filter(|address| address.starts_with("https://github.com/")) else {
                    return fail("no pull request of the link waits for you");
                };
                terminal::open_here(address);
                Ok(json!({}))
            }
            Repos::Found => self.search(computer),
            Repos::FromGithub => self.list_github(computer),
            Repos::Where { repo } => {
                let (folder, at) = find::target(computer, &repo)?;
                let shown = plain_line(&folder.display().to_string());
                Ok(json!({"folder": folder, "shown": shown, "there": at != At::Nothing, "same": at == At::Same}))
            }
            Repos::Clone { repo } => self.clone_and_link(computer, repo),
        }
    }

    fn search(&self, computer: &Computer) -> Result<Value> {
        let search = find::search(computer)?;
        *held(&self.found) = search.projects.iter().map(|one| one.repo.to_lowercase()).collect();
        // The folder goes back as it is, to be linked, and `shown` is for the eyes.
        let projects = search.projects.iter().filter_map(|one| {
            let folder = one.folder.to_str()?;
            Some(json!({"repo": plain_line(&one.repo), "folder": folder, "shown": plain_line(folder)}))
        });
        Ok(json!({"projects": projects.collect::<Vec<_>>(), "stopped": search.stopped}))
    }

    fn list_github(&self, computer: &Computer) -> Result<Value> {
        if let Some(command) = gates::login_command() {
            return Ok(json!({"login": gates::shown(&command)}));
        }
        let mut repos = find::on_github(computer)?;
        let found = held(&self.found);
        repos.retain(|one| !found.contains(&one.to_lowercase()));
        *held(&self.offered) = repos.iter().cloned().collect();
        Ok(json!({"repos": repos}))
    }

    fn clone_and_link(&self, computer: &Computer, repo: String) -> Result<Value> {
        if !held(&self.offered).contains(&repo) {
            return fail("that repository is not in the list from GitHub, so nothing was cloned. Get the list again");
        }
        let (folder, at) = find::target(computer, &repo)?;
        if at != At::Nothing {
            return fail(format!("{} is there already, so nothing was cloned", folder.display()));
        }
        self.run_link(folder, Some(repo))
    }

    /// Start a link on a thread of its own, after the clone of `repo` when one is named.
    fn run_link(&self, folder: PathBuf, repo: Option<String>) -> Result<Value> {
        let mut said = held(&self.link.said);
        if said.running {
            return fail(format!("the link of {} runs: wait for its end, or stop it", said.folder));
        }
        *said = Said { running: true, folder: folder.display().to_string(), ..Said::default() };
        drop(said);
        let link = self.link.clone();
        let started = thread::Builder::new().spawn(move || run(&link, &folder, repo.as_deref()));
        if let Err(error) = started {
            held(&self.link.said).running = false;
            return fail(format!("the link did not start: {error}"));
        }
        Ok(json!({}))
    }

    fn look(&self, computer: &Computer, repo: &str) -> Result<Value> {
        let look = consent::look(computer, repo)?;
        let changes = changes_of(&look);
        let names: Vec<&str> = changes.iter().map(|(name, _)| name.as_str()).collect();
        let number = secret()?;
        let answer = json!({
            "look": number, "repo": look.repo, "commit": look.shown.commit(), "changes": names,
            "branch": look.new_default.as_deref().map(plain_line).unwrap_or_default(),
            "old_branch": plain_line(look.old_default()),
        });
        let mut looks = held(&self.looks);
        looks.retain(|_, one| one.look.repo != look.repo); // one for each repository
        looks.insert(number, Looked { opened: vec![false; changes.len()], look });
        Ok(answer)
    }

    fn open(&self, number: &str, change: usize) -> Result<Value> {
        let mut looks = held(&self.looks);
        let looked = looks.get_mut(number).ok_or_else(gone)?;
        let shown = changes_of(&looked.look).into_iter().nth(change).ok_or_else(gone)?.1;
        if let Some(opened) = looked.opened.get_mut(change) {
            *opened = true;
        }
        Ok(shown)
    }

    fn accept(&self, computer: &Computer, number: &str, branch: &str) -> Result<Value> {
        let looked = {
            let mut looks = held(&self.looks);
            let looked = looks.get(number).ok_or_else(gone)?;
            if !looked.opened.iter().all(|opened| *opened) {
                return fail("open each change first, so nothing changed");
            }
            if looked.look.new_default.as_deref().map(plain_line).unwrap_or_default() != branch {
                return fail("the yes names another default branch than was shown, so nothing changed");
            }
            looks.remove(number).ok_or_else(gone)?
        };
        // The yes is for the commit that was shown. After another merge of settings, the person looks again.
        let now = consent::look(computer, &looked.look.repo)?;
        if now.shown.settings() != looked.look.shown.settings() || now.new_default != looked.look.new_default {
            return fail("something was merged since you looked, so nothing was accepted. Look at the settings again");
        }
        let repo = looked.look.repo.clone();
        looked.look.accept(computer)?;
        Ok(json!({"done": format!("{repo}: this computer uses what you saw")}))
    }

    fn start(&self, computer: &Computer, folder: &str) -> Result<Value> {
        let folder = PathBuf::from(folder);
        if !folder.is_absolute() {
            return fail("give the whole path of the folder, from `/`");
        }
        // A wrong folder is said at once, before anything starts.
        link::refuse_pulsars_own(computer, &folder)?;
        let project = Project::of(computer, &folder)?;
        link::refuse_pulsars_own(computer, project.root())?;
        self.run_link(folder, None)
    }

    fn progress(&self) -> Value {
        let said = held(&self.link.said);
        json!({"running": said.running, "folder": said.folder, "steps": said.steps, "question": said.question, "fault": said.fault})
    }
}

fn gone() -> Fault {
    Fault::new("that look at the settings is not there any more, so nothing changed. Look again")
}

/// Each change of a look, with its name and what the screen shows when the person opens it. A file that cannot be read
/// as settings is one more, with its text.
fn changes_of(look: &Look) -> Vec<(String, Value)> {
    let value = |one: &Option<Value>| one.as_ref().map(|one| plain_line(&one.to_string()));
    let mut changes: Vec<(String, Value)> = look
        .shown
        .changes
        .iter()
        .map(|one| {
            let name = plain_line(&one.name);
            let shown = json!({"name": name, "sentence": one.sentence, "before": value(&one.before), "after": value(&one.after)});
            (name, shown)
        })
        .collect();
    let told = look.shown.told();
    if told.len() > changes.len() {
        let text = told.join("\n");
        changes.push(("config.toml as it is".into(), json!({"name": "config.toml as it is", "text": text})));
    }
    changes
}

/// The text of what goes and what stays, and whether the repository was taken off. Without `seen` it only looks.
fn remove(computer: &Computer, repo: &str, seen: Option<&str>) -> Result<(String, bool)> {
    let repo = linked(computer, repo)?;
    let heard = Mutex::new(Vec::<String>::new());
    let text = || held(&heard).join("\n");
    let removed = ::setup::remove::remove(computer, &repo, &computer.home, &|said| held(&heard).push(said.to_string()), &|| {
        Ok(seen.is_some_and(|seen| sha256(text().as_bytes()) == seen))
    })?;
    Ok((text(), removed))
}

/// How long the screen's "on" waits to hear that the program holds its lock, or why it ran nothing.
const STARTS: Duration = Duration::from_secs(8);

/// `pulsar supervisor on`, started apart: it goes on after the app has stopped.
fn supervise(computer: &Computer, repo: &str, hours: u32) -> Result<Value> {
    if !HOURS.contains(&hours) {
        return fail("that is not one of the lengths, so nothing started");
    }
    let on_already = || Fault::new(format!("the supervisor of {repo} is on already, so nothing started"));
    if base::supervisor::is_running(computer, repo) {
        if base::supervisor::is_off(computer, repo) {
            return fail(base::supervisor::still_ending(repo));
        }
        return Err(on_already());
    }
    base::supervisor::set_failed(computer, repo, None)?;
    let hours_word = hours.to_string();
    let words = ["supervisor", "on", "--hours", &hours_word, "--repo", repo];
    // One name for each repository: systemd refuses a second unit of it, and the lock of the program a second program.
    if let Err(fault) = routines::start_apart(computer, &format!("supervisor-{repo}"), &words) {
        let there = ["was already loaded", "already exists"].iter().any(|said| fault.to_string().contains(said));
        return Err(if there { on_already() } else { fault });
    }
    let until = Instant::now() + STARTS;
    while Instant::now() < until {
        if let Some(why) = base::supervisor::failed(computer, repo) {
            return fail(plain_line(&why));
        }
        if base::supervisor::is_on(computer, repo) {
            return Ok(json!({"done": format!("{repo}: the supervisor is on for {hours} hours")}));
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(json!({"done": format!("{repo}: the supervisor starts. Its card shows when it is on, or why not")}))
}

/// What the card of a repository says of its supervisor.
fn supervised(computer: &Computer, repo: &str) -> Value {
    let watch = Watch::of(computer, repo).ok().flatten().filter(|_| base::supervisor::is_on(computer, repo));
    let time = |second: i64| Timestamp::from_second(second).ok();
    json!({
        "on": watch.is_some(),
        "ending": base::supervisor::is_off(computer, repo) && base::supervisor::is_running(computer, repo),
        "until": watch.as_ref().and_then(|watch| time(watch.ends)).map(limit::words),
        "started": watch.as_ref().and_then(|watch| time(watch.started)).map(|moment| moment.to_string()),
        "failed": base::supervisor::failed(computer, repo).map(|why| plain_line(&why)),
    })
}

/// The repository that a screen named. A command takes the one of its folder for an empty name, and a screen has no folder.
fn linked(computer: &Computer, repo: &str) -> Result<String> {
    if repo.is_empty() { fail("no repository was named, so nothing changed") } else { pause::known(computer, repo) }
}

fn list(computer: &Computer) -> Result<Value> {
    let mut repos: Vec<String> = routines::all(computer).iter().map(|one| one.repo().to_string()).collect();
    repos.sort();
    repos.dedup();
    let shown = repos.iter().map(|repo| {
        let reason = pause::why(computer, repo).map(|why| plain_line(&why)).unwrap_or_else(|fault| fault.to_string());
        let paused = pause::on(computer, repo);
        let squads: Vec<String> = routines::of(computer, repo).iter().filter_map(|one| one.constellation().map(plain_line)).collect();
        let account = match account::read(computer, repo, "") {
            Ok(one) => json!({"word": one.word, "folder": one.folder.display().to_string(), "logged_in": one.logged_in}),
            Err(fault) => json!({"fault": fault.to_string()}),
        };
        let waits = !trouble::under(computer, repo, "settings").is_empty();
        json!({"repo": repo, "paused": paused, "reason": reason, "squads": squads, "account": account, "waits": waits, "supervisor": supervised(computer, repo)})
    });
    Ok(json!({"repos": shown.collect::<Vec<_>>()}))
}

/// One link, on a thread of its own. It has a `Computer` of its own, so that no line of another act lands in its steps.
fn run(link: &Arc<Link>, folder: &Path, clone: Option<&str>) {
    let done = Computer::here().and_then(|computer| {
        let umask = PersonsUmask::of_this_start();
        if let Some(repo) = clone {
            let words = format!("Cloning {repo} into {}. This can take a while.", plain_line(&folder.display().to_string()));
            held(&link.said).steps.push(json!({"kind": "said", "words": words}));
            find::clone(&computer, repo, umask)?;
            if held(&link.said).stopped {
                return Ok(());
            }
        }
        let start = Start { folder, plan: None, may_propose: true, prepare: true, umask, myself: Path::new(MYSELF) };
        link::link(&computer, &start, &InApp { computer: &computer, folder, link }).map(drop)
    });
    let mut said = held(&link.said);
    said.running = false;
    said.question = None;
    said.number.clear();
    said.fault = done.err().map(|fault| fault.to_string());
}

/// The person in the app, as the link needs them.
struct InApp<'a> {
    computer: &'a Computer,
    folder: &'a Path,
    link: &'a Link,
}

impl InApp<'_> {
    /// Put a question on the screen and wait for its answer.
    fn yes(&self, number: String, question: Value) -> Reply {
        let mut said = held(&self.link.said);
        said.reply = None;
        said.number = number;
        said.question = Some(question);
        let waited = self.link.heard.wait_timeout_while(said, ANSWER_TIME, |said| said.reply.is_none() && !said.stopped);
        let mut said = waited.map_or_else(|poisoned| poisoned.into_inner().0, |(said, _)| said);
        said.number.clear();
        said.question = None;
        // A question that nobody answered is not a no: the control page would not be asked about again.
        match said.reply.take() {
            Some(true) => Reply::Yes,
            Some(false) => Reply::No,
            None => Reply::Unasked,
        }
    }

    fn step(&self, step: Value) {
        held(&self.link.said).steps.push(step);
    }
}

/// Do `work`, and give each line that it has for the person to `tell` while it runs: some wait for the person's hand.
fn relay<T: Send>(computer: &Computer, work: impl FnOnce() -> T + Send, tell: &dyn Fn(Line)) -> Result<T> {
    computer.listening(|| {
        thread::scope(|scope| {
            let running = scope.spawn(work);
            loop {
                let ended = running.is_finished();
                computer.heard().into_iter().for_each(tell);
                if ended {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
            running.join().map_err(|_| Fault::new("it ended with a panic: link the folder again"))
        })
    })
}

impl Person for InApp<'_> {
    fn ask(&self, question: Question) -> Result<Reply> {
        Ok(match question {
            Question::Plan { number, plan } => {
                let number = number.to_string();
                let words = json!({"kind": "plan", "number": number, "text": plan.text});
                self.yes(number, words)
            }
            Question::Command { why, command, runs } => {
                let shown = gates::shown(command);
                let number = secret()?;
                match runs {
                    Runs::Terminal => {
                        self.step(json!({"kind": "command", "words": why, "command": shown}));
                        Reply::Unasked
                    }
                    // The screen shows the settings and takes the yes. This answer only says to look again.
                    Runs::Settings { repo } => {
                        held(&self.link.said).settings = repo.clone();
                        self.yes(number.clone(), json!({"kind": "settings", "number": number, "text": why, "repo": repo}))
                    }
                    Runs::Here => {
                        let asked = json!({"kind": "command", "number": number, "text": why, "command": shown});
                        let reply = self.yes(number, asked);
                        if reply == Reply::Yes
                            && let Some((program, words)) = command.split_first()
                        {
                            // The gate is measured again, so how it ends does not matter here.
                            let mut run = Command::new(program);
                            let _ = run.args(words).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
                        }
                        reply
                    }
                }
            }
            Question::App { repo } => {
                if terminal::browser().is_none() {
                    return Ok(Reply::Unasked);
                }
                self.step(json!({"kind": "said", "words": "Your browser opens GitHub. Press the two buttons there."}));
                // What it says while it waits for the buttons goes to the screen: the advice on which repositories, and each fault.
                let computer = self.computer;
                relay(computer, || crate::app::app(computer, repo, None), &|said| {
                    self.step(json!({"kind": "said", "words": gates::plain(&said.line), "fault": said.fault}));
                })??;
                Reply::Yes
            }
            Question::Page { address } => {
                terminal::open_here(address);
                self.step(json!({"kind": "page", "address": plain_line(address)}));
                Reply::Yes
            }
            Question::ControlPage { full } => {
                let number = secret()?;
                self.yes(number.clone(), json!({"kind": "control-page", "number": number, "text": plain_line(full)}))
            }
        })
    }

    fn tell(&self, step: &Step) {
        self.step(match step {
            Step::Gate { name, state, words, command } => {
                json!({"kind": "gate", "name": name, "state": state.word(), "words": words, "command": gates::shown(command)})
            }
            Step::WaitsForMerge { address } => json!({"kind": "merge", "address": address}),
            Step::CanGo => json!({"kind": "can-go"}),
            Step::Said { line, fault } => json!({"kind": "said", "words": line, "fault": fault}),
            Step::ControlPage { said, faults } => {
                json!({"kind": "said", "words": said.iter().chain(faults).cloned().collect::<Vec<_>>().join(" ")})
            }
            Step::End { passed, of, yours, .. } => json!({"kind": "end", "passed": passed, "of": of, "yours": yours}),
            Step::Skills { by_hand, .. } => json!({"kind": "skills", "command": by_hand.join(" && ")}),
            Step::FirstMilestone { on_page, .. } => json!({"kind": "milestone", "on_page": on_page}),
        });
    }

    fn waits(&self) -> bool {
        let said = held(&self.link.said);
        !said.stopped && self.folder.exists()
    }
}

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;

    use super::*;

    #[test]
    fn a_line_reaches_the_screen_while_the_work_still_waits_for_the_person() {
        let made = tempfile::tempdir().expect("a folder");
        let at = |name: &str| made.path().join(name);
        let computer = Computer::at(&at("home"), at("state"), at("config"), Systemd { units: at("units"), live: false }, Vec::new());
        let (heard, seen) = std::sync::mpsc::channel();
        let told = &computer;
        let work = move || {
            told.tell("Choose \"Only select repositories\"");
            // The work goes on only after the screen had the line.
            seen.recv_timeout(Duration::from_secs(10))
        };
        let lines = Mutex::new(Vec::new());
        let ended = relay(&computer, work, &|said| {
            held(&lines).push(said.line);
            let _ = heard.send(());
        });
        assert!(matches!(ended, Ok(Ok(()))), "the line came only after the work");
        assert_eq!(*held(&lines), ["Choose \"Only select repositories\""]);
    }
}
