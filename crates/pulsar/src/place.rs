//! `pulsar place`: what the person does once for each place, in a terminal. No agent session gets past [`mine`].
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::time::Duration;

use base::text::plain_line;
use base::{Computer, Fault, Result, fail, files};
use clap::{Args, Subcommand, ValueEnum};
use jobs::names::{is_open, words_of};
use jobs::place::{self, Kind, New, NewBox, NewLimits, Nickname, Place, Private, Share};
use jobs::reach::{Trouble, Way};
use jobs::store::State;
use jobs::there::{self, Seen, There};
use jobs::{choose, real, step, store, trial};
use rustix::termios::{LocalModes, OptionalActions, SpecialCodeIndex, Termios, tcgetattr, tcsetattr};

/// Between two looks at the test, from the first to the longest. A cluster is asked once a minute.
const LOOKS: [Duration; 2] = [Duration::from_millis(100), Duration::from_secs(2)];
const CLUSTER_LOOK: Duration = Duration::from_secs(60);
const CTRL_C: u8 = 3;

#[derive(Subcommand)]
pub enum Action {
    /// Each place: ready, needs a login, or what is wrong
    List,
    /// Connect a computer or a cluster, and test its box
    Add(Box<Add>),
    /// Test the box again
    Test {
        /// The nickname, the only name that agents see
        name: String,
        /// Test with so many GPUs
        #[arg(long, default_value_t = 0)]
        gpus: usize,
        /// Test with this image, not the first one
        #[arg(long, default_value = "")]
        image: String,
        /// Also run real jobs: to a result, with a cut line, with a stop. It prints a report to paste
        #[arg(long)]
        real: bool,
        /// With --real: the seconds for which the line is cut
        #[arg(long, default_value_t = 30, requires = "real", value_parser = clap::value_parser!(u64).range(1..=600))]
        cut: u64,
        /// With --real: the minutes that each job may wait for its turn
        #[arg(long, default_value_t = 60, requires = "real", value_parser = clap::value_parser!(u64).range(1..=10_000))]
        wait: u64,
    },
    /// Let one repository use a place, and say how much of it
    Allow {
        /// The nickname of the place
        name: String,
        /// The repository, as owner/name
        project: String,
    },
    /// Sign in: ssh asks its questions here
    Login { name: String },
    /// Forget a place, and close the connection. What lies there stays
    Remove { name: String },
}

#[derive(Clone, Copy, ValueEnum)]
enum Engine {
    Bwrap,
    Docker,
    Podman,
    Apptainer,
}

#[derive(Args)]
pub struct Add {
    /// The nickname, the only name that agents see
    name: String,
    /// A repository whose agents may use it; repeat for more
    #[arg(long, value_name = "OWNER/NAME")]
    project: Vec<String>,
    /// A Host of your ~/.ssh/config; without it, the place is this computer
    #[arg(long, value_name = "HOST", default_value = "")]
    ssh: String,
    /// That host is the login computer of a Slurm cluster
    #[arg(long)]
    slurm: bool,
    /// There, for pulsar alone. ~/pulsar-jobs when left out
    #[arg(long, default_value = "")]
    folder: String,
    #[arg(long, default_value = "")]
    account: String,
    #[arg(long, default_value = "")]
    partition: String,
    #[arg(long, default_value = "")]
    qos: String,
    /// One more word that no agent reads
    #[arg(long, value_name = "WORD")]
    hide: Vec<String>,
    /// One line for the agents, with no private name in it
    #[arg(long, default_value = "")]
    about: String,
    #[arg(long = "box", value_name = "KIND")]
    engine: Option<Engine>,
    /// Let jobs reach the network
    #[arg(long)]
    network: bool,
    #[arg(long, value_name = "NAME=PINNED")]
    image: Vec<String>,
    #[arg(long, value_name = "NAME=PATH")]
    data: Vec<String>,
    /// For bwrap: a folder with programs that jobs may use
    #[arg(long, value_name = "PATH")]
    programs: Vec<String>,
    /// At the same time
    #[arg(long, default_value_t = 1)]
    jobs: u32,
    /// The most for one job
    #[arg(long, default_value_t = 24.0)]
    hours: f64,
    /// Test with so many GPUs
    #[arg(long, default_value_t = 0)]
    gpus: usize,
}

pub fn place(computer: &Computer, action: Action) -> Result<()> {
    if !matches!(action, Action::List) {
        mine()?;
    }
    match action {
        Action::List => list(computer),
        Action::Add(new) => add(computer, *new),
        Action::Test { name, gpus, image, real: false, .. } => test(computer, &read(computer, &name)?, gpus, &image),
        Action::Test { name, gpus, image, cut, wait, .. } => {
            let (cut, wait) = (Duration::from_secs(cut), Duration::from_secs(60 * wait));
            real_test(computer, &read(computer, &name)?, real::Options { gpus, image, cut, wait })
        }
        Action::Allow { name, project } => allow(computer, &read(computer, &name)?, &project),
        Action::Login { name } => login(computer, &read(computer, &name)?),
        Action::Remove { name } => remove(computer, &name),
    }
}

fn mine() -> Result<()> {
    if base::computer::in_session_of_an_agent() || !crate::at_terminal() {
        return fail("this is for a person at a terminal: it opens a way to another computer");
    }
    Ok(())
}

fn read(computer: &Computer, name: &str) -> Result<Place> {
    Place::read(computer, &Nickname::new(name)?)
}

/// `<short name>=<value>` of each use of an option.
fn pairs(given: Vec<String>, option: &str) -> Result<BTreeMap<String, String>> {
    let pair = |one: String| match one.split_once('=') {
        Some((name, value)) if !name.is_empty() && !value.is_empty() => Ok((name.to_string(), value.to_string())),
        _ => fail(format!("`{option} {one}`: write {option} <short name>=<value>")),
    };
    given.into_iter().map(pair).collect()
}

/// Write the file, sign in, look, and test the box.
fn add(computer: &Computer, new: Add) -> Result<()> {
    let name = Nickname::new(&new.name)?;
    place::is_free(computer, &name)?;
    if let Some(wrong) = new.project.iter().find(|project| !place::is_repository(project)) {
        return fail(format!("`--project {}`: write owner/name", plain_line(wrong)));
    }
    if new.jobs == 0 || new.hours <= 0.0 || !new.hours.is_finite() {
        return fail("`--jobs` and `--hours` must be above 0");
    }
    let kind = match () {
        () if new.slurm => Kind::Slurm,
        () if !new.ssh.is_empty() => Kind::Ssh,
        () => Kind::Here,
    };
    let engine = new.engine.map(|engine| match engine {
        Engine::Bwrap => place::Engine::Bwrap,
        Engine::Docker => place::Engine::Docker,
        Engine::Podman => place::Engine::Podman,
        Engine::Apptainer => place::Engine::Apptainer,
    });
    let usual = match kind {
        Kind::Slurm => place::Engine::Apptainer,
        _ if !new.image.is_empty() => place::Engine::Docker,
        _ => place::Engine::Bwrap,
    };
    let mut folder = new.folder;
    if folder.is_empty() && kind != Kind::Here {
        folder = NEUTRAL.into();
        computer.tell(format!("its jobs go to {NEUTRAL} there: `--folder` names another"));
    }
    let settings = New {
        kind: kind.name(),
        shares: BTreeMap::new(),
        about: new.about,
        private: Private { ssh: new.ssh, folder, account: new.account, partition: new.partition, qos: new.qos, hide: new.hide },
        r#box: NewBox {
            kind: engine.unwrap_or(usual).name(),
            network: new.network,
            programs: new.programs,
            images: pairs(new.image, "--image")?,
        },
        data: pairs(new.data, "--data")?,
        limits: NewLimits { jobs: new.jobs, hours: new.hours, ..careful_limits(kind, None) },
    };
    let place = place::add(computer, &name, &settings)?;
    let place = careful(computer, &place, settings, &new.project)?;
    computer.tell(format!("written: {}", place::file_of(computer, &name).display()));
    test(computer, &place, new.gpus, "")
}

/// What a place gets for each limit that the person did not give: from what the last look found, so that no job fills
/// the machine.
fn careful_limits(kind: Kind, seen: Option<&Seen>) -> NewLimits {
    // A cluster's login computer says nothing about the GPUs of its other computers.
    let none = kind != Kind::Slurm && seen.is_some_and(|seen| seen.gpus.is_empty());
    let half = seen.map_or(place::DISK_GB, |seen| (seen.free_kb as f64 / 2e6).floor().max(1.0));
    NewLimits {
        jobs: 1,
        hours: 24.0,
        gpus: if none { 0 } else { 1 },
        gpu_hours_week: place::GPU_HOURS_WEEK,
        disk_gb: place::DISK_GB.min(half),
        result_gb: 2.0,
    }
}

/// Lower the limits of a new place to what its first look finds, name each value that pulsar chose, and give each named
/// repository the whole of the place: the person typed its name. A place that does not answer keeps the limits.
fn careful(computer: &Computer, place: &Place, mut settings: New, projects: &[String]) -> Result<Place> {
    let there = There::new(computer, place);
    let signed = place.kind() == Kind::Here || there.way().sign_in()?;
    if let Some(seen) = signed.then(|| there.look().ok()).flatten() {
        let NewLimits { jobs, hours, .. } = settings.limits;
        settings.limits = NewLimits { jobs, hours, ..careful_limits(place.kind(), Some(&seen)) };
    }
    let limits = &settings.limits;
    let whole = Share { jobs: f64::from(limits.jobs), gpu_hours_week: limits.gpu_hours_week };
    settings.shares = projects.iter().map(|project| (project.clone(), whole)).collect();
    computer.tell(format!(
        "limits: {} jobs, {} hours, {} GPUs, {} GPU hours a week, {} GB of disk. Change them in the file of the place",
        limits.jobs, limits.hours, limits.gpus, limits.gpu_hours_week, limits.disk_gb
    ));
    place::write(computer, place.name(), &settings)
}

/// A number that the person types, or the offered one for Enter. A terminal that closes gives no answer.
fn number(question: &str, offered: f64, above_zero: bool) -> Result<f64> {
    let Some(typed) = crate::terminal::ask(&format!("{question} [{offered}]: ")) else {
        return fail("no answer: nothing changed");
    };
    if typed.is_empty() {
        return Ok(offered);
    }
    let good = |value: &f64| value.is_finite() && *value >= 0.0 && (!above_zero || *value > 0.0);
    typed.parse().ok().filter(good).map_or_else(
        || fail(format!("`{}` is no number {}: nothing changed", plain_line(&typed), if above_zero { "above 0" } else { "from 0 on" })),
        Ok,
    )
}

/// Ask for the limits that the place lacks, then for the share of one repository, and write both.
fn allow(computer: &Computer, place: &Place, project: &str) -> Result<()> {
    if !place::is_repository(project) {
        return fail(format!("`{}` is no repository: write owner/name", plain_line(project)));
    }
    let name = place.name();
    let offered = careful_limits(place.kind(), There::new(computer, place).facts().seen.as_ref());
    let mut limits = Vec::new();
    for &lack in place.lacks() {
        let (value, above_zero) = match lack {
            "jobs" => (f64::from(offered.jobs), true),
            "hours" => (offered.hours, true),
            "gpus" => (f64::from(offered.gpus), false),
            "gpu_hours_week" => (offered.gpu_hours_week, false),
            _ => (offered.disk_gb, true),
        };
        limits.push((lack, number(&format!("{name} has no limit `{lack}`"), value, above_zero)?));
    }
    let of_place = |limit: &str, known: f64| limits.iter().find(|(one, _)| *one == limit).map_or(known, |(_, value)| *value);
    let before = place.share(project).unwrap_or_else(|| Share {
        jobs: of_place("jobs", place.limits().jobs),
        gpu_hours_week: of_place("gpu_hours_week", place.limits().gpu_hours_week),
    });
    let share = Share {
        jobs: number(&format!("Jobs of {project} at the same time"), before.jobs, true)?,
        gpu_hours_week: number(&format!("GPU hours of {project} in 7 days, 0 for none"), before.gpu_hours_week, false)?,
    };
    place::allow(computer, name, &limits, project, share)?;
    computer.tell(format!("{project} may use {name}: {} jobs at the same time, {} GPU hours in 7 days", share.jobs, share.gpu_hours_week));
    Ok(())
}

/// A job at a place with `network = true` can send away what it reads. So the person types the nickname again, once for
/// each form of the file, before any job goes there.
fn opens_network(computer: &Computer, place: &Place) -> Result<()> {
    let (name, there) = (place.name(), There::new(computer, place));
    if !place.network() || there.facts().shared.as_deref() == Some(place.digest()) {
        return Ok(());
    }
    computer.tell(format!(
        "{name} gives its jobs the network. A job can then send away its code, its results and each data folder of the file, \
         and reach other computers in the network of the place."
    ));
    if crate::terminal::ask(&format!("Type {name} to allow that: ")).as_deref() != Some(name.as_str()) {
        return fail(format!("{name} takes no job: its network is not allowed. Set `network = false`, or run `pulsar place test {name}`"));
    }
    there.note(|facts| facts.shared = Some(place.digest().into()))
}

fn login(computer: &Computer, place: &Place) -> Result<()> {
    let (name, there) = (place.name(), There::new(computer, place));
    if place.kind() == Kind::Here {
        return fail(format!("{name} is this computer: it needs no login"));
    }
    if !there.way().sign_in()? {
        return fail(format!(
            "ssh did not sign in. When the place gives short-lived logins, get one the way its owner says, then run `pulsar place login {name}` again"
        ));
    }
    look(&there)?;
    computer.tell(format!("{name} answers. Pulsar uses this login until it ends"));
    Ok(())
}

/// Look at the place. The person reads here what ssh itself said.
fn look(there: &There) -> Result<Seen> {
    let name = there.place().name();
    there.look().map_err(|trouble| match trouble {
        Trouble::Away(away) => {
            let next = if away.login { format!(". Run `pulsar place login {name}`") } else { String::new() };
            let said: String = away.said.trim().lines().map(|line| format!("\n{}", plain_line(line))).collect();
            Fault::new(format!("{name}: {}{next}{said}", away.why))
        }
        trouble => Fault::new(format!("{name}: {trouble}")),
    })
}

/// The image that was named, or the first one of the file. "" for a place with none.
fn image_of<'a>(place: &'a Place, image: &'a str) -> Result<&'a str> {
    let images: Vec<&str> = place.images().keys().map(String::as_str).collect();
    if !image.is_empty() && !images.contains(&image) {
        let known = if images.is_empty() { "none".into() } else { images.join(", ") };
        return fail(format!("no image `{image}` in the file: {known}"));
    }
    Ok(if image.is_empty() { images.first().copied().unwrap_or("") } else { image })
}

/// The terminal gives Ctrl-C as a key while this lives. As a signal it would end the program, and leave a job running.
struct Keys(Termios);

impl Keys {
    fn new() -> Result<Keys> {
        let set = || {
            let before = tcgetattr(std::io::stdin())?;
            let mut now = before.clone();
            now.local_modes -= LocalModes::ECHO | LocalModes::ICANON | LocalModes::ISIG;
            // A read gives what is there, and waits for nothing.
            now.special_codes[SpecialCodeIndex::VMIN] = 0;
            now.special_codes[SpecialCodeIndex::VTIME] = 0;
            tcsetattr(std::io::stdin(), OptionalActions::Now, &now)?;
            Ok(Keys(before))
        };
        set().map_err(|error: rustix::io::Errno| Fault::new(format!("the terminal cannot be set: {error}")))
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        let _ = tcsetattr(std::io::stdin(), OptionalActions::Now, &self.0); // a terminal that is gone needs nothing
    }
}

struct AtTerminal<'a> {
    computer: &'a Computer,
    keys: RefCell<Option<Keys>>,
    presses: Cell<u32>,
}

impl real::Person for AtTerminal<'_> {
    fn tell(&self, line: String) {
        self.computer.tell(line);
    }

    fn presses(&self) -> u32 {
        let mut typed = [0; 64];
        if self.keys.borrow().is_some() {
            let count = std::io::stdin().lock().read(&mut typed).unwrap_or(0);
            let pressed = typed[..count].iter().filter(|key| **key == CTRL_C).count();
            self.presses.set(self.presses.get() + u32::try_from(pressed).unwrap_or(0));
        }
        self.presses.get()
    }

    fn sign_in(&self, way: &Way) -> Result<bool> {
        self.presses(); // what was typed so far is not for `ssh`
        self.keys.replace(None);
        let signed = way.sign_in();
        self.keys.replace(Some(Keys::new()?));
        signed
    }
}

/// All steps of the real test, and the report that the person pastes.
fn real_test(computer: &Computer, place: &Place, mut options: real::Options) -> Result<()> {
    options.image = image_of(place, &options.image)?.to_string();
    opens_network(computer, place)?;
    let there = There::new(computer, place);
    let report = {
        let person = AtTerminal { computer, keys: RefCell::new(Some(Keys::new()?)), presses: Cell::new(0) };
        real::run(&there, &person, &options)
    };
    computer.tell(format!("\n--- report ---\n{}--- end of report ---", report.text()));
    if !report.passed() {
        return fail(format!("{} did not pass the real test", place.name()));
    }
    Ok(())
}

/// The folder of the jobs at another computer that got none: its name says nothing of the person.
const NEUTRAL: &str = "~/pulsar-jobs";

/// Run the test job, and say what the box holds back.
fn test(computer: &Computer, place: &Place, gpus: usize, image: &str) -> Result<()> {
    let (name, there) = (place.name(), There::new(computer, place));
    opens_network(computer, place)?;
    if place.kind() != Kind::Here && !there.way().sign_in()? {
        return fail(format!(
            "ssh did not sign in to {name}. The file stays: run `pulsar place login {name}`, then `pulsar place test {name}`"
        ));
    }
    let seen = look(&there)?;
    if let Some(why) = there.unfit(&seen)? {
        return fail(format!("{name}: {why}"));
    }
    let top = there.top();
    let whole = top.strip_prefix('~').map_or_else(|| top.clone(), |rest| format!("{}{rest}", seen.home));
    if !seen.user.is_empty() && whole.contains(&seen.user) {
        computer.tell(
            "the path of the folder for its jobs holds the name of the user there, and a job can read that path. \
             A folder that does not name them is set with `--folder`",
        );
    }
    let open: Vec<String> = words_of(computer, place, Some(&seen), &[]).into_iter().filter(|word| is_open(word)).collect();
    if !open.is_empty() {
        computer.tell(format!("these private words are too short or too usual to hide: {}", open.join(", ")));
    }
    let image = image_of(place, image)?;
    let mut job = trial::begin(&there, &seen, gpus, image)?;
    let waits = ". It waits in the queue of the cluster: Ctrl-C leaves it to the timer, and `pulsar place list` shows the result";
    computer.tell(format!("the test {} is on its way{}", job.id, if place.kind() == Kind::Slurm { waits } else { "" }));
    let [mut pause, longest] = LOOKS;
    while job.state.is_active() {
        let now = step::pass_over(computer, &job.id)?;
        if now.note != job.note && now.state.is_active() {
            let note = if now.note.is_empty() { String::new() } else { format!(": {}", now.note) };
            computer.tell(format!("  {}{note}", now.state.name()));
        }
        job = now;
        if job.state.is_active() {
            std::thread::sleep(if place.kind() == Kind::Slurm { CLUSTER_LOOK } else { pause });
            pause = (pause * 2).min(longest);
        }
    }
    for (held, what) in there.facts().verdict {
        computer.tell(format!("{}  {what}", if held { "pass" } else { "FAIL" }));
    }
    if job.state != State::Done || !there.is_ready() {
        return fail(format!("{name} takes no job. The log: `pulsar job log {}`", job.id));
    }
    computer.tell(format!("{name} is ready"));
    Ok(())
}

fn list(computer: &Computer) -> Result<()> {
    let (good, bad) = place::every(computer);
    for place in &good {
        let (name, there) = (place.name(), There::new(computer, place));
        let (facts, ready, closed) = (there.facts(), there.is_ready(), there.closed_because());
        let state = match &facts.away {
            Some(away) if away.login => "needs a login".into(),
            Some(away) => format!("no answer since {}", away.since.chars().take(16).collect::<String>()),
            None if closed.is_none() => "ready".into(),
            None if ready => "takes no job".into(),
            None => "not tested".to_string(),
        };
        let allowed: Vec<&str> = place.shares().keys().map(String::as_str).collect();
        let projects = if allowed.is_empty() { "no project yet".into() } else { allowed.join(", ") };
        let (kind, engine, jobs) = (place.kind().name(), place.engine().name(), store::active_at(computer, name.as_str()).len());
        computer.tell(format!("{name:<16} {kind:<6} {engine:<10} {state:<14} {jobs} jobs  for {projects}"));
        if facts.away.is_none() && !ready {
            facts.verdict.iter().filter(|(held, _)| !held).for_each(|(_, what)| computer.tell(format!("  FAIL  {what}")));
            computer.tell(format!("  run `pulsar place test {name}`"));
        } else if let Some(why) = closed.filter(|_| ready) {
            computer.tell(format!("  {why}"));
        }
        for (project, share) in place.shares() {
            let used = choose::gpu_hours(&there, Some(project));
            computer.tell(format!(
                "  {project}: {} jobs at the same time, {used:.1} of {} GPU hours in the last 7 days",
                share.jobs, share.gpu_hours_week
            ));
        }
        for project in place.unallowed() {
            computer.tell(format!("  {project} takes nothing from it: run `pulsar place allow {name} {project}`"));
        }
    }
    for damaged in store::all(computer).1 {
        computer.tell(format!("{damaged}. No place takes a job until then. The state: {}", computer.state.display()));
    }
    for (name, why) in &bad {
        computer.tell(format!("{:<16} NOT USED: {why}", plain_line(name)));
    }
    if good.is_empty() && bad.is_empty() {
        computer.tell("no place yet: `pulsar place add <nickname>`");
    }
    Ok(())
}

fn remove(computer: &Computer, name: &str) -> Result<()> {
    let known: BTreeSet<Nickname> = place::names(computer).0.into_iter().collect();
    let Some(name) = Nickname::new(name).ok().filter(|name| known.contains(name)) else {
        return fail(format!("no place `{name}` here"));
    };
    let busy: Vec<String> = store::active_at(computer, name.as_str()).into_iter().map(|job| job.id).collect();
    if !busy.is_empty() {
        return fail(format!("jobs are there: {}. Stop them first with `pulsar job stop <id>`", busy.join(", ")));
    }
    if let Ok(place) = Place::read(computer, &name) {
        There::new(computer, &place).way().sign_out(); // a file with a fault goes too
    }
    files::remove(&place::file_of(computer, &name))?;
    there::forget(computer, &name)?;
    computer.tell(format!("{name} is removed. Files that jobs left there stay"));
    Ok(())
}
