//! The person at this terminal, and their answer.
use std::io::Write;

/// The one form of a yes or no: Enter is yes. A terminal that closes is no answer, and so no yes.
pub fn says_yes(question: &str) -> bool {
    let mut out = std::io::stdout();
    let _ = write!(out, "{question} [Y/n] ").and_then(|()| out.flush());
    let mut answer = String::new();
    let read = std::io::stdin().read_line(&mut answer).unwrap_or(0);
    read > 0 && ["", "y", "yes"].contains(&answer.trim().to_lowercase().as_str())
}
