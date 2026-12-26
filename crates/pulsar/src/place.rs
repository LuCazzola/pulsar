//! `pulsar place`: what the person does once for each place, in a terminal. No agent session gets past [`mine`].
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::time::Duration;

use base::text::plain_line;
use base::{Computer, Fault, Result, fail, files};
use clap::{Args, Subcommand, ValueEnum};
use jobs::names::{is_open, words_of};
use jobs::place::{self, Kind, New, NewBox, NewLimits, Nickname, Place, Private};
use jobs::reach::{Trouble, Way};
use jobs::store::State;
use jobs::there::{self, Seen, There};
use jobs::{real, step, store, trial};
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
    /// There, for pulsar alone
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
    let settings = New {
        kind: kind.name(),
        projects: new.project,
        about: new.about,
        private: Private { ssh: new.ssh, folder: new.folder, account: new.account, partition: new.partition, qos: new.qos, hide: new.hide },
        r#box: NewBox {
            kind: engine.unwrap_or(usual).name(),
            network: new.network,
            programs: new.programs,
            images: pairs(new.image, "--image")?,
        },
        data: pairs(new.data, "--data")?,
        limits: NewLimits {
            jobs: new.jobs,
            hours: new.hours,
            gpus: 1,
            gpu_hours_week: place::GPU_HOURS_WEEK,
            disk_gb: place::DISK_GB,
            result_gb: 2.0,
        },
    };
    let place = place::add(computer, &name, &settings)?;
    let place = careful(computer, &place, settings)?;
    computer.tell(format!("written: {}", place::file_of(computer, &name).display()));
    test(computer, &place, new.gpus, "")
}

/// Lower the limits of a new place to what its first look finds, and name each value that pulsar chose. A place that
/// does not answer keeps them.
fn careful(computer: &Computer, place: &Place, mut settings: New) -> Result<Place> {
    let there = There::new(computer, place);
    let signed = place.kind() == Kind::Here || there.way().sign_in()?;
    if let Some(seen) = signed.then(|| there.look().ok()).flatten() {
        // A cluster's login computer says nothing about the GPUs of its other computers.
        if seen.gpus.is_empty() && place.kind() != Kind::Slurm {
            settings.limits.gpus = 0;
        }
        let half = (seen.free_kb as f64 / 2e6).floor().max(1.0);
        settings.limits.disk_gb = settings.limits.disk_gb.min(half);
    }
    let limits = &settings.limits;
    computer.tell(format!(
        "limits: {} jobs, {} hours, {} GPUs, {} GPU hours a week, {} GB of disk. Change them in the file of the place",
        limits.jobs, limits.hours, limits.gpus, limits.gpu_hours_week, limits.disk_gb
    ));
    place::write(computer, place.name(), &settings)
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

/// Run the test job, and say what the box holds back.
fn test(computer: &Computer, place: &Place, gpus: usize, image: &str) -> Result<()> {
    let (name, there) = (place.name(), There::new(computer, place));
    if place.kind() != Kind::Here && !there.way().sign_in()? {
        return fail(format!(
            "ssh did not sign in to {name}. The file stays: run `pulsar place login {name}`, then `pulsar place test {name}`"
        ));
    }
    let seen = look(&there)?;
    if let Some(why) = there.unfit(&seen)? {
        return fail(format!("{name}: {why}"));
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
        let (facts, ready) = (there.facts(), there.is_ready());
        let state = match &facts.away {
            Some(away) if away.login => "needs a login".into(),
            Some(away) => format!("no answer since {}", away.since.chars().take(16).collect::<String>()),
            None if ready => "ready".into(),
            None => "not tested".to_string(),
        };
        let projects = if place.projects().is_empty() { "no project yet".into() } else { place.projects().join(", ") };
        let (kind, engine, jobs) = (place.kind().name(), place.engine().name(), store::active_at(computer, name.as_str()).len());
        computer.tell(format!("{name:<16} {kind:<6} {engine:<10} {state:<14} {jobs} jobs  for {projects}"));
        if facts.away.is_none() && !ready {
            facts.verdict.iter().filter(|(held, _)| !held).for_each(|(_, what)| computer.tell(format!("  FAIL  {what}")));
            computer.tell(format!("  run `pulsar place test {name}`"));
        }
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
