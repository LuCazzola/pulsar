//! `pulsar place`: what the person does once for each place, in a terminal. No agent session gets past [`mine`].
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::Read;
use std::time::Duration;

use base::{Computer, Fault, Result, fail};
use clap::{Args, Subcommand, ValueEnum};
use jobs::place::{self, Connect, Kind, Nickname, Person, Place, Private};
use jobs::reach::Way;
use jobs::there::There;
use jobs::{real, trial};
use rustix::termios::{LocalModes, OptionalActions, SpecialCodeIndex, Termios, tcgetattr, tcsetattr};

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
    /// Show the limits of a place, or change some of them: hours=12 gpus=2
    Limit {
        /// The nickname of the place
        name: String,
        #[arg(value_name = "NAME=VALUE")]
        limits: Vec<String>,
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
    let person = Terminal(computer);
    match action {
        Action::List => place::list(computer, &person),
        Action::Add(new) => add(computer, *new),
        Action::Test { name, gpus, image, real: false, .. } => trial::run(computer, &person, &read(computer, &name)?, gpus, &image),
        Action::Test { name, gpus, image, cut, wait, .. } => {
            let (cut, wait) = (Duration::from_secs(cut), Duration::from_secs(60 * wait));
            real_test(computer, &read(computer, &name)?, real::Options { gpus, image, cut, wait })
        }
        Action::Allow { name, project } => place::allow(computer, &person, &read(computer, &name)?, &project),
        Action::Limit { name, limits } => place::limit(computer, &person, &name, &limits),
        Action::Login { name } => login(computer, &read(computer, &name)?),
        Action::Remove { name } => place::remove(computer, &person, &name),
    }
}

fn mine() -> Result<()> {
    if base::computer::in_session_of_an_agent() || !crate::at_terminal() {
        return fail("this is for a person at a terminal: it opens a way to another computer");
    }
    Ok(())
}

/// The person who typed the command.
struct Terminal<'a>(&'a Computer);

impl Person for Terminal<'_> {
    fn tell(&self, line: String) {
        self.0.tell(line);
    }

    fn ask(&self, question: &str) -> Option<String> {
        crate::terminal::ask(question)
    }

    fn sign_in(&self, way: &Way) -> Result<bool> {
        way.sign_in()
    }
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

fn add(computer: &Computer, new: Add) -> Result<()> {
    let engine = new.engine.map(|engine| match engine {
        Engine::Bwrap => place::Engine::Bwrap,
        Engine::Docker => place::Engine::Docker,
        Engine::Podman => place::Engine::Podman,
        Engine::Apptainer => place::Engine::Apptainer,
    });
    let asked = Connect {
        name: new.name,
        projects: new.project,
        slurm: new.slurm,
        private: Private { ssh: new.ssh, folder: new.folder, account: new.account, partition: new.partition, qos: new.qos, hide: new.hide },
        engine,
        network: new.network,
        programs: new.programs,
        images: pairs(new.image, "--image")?,
        data: pairs(new.data, "--data")?,
        about: new.about,
        jobs: new.jobs,
        hours: new.hours,
    };
    place::add(computer, &Terminal(computer), asked, new.gpus)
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
    trial::look(&there)?;
    computer.tell(format!("{name} answers. Pulsar uses this login until it ends"));
    Ok(())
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
    options.image = trial::image_of(place, &options.image)?.to_string();
    trial::opens_network(computer, &Terminal(computer), place)?;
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
