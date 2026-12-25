//! The two questions in a person's own session, for a person who wants them: `pulsar set questions on`.
//!
//! No agent's session comes here: [`crate::role`] refuses it both acts.
use std::path::Path;

use crate::call::{Asked, Call, Files};
use crate::paths::{Places, Real};
use crate::role::{OWN, approves, touches};

/// Why the person is asked before this call. None for each other call, and for one that cannot be read: this is a question and
/// no lock, and nothing may slow a person's own work. `project` is the folder of the session.
pub fn about(asked: &Asked, project: &Path, places: &Places) -> Option<String> {
    match &asked.call {
        Call::Command(command) if approves(command) => {
            Some("`pulsar approve` posts the owner's approval of a pull request, with no review.".into())
        }
        Call::Files(files) if files.act.changes() => {
            let file = own_file(files, asked.folder(project), project, places)?;
            Some(format!("{file} is one of pulsar's own files: it decides what the agents do."))
        }
        _ => None,
    }
}

/// The first of the files that is pulsar's own, from the top of the project.
fn own_file(files: &Files, folder: &Path, project: &Path, places: &Places) -> Option<String> {
    let top = Real::of(project).ok()?;
    let own = |written: &String| {
        let target = Real::of(&places.from(folder, written).ok()?).ok()?;
        let inside = target.path().strip_prefix(top.path()).ok()?.to_str()?;
        (!inside.is_empty() && OWN.iter().any(|place| touches(inside, place))).then(|| inside.to_string())
    };
    files.paths.iter().find_map(own)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn only_the_two_acts_are_asked_about() {
        let made = tempfile::tempdir().expect("a folder");
        let project = made.path().join("demo");
        std::fs::create_dir_all(project.join(".skills/pulsar")).expect("folders");
        std::os::unix::fs::symlink(project.join(".skills"), made.path().join("way")).expect("a link");
        let places = Places { home: made.path().into(), state: made.path().join("state"), temporary: made.path().join("tmp") };
        let asks = |tool: &str, input: Value| {
            let call = json!({"tool_name": tool, "tool_input": input, "cwd": project.join(".skills")}).to_string();
            about(&crate::claude_code::read(&call).expect("a call"), &project, &places).is_some()
        };
        let edits = |path: &str| asks("Edit", json!({"file_path": path}));
        let whole = |path: &str| made.path().join(path).display().to_string();
        for path in
            [&whole("demo/.skills/pulsar/config.toml"), &whole("way/pulsar/notes/x.md"), "pulsar/RULES.md", "../.claude/settings.json"]
        {
            assert!(edits(path), "{path}");
        }
        for path in [&whole("demo/src/a.py"), &whole("demo/CLAUDE.md"), &whole("x/.skills/pulsar/config.toml"), "~x/y", "azimuth/RULES.md"]
        {
            assert!(!edits(path), "{path}");
        }
        assert!(!asks("Read", json!({"file_path": whole("demo/.skills/pulsar/config.toml")})));
        for command in ["cd x && pulsar approve 7", "echo 'not closed; pulsar approve 7"] {
            assert!(asks("Bash", json!({"command": command})), "{command}");
        }
        for command in ["echo 'not closed; ls", "git push", "grep 'pulsar approve 7' x", "pulsar status", "gh pr merge 5"] {
            assert!(!asks("Bash", json!({"command": command})), "{command}");
        }
    }
}
