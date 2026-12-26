//! What Claude Code hands a hook before a tool call. Another coding agent gets a module with the same function.
use serde_json::{Map, Value, json};

use crate::call::{Act, Asked, Call, Files, Subagent};
use crate::{Refused, Result, refuse};

/// Tools of a session that pass every guard: they plan, or they load what the agent has already.
const PLAIN: [&str; 9] =
    ["Skill", "SubagentHandback", "TaskCreate", "TaskGet", "TaskList", "TaskStop", "TaskUpdate", "TodoWrite", "ToolSearch"];
/// What a subagent may be started with.
const SUBAGENT: [&str; 6] = ["description", "effort", "model", "prompt", "run_in_background", "subagent_type"];

/// The tool call in the text on standard input.
pub fn read(text: &str) -> Result<Asked> {
    let event: Value = serde_json::from_str(text).map_err(|error| Refused::unchecked(format!("the hook got no JSON: {error}")))?;
    let Some(event) = event.as_object() else { return Err(Refused::unchecked("the hook got no JSON object")) };
    let tool = said(event, "tool_name")?;
    let empty = Map::new();
    let given = match event.get("tool_input") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(given)) => given,
        Some(_) => return Err(Refused::unchecked("`tool_input` is no object")),
    };
    let cwd = Some(said(event, "cwd")?).filter(|cwd| !cwd.is_empty()).map(Into::into);
    let call = match tool {
        "Bash" => Call::Command(needed(given, "command")?.into()),
        "Read" => files(Act::Read, given)?,
        "Edit" | "MultiEdit" | "NotebookEdit" => files(Act::Edit, given)?,
        "Write" => files(Act::Write, given)?,
        "Grep" => files(Act::Search, given)?,
        "Glob" => match files(Act::Search, given)? {
            Call::Files(files) => Call::Files(Files { pattern: said(given, "pattern")?.into(), ..files }),
            other => other,
        },
        "Agent" | "Task" => Call::Subagent(Subagent {
            model: said(given, "model")?.into(),
            effort: said(given, "effort")?.into(),
            fork: said(given, "subagent_type")? == "fork",
            unknown: given.keys().filter(|key| !SUBAGENT.contains(&key.as_str())).cloned().collect(),
        }),
        tool if PLAIN.contains(&tool) => Call::Plain,
        tool => Call::Other(tool.into()),
    };
    let unasked = event.get("permission_mode").is_some_and(|mode| mode == "bypassPermissions");
    Ok(Asked { call, cwd, unasked })
}

/// What a hook prints so that the person is asked before the call.
pub fn question(why: &str) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "ask", "permissionDecisionReason": why}})
}

fn files(act: Act, given: &Map<String, Value>) -> Result<Call> {
    let mut paths = Vec::new();
    for key in ["file_path", "notebook_path", "path"] {
        paths.extend(Some(said(given, key)?).filter(|path| !path.is_empty()).map(str::to_string));
    }
    if paths.is_empty() && act != Act::Search {
        return Err(Refused::unchecked("the call names no file"));
    }
    let content = if act == Act::Write { said(given, "content")?.into() } else { String::new() };
    Ok(Call::Files(Files { act, paths, pattern: String::new(), content }))
}

/// A text, "" when it is not there.
fn said<'a>(of: &'a Map<String, Value>, key: &str) -> Result<&'a str> {
    match of.get(key) {
        None | Some(Value::Null) => Ok(""),
        Some(Value::String(text)) => Ok(text),
        Some(_) => Err(Refused::unchecked(format!("`{key}` is no text"))),
    }
}

fn needed<'a>(of: &'a Map<String, Value>, key: &str) -> Result<&'a str> {
    match said(of, key)? {
        "" => refuse(format!("the call has no `{key}`")),
        text => Ok(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_in_another_form_is_refused() {
        for text in [
            "",
            "[]",
            "null",
            r#"{"tool_name": "Bash""#,
            r#"{"tool_name": 5}"#,
            r#"{"tool_name": "Bash"}"#,
            r#"{"tool_name": "Bash", "tool_input": "ls"}"#,
            r#"{"tool_name": "Bash", "tool_input": {"command": ["ls"]}}"#,
            r#"{"tool_name": "Bash", "tool_input": {"command": "ls"}, "cwd": 5}"#,
            r#"{"tool_name": "Read", "tool_input": {}}"#,
            r#"{"tool_name": "Edit", "tool_input": {"file_path": {"a": 1}}}"#,
        ] {
            assert!(read(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_tool_that_nobody_knows_is_named_so() {
        for tool in ["", "Monitor", "mcp__mail__send", "bash"] {
            let asked = read(&serde_json::json!({"tool_name": tool}).to_string()).expect("a call");
            assert!(matches!(asked.call, Call::Other(name) if name == tool), "{tool}");
        }
        assert!(matches!(read(r#"{"tool_name": "TaskUpdate"}"#).expect("a call").call, Call::Plain));
    }
}
