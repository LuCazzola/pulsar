//! `pulsar setup plan`, and the hook of the plugin that asks the person about the plan before it starts.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use ::setup::plan::{self, Number};
use ::setup::project::Project;
use ::setup::yes::{self, Question};
use base::computer::{in_session_of_an_agent, variable};
use base::ordered::{Json, Ordered};
use base::text::pattern;
use base::{Computer, Fault, Result, fail};
use regex::Regex;
use serde_json::{Value, json};

const OWNERS: &str = "`pulsar setup` is the owner's; an agent session does not run it";

/// Shows what a setup would change. Only the plan's own file is written, on this computer.
pub fn plan(computer: &Computer, folder: &Path, answers: Option<&Path>) -> Result<()> {
    if in_session_of_an_agent() {
        return fail(OWNERS);
    }
    let given = answers.map_or_else(|| Ok(Json::Object(Ordered::default())), read)?;
    let plan = plan::make(&Project::of(computer, folder)?, &given)?;
    computer.tell(format!("{}\n\nTo start: pulsar setup apply --plan {}", plan.text, plan.number));
    Ok(())
}

fn read(file: &Path) -> Result<Json> {
    let unread = |error: String| Fault::new(format!("{} cannot be read as JSON: {error}", file.display()));
    let text = std::fs::read_to_string(file).map_err(|error| unread(error.to_string()))?;
    serde_json::from_str(&text).map_err(|error| unread(error.to_string()))
}

enum Answer {
    /// A command that is not the start of a setup.
    Silent,
    Deny(String),
    /// The person sees the text. Their yes runs this input in place of the session's.
    Ask {
        text: String,
        input: Value,
    },
    /// The same without a question: the person started the session so.
    Allow {
        text: String,
        input: Value,
    },
}

/// Before a session's command: the start of a setup shows its plan first, and needs the person's yes. It stands apart from the
/// other hooks, because on a doubt it refuses.
pub fn consent() -> Option<Value> {
    let mut input = Vec::new();
    let read = std::io::stdin().read_to_end(&mut input);
    let (decision, reason, input) = match read.map_or_else(|error| deny(format!("the command cannot be read: {error}")), |_| judge(&input))
    {
        Answer::Silent => return None,
        Answer::Deny(why) => ("deny", why, None),
        Answer::Ask { text, input } => ("ask", text, Some(input)),
        Answer::Allow { text, input } => ("allow", text, Some(input)),
    };
    let mut answer = json!({"hookEventName": "PreToolUse", "permissionDecision": decision, "permissionDecisionReason": reason});
    if let Some(input) = input {
        answer["updatedInput"] = input;
    }
    Some(json!({ "hookSpecificOutput": answer }))
}

fn deny(why: impl AsRef<str>) -> Answer {
    Answer::Deny(format!("pulsar setup: {}", why.as_ref()))
}

fn judge(input: &[u8]) -> Answer {
    static START: LazyLock<Regex> = LazyLock::new(|| pattern(r"\bsetup\s+apply\b"));
    static ALONE: LazyLock<Regex> = LazyLock::new(|| {
        let places = [
            r#""[^"$`\\\n]*/pulsar""#,
            r#"(?:\$\{?CLAUDE_PLUGIN_ROOT\}?|"\$\{?CLAUDE_PLUGIN_ROOT\}?")/bin/pulsar"#,
            r"(?:[\w.~+/-]*/)?pulsar",
        ];
        pattern(&format!(r"^\s*(?:python3 )?(?:{}) setup apply (--plan)[ =]([0-9a-f]{{10}})\s*$", places.join("|")))
    });
    let starts = |text: &str| START.is_match(text) && text.contains("--plan");
    let event: Value = serde_json::from_slice(input).unwrap_or_default();
    let Some(command) = event["tool_input"]["command"].as_str() else {
        // Another tool has no command. One that names a setup, in a form that this hook does not know, does not pass.
        let names_one = starts(&String::from_utf8_lossy(input));
        return if names_one { deny("this call cannot be read, so the person cannot be asked about it.") } else { Answer::Silent };
    };
    if !starts(command) {
        return Answer::Silent;
    }
    if command.contains("--yes") {
        return deny("only the person's answer adds `--yes`. Leave it out.");
    }
    let alone = ALONE.captures(command).and_then(|found| Some((found.get(1)?.start(), Number::of(&found[2])?)));
    let Some((at, number)) = alone else {
        return deny(
            "write `pulsar setup apply --plan <number>` as a command of its own, with the number that `pulsar setup plan` prints, \
             and nothing beside it.",
        );
    };
    if in_session_of_an_agent() {
        return Answer::Deny(format!("{OWNERS}."));
    }
    let by_word = variable("PULSAR_HUMAN").is_some_and(|word| word == "1");
    if !by_word && ["bypassPermissions", "dontAsk"].iter().any(|mode| event["permission_mode"] == *mode) {
        return deny(format!("it needs the person's yes, and this session shows no question. The person runs in a terminal: {command}"));
    }
    let asked = Computer::here().and_then(|computer| {
        computer.keep_private();
        yes::ask(&computer, &number)
    });
    let Question { text, word } = match asked {
        Ok(Some(question)) => question,
        Ok(None) => return deny(format!("there is no plan {number}. Run `pulsar setup plan` first.")),
        Err(fault) => return deny(format!("the question cannot be shown: {fault}")),
    };
    let mut input = event["tool_input"].clone();
    input["command"] = json!(format!("{}--yes {word} {}", &command[..at], &command[at..]));
    let text = format!("{text}\n\nSay yes to start this setup.");
    if by_word { Answer::Allow { text, input } } else { Answer::Ask { text, input } }
}

/// The arguments of `pulsar setup plan`.
#[derive(clap::Args)]
pub struct Plan {
    /// A JSON file with what differs from the proposal
    #[arg(long)]
    pub answers: Option<PathBuf>,
    #[arg(long, default_value = ".")]
    pub path: PathBuf,
}
