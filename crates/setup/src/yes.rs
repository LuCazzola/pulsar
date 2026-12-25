//! The person's yes to a plan in a coding agent's session. The plugin's hook shows the plan, and adds a word to the command that
//! is made for this one question. The word counts once, for one hour, and only for the text that was shown.
//!
//! It stops a slip, not a disguise: a session that writes the note itself passes for a person.
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use base::text::sha256;
use base::{Computer, Fault, Result, files};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

use crate::plan::{Number, text_of};

/// How long a question counts for its plan.
const SECONDS: f64 = 3600.0;

/// What a question leaves on this computer. The word itself stands only in the command of the person's yes.
#[derive(Serialize, Deserialize)]
struct Asked {
    at: f64,
    yes: String,
    text: String,
}

/// A question to the person.
pub struct Question {
    /// The plan as the program wrote it.
    pub text: String,
    /// What the command needs to be the answer to it.
    pub word: String,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64())
}

/// Makes the question of a plan, None when there is no such plan. An earlier question of it counts no more.
pub fn ask(computer: &Computer, number: &Number) -> Result<Option<Question>> {
    let Some(text) = text_of(computer, number)? else { return Ok(None) };
    let mut bytes = [0; 16];
    SystemRandom::new().fill(&mut bytes).map_err(|_| Fault::new("this computer gives no random number"))?;
    let word: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let asked = Asked { at: now(), yes: sha256(word.as_bytes()), text: sha256(text.as_bytes()) };
    let asked = serde_json::to_string(&asked).expect("a question is JSON");
    files::write_whole(&number.file(computer, "asked"), &asked)?;
    Ok(Some(Question { text, word }))
}

/// Whether the word is the person's yes to exactly this text. The question is gone after it, whatever the word is.
pub fn answered(computer: &Computer, number: &Number, word: &str, text: &str) -> bool {
    let (note, taken) = (number.file(computer, "asked"), number.file(computer, &format!("taken-{}", std::process::id())));
    // One step, so of two commands at the same time only one has it.
    if fs::rename(&note, &taken).is_err() {
        return false;
    }
    let asked = fs::read(&taken).ok().and_then(|asked| serde_json::from_slice::<Asked>(&asked).ok());
    let gone = fs::remove_file(&taken).is_ok();
    asked.is_some_and(|asked| {
        let age = now() - asked.at;
        gone && (0.0..SECONDS).contains(&age) && asked.yes == sha256(word.as_bytes()) && asked.text == sha256(text.as_bytes())
    })
}
