//! The person at this terminal, their answer, and their browser.
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use base::computer::variable;
use base::programs::find;

/// The one form of a yes or no: Enter is yes. A terminal that closes is no answer, and so no yes.
pub fn says_yes(question: &str) -> bool {
    let mut out = std::io::stdout();
    let _ = write!(out, "{}", crate::paint::text(&format!("{question} [Y/n] "))).and_then(|()| out.flush());
    let mut answer = String::new();
    let read = std::io::stdin().read_line(&mut answer).unwrap_or(0);
    read > 0 && ["", "y", "yes"].contains(&answer.trim().to_lowercase().as_str())
}

/// What the person types from now on, line by line. A thread reads it for the rest of the program, because no wait for a line
/// can be ended. So nothing else may read the terminal afterwards.
pub fn typed() -> Receiver<String> {
    let (send, typed) = channel();
    std::thread::spawn(move || std::io::stdin().lines().map_while(Result::ok).try_for_each(|line| send.send(line)));
    typed
}

/// The program that opens a page where the person sees it, with its words. None in a remote shell and in an agent's session.
pub fn browser() -> Option<Vec<String>> {
    let far = ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"].iter().any(|name| variable(name).is_some());
    let screen = ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|name| variable(name).is_some());
    if far || !screen || base::computer::in_session_of_an_agent() {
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
