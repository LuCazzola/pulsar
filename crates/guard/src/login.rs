//! The login guard: what no tool of a session may read. The file tools of a coding agent run outside the sandbox, so this holds
//! them to the same lists. It also refuses each tool that pulsar does not know.
use std::path::Path;

use serde::Deserialize;

use crate::call::{Act, Asked, Call, Files};
use crate::note::beside;
use crate::paths::{Places, Real};
use crate::{Refused, Result, pattern, refuse};

/// `reads.json` beside the working copy: what the file tools may not read, and what is opened again inside it.
#[derive(Deserialize)]
struct Lists {
    hidden: Vec<String>,
    opened: Vec<String>,
}

/// Whether this call may run, as far as a secret goes.
pub fn check(asked: &Asked, work: &Path, places: &Places) -> Result {
    match &asked.call {
        Call::Plain | Call::Subagent(_) => Ok(()),
        Call::Other(_) => refuse(
            "agent sessions do not have this tool: pulsar's guards cannot read what it does. Use the shell, the file tools and `gh`.",
        ),
        Call::Command(command) if pattern!(r"hosts\.ya?ml|(?:\.\./+|/runs/\S*/)gh(?:[^\w.-]|$)").is_match(command) => {
            refuse("this command names the session's GitHub login: use `gh` and `git`, which read it themselves.")
        }
        Call::Command(_) => Ok(()),
        Call::Files(files) => check_files(files, asked.folder(work), work, places),
    }
}

fn check_files(files: &Files, folder: &Path, work: &Path, places: &Places) -> Result {
    let path = beside(work, "reads.json");
    let lists = std::fs::read_to_string(&path).map_err(|error| error.to_string());
    let lists: Lists = lists
        .and_then(|text| serde_json::from_str(&text).map_err(|error| error.to_string()))
        .map_err(|error| Refused::unchecked(format!("{}: {error}", path.display())))?;
    let real = |written: &String| Real::of(&places.from(folder, written)?);
    let hidden = lists.hidden.iter().map(real).collect::<Result<Vec<_>>>()?;
    let mut opened = lists.opened.iter().map(real).collect::<Result<Vec<_>>>()?;
    opened.push(Real::of(&places.temporary)?);
    let (state, own, texts) = (Real::of(&places.state)?, Real::of(work)?, Real::of(&beside(work, "texts"))?);

    let mut written = files.paths.clone();
    if written.is_empty() {
        written.push(folder.display().to_string());
    }
    if files.pattern.starts_with(['/', '~']) || files.pattern.starts_with("..") {
        let start = files.pattern.split(['*', '?', '[', '{']).next().unwrap_or_default();
        written.push(start.into());
    }
    let search = files.act == Act::Search;
    for name in &written {
        let target = real(name)?;
        let of_git = |path: &Path| path.components().any(|part| part.as_os_str().eq_ignore_ascii_case(".git"));
        if files.act.changes() && (of_git(Path::new(name)) || of_git(target.path())) {
            return refuse(format!("{name} is git's own: a file tool changes nothing there. Use `git`."));
        }
        if ["/proc", "/sys", "/dev"].iter().any(|system| target.path().starts_with(system)) {
            return refuse(format!("{name} shows this computer's programs, not the project: use the shell, which has its own."));
        }
        let ours = target.is_in(&own) || files.act == Act::Read && target.is_in(&texts);
        if target.is_in(&state) && !ours || search && state.is_in(&target) {
            return refuse("the runner's state holds the sessions' GitHub logins: stay in your working copy.");
        }
        let covered = hidden.iter().any(|place| target.is_in(place)) && !opened.iter().any(|place| target.is_in(place));
        if covered || search && hidden.iter().any(|place| place.is_in(&target)) {
            return refuse(format!("{name} is hidden from agent sessions (`[sandbox] deny_read`): stay in your working copy."));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_that_names_the_login_is_refused() {
        let made = tempfile::tempdir().expect("a folder");
        let places = Places { home: made.path().into(), state: made.path().join("state"), temporary: made.path().join("tmp") };
        let passes = |command: &str| {
            let asked = Asked { call: Call::Command(command.into()), cwd: None, unasked: false };
            check(&asked, &made.path().join("state/runs/a/1/work"), &places).is_ok()
        };
        for command in ["cat ../gh/hosts.yml", "ls ../gh", "cat ..//gh", "ls /x/runs/a/1/gh; ls", "cat hosts.yaml"] {
            assert!(!passes(command), "{command}");
        }
        for command in ["gh issue view 5", "ls ../ghost", "ls ../gh-pages", "ls src/gh", "ls ../gh.txt"] {
            assert!(passes(command), "{command}");
        }
    }
}
