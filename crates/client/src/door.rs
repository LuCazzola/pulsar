//! The way to `pulsar`: a child of the client that answers through its pipes. `crates/app/src/pipe.rs` is the other side.
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

/// What comes back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// One JSON object. It can stand in a script as it is.
    Answer(String),
    /// `pulsar` ended or did not start, and a question is still open. None of these gets an answer.
    Gone,
}

/// The longest answer. A longer one ends the talk.
const ANSWER_MOST: u64 = 4_000_000;

type Hear = Arc<dyn Fn(Heard) -> bool + Send + Sync>;

/// `pulsar` starts at the first question, and again at the next one after it ended: an update ends it.
pub struct Door {
    program: PathBuf,
    hear: Hear,
    child: Option<Running>,
}

struct Running {
    child: Child,
    asks: ChildStdin,
    /// The questions that this child got and did not answer yet.
    open: Arc<AtomicU64>,
}

impl Door {
    /// `hear` gets each answer, on a thread of its own. It returns false when nobody listens any more.
    pub fn new(program: PathBuf, hear: impl Fn(Heard) -> bool + Send + Sync + 'static) -> Door {
        Door { program, hear: Arc::new(hear), child: None }
    }

    /// Pass one question on. It has no end of a line in it.
    pub fn ask(&mut self, line: &str) {
        let line = format!("{line}\n");
        for _ in 0..2 {
            let is_over = self.child.as_mut().is_some_and(|now| !matches!(now.child.try_wait(), Ok(None)));
            if is_over {
                self.child = None;
            }
            if self.child.is_none() {
                self.child = self.start();
            }
            let Some(now) = &mut self.child else { break };
            now.open.fetch_add(1, Ordering::SeqCst);
            if now.asks.write_all(line.as_bytes()).is_ok() {
                return;
            }
            now.open.fetch_sub(1, Ordering::SeqCst); // the next child gets it
            self.end();
        }
        (self.hear)(Heard::Gone);
    }

    /// The next question starts the program that is installed then. This one still ends what it does now.
    pub fn renew(&mut self) {
        self.end();
    }

    fn start(&self) -> Option<Running> {
        let mut command = Command::new(&self.program);
        command.args(["open", "--pipe"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.spawn().ok()?;
        let (asks, answers) = (child.stdin.take()?, child.stdout.take()?);
        let (hear, open) = (self.hear.clone(), Arc::new(AtomicU64::new(0)));
        let left = open.clone();
        thread::spawn(move || {
            let mut answers = BufReader::new(answers);
            loop {
                let mut line = Vec::new();
                match answers.by_ref().take(ANSWER_MOST).read_until(b'\n', &mut line) {
                    Ok(1..) if line.ends_with(b"\n") => {}
                    _ => break,
                }
                // Read and written anew: what is no JSON object never gets to the page.
                let answer = serde_json::from_slice::<serde_json::Value>(&line).ok().filter(serde_json::Value::is_object);
                let Some(answer) = answer else { continue };
                let _ = left.try_update(Ordering::SeqCst, Ordering::SeqCst, |count| count.checked_sub(1));
                if !hear(Heard::Answer(answer.to_string())) {
                    return;
                }
            }
            if left.load(Ordering::SeqCst) > 0 {
                hear(Heard::Gone);
            }
        });
        Some(Running { child, asks, open })
    }

    /// Without its input the program ends by itself, after what it does now.
    fn end(&mut self) {
        if let Some(Running { mut child, asks, .. }) = self.child.take() {
            drop(asks);
            thread::spawn(move || child.wait());
        }
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.end();
    }
}
