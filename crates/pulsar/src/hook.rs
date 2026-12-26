//! The hooks of the plugin. Each one runs in a person's own session, so it never stops one: what it cannot read, or does not
//! know, makes it silent, and it ends with 0. A session that has nothing to do with pulsar gets no word from it. Two hooks
//! can refuse a call. `setup-consent` stands before the start of a setup, and refuses it on a doubt. [`Hook::Questions`]
//! refuses where the person wants to be asked, and the session shows no question.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::LazyLock;

use base::Computer;
use base::computer::{in_session_of_an_agent, variable};
use base::programs::end_of;
use base::text::{json, pattern};
use base::version::Version;
use clap::Subcommand;
use guard::{claude_code, questions, writing};
use regex::Regex;
use serde_json::{Value, json};

#[derive(Subcommand)]
pub enum Hook {
    /// At the start of a session: says when the program that the timers start is older than this one
    RunnerAge,
    /// Before a command: shows the person the plan of a setup that starts, and asks
    SetupConsent,
    /// At the end of an answer: asks for one rewrite when it breaks the rules of WRITING.md that can be counted
    Writing,
    /// Before a tool call: asks before an edit of pulsar's own files and before `pulsar approve`, where the person wants that
    Questions,
}

pub fn run(hook: &Hook) -> ExitCode {
    let answer = match hook {
        Hook::SetupConsent => crate::setup::consent(), // first: it refuses an agent's session, and is not silent there
        _ if in_session_of_an_agent() => None,
        Hook::RunnerAge => runner_age(),
        Hook::Writing => rewrite(),
        Hook::Questions => match question() {
            Some(Question { why, unasked: true }) => {
                let _ = writeln!(std::io::stderr(), "pulsar: {why}");
                return ExitCode::from(2); // for the coding agent no other code is a refusal
            }
            asked => asked.map(|asked| claude_code::question(&format!("pulsar: {} Say yes if you want this.", asked.why))),
        },
    };
    if let Some(answer) = answer {
        let _ = writeln!(std::io::stdout(), "{}", json(&answer));
    }
    ExitCode::SUCCESS
}

/// The folder of the session, when its repository uses pulsar.
fn project() -> Option<PathBuf> {
    let project = variable("CLAUDE_PROJECT_DIR").map_or_else(|| PathBuf::from("."), PathBuf::from);
    project.join(base::repository::CONFIG).is_file().then_some(project)
}

struct Question {
    why: String,
    /// The session would show it to nobody.
    unasked: bool,
}

/// None where the person did not switch the questions on: that comes before all else, because it holds for nearly everybody.
fn question() -> Option<Question> {
    let places = crate::guards::places().ok()?;
    if variable("PULSAR_HUMAN").as_deref() == Some("1") || !places.state.join("questions").exists() {
        return None;
    }
    let project = std::path::absolute(project()?).ok()?;
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).ok()?;
    let asked = claude_code::read(&text).ok()?;
    questions::about(&asked, &project, &places).map(|why| Question { why, unasked: asked.unasked })
}

/// An update of the plugin does not replace the program that the timers start.
fn runner_age() -> Option<Value> {
    project()?;
    let (mine, theirs) = (plugin_version(), version_of(&Computer::here().ok()?.installed())?);
    let line = format!(
        "pulsar: the timers run the runner {theirs}, and the plugin is {mine}. Run /pulsar:init to update this repository and the runner."
    );
    is_older(&theirs, &mine).then(|| json!({ "systemMessage": line }))
}

/// The version of the plugin whose hook this is. The installed program can be the one that runs the hook, so its own version
/// says nothing about the plugin. Without the plugin's folder, it is the version of this program.
fn plugin_version() -> String {
    let file = variable("CLAUDE_PLUGIN_ROOT").map(|root| Path::new(&root).join(".claude-plugin/plugin.json"));
    let plugin = file.and_then(|file| std::fs::read(file).ok()).and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    let version = plugin.and_then(|plugin| plugin["version"].as_str().map(str::to_string));
    version.unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

/// The version of an installed program: the one in Python has it in its text, and a compiled one says it.
fn version_of(program: &Path) -> Option<String> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?m)^VERSION = "([^"]+)""#));
    const SECONDS: u64 = 3;
    let bytes = std::fs::read(program).ok()?;
    if bytes.starts_with(b"\x7fELF") {
        let mut ask = Command::new(program);
        ask.arg("--version");
        return end_of(ask, Some(SECONDS)).text().strip_prefix("pulsar ").map(str::to_string);
    }
    LINE.captures(&String::from_utf8_lossy(&bytes)).map(|found| found[1].to_string())
}

/// A program whose version nobody can read is one to replace too.
fn is_older(theirs: &str, mine: &str) -> bool {
    Version::of(theirs) < Version::of(mine)
}

/// Never a second time: the coding agent says when a hook already sent the answer back.
fn rewrite() -> Option<Value> {
    /// Sentences a little too long are not worth a second answer.
    const FEW: usize = 3;
    const WORDS_MOST: usize = 300;
    let mut input = Vec::new();
    std::io::stdin().read_to_end(&mut input).ok()?;
    let event: Value = serde_json::from_slice(&input).ok()?;
    let answer = event["last_assistant_message"].as_str()?;
    if event["stop_hook_active"] == true || !in_skill_of_pulsar(Path::new(event["transcript_path"].as_str()?))? {
        return None;
    }
    let found = writing::count(answer);
    let mut faults = found.faults;
    let few = faults.len() < FEW;
    if found.words > WORDS_MOST {
        let words = found.words;
        faults.push(format!(
            "{words} words in the message, {WORDS_MOST} at most: keep what the person must know or decide, and offer the rest"
        ));
    }
    if found.questions > 1 {
        faults.push(format!("{} questions in one message: ask the first one alone", found.questions));
    }
    if few && found.words <= WORDS_MOST && found.questions <= 1 {
        return None;
    }
    faults.truncate(8);
    let reason = format!(
        "pulsar: this answer breaks the writing rules of pulsar's skills. Send it once more, shorter, and lose no fact the person needs. \
         Do not mention this check.\n- {}",
        faults.join("\n- ")
    );
    Some(json!({"decision": "block", "reason": reason}))
}

/// Whether the last skill or command in the transcript of a session is one of pulsar's.
fn in_skill_of_pulsar(transcript: &Path) -> Option<bool> {
    /// Bytes from the end that are read.
    const TAIL: u64 = 4_000_000;
    static USED: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r#"<command-name>/?([\w:-]+)</command-name>|"name":\s*"Skill",\s*"input":\s*\{\s*"skill":\s*"([\w:-]+)""#)
    });
    let mut file = File::open(transcript).ok()?;
    let size = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(TAIL))).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let last = USED.captures_iter(&text).last()?;
    Some(last.get(1).or(last.get(2))?.as_str().starts_with("pulsar:"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_before_its_release_is_the_older_one() {
        for (theirs, mine, older) in [
            ("0.4.0-dev", "0.4.0", true),
            ("0.4.0", "0.4.0-dev", false),
            ("0.4.0-dev", "0.4.0-dev", false),
            ("0.3.22", "0.4.0-dev", true),
            ("0.10.0", "0.9.0", false),
            ("no version", "0.4.0", true),
        ] {
            assert_eq!(is_older(theirs, mine), older, "{theirs} and {mine}");
        }
    }
}
