//! The timers on Linux: user units of systemd. All that pulsar knows of systemd is here.
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::programs::{Said, command, end_of};
use crate::{Fault, Result, State, fail, files};

/// A command that takes too much memory dies alone. Without the first, systemd ends the whole run with it.
const MEMORY: [&str; 2] = ["OOMPolicy=continue", "MemoryMax=80%"];
/// Who writes there starts programs at the next login.
pub const START_FOLDERS: [&str; 2] = ["~/.config/systemd", "~/.local/share/systemd"];

/// A control character would make more lines of a unit.
fn one_line_each<'a>(name: &'a str, words: impl IntoIterator<Item = &'a str>) -> Result<()> {
    match [name].into_iter().chain(words).find(|text| text.contains(|c| c < ' ')) {
        Some(wrong) => fail(format!("the timer of '{name}' was not written: {wrong:?} has a control character")),
        None => Ok(()),
    }
}

pub struct Systemd {
    /// The folder of the units.
    pub units: PathBuf,
    /// Off in tests: the files are written, and nothing is told to systemd.
    pub live: bool,
}

impl Systemd {
    fn unit(&self, name: &str, kind: &str) -> PathBuf {
        self.units.join(format!("pulsar-{name}.{kind}"))
    }

    fn tell(&self, args: &[&str]) -> Said {
        if !self.live {
            return Said { ok: true, ..Said::default() };
        }
        end_of(command("systemctl", &[&["--user"], args].concat(), None), None)
    }

    /// What is here of systemd. The timers must also run while the person is logged out.
    pub fn state(&self) -> State {
        if !self.live {
            return State { installed: true, ..State::default() };
        }
        let said = end_of(command("systemctl", &["--version"], None), None);
        if !said.ok {
            return State::default().lacks("systemd is not on this computer", "Pulsar has no other timer yet");
        }
        let version = said.text().split_whitespace().nth(1).unwrap_or("").to_string();
        let here = State { installed: true, version, ..State::default() };
        if !self.tell(&["show-environment"]).ok {
            return here.lacks("systemd does not answer for your user", "Log in to this computer once, not through `su`");
        }
        let lingers =
            end_of(command("loginctl", &["show-user", &rustix::process::getuid().to_string(), "-p", "Linger", "--value"], None), None);
        if lingers.text() != "yes" {
            return here.lacks("timers stop when you log out", "Run: loginctl enable-linger");
        }
        here
    }

    fn must(&self, args: &[&str]) -> Result<()> {
        let said = self.tell(args);
        if said.ok { Ok(()) } else { fail(format!("`systemctl --user {}` failed: {}", args.join(" "), said.err)) }
    }

    /// A fault when this is no time that systemd knows.
    pub fn check(&self, schedule: &str) -> Result<()> {
        if schedule.starts_with('-') || schedule.chars().any(char::is_control) {
            // An option, or more lines of the unit.
            return fail(format!("{schedule:?} is not a systemd calendar expression: it is one line, and it starts with no `-`"));
        }
        let said = end_of(command("systemd-analyze", &["calendar", "--", schedule], None), None);
        if said.ok { Ok(()) } else { fail(format!("'{schedule}' is not a systemd calendar expression: {}", said.err)) }
    }

    /// Write the units of a routine and start its timer. With no `schedule` it has none.
    pub fn install(
        &self,
        name: &str,
        program: &Path,
        args: &[&str],
        env: &[(String, String)],
        schedule: &str,
        enabled: bool,
    ) -> Result<()> {
        one_line_each(name, [schedule])?;
        self.write_service(name, program, args, env, "")?;
        if schedule.is_empty() {
            files::remove(&self.unit(name, "timer"))?;
            return self.must(&["daemon-reload"]);
        }
        self.write_timer(name, schedule, "Persistent=true")?;
        self.must(&["daemon-reload"])?;
        self.must(&[if enabled { "enable" } else { "disable" }, "--now", &format!("pulsar-{name}.timer")])
    }

    /// Start a program at each minute, on the second. One start may take `hours`.
    pub fn install_each_minute(&self, name: &str, program: &Path, args: &[&str], env: &[(String, String)], hours: u32) -> Result<()> {
        self.write_service(name, program, args, env, &format!("TimeoutStartSec={hours}h\n"))?;
        self.write_timer(name, "*-*-* *:*:00", "AccuracySec=5s")?;
        self.must(&["daemon-reload"])?;
        self.must(&["enable", "--now", &format!("pulsar-{name}.timer")])
    }

    fn write_service(&self, name: &str, program: &Path, args: &[&str], env: &[(String, String)], limit: &str) -> Result<()> {
        let program = program.display().to_string();
        let words = [&[program.as_str()], args].concat();
        one_line_each(name, words.iter().copied().chain(env.iter().flat_map(|(key, value)| [key.as_str(), value.as_str()])))?;
        fs::create_dir_all(&self.units).map_err(|error| Fault::at(&self.units, error))?;
        let env: String = env.iter().map(|(key, value)| format!("Environment=\"{key}={value}\"\n")).collect();
        files::write_whole(
            &self.unit(name, "service"),
            &format!(
                "[Unit]\nDescription=pulsar routine {name}\n\n[Service]\nType=oneshot\n{limit}{}\n{env}ExecStart={}\n",
                MEMORY.join("\n"),
                words.join(" ")
            ),
        )
    }

    fn write_timer(&self, name: &str, schedule: &str, how: &str) -> Result<()> {
        files::write_whole(
            &self.unit(name, "timer"),
            &format!(
                "[Unit]\nDescription=pulsar timer {name}\n\n[Timer]\nOnCalendar={schedule}\n{how}\n\n[Install]\nWantedBy=timers.target\n"
            ),
        )
    }

    /// Whether there is a timer of this name.
    pub fn has(&self, name: &str) -> bool {
        self.unit(name, "timer").is_file()
    }

    /// When the timer fires next, in systemd's own words. "" when it does not say.
    pub fn next_start(&self, name: &str) -> String {
        let said = self.tell(&["show", &format!("pulsar-{name}.timer"), "-p", "NextElapseUSecRealtime", "--value"]);
        if said.ok { said.text() } else { String::new() }
    }

    /// Start a program as a unit of its own, which outlives this one: what a timer's program starts ends with that program.
    pub fn start_detached(&self, name: &str, program: &str, args: &[&str], env: &[(String, String)]) -> Result<()> {
        if !self.live {
            let mut alone = Command::new(program);
            alone.args(args).envs(env.iter().map(|(key, value)| (key, value))).process_group(0);
            alone.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            return alone.spawn().map(drop).map_err(|error| Fault::new(format!("{program} did not start: {error}")));
        }
        let mut unit: Vec<String> = ["--user", "--collect", "--quiet"].map(String::from).into();
        unit.push(format!("--unit=pulsar-{name}"));
        unit.extend(MEMORY.iter().map(|one| format!("--property={one}")));
        unit.extend(env.iter().map(|(key, value)| format!("--setenv={key}={value}")));
        // systemd puts its own variables in the place of `$NAME`.
        unit.extend([&program].into_iter().chain(args).map(|word| word.replace('$', "$$")));
        let said = end_of(command("systemd-run", &unit.iter().map(String::as_str).collect::<Vec<_>>(), None), None);
        if said.ok { Ok(()) } else { fail(format!("systemd did not start {name}: {}", said.err)) }
    }

    pub fn remove(&self, name: &str) -> Result<()> {
        if self.has(name) {
            self.tell(&["disable", "--now", &format!("pulsar-{name}.timer")]); // one that systemd forgot is off already
        }
        files::remove(&self.unit(name, "timer"))?;
        files::remove(&self.unit(name, "service"))?;
        self.must(&["daemon-reload"])
    }

    /// Whether the service is as this version writes it.
    pub fn current(&self, name: &str) -> bool {
        let text = fs::read_to_string(self.unit(name, "service")).unwrap_or_default();
        MEMORY.iter().all(|wanted| text.lines().any(|line| line == *wanted))
    }
}
