//! This computer as the program finds it: where the files of pulsar are, and where its words go.
use std::fs;
use std::io::{IsTerminal, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use rustix::fs::Mode;

use crate::systemd::Systemd;
use crate::{Fault, Result};

/// The umask that this program started with: that of the person's shell. Only [`Computer::keep_private`] notes it, the first
/// time, so no later look can take the closed one for it.
static PERSONS: OnceLock<Mode> = OnceLock::new();

/// The rights that the person's shell gives a new file. Their own files get them, such as those of a checkout. No setting
/// and no text makes one.
#[derive(Clone, Copy)]
pub struct PersonsUmask(Mode);

impl PersonsUmask {
    pub fn of_this_start() -> PersonsUmask {
        // With no note, nothing closed the umask yet: a look is a set and a set back.
        PersonsUmask(*PERSONS.get_or_init(|| {
            let now = rustix::process::umask(Mode::from_raw_mode(0o077));
            rustix::process::umask(now);
            now
        }))
    }

    /// The mask as a number, for a program that sets it for itself.
    pub fn bits(self) -> u32 {
        self.0.as_raw_mode()
    }

    /// Do one thing with the person's umask, such as to write in their checkout or to start a program that needs it. It
    /// holds for each thread of this program meanwhile: the state and the settings stay closed by their folders.
    pub fn lend<T>(self, act: impl FnOnce() -> T) -> T {
        let before = rustix::process::umask(self.0);
        let done = act();
        rustix::process::umask(before);
        done
    }
}

pub struct Computer {
    pub home: PathBuf,
    /// What pulsar keeps: routines, records, clones, locks.
    pub state: PathBuf,
    /// The person's own files: the app's key, the team, and the settings of this computer.
    pub config: PathBuf,
    pub timer: Systemd,
    /// Waits between two tries of a fetch, in seconds.
    pub fetch_retries: Vec<u64>,
    /// Whether the words for the person go to standard error, because standard output is for a program.
    aside: AtomicBool,
    /// Whether nobody hears them.
    hushed: AtomicBool,
    /// Who gets each line as soon as it is told, in place of a terminal.
    hear: Option<Hear>,
    /// How a line looks at a terminal. Without it, and everywhere else, a line goes out as it is.
    look: OnceLock<fn(&str) -> String>,
    /// The lines that a listener has not taken yet. None: nobody listens, and they go out.
    heard: Mutex<Option<Vec<Said>>>,
    /// Nothing may wait for GitHub: what reads the default branch takes it as the last fetch left it.
    pub as_fetched: bool,
}

/// A line for the person, as a listener gets it.
#[derive(Debug)]
pub struct Said {
    pub line: String,
    /// It tells of a fault.
    pub fault: bool,
}

/// Who gets the lines of a [`Computer`], from any of its threads.
pub type Hear = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

/// A variable of the environment that is set and not empty.
pub fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// Whether this process belongs to an agent's session.
pub fn in_session_of_an_agent() -> bool {
    variable("PULSAR_CAN").is_some()
}

impl Computer {
    pub fn here() -> Result<Computer> {
        let home = std::env::home_dir().filter(|home| home.is_absolute()).ok_or_else(|| Fault::new("HOME names no folder"))?;
        let retries = std::env::var("PULSAR_FETCH_RETRIES").unwrap_or_else(|_| "2,5,15".into());
        Ok(Computer::at(
            &home,
            variable("PULSAR_HOME").map_or_else(|| home.join(".local/share/pulsar"), PathBuf::from),
            variable("PULSAR_CONFIG").map_or_else(|| home.join(".config/pulsar"), PathBuf::from),
            Systemd {
                units: variable("PULSAR_UNIT_DIR").map_or_else(|| home.join(".config/systemd/user"), PathBuf::from),
                live: variable("PULSAR_NO_SYSTEMCTL").as_deref() != Some("1"),
            },
            retries.split(',').filter_map(|seconds| seconds.trim().parse().ok()).collect(),
        ))
    }

    pub fn at(home: &Path, state: PathBuf, config: PathBuf, timer: Systemd, fetch_retries: Vec<u64>) -> Computer {
        let (aside, hushed) = (AtomicBool::new(false), AtomicBool::new(false));
        let (home, look, heard) = (home.into(), OnceLock::new(), Mutex::new(None));
        Computer { home, state, config, timer, fetch_retries, aside, hushed, hear: None, look, heard, as_fetched: false }
    }

    /// The same computer for one act that must not wait for GitHub, with words of its own that another thread does not hush.
    pub fn without_github(&self) -> Computer {
        let mut copy = self.apart();
        copy.as_fetched = true;
        copy
    }

    /// The same computer with words of its own, for an act beside others: its listener gets its lines alone.
    pub fn apart(&self) -> Computer {
        let timer = Systemd { units: self.timer.units.clone(), live: self.timer.live };
        Computer::at(&self.home, self.state.clone(), self.config.clone(), timer, self.fetch_retries.clone())
    }

    /// From now on each line goes to `hear` as soon as it is told, and to no terminal: for an act that a screen follows.
    pub fn tell_to(&mut self, hear: Hear) {
        self.hear = Some(hear);
    }

    /// The state and the keys are this person's alone, whatever umask the shell or the timer has.
    pub fn keep_private(&self) {
        let before = rustix::process::umask(Mode::from_raw_mode(0o077));
        PERSONS.get_or_init(|| before);
        for folder in [&self.state, &self.config] {
            if let Ok(about) = fs::symlink_metadata(folder)
                && about.is_dir()
                && about.permissions().mode() & 0o077 != 0
            {
                let _ = fs::set_permissions(folder, fs::Permissions::from_mode(0o700)); // a folder of somebody else stays as it is
            }
        }
    }

    /// The program that a timer starts: a link that an update moves in one step.
    pub fn installed(&self) -> PathBuf {
        self.state.join("bin/pulsar")
    }

    /// The file of this program, as an agent's session names it: an update moves the link, and a session that runs keeps the
    /// version that it started with. An install removes no version that a process runs.
    pub fn running(&self) -> Result<PathBuf> {
        std::env::current_exe().map_err(|error| Fault::new(format!("the program does not find itself: {error}")))
    }

    /// This program by its stable name when it is the installed one, which tells whether it is that.
    pub fn program(&self) -> Result<PathBuf> {
        let own = self.running()?;
        let installed = self.installed();
        let ours = installed.parent().and_then(|folder| folder.canonicalize().ok()).is_some_and(|folder| own.starts_with(folder));
        Ok(if ours { installed } else { own })
    }

    /// `~/x` with the home folder in it.
    pub fn full(&self, path: &str) -> PathBuf {
        match path.strip_prefix('~') {
            Some("") => self.home.clone(),
            Some(rest) if rest.starts_with('/') => self.home.join(rest.trim_start_matches('/')),
            _ => path.into(),
        }
    }

    /// From now on standard output is for a program, and the words for the person go to standard error.
    pub fn talk_aside(&self) {
        self.aside.store(true, Ordering::Relaxed);
    }

    /// From now on each line has this look where a terminal shows it. The first look stays.
    pub fn dress(&self, look: fn(&str) -> String) {
        let _ = self.look.set(look);
    }

    /// Nobody may read it any more, as in `pulsar list | head`: that is no fault.
    fn say(&self, mut to: impl Write + IsTerminal, line: &str) {
        let _ = match self.look.get().filter(|_| to.is_terminal()) {
            Some(look) => writeln!(to, "{}", look(line)),
            None => writeln!(to, "{line}"),
        };
    }

    /// Do something that the person hears nothing of but its fault.
    pub fn hushed<T>(&self, work: impl FnOnce() -> T) -> T {
        let before = self.hushed.swap(true, Ordering::Relaxed);
        let done = work();
        self.hushed.store(before, Ordering::Relaxed);
        done
    }

    /// Do something whose lines go to nobody's terminal: they wait for [`Computer::heard`].
    pub fn listening<T>(&self, work: impl FnOnce() -> T) -> T {
        let before = self.lines().replace(Vec::new());
        let done = work();
        *self.lines() = before;
        done
    }

    /// The lines since the last call of this, while [`Computer::listening`].
    pub fn heard(&self) -> Vec<Said> {
        self.lines().as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// Do something whose lines go out again, as the listener does with what it heard.
    pub fn aloud<T>(&self, work: impl FnOnce() -> T) -> T {
        let before = self.lines().take();
        let done = work();
        *self.lines() = before;
        done
    }

    fn lines(&self) -> MutexGuard<'_, Option<Vec<Said>>> {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a listener took the line.
    fn kept(&self, line: &str, fault: bool) -> bool {
        if let Some(hear) = &self.hear {
            hear(line);
            return true;
        }
        self.lines().as_mut().map(|lines| lines.push(Said { line: line.to_string(), fault })).is_some()
    }

    /// A line for the person.
    pub fn tell(&self, line: impl AsRef<str>) {
        if self.hushed.load(Ordering::Relaxed) || self.kept(line.as_ref(), false) {
            return;
        }
        if self.aside.load(Ordering::Relaxed) {
            self.say(std::io::stderr(), line.as_ref());
        } else {
            self.say(std::io::stdout(), line.as_ref());
        }
    }

    /// A line that tells of a fault, and goes to standard error.
    pub fn warn(&self, line: impl AsRef<str>) {
        if !self.kept(line.as_ref(), true) {
            self.say(std::io::stderr(), line.as_ref());
        }
    }
}

/// The seconds since 1970, and 0 for a clock before that.
pub fn seconds_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64())
}
