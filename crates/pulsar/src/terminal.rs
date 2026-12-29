//! The person at this terminal, their answer, and their browser.
use std::io::{Read, Write, stdin, stdout};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use base::computer::{in_session_of_an_agent, variable};
use base::programs::find;
use base::{Fault, Result, fail};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::termios::{LocalModes, OptionalActions, SpecialCodeIndex, Termios, tcgetattr, tcgetwinsize, tcsetattr};

use crate::paint;

/// What the person types after these words. None when the terminal closes.
pub fn ask(question: &str) -> Option<String> {
    say(&paint::text(question));
    let mut answer = String::new();
    (stdin().read_line(&mut answer).unwrap_or(0) > 0).then(|| answer.trim().to_string())
}

/// The one form of a yes or no: Enter is yes. A terminal that closes is no answer, and so no yes.
pub fn says_yes(question: &str) -> bool {
    ask(&format!("{question} [Y/n] ")).is_some_and(|answer| ["", "y", "yes"].contains(&answer.to_lowercase().as_str()))
}

fn say(words: &str) {
    let _ = stdout().write_all(words.as_bytes()).and_then(|()| stdout().flush()); // a terminal that is gone gives no answer either
}

/// The terminal gives each key at once, and shows none. Ctrl-C is a key too: as a signal it would end the program before the
/// terminal is as it was.
struct Quiet(Termios);

impl Quiet {
    fn new() -> Result<Quiet> {
        let hides = || {
            let before = tcgetattr(stdin())?;
            let mut now = before.clone();
            now.local_modes -= LocalModes::ECHO | LocalModes::ICANON | LocalModes::ISIG;
            now.special_codes[SpecialCodeIndex::VMIN] = 1;
            now.special_codes[SpecialCodeIndex::VTIME] = 0;
            tcsetattr(stdin(), OptionalActions::Now, &now)?;
            Ok(before)
        };
        let before = hides().map_err(|_: Errno| Fault::new("this terminal cannot hide what you paste. Use another one"))?;
        Ok(Quiet(before))
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        let _ = tcsetattr(stdin(), OptionalActions::Now, &self.0);
    }
}

const CTRL_C: u8 = 3;
const CTRL_D: u8 = 4;

/// One line that the person types or pastes. `shown`: whether the terminal shows it. Ctrl-C is a fault, so each guard that is
/// alive cleans up.
pub fn line(question: &str, shown: bool) -> Result<String> {
    typed_line(question, shown, || stdin().lock().bytes().next().and_then(|key| key.ok()).unwrap_or(CTRL_D))
}

/// The same, and shown. None as soon as `is_over` says so, which is asked some times in each second.
pub fn line_unless(question: &str, is_over: impl Fn() -> bool) -> Result<Option<String>> {
    const LOOK: Timespec = Timespec { tv_sec: 0, tv_nsec: 250_000_000 };
    let mut ended = false;
    let said = typed_line(question, true, || {
        loop {
            match poll(&mut [PollFd::new(&stdin(), PollFlags::IN)], Some(&LOOK)) {
                Ok(0) | Err(Errno::INTR) => {}
                // Not through the buffer of `stdin`, which could take more than this key and hide it from `poll`.
                _ => {
                    let mut key = [CTRL_D];
                    let _ = rustix::io::read(stdin(), &mut key); // no key means that the terminal is gone
                    return key[0];
                }
            }
            if is_over() {
                ended = true;
                return b'\n';
            }
        }
    })?;
    Ok((!ended).then_some(said))
}

fn typed_line(question: &str, shown: bool, mut next: impl FnMut() -> u8) -> Result<String> {
    const BACK: [u8; 2] = [8, 127];
    let _quiet = Quiet::new()?; // before the question, so no answer comes too early
    say(&paint::text(question));
    let mut typed = Vec::new();
    loop {
        match next() {
            b'\n' | b'\r' | CTRL_D => break,
            CTRL_C => {
                say("\n");
                return fail("you stopped it");
            }
            key if BACK.contains(&key) => {
                if typed.pop().is_some() && shown {
                    say("\u{8} \u{8}");
                }
            }
            key => {
                typed.push(key);
                if shown && key.is_ascii_graphic() {
                    say(&char::from(key).to_string());
                }
            }
        }
    }
    say("\n");
    Ok(String::from_utf8_lossy(&typed).trim().to_string())
}

/// The second screen of the terminal, which leaves nothing to scroll back to.
pub struct Screen(());

impl Screen {
    pub fn open() -> Screen {
        say("\x1b[?1049h");
        Screen(())
    }

    pub fn show(&self, words: &str) {
        say(&format!("\x1b[2J\x1b[H{words}"));
    }

    /// Its columns and its lines, as they are now. The variables count only where the terminal does not say: a shell sets
    /// them once, and they stay as they were when the window gets another size.
    pub fn size(&self) -> (usize, usize) {
        let real = tcgetwinsize(stdout()).ok();
        let of = |real: Option<u16>, name: &str, usual| {
            let given = || variable(name)?.parse().ok().filter(|count| *count > 0);
            real.map(usize::from).filter(|count| *count > 0).or_else(given).unwrap_or(usual)
        };
        (of(real.map(|size| size.ws_col), "COLUMNS", 80), of(real.map(|size| size.ws_row), "LINES", 24))
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        say("\x1b[2J\x1b[H\x1b[?1049l");
    }
}

/// What the person types from now on, line by line. A thread reads it for the rest of the program, because no wait for a line
/// can be ended. So nothing else may read the terminal afterwards.
pub fn typed() -> Receiver<String> {
    let (send, typed) = channel();
    std::thread::spawn(move || stdin().lines().map_while(Result::ok).try_for_each(|line| send.send(line)));
    typed
}

/// The program that opens a page where the person sees it, with its words. None in a remote shell and in an agent's session.
pub fn browser() -> Option<Vec<String>> {
    let far = ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"].iter().any(|name| variable(name).is_some());
    let screen = ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|name| variable(name).is_some());
    if far || !screen || in_session_of_an_agent() {
        return None;
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let named = variable("BROWSER").unwrap_or_default();
    let usual = ["xdg-open", "x-www-browser", "firefox", "chromium", "google-chrome"];
    let words = |line: &str| line.split_whitespace().map(str::to_string).collect::<Vec<_>>();
    named.split(':').chain(usual).map(words).find(|words| words.first().is_some_and(|program| find(program, &path).is_some()))
}

/// Open a page in it. Whether it did: a browser that goes on is one that opened.
pub fn open(browser: &[String], address: &str) -> bool {
    let Some((program, words)) = browser.split_first() else { return false };
    let mut command = Command::new(program);
    command.args(words.iter().map(|word| word.replace("%s", address)));
    if !words.iter().any(|word| word.contains("%s")) {
        command.arg(address);
    }
    // In a group of its own, Ctrl-C ends this program and not the browser.
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    let Ok(mut started) = command.spawn() else { return false };
    let end = Instant::now() + Duration::from_secs(1);
    while Instant::now() < end {
        match started.try_wait() {
            Ok(Some(done)) => return done.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => return false,
        }
    }
    true
}

/// Open a page where the person sees it, if they can see one here. The address is on the screen too, so it may fail.
pub fn open_here(address: &str) {
    if let Some(browser) = browser() {
        open(&browser, address);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_that_cannot_hide_gets_no_token() {
        // This program's input can be a terminal, so the test starts itself again with none.
        if std::env::var_os("PULSAR_TEST_NO_TERMINAL").is_some() {
            let fault = line("Paste the token: ", false).expect_err("nothing hides it").to_string();
            assert!(fault.contains("cannot hide"), "{fault}");
            return;
        }
        let done = Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", "terminal::tests::a_terminal_that_cannot_hide_gets_no_token"])
            .env("PULSAR_TEST_NO_TERMINAL", "1")
            .stdin(Stdio::null())
            .output()
            .expect("it starts");
        let out = String::from_utf8_lossy(&done.stdout);
        assert!(done.status.success() && out.contains("1 passed") && !out.contains("Paste"), "{out}");
    }

    /// The variables of the shell say 200 columns and 90 lines, as a shell that started in a larger window. The window counts.
    #[test]
    fn a_window_that_gets_another_size_ends_the_question_and_its_true_size_counts() {
        use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
        use rustix::termios::{Winsize, tcsetwinsize};
        if std::env::var_os("PULSAR_TEST_WINDOW").is_some() {
            let screen = Screen(());
            let before = screen.size();
            let first = line_unless("first? ", || screen.size() != before).expect("a terminal");
            let after = screen.size();
            let second = line_unless("second? ", || screen.size() != after).expect("a terminal");
            assert_eq!((before, first, after, second.as_deref()), ((80, 24), None, (120, 50), Some("here")));
            return;
        }
        let ours = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a terminal");
        grantpt(&ours).and_then(|()| unlockpt(&ours)).expect("the terminal opens");
        let resize = |ws_col, ws_row| tcsetwinsize(&ours, Winsize { ws_col, ws_row, ws_xpixel: 0, ws_ypixel: 0 }).expect("a size");
        resize(80, 24);
        let name = ptsname(&ours, Vec::new()).expect("its name").into_string().expect("a path");
        let theirs = std::fs::File::options().read(true).write(true).open(name).expect("the other end");
        let mut child = Command::new(std::env::current_exe().expect("this program"));
        child.args([
            "--exact",
            "--nocapture",
            "terminal::tests::a_window_that_gets_another_size_ends_the_question_and_its_true_size_counts",
        ]);
        child.env("PULSAR_TEST_WINDOW", "1").env("COLUMNS", "200").env("LINES", "90");
        let mut child =
            child.stdin(theirs.try_clone().expect("it")).stdout(theirs.try_clone().expect("it")).stderr(theirs).spawn().expect("it starts");
        let (mut reader, mut writer) =
            (std::fs::File::from(ours.try_clone().expect("it")), std::fs::File::from(ours.try_clone().expect("it")));
        let mut said = String::new();
        let mut until = |wanted: &str| {
            let mut bytes = [0; 512];
            while !said.contains(wanted) {
                let count = reader.read(&mut bytes).unwrap_or_else(|_| panic!("it ended before {wanted}: {said}"));
                said += &String::from_utf8_lossy(&bytes[..count]);
            }
        };
        until("first? ");
        resize(120, 50);
        until("second? ");
        writer.write_all(b"here\r").expect("the person types");
        until("test result: ");
        assert!(child.wait().expect("it ends").success(), "{said}");
    }
}
