//! Who works on what, when several computers work on one project.
//!
//! A lock is a reference on the project itself, `refs/pulsar/locks/<name>`. Each change of it is a push that names the value it
//! replaces, so GitHub lets one computer win and tells the others. It points at a commit with no files, whose message says who
//! holds it. The holder gives a new sign every few minutes. A lock is over when this computer saw the same sign for [`LEASE`]
//! seconds.
//!
//! The runner does all of it. A session only asks, or is told no. The message is anybody's text: all of it that is shown is a
//! short plain name.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use base::text::{pattern, plain_line, random, slug};
use base::trouble::time;
use base::{Computer, Fault, Result, files, tables, trouble};
use jiff::Timestamp;
use regex::Regex;
use serde_json::{Value, json};

use crate::clock::{Moment, ages};
use crate::hands::{Hands, NotPushed, Tray};
use crate::identity::Identity;

const PLACE: &str = "refs/pulsar/locks/";
/// The holder gives a new sign after this many seconds.
const SIGN: f64 = 5.0 * 60.0;
/// A lock with the same sign for this many seconds is over.
const LEASE: f64 = 30.0 * 60.0;
/// One that nobody came back for in this many seconds is taken away.
const LEFT: f64 = 3.0 * 86400.0;

/// What a lock is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Name {
    Issue(u64),
    /// A pull request under review.
    Pull(u64),
    PlanRound,
    /// The repair of a red target branch: one agent does it, on all computers together.
    Repair,
    /// One session watches the others, on all computers together.
    Supervisor,
    /// No task: the computer whose id begins so looks whether GitHub takes locks.
    Trial(u32),
}

/// As the reference has it.
impl fmt::Display for Name {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Name::Issue(number) => write!(to, "issue-{number}"),
            Name::Pull(number) => write!(to, "pull-{number}"),
            Name::PlanRound => to.write_str("plan-round"),
            Name::Repair => to.write_str("repair"),
            Name::Supervisor => to.write_str("supervisor"),
            Name::Trial(computer) => write!(to, "doctor-{computer:08x}"),
        }
    }
}

impl FromStr for Name {
    type Err = Fault;

    fn from_str(text: &str) -> Result<Name> {
        let number = |kind: &str| text.strip_prefix(kind).and_then(|number| number.parse().ok());
        let name = number("issue-").map(Name::Issue).or_else(|| number("pull-").map(Name::Pull));
        let trial = || u32::from_str_radix(text.strip_prefix("doctor-")?, 16).ok().map(Name::Trial);
        let repair = || (text == "repair").then_some(Name::Repair);
        let supervisor = || (text == "supervisor").then_some(Name::Supervisor);
        let name = name.or_else(trial).or_else(repair).or_else(supervisor).unwrap_or(Name::PlanRound);
        // `issue-05` is another reference than `issue-5`.
        if name.to_string() == text { Ok(name) } else { Err(Fault::new(format!("`{}` names no lock", shown(text)))) }
    }
}

impl Name {
    /// In words.
    fn said(self) -> String {
        match self {
            Name::Issue(number) | Name::Pull(number) => format!("#{number}"),
            Name::PlanRound => "the planning round".into(),
            Name::Repair => "the repair of the target branch".into(),
            Name::Supervisor => "the supervisor of this repository".into(),
            Name::Trial(_) => "the trial of `pulsar doctor`".into(),
        }
    }
}

/// Why a lock is not ours.
#[derive(Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// Another agent has it, here or on another computer.
    Taken(String),
    /// It is not known who has it, so nobody may work on it.
    Unknown(Fault),
}

impl fmt::Display for NotTaken {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            NotTaken::Taken(why) => to.write_str(why),
            NotTaken::Unknown(fault) => fault.fmt(to),
        }
    }
}

impl From<Fault> for NotTaken {
    fn from(fault: Fault) -> NotTaken {
        NotTaken::Unknown(fault)
    }
}

/// What another agent works on now.
#[derive(Debug, PartialEq, Eq)]
pub struct Held {
    /// None for a reference that pulsar did not make.
    pub name: Option<Name>,
    /// Who has it, for a person.
    pub said: String,
    /// An agent of this computer has it.
    pub here: bool,
    /// The id of the agent that has it, as its computer wrote it.
    pub agent: String,
}

/// A lock, as GitHub has it.
struct Lock {
    sign: String,
    owner: String,
    /// The name of the holder's computer, "" when it is no plain one.
    computer: String,
    /// The login of the person whose computer it is, or "".
    person: String,
    /// For how many seconds this computer sees this same sign.
    age: f64,
}

/// The locks of one agent on this computer. It runs once at a time, so a lock in its name is its own, also after a crash.
pub struct Locks<'a> {
    computer: &'a Computer,
    repo: String,
    here: Identity,
    owner: String,
    /// Each with the sign that was given last.
    mine: BTreeMap<Name, String>,
    lost: BTreeSet<Name>,
    /// The line was cut in the push, so GitHub can have it.
    unsure: BTreeSet<Name>,
    /// When the last signs were given, in the time since the start of the computer.
    signed: f64,
    /// Those that still wait for their sign of this time.
    due: BTreeSet<Name>,
    clock: Box<dyn Fn() -> Result<Moment> + Send + 'a>,
}

impl<'a> Locks<'a> {
    /// Those of the agent with this id.
    pub fn of(computer: &'a Computer, repo: &str, agent: &str) -> Result<Locks<'a>> {
        Locks::with_clock(computer, repo, agent, Moment::now)
    }

    /// The same with another clock, for a test.
    pub fn with_clock(
        computer: &'a Computer,
        repo: &str,
        agent: &str,
        clock: impl Fn() -> Result<Moment> + Send + 'a,
    ) -> Result<Locks<'a>> {
        let here = Identity::here(computer)?;
        Ok(Locks {
            computer,
            repo: repo.into(),
            owner: format!("{}/{agent}", here.id),
            here,
            mine: BTreeMap::new(),
            lost: BTreeSet::new(),
            unsure: BTreeSet::new(),
            signed: clock()?.running,
            due: BTreeSet::new(),
            clock: Box::new(clock),
        })
    }

    /// The locks that this agent has, each with its last sign: a session that is cut goes on with them.
    pub fn mine(&self) -> &BTreeMap<Name, String> {
        &self.mine
    }

    /// What others work on now.
    pub fn held(&self, hands: &Hands) -> Result<Vec<Held>> {
        let all = self.listed(&hands.tray()?)?;
        let others = all.iter().filter(|(_, lock)| lock.owner != self.owner && lock.age < LEASE);
        let held = |(name, lock): (&String, &Lock)| {
            let known = name.parse::<Name>().ok();
            let what = known.map_or_else(|| format!("`{}`", shown(name)), Name::said);
            let agent = lock.owner.split_once('/').map(|(_, agent)| agent.to_string()).unwrap_or_default();
            Held { name: known, said: format!("{what} is taken by {}", self.whose(lock)), here: self.is_here(lock), agent }
        };
        Ok(others.map(held).collect())
    }

    /// How many other agents work now, on each computer. A squad runs its agents one after another, so each one is a squad.
    pub fn others(&self, hands: &Hands) -> Result<usize> {
        let all = self.listed(&hands.tray()?)?;
        let others = all.values().filter(|lock| lock.owner != self.owner && lock.age < LEASE);
        Ok(others.map(|lock| lock.owner.as_str()).collect::<BTreeSet<_>>().len())
    }

    /// Who works on what, for the control page: a computer of this person by its name, one of somebody else with their login.
    pub fn workers(&self, hands: &Hands) -> Result<BTreeMap<Name, String>> {
        let me = person(self.computer);
        let who = |lock: &Lock| {
            let person = Some(&lock.person).filter(|person| **person != me);
            let parts: Vec<&str> = person.into_iter().chain([&lock.computer]).map(String::as_str).filter(|part| !part.is_empty()).collect();
            if parts.is_empty() { "another computer".into() } else { parts.join(", ") }
        };
        let all = self.listed(&hands.tray()?)?;
        let now = all.iter().filter(|(_, lock)| lock.age < LEASE);
        Ok(now.filter_map(|(name, lock)| Some((name.parse().ok()?, who(lock)))).collect())
    }

    /// Take a lock, or give a new sign of it. Where GitHub takes no locks at all, the work goes on without: one computer alone
    /// works well so, and the control page tells it.
    pub fn take(&mut self, name: Name, hands: &Hands) -> Result<(), NotTaken> {
        let tray = hands.tray()?;
        let found = self.listed(&tray)?.remove(&name.to_string());
        let ours = found.as_ref().is_some_and(|lock| lock.owner == self.owner);
        if self.lost.contains(&name) || self.mine.contains_key(&name) && !ours {
            return Err(self.lose(name));
        }
        if let Some(lock) = found.as_ref().filter(|lock| !ours && lock.age < LEASE) {
            return Err(self.taken(name, Some(lock)));
        }
        let old = found.map(|lock| lock.sign).unwrap_or_default();
        match self.sign(name, &old, &tray) {
            Ok(sign) => self.keep(name, sign),
            Err(NotPushed::Moved) => match self.listed(&tray)?.remove(&name.to_string()) {
                // Somebody was faster, and GitHub says who.
                Some(lock) if lock.owner == self.owner => self.keep(name, lock.sign),
                _ if self.mine.contains_key(&name) => Err(self.lose(name)),
                other => Err(self.taken(name, other.as_ref())),
            },
            Err(NotPushed::Declined(why)) => {
                let said = format!("GitHub takes no locks here, so two computers can do one task twice. {why}");
                Ok(trouble::note(self.computer, &self.repo, "locks", &said, None)?)
            }
            Err(NotPushed::Failed(fault)) => {
                self.unsure.insert(name);
                Err(fault.into())
            }
        }
    }

    /// New signs, when it is time. `hands` is called only then. A holder that lost a lock hears it here, and stops. After any
    /// other fault the lock is ours until another one takes it, and a later call tries again.
    pub fn renew(&mut self, hands: impl FnOnce() -> Result<Hands>) -> Result<(), NotTaken> {
        if !self.is_time()? {
            return Ok(());
        }
        let hands = hands()?;
        let mut worst = Ok(());
        for name in std::mem::take(&mut self.due) {
            let done = self.take(name, &hands);
            // A lost lock counts more than a cut line.
            if matches!(done, Err(NotTaken::Taken(_))) || worst.is_ok() {
                worst = done;
            }
        }
        worst
    }

    /// The same for one lock, the next that is due, with `within` for the login and all calls after it: no call to GitHub
    /// starts later. One that got no sign is due again with the others.
    pub fn renew_one(&mut self, hands: impl FnOnce() -> Result<Hands>, within: Duration) -> Result<(), NotTaken> {
        if self.due.is_empty() && !self.is_time()? {
            return Ok(());
        }
        let Some(name) = self.due.pop_first().filter(|name| self.mine.contains_key(name)) else { return Ok(()) };
        let end = Instant::now() + within;
        self.take(name, &hands()?.until(end))
    }

    /// Whether new signs are due. Then each lock of ours waits for one.
    fn is_time(&mut self) -> Result<bool> {
        let now = (self.clock)()?.running;
        if self.mine.is_empty() || now - self.signed < SIGN {
            return Ok(false);
        }
        self.signed = now;
        self.due = self.mine.keys().copied().collect();
        Ok(true)
    }

    /// Whether a cut session may go on with the locks that it had: nobody took over what it worked on. Else the others are freed.
    pub fn still(&mut self, had: BTreeMap<Name, String>, hands: impl Fn() -> Result<Hands>) -> bool {
        self.mine = had;
        self.signed = f64::NEG_INFINITY;
        let _ = self.renew(&hands); // without an answer they are ours until another one takes them
        if !self.lost.is_empty() {
            let _ = self.free(&hands); // what stays is over after its time
        }
        self.lost.is_empty()
    }

    /// At the end of a session. What cannot be freed now is over after [`LEASE`].
    pub fn free(&mut self, hands: impl FnOnce() -> Result<Hands>) -> Result<()> {
        let mut names = std::mem::take(&mut self.unsure);
        names.extend(std::mem::take(&mut self.mine).into_keys());
        if names.is_empty() {
            return Ok(());
        }
        let hands = hands()?;
        let tray = hands.tray()?;
        let there = self.listed(&tray)?;
        // With the sign that GitHub has: the answer to our last push can be lost.
        let ours = there.iter().filter(|(name, lock)| lock.owner == self.owner && name.parse().is_ok_and(|name| names.contains(&name)));
        delete(&tray, ours)
    }

    /// Take away what a computer that never came back left.
    pub fn sweep(&self, hands: &Hands) -> Result<()> {
        let tray = hands.tray()?;
        delete(&tray, self.listed(&tray)?.iter().filter(|(_, lock)| lock.age > LEFT))
    }

    /// Each lock on GitHub, by its name.
    fn listed(&self, tray: &Tray) -> Result<BTreeMap<String, Lock>> {
        tray.fetch(&format!("+{PLACE}*:{PLACE}*"))?;
        let said = tray.git(&["for-each-ref", "--format=%(objectname) %(refname:lstrip=3) %(contents:subject)", PLACE])?;
        let line = |line: &str| -> Option<(String, String, Value)> {
            let mut parts = line.splitn(3, ' ');
            let (sign, name) = (parts.next()?, parts.next()?);
            Some((sign.into(), name.into(), serde_json::from_str(parts.next().unwrap_or("")).unwrap_or_default()))
        };
        let found: Vec<(String, String, Value)> = said.lines().filter_map(line).collect();
        let signs: Vec<(&str, &str)> = found.iter().map(|(sign, name, _)| (name.as_str(), sign.as_str())).collect();
        let ages = ages(self.computer, &self.repo, &self.clock, &signs)?;
        let lock = |((sign, name, note), age): ((String, String, Value), f64)| {
            let text = |key: &str| note[key].as_str().unwrap_or("").to_string();
            let plain = |key: &str| Some(text(key)).filter(|name| is_plain(name)).unwrap_or_default();
            (name, Lock { sign, owner: text("owner"), computer: plain("computer"), person: plain("person"), age })
        };
        Ok(found.into_iter().zip(ages).map(lock).collect())
    }

    /// The one change of a lock: from the sign `old` ("": there is none) to a new one of ours, which it gives.
    fn sign(&self, name: Name, old: &str, tray: &Tray) -> Result<String, NotPushed> {
        let made = || -> Result<String> {
            let person = person(self.computer);
            let at = time(Timestamp::now()); // for a person who looks. Nothing reads it
            let note = json!({"owner": self.owner, "computer": self.here.name, "at": at, "sign": random::<16>()?, "person": person});
            let empty = tray.git(&["hash-object", "-t", "tree", "-w", "/dev/null"])?;
            tray.git(&["-c", "user.name=pulsar", "-c", "user.email=pulsar@localhost", "commit-tree", "-m", &note.to_string(), &empty])
        };
        let sign = made().map_err(NotPushed::Failed)?;
        tray.push(&sign, &format!("{PLACE}{name}"), old)?;
        Ok(sign)
    }

    fn keep(&mut self, name: Name, sign: String) -> Result<(), NotTaken> {
        self.unsure.remove(&name);
        self.mine.insert(name, sign);
        Ok(trouble::note(self.computer, &self.repo, "locks", "", None)?)
    }

    fn lose(&mut self, name: Name) -> NotTaken {
        self.mine.remove(&name);
        self.lost.insert(name);
        NotTaken::Taken(format!(
            "{} went to another agent, because this one gave no sign for a while. Leave it, and take the next one",
            name.said()
        ))
    }

    fn taken(&self, name: Name, by: Option<&Lock>) -> NotTaken {
        let who = by.map_or_else(|| "another agent at this moment".into(), |lock| self.whose(lock));
        NotTaken::Taken(format!("{} is taken by {who}. Take the next one", name.said()))
    }

    fn is_here(&self, lock: &Lock) -> bool {
        lock.owner.split_once('/').is_some_and(|(id, _)| id == self.here.id)
    }

    /// Who holds a lock, in words.
    fn whose(&self, lock: &Lock) -> String {
        match lock.owner.split_once('/') {
            Some((id, agent)) if id == self.here.id => {
                format!("another agent of this computer ({})", slug(agent).chars().take(60).collect::<String>())
            }
            _ if lock.computer.is_empty() => "another computer".into(),
            _ => format!("another computer ({})", lock.computer),
        }
    }
}

/// Whether GitHub keeps a lock: one that no task has is taken and freed for real.
pub fn trial(computer: &Computer, repo: &str, hands: impl Fn() -> Result<Hands>) -> Result<bool, NotTaken> {
    let mut locks = Locks::of(computer, repo, "doctor")?;
    let name = Name::Trial(locks.here.id.get(..8).and_then(|start| u32::from_str_radix(start, 16).ok()).unwrap_or(0));
    locks.take(name, &hands()?)?;
    let kept = locks.mine.contains_key(&name);
    locks.free(hands)?;
    Ok(kept)
}

/// The login of the person of this computer, "" when the control page is not set up here.
fn person(computer: &Computer) -> String {
    let page = files::note(&computer.config.join("page.json"));
    tables::text(&page, "state_repo").split('/').next().unwrap_or("").into()
}

/// Take locks away. One that changed at this moment stays. One that cannot go keeps no other, and the first fault is told.
fn delete<'l>(tray: &Tray, locks: impl Iterator<Item = (&'l String, &'l Lock)>) -> Result<()> {
    let mut first = Ok(());
    for (name, lock) in locks {
        let done = match tray.push("", &format!("{PLACE}{name}"), &lock.sign) {
            Ok(()) | Err(NotPushed::Moved) => Ok(()),
            Err(NotPushed::Declined(why)) => Err(Fault::new(why)),
            Err(NotPushed::Failed(fault)) => Err(fault),
        };
        first = first.and(done);
    }
    first
}

/// Whether a name of a computer can be shown as it is.
fn is_plain(name: &str) -> bool {
    static PLAIN: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\w[\w .-]{0,39}$"));
    PLAIN.is_match(name)
}

/// The name of a reference that anybody can have made.
fn shown(name: &str) -> String {
    plain_line(name).replace('`', "?").chars().take(60).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_name_is_read_as_it_is_written() {
        for name in [Name::Issue(5), Name::Pull(7), Name::PlanRound, Name::Repair, Name::Supervisor, Name::Trial(0xab)] {
            assert_eq!(name.to_string().parse::<Name>().ok(), Some(name));
        }
        for wrong in ["", "supervisor-2", "Supervisor", "issue-05", "x"] {
            assert!(wrong.parse::<Name>().is_err(), "{wrong}");
        }
    }
}
