//! What needs the person now, in all repositories of this computer, as typed data: for `pulsar status --all` and for the app.
//! It prints nothing and asks the person nothing.
//!
//! What this computer knows comes from its files, and is complete. The questions are GitHub's. A repository whose last answer
//! is old asks again in a process of its own, all of them at the same time, and each process is stopped at one deadline. So a
//! GitHub that never answers holds up nothing, and the last answers stand. Such a process also ends when the one that
//! started it is gone, so none is left to ask on its own.
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use base::text::plain_line;
use base::{Computer, Result, Routine, limit, pause, programs, routines, runs, tables, trouble};
use jiff::Timestamp;
use rustix::process::{Pid, Signal, getpid, kill_process_group};
use session::agent;

use crate::known::{self, Age};
use crate::state;
use crate::times::iso;

/// After the signal to end, the time that git has to remove its lock files.
const LEAVE: Duration = Duration::from_secs(2);

/// How GitHub is asked.
pub struct Ask<'a> {
    /// The pulsar program that asks. It is started with `status --all --refresh <repo>`, which calls [`refresh`].
    pub program: &'a Path,
    /// The most time that all the asking takes.
    pub within: Duration,
}

/// Why something needs the person. The order is that of urgency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Pulsar paused a repository itself: a guarantee is broken.
    Paused,
    /// Changed settings wait for a yes.
    Settings,
    /// A run stopped, or something else does not work.
    Stopped,
    Question,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub repo: String,
    pub kind: Kind,
    /// One line, without a sign that a terminal obeys. The same holds for `next`.
    pub text: String,
    pub since: Option<Timestamp>,
    /// The command or the link for the next step.
    pub next: String,
    /// The squad that stopped, when this is why. Its text is from the summary of its last run.
    pub squad: Option<Squad>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Squad {
    /// The id of its routine, which `pulsar logs` takes.
    pub id: String,
    pub name: String,
}

/// Something that happened and is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    pub repo: String,
    pub text: String,
    pub since: Option<Timestamp>,
    /// The name and the time of its note, which the request `news-close` takes.
    pub note: (String, String),
}

/// How one repository works now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub name: String,
    /// The constellations that are on, and how many there are.
    pub on: usize,
    pub constellations: usize,
    pub at_work: Vec<String>,
    pub paused: bool,
    /// Its account reached a usage limit, and waits until then.
    pub waits_until: Option<Timestamp>,
    pub questions: Age,
    /// What of this computer's files could not be read.
    pub faults: Vec<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Overview {
    /// The most urgent first, then the one that waits longest.
    pub needs: Vec<Need>,
    pub news: Vec<News>,
    pub repos: Vec<Repo>,
    /// The routine files that are damaged. Whose they are is in them, so their repository can be missing from `repos`.
    pub unread: Vec<String>,
}

/// Ask GitHub about one repository and keep the answer. It is the work of the process that [`look`] starts, and only of
/// that one: it ends itself when its input closes.
pub fn refresh(computer: &Computer, repo: &str) -> Result<()> {
    end_with_parent();
    let url = routines::address_of(computer, repo)?;
    known::renew(computer, repo, &url)
}

/// The input is a pipe that only the parent holds, so it closes however the parent ends: also by Ctrl-C, which does not
/// reach this group of processes.
fn end_with_parent() {
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink()); // an input that fails is closed too
        let _ = kill_process_group(getpid(), Signal::TERM); // this process leads the group of all that it started
        std::process::exit(1); // it led none
    });
}

/// What needs the person now, in each repository that has a routine here.
pub fn look(computer: &Computer, ask: &Ask) -> Overview {
    let (routines, damaged) = routines::all_and_damaged(computer);
    let mut names: Vec<&str> = routines.iter().map(Routine::repo).collect();
    names.sort_unstable();
    names.dedup();
    ask_github(computer, ask, &names);
    gather(computer, &routines, &damaged, &names)
}

/// The same from what this computer knows now. It asks GitHub nothing.
pub fn kept(computer: &Computer) -> Overview {
    let (routines, damaged) = routines::all_and_damaged(computer);
    let mut names: Vec<&str> = routines.iter().map(Routine::repo).collect();
    names.sort_unstable();
    names.dedup();
    gather(computer, &routines, &damaged, &names)
}

fn gather(computer: &Computer, routines: &[Routine], damaged: &[std::path::PathBuf], names: &[&str]) -> Overview {
    let unread = damaged.iter().map(|path| plain_line(&path.display().to_string())).collect();
    let mut all = Overview { unread, ..Overview::default() };
    for name in names {
        let of: Vec<&Routine> = routines.iter().filter(|routine| routine.repo() == *name).collect();
        one(computer, name, &of, &mut all);
    }
    all.needs.sort_by(|one, other| (one.kind, one.since, &one.repo).cmp(&(other.kind, other.since, &other.repo)));
    all.news.sort_by(|one, other| (other.since, &one.repo).cmp(&(one.since, &other.repo)));
    all
}

/// Bring the old answers up to date, as far as GitHub gives them in time. It does this also while the page's loop works: the
/// loop reads GitHub only for the repositories on the phone page, and not each time that it looks. While another process asks
/// about a repository, the process for that one waits, at most until the deadline. The others go on.
fn ask_github(computer: &Computer, ask: &Ask, names: &[&str]) {
    let old: Vec<&&str> = names.iter().filter(|name| known::last(computer, name).1 != Age::Current).collect();
    if old.is_empty() {
        return;
    }
    let end = Instant::now() + ask.within;
    let start = |name: &&&str| {
        let mut command = Command::new(ask.program);
        command.args(["status", "--all", "--refresh", name]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        command.process_group(0).spawn().ok() // one that does not start leaves the last answer, which is marked as old
    };
    let started: Vec<Child> = old.iter().filter_map(start).collect();
    for mut child in started {
        end_by(&mut child, end);
    }
}

/// Wait for a process until `end`, then end it with all that it started.
fn end_by(child: &mut Child, end: Instant) {
    if matches!(programs::ends_by(child, end), Ok(Some(_))) {
        return;
    }
    let group = Pid::from_child(child);
    let _ = kill_process_group(group, Signal::TERM);
    let _ = programs::ends_by(child, Instant::now() + LEAVE);
    let _ = kill_process_group(group, Signal::KILL); // what did not listen
    let _ = child.wait();
}

fn moment(time: &str) -> Option<Timestamp> {
    iso(time).and_then(|time| time.parse().ok())
}

/// Add what one repository has to say. A file that cannot be read is a line of this repository, and stops nothing else.
fn one(computer: &Computer, name: &str, routines: &[&Routine], all: &mut Overview) {
    let mut faults = Vec::new();
    let mut need = |kind, text: &str, since, next: String| {
        all.needs.push(Need { repo: name.into(), kind, text: plain_line(text), since, next: plain_line(&next), squad: None });
    };
    let paused = pause::on(computer, name);
    match pause::why(computer, name) {
        Ok(why) if why.is_empty() => {}
        Ok(why) => need(Kind::Paused, &format!("pulsar paused it: {why}"), pause::since(computer, name), format!("pulsar resume {name}")),
        Err(fault) => faults.push(plain_line(fault.first_line())),
    }

    if let Err(fault) = trouble::readable(computer, name) {
        faults.push(plain_line(fault.first_line()));
    }

    // GitHub's trouble is told by the age of the questions, and settings that wait have a next step of their own.
    let settings = trouble::under(computer, name, "settings");
    let github = trouble::under(computer, name, "github");
    let news = trouble::news_of(computer, name);
    for (text, since) in trouble::noted(computer, name) {
        let line = plain_line(&text);
        if let Some(key) = news.get(&text) {
            all.news.push(News { repo: name.into(), text: line, since: moment(&since), note: (key.clone(), since.clone()) });
        } else if line == settings {
            need(Kind::Settings, &line, moment(&since), format!("pulsar accept {name}"));
        } else if line != github {
            need(Kind::Stopped, &line, moment(&since), format!("pulsar status {name}"));
        }
    }

    let (mut on, mut constellations, mut at_work) = (0, 0, Vec::new());
    let mut stopped_squads = Vec::new();
    for routine in routines {
        let Some(constellation) = routine.constellation() else { continue };
        constellations += 1;
        on += usize::from(routine.enabled());
        let read =
            runs::last(computer, routine.id()).and_then(|_| Ok((state::stopped(computer, routine)?, runs::active(computer, routine)?)));
        match read {
            Ok((stopped, active)) => {
                if let Some(active) = active {
                    let waits = tables::text(&active, "waiting_for");
                    at_work.push(plain_line(&if waits.is_empty() { constellation.into() } else { format!("{constellation} (waits)") }));
                }
                if let Some((text, since)) = stopped.filter(|_| routine.enabled()) {
                    stopped_squads.push(Need {
                        repo: name.into(),
                        kind: Kind::Stopped,
                        text: plain_line(&text),
                        since: moment(&since),
                        next: plain_line(&format!("pulsar logs {}", routine.id())),
                        squad: Some(Squad { id: routine.id().into(), name: plain_line(constellation) }),
                    });
                }
            }
            Err(fault) => faults.push(plain_line(fault.first_line())),
        }
    }

    let (known, questions) = known::last(computer, name);
    for ask in &known.asks {
        let next = Some(tables::text(ask, "url")).filter(|url| !url.is_empty());
        let next = next.map_or_else(|| format!("pulsar status {name}"), str::to_string);
        need(Kind::Question, tables::text(ask, "title"), moment(tables::text(ask, "asked")), next);
    }

    let waits = agent::named("").and_then(|agent| limit::until(computer, &agent.account(computer, name)?));
    let waits_until = waits.unwrap_or_else(|fault| {
        faults.push(plain_line(fault.first_line()));
        None
    });
    all.needs.append(&mut stopped_squads);
    all.repos.push(Repo { name: name.into(), on, constellations, at_work, paused, waits_until, questions, faults });
}
