//! The one way to a place: `sh` here, or `sh` on the other computer through the system's `ssh`. The command is always the same
//! few words, and the program and its values come on standard input. A session never holds this way: the socket of the
//! connection lies in the state of pulsar.
use std::fmt;
use std::fs::{self, DirBuilder, File};
use std::io::{Read, Seek, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::LazyLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use base::programs::end_of;
use base::text::{pattern, random};
use base::{Computer, Fault, Result};
use jiff::Timestamp;
use regex::Regex;
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid};

use crate::launcher::join;
use crate::place::{Kind, Place};

/// The one program that runs at a place, the same on each kind. Nothing of an agent is a part of a command line.
const PROGRAM: &str = include_str!("far.sh");
/// Fixed, whatever the person's own configuration of ssh says: no question, no unknown computer, nothing forwarded.
const FIXED: &[&str] = &[
    "StrictHostKeyChecking=yes",
    "ForwardAgent=no",
    "ForwardX11=no",
    "ForwardX11Trusted=no",
    "ClearAllForwardings=yes",
    "PermitLocalCommand=no",
    "RemoteCommand=none",
    "Tunnel=no",
    "UpdateHostKeys=no",
    "RequestTTY=no",
    "ConnectTimeout=20",
    "ServerAliveInterval=15",
    "ServerAliveCountMax=4",
];
/// The longest that a line stays cut.
const CUT_MOST: Duration = Duration::from_secs(600);
/// What a login shell may say before the program does, in bytes.
const NOISE: usize = 200_000;
const PIECE: usize = 64 * 1024;
/// What a place may say beside its answer, in bytes. It goes to a file on this disk, and a question can take hours.
const SAID: u64 = 1_000_000;
/// How often the size of that file is looked at, while no piece of the answer comes.
const GLANCE: Duration = Duration::from_millis(100);
/// How long a program that said all may take to end.
const LAST: Duration = Duration::from_secs(2);
/// What the program of a place ends with when it does not do what it was asked.
const NO: i32 = 7;

/// Why a place did not do what it was asked.
#[derive(Debug, Clone)]
pub enum Trouble {
    /// It did not answer.
    Away(Away),
    /// It answered, and does not do it.
    Refused(String),
    /// Something went wrong on this computer. The words can name its folders, so they are for the person's log alone.
    Here(Fault),
}

#[derive(Debug, Clone)]
pub struct Away {
    pub why: String,
    /// Whether only the person's sign-in helps.
    pub login: bool,
    /// The words of ssh, for the person's terminal alone: they name the computer and the user.
    pub said: String,
}

pub type Answer<T> = std::result::Result<T, Trouble>;

impl From<Fault> for Trouble {
    fn from(fault: Fault) -> Trouble {
        Trouble::Here(fault)
    }
}

impl From<std::io::Error> for Trouble {
    fn from(error: std::io::Error) -> Trouble {
        Trouble::Here(Fault::new(error.to_string()))
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Trouble::Away(away) => to.write_str(&away.why),
            Trouble::Refused(why) => to.write_str(why),
            Trouble::Here(fault) => fault.fmt(to),
        }
    }
}

fn away<T>(why: impl Into<String>, login: bool, said: &str) -> Answer<T> {
    Err(Trouble::Away(Away { why: why.into(), login, said: said.into() }))
}

/// It answered, and the words are not those of our program: as good as no answer.
pub fn wrong_form<T>() -> Answer<T> {
    away("its answer has a wrong form", false, "")
}

/// One question to a place.
pub struct Question<'a> {
    /// What the program does, such as `look`.
    pub act: &'a str,
    pub values: &'a [&'a str],
    /// A file that the program reads after its values.
    pub data: Option<File>,
    /// The longest answer, in bytes.
    pub most: u64,
    pub seconds: u64,
}

/// The way to one place.
pub struct Way<'a> {
    pub computer: &'a Computer,
    pub place: &'a Place,
    /// How `ssh` is started.
    ssh: &'a [&'a str],
}

impl<'a> Way<'a> {
    pub fn to(computer: &'a Computer, place: &'a Place) -> Way<'a> {
        Way { computer, place, ssh: &["ssh"] }
    }

    #[cfg(test)]
    pub(crate) fn through(computer: &'a Computer, place: &'a Place, ssh: &'a [&'a str]) -> Way<'a> {
        Way { computer, place, ssh }
    }

    fn socket(&self) -> PathBuf {
        self.computer.state.join("ssh").join(self.place.name().as_str())
    }

    /// The folder of the sockets, for this person alone.
    fn socket_folder(&self) -> Result<PathBuf> {
        let folder = self.computer.state.join("ssh");
        DirBuilder::new().recursive(true).mode(0o700).create(&folder).map_err(|error| Fault::at(&folder, error))?;
        Ok(folder)
    }

    /// `ssh` with these options, the fixed ones, and `act` for the computer of the place. The first value of an option counts.
    fn ssh(&self, options: &[&str], act: &[&str]) -> Command {
        let mut command = Command::new(self.ssh[0]);
        command.args(&self.ssh[1..]);
        for option in options.iter().chain(FIXED) {
            command.args(["-o", option]);
        }
        command.arg("-o").arg(format!("ControlPath={}", self.socket().display()));
        command.args(act).args(["--", &self.place.private().ssh]);
        command
    }

    /// The program is read byte by byte, so that the data after it is left for the program.
    fn command(&self, length: usize) -> Command {
        let start = format!("eval \"$(dd bs=1 count={length} 2>/dev/null)\"");
        if self.place.kind() == Kind::Here {
            let mut command = Command::new("sh");
            command.args(["-c", &start]);
            return command;
        }
        let mut command = self.ssh(&["BatchMode=yes", "ControlMaster=auto", "ControlPersist=50"], &[]);
        command.arg(join(&["sh", "-c", &start])); // one word for the login shell there, whichever that is
        command
    }

    /// Whether something of a question goes on when its program ended by itself. A job that `start` starts on this computer
    /// is in the program's group until its own `setsid`, and a stand-in for `ssh` runs a far place here too. A shared
    /// connection has its socket, and what carries it, such as a jump host, is in the group of the question that opened it.
    fn stays(&self, act: &str) -> bool {
        act == "start" || (self.place.kind() != Kind::Here && fs::symlink_metadata(self.socket()).is_ok())
    }

    fn cut_file(&self) -> PathBuf {
        self.computer.state.join("cut").join(self.place.name().as_str())
    }

    /// Cut the line to this place for so long: close the shared connection, and open no new one, also not in another program
    /// of pulsar on this computer. It mends by itself, so a program that dies meanwhile leaves no place without a line.
    pub fn cut(&self, how_long: Duration) -> Result<()> {
        let until = Timestamp::now() + how_long.min(CUT_MOST);
        base::files::write_whole(&self.cut_file(), &until.to_string())?;
        self.sign_out();
        Ok(())
    }

    pub fn mend(&self) -> Result<()> {
        base::files::remove(&self.cut_file())
    }

    pub fn is_cut(&self) -> bool {
        let until = fs::read_to_string(self.cut_file()).ok().and_then(|until| until.parse::<Timestamp>().ok());
        let now = Timestamp::now();
        // One that is further off than a cut ever is, is none.
        until.is_some_and(|until| now < until && until <= now + CUT_MOST)
    }

    /// Ask the program of the place, and write its answer to `out`.
    pub fn ask(&self, question: Question, out: &mut dyn Write) -> Answer<()> {
        self.ask_with(PROGRAM, question, out)
    }

    /// The same of another text of ours.
    pub(crate) fn ask_with(&self, text: &str, question: Question, out: &mut dyn Write) -> Answer<()> {
        if self.is_cut() {
            return away("its line is cut for the real test of the place", false, "");
        }
        self.socket_folder()?;
        let mark = random::<16>()?;
        let values = [&[mark.as_str(), self.place.kind().name(), question.act], question.values].concat();
        let program = format!("set -- {}\n{text}", join(&values));
        let mut said = tempfile::tempfile()?; // no pipe: a shared connection that stays open would hold its end
        let mut command = self.command(program.len());
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(said.try_clone()?).process_group(0);
        let child = command.spawn().map_err(|error| Fault::new(format!("`{}` did not start: {error}", command.get_program().display())))?;
        let mut run = Run { child, said: said.try_clone()?, end: Instant::now() + Duration::from_secs(question.seconds) };
        run.feed(program, question.data);
        let heard = run.hear(&mark, question.most, out);
        let code = run.end(matches!(heard, Ok(Heard::Whole)), self.stays(question.act));
        if said.metadata()?.len() > SAID {
            return away("it says too much beside its answer", false, "");
        }

        said.rewind()?;
        let mut words = Vec::new();
        said.take(20_000).read_to_end(&mut words)?;
        let words = String::from_utf8_lossy(&words);
        let heard = heard?;
        match heard {
            Heard::TooMuch => return Err(Trouble::Refused("the answer is larger than the limit of this place".into())),
            Heard::Noise => return away("its login says too much before the answer", false, &words),
            _ => {}
        }
        let Some(code) = code.filter(|_| heard != Heard::Late) else {
            return away(format!("no answer in {} seconds", question.seconds), false, "");
        };
        static OURS: LazyLock<Regex> = LazyLock::new(|| pattern("(?m)^pulsar: (.+)$"));
        static STRANGE_KEY: LazyLock<Regex> = LazyLock::new(|| pattern("Host key verification failed|HOST IDENTIFICATION HAS CHANGED"));
        static NEEDS_LOGIN: LazyLock<Regex> =
            LazyLock::new(|| pattern("Permission denied|Too many authentication failures|No more authentication methods"));
        if code == NO
            && let Some(ours) = OURS.captures_iter(&words).last()
        {
            return Err(Trouble::Refused(ours[1].into()));
        }
        if STRANGE_KEY.is_match(&words) {
            return away("its host key is not the one that this computer knows", true, &words);
        }
        if code == 255 && NEEDS_LOGIN.is_match(&words) {
            return away("it needs a login", true, &words);
        }
        if code == 255 && self.place.kind() != Kind::Here {
            return away("the connection failed", false, &words);
        }
        if code != 0 {
            return away(format!("its program ended with code {code}"), false, &words);
        }
        if heard == Heard::Nothing {
            return away("its program ended and gave no answer", false, &words);
        }
        Ok(())
    }

    /// Open the shared connection with the person at the terminal: ssh itself shows a new host key and asks for what the
    /// computer wants. The connection stays until the computer or `ssh` ends it. Nothing that is typed is kept.
    pub fn sign_in(&self) -> Result<bool> {
        let socket = self.socket_folder()?.join(self.place.name().as_str());
        if end_of(self.ssh(&["BatchMode=yes"], &["-O", "check"]), None).ok {
            return Ok(true);
        }
        base::files::remove(&socket)?;
        let status = self.ssh(&["StrictHostKeyChecking=ask", "ControlMaster=yes", "ControlPersist=yes"], &["-N", "-f"]).status();
        status.map(|status| status.success()).map_err(|error| Fault::new(format!("`ssh` did not start: {error}")))
    }

    /// Close the shared connection. That there is none is no fault.
    pub fn sign_out(&self) {
        if self.place.kind() != Kind::Here && fs::symlink_metadata(self.socket()).is_ok() {
            end_of(self.ssh(&["BatchMode=yes"], &["-O", "exit"]), Some(20));
        }
    }

    /// The computer and the user that ssh takes for this place, from the person's configuration, with no connection.
    pub fn own_names(&self) -> Vec<String> {
        static CUT: LazyLock<Regex> = LazyLock::new(|| pattern(r"[,@]|:\d+"));
        if self.place.kind() == Kind::Here {
            return Vec::new();
        }
        let mut command = Command::new(self.ssh[0]);
        command.args(&self.ssh[1..]).args(["-G", "--", &self.place.private().ssh]);
        let said = end_of(command, Some(20)).text();
        let named = said.lines().filter_map(|line| line.split_once(' '));
        let ours = named.filter(|(key, _)| ["hostname", "user", "hostkeyalias", "proxyjump"].contains(key));
        let words = ours.flat_map(|(_, value)| CUT.split(value)).filter(|word| !word.is_empty() && *word != "none");
        words.map(str::to_string).collect()
    }
}

/// How much of an answer came.
#[derive(Debug, PartialEq, Eq)]
enum Heard {
    Whole,
    /// It ended before the mark.
    Nothing,
    /// It said too much before the mark.
    Noise,
    TooMuch,
    Late,
}

/// A program that answers, in a group of its own.
struct Run {
    child: Child,
    /// The file that gets what it says beside its answer.
    said: File,
    end: Instant,
}

impl Run {
    /// Give it the program and the data, beside the reading of its answer.
    fn feed(&mut self, program: String, data: Option<File>) {
        if let Some(mut to) = self.child.stdin.take() {
            std::thread::spawn(move || {
                // It can end early, and its code says why.
                let _ = to.write_all(program.as_bytes()).and_then(|()| data.map_or(Ok(0), |mut data| std::io::copy(&mut data, &mut to)));
            });
        }
    }

    /// Its output in pieces. A thread reads it, so that a program that says nothing holds up nobody.
    fn pieces(&mut self) -> Receiver<Vec<u8>> {
        let (to, pieces) = sync_channel(4);
        if let Some(mut from) = self.child.stdout.take() {
            std::thread::spawn(move || {
                let mut piece = vec![0; PIECE];
                while let Ok(read @ 1..) = from.read(&mut piece) {
                    if to.send(piece[..read].to_vec()).is_err() {
                        return;
                    }
                }
            });
        }
        pieces
    }

    /// What comes after the mark goes to `out`, `most` bytes of it.
    fn hear(&mut self, mark: &str, most: u64, out: &mut dyn Write) -> Answer<Heard> {
        let sign = format!("\n{mark}\n").into_bytes();
        let (pieces, mut head, mut size) = (self.pieces(), Some(Vec::new()), 0);
        loop {
            if self.floods() {
                return Ok(Heard::Noise);
            }
            let left = self.end.saturating_duration_since(Instant::now());
            let piece = match pieces.recv_timeout(left.min(GLANCE)) {
                Ok(piece) => piece,
                Err(RecvTimeoutError::Timeout) if left > GLANCE => continue,
                Err(RecvTimeoutError::Timeout) => return Ok(Heard::Late),
                Err(RecvTimeoutError::Disconnected) => return Ok(if head.is_none() { Heard::Whole } else { Heard::Nothing }),
            };
            let piece = match &mut head {
                None => piece,
                Some(before) => {
                    // The mark can be cut in two, so the end of what came before is looked at again.
                    let from = before.len().saturating_sub(sign.len());
                    before.extend(piece);
                    let Some(at) = before[from..].windows(sign.len()).position(|part| part == sign) else {
                        if before.len() > NOISE {
                            return Ok(Heard::Noise);
                        }
                        continue;
                    };
                    let rest = before.split_off(from + at + sign.len());
                    head = None;
                    rest
                }
            };
            size += piece.len() as u64;
            if size > most {
                return Ok(Heard::TooMuch);
            }
            out.write_all(&piece)?;
        }
    }

    fn floods(&self) -> bool {
        self.said.metadata().is_ok_and(|about| about.len() > SAID)
    }

    /// Its exit code. One that `answered` has its whole time to end, and each other one is stopped soon. None when it was
    /// stopped here. What it left running is ended with it, unless that `stays`: else it could write to `said` for ever, a
    /// file that no folder shows.
    fn end(mut self, answered: bool, stays: bool) -> Option<i32> {
        let end = if answered { self.end } else { self.end.min(Instant::now() + LAST) };
        let group = Pid::from_child(&self.child);
        // Looked at and not waited for, so that its number is still its own, and so is its group's.
        let look = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        let ended = loop {
            match waitid(WaitId::Pid(group), look) {
                Ok(Some(_)) => break true,
                Ok(None) if Instant::now() < end && !self.floods() => std::thread::sleep(Duration::from_millis(5)),
                _ => break false,
            }
        };
        if !(ended && stays) {
            let _ = kill_process_group(group, Signal::KILL); // that nobody is left in it is no fault
        }
        let status = self.child.wait().ok().filter(|_| ended)?;
        status.code().or_else(|| status.signal().map(|signal| -signal))
    }
}

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;

    use super::*;

    /// A cut line mends by itself, so no program that died leaves a place without one. A note that is no moment, or one that
    /// is too far off, cuts nothing.
    #[test]
    fn a_cut_line_mends_by_itself() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let computer = Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, Vec::new());
        let text = "kind = \"ssh\"\n[private]\nssh = \"zofia@big\"\nfolder = \"~/jobs\"\n[box]\nkind = \"bwrap\"\n";
        let place = crate::place::tests::place("far", text).expect("a place");
        let way = Way::through(&computer, &place, &["false"]);
        way.cut(Duration::from_secs(60)).expect("cut");
        assert!(way.is_cut());
        let asked = way.ask(Question { act: "look", values: &[], data: None, most: 10, seconds: 1 }, &mut Vec::new());
        assert!(matches!(asked, Err(Trouble::Away(away)) if !away.login && away.why.contains("cut")));
        way.mend().expect("mended");
        assert!(!way.is_cut());
        way.cut(Duration::ZERO).expect("cut");
        assert!(!way.is_cut(), "it is over");
        for note in ["2999-01-01T00:00:00Z", "soon", ""] {
            fs::write(way.cut_file(), note).expect("a note");
            assert!(!way.is_cut(), "{note}");
        }
    }

    /// `start` puts a job here into its own group with `setsid`, after its program may have ended.
    #[test]
    fn a_job_that_starts_here_is_not_ended_with_its_question() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let computer = Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, Vec::new());
        let place = crate::place::tests::place("here", "kind = \"here\"\n[box]\nkind = \"bwrap\"\n").expect("a place");
        let way = Way::to(&computer, &place);
        let (job, ran) = (at.join("job"), at.join("ran"));
        fs::create_dir_all(job.join("work")).expect("the code");
        let values = ["mark", "here", "start", &job.display().to_string(), "apart", &format!(": >'{}'", ran.display())];
        // A slow `setsid`, so that the group is surely ended before the job left it. The `exec` closes what the shell keeps
        // of the answer's pipe for a function, so that the answer ends as early as with the real `setsid`.
        let slow = r#"setsid() { exec sh -c 'sleep 0.3; exec setsid "$@"' slow "$@"; }"#;
        let program = format!("{slow}\nset -- {}\n{PROGRAM}", join(&values));
        let mut command = way.command(program.len());
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).process_group(0);
        let child = command.spawn().expect("a shell");
        let said = tempfile::tempfile().expect("a file");
        let mut run = Run { child, said, end: Instant::now() + Duration::from_secs(20) };
        run.feed(program, None);
        let mut answer = Vec::new();
        assert_eq!(run.hear("mark", 100, &mut answer).expect("an answer"), Heard::Whole);
        assert_eq!(run.end(true, way.stays("start")), Some(0));
        let soon = Instant::now() + Duration::from_secs(10);
        while !ran.exists() && Instant::now() < soon {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(ran.exists(), "the job did not run");
    }
}
