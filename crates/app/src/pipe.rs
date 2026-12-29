//! What the Pulsar client asks of this program, through the pipes to its child `pulsar open --pipe`. One line asks, one line
//! answers with the same number. Only who started the program holds its pipes, so there is no port and no session here.
use std::io::{BufRead, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;

use base::Result;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Pulsar, Repos};

/// The longest line. A longer one ends the talk: nothing after it can be told from its rest.
const LINE_MOST: u64 = 20_000;
/// How many questions are worked on at once. One more is refused.
const AT_ONCE: usize = 8;

/// All that the client can ask for. A line with another word, or with one key more, is refused.
#[derive(Deserialize)]
#[serde(tag = "ask", rename_all = "lowercase", deny_unknown_fields)]
enum Ask {
    /// The version of this program.
    Version {
        id: u32,
    },
    /// Each linked repository.
    Repositories {
        id: u32,
    },
    Pause {
        id: u32,
        repo: String,
    },
    /// `reason`: pulsar's own reason that the window showed, "" for a person's pause.
    Resume {
        id: u32,
        repo: String,
        reason: String,
    },
}

impl Ask {
    fn id(&self) -> u32 {
        match self {
            Ask::Version { id } | Ask::Repositories { id } | Ask::Pause { id, .. } | Ask::Resume { id, .. } => *id,
        }
    }

    fn done(self, pulsar: &dyn Pulsar, version: &str) -> Result<Value> {
        pulsar.repos(match self {
            Ask::Version { .. } => return Ok(json!({"version": version})),
            Ask::Repositories { .. } => Repos::List,
            Ask::Pause { repo, .. } => Repos::Pause { repo },
            Ask::Resume { repo, reason, .. } => Repos::Resume { repo, reason },
        })
    }
}

/// Answer each line of `input` on `output`, until the client closes its end. A slow answer keeps no other one waiting.
pub fn pipe(pulsar: &dyn Pulsar, version: &str, input: impl BufRead, output: impl Write + Send) {
    let (mut input, output, working) = (input, Mutex::new(output), AtomicUsize::new(0));
    let say = |answer: Value| {
        let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
        // A client that is gone reads nothing, and the loop below ends by itself.
        let _ = output.write_all(format!("{answer}\n").as_bytes()).and_then(|()| output.flush());
    };
    thread::scope(|scope| {
        loop {
            let mut line = Vec::new();
            match input.by_ref().take(LINE_MOST).read_until(b'\n', &mut line) {
                Ok(1..) if line.ends_with(b"\n") => {}
                _ => return, // the end, half a line, or one that is too long
            }
            let Ok(ask) = serde_json::from_slice::<Ask>(&line) else {
                say(json!({"id": null, "fault": "this pulsar does not know that question"}));
                continue;
            };
            let id = ask.id();
            if working.fetch_add(1, Ordering::SeqCst) >= AT_ONCE {
                working.fetch_sub(1, Ordering::SeqCst);
                say(json!({"id": id, "fault": "too much at once: try again"}));
                continue;
            }
            let (say, working) = (&say, &working);
            scope.spawn(move || {
                say(match ask.done(pulsar, version) {
                    Ok(answer) => json!({"id": id, "answer": answer}),
                    Err(fault) => json!({"id": id, "fault": fault.to_string()}),
                });
                working.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
}
