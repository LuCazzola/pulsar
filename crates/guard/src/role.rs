//! The role guard: the files that no session edits, and the acts on GitHub that belong to the human or to the runner. It needs no
//! answer from outside.
use std::path::Path;

use crate::call::{Asked, Call, Files};
use crate::note::{Note, Role};
use crate::paths::{Places, Real};
use crate::running::{GH_VALUES, GIT_VALUES, Run, running, subcommand, without_carried};
use crate::session::api::Api;
use crate::shell::base;
use crate::trust::is_work;
use crate::{Result, pattern, refuse};

/// Pulsar's own files: they decide what the agents do.
pub const OWN: [&str; 12] = [
    ".skills/pulsar/config.toml",
    ".skills/pulsar/RULES.md",
    ".skills/pulsar/STANDARDS.md",
    ".skills/pulsar/notes/",
    // From before 0.3.19. A computer with an older pulsar still takes its agents and its guard from them.
    ".skills/pulsar/PROTOCOL.md",
    ".skills/pulsar/WRITING.md",
    ".skills/pulsar/hooks/",
    ".skills/pulsar/agents/",
    ".skills/pulsar/constellations/",
    ".skills/pulsar/methods/",
    ".claude/settings.json",
    ".github/workflows/pulsar-owner.yml",
];
/// Those of its neighbours that decide what passes. Not `mkdocs.yml`: agents add each new page to its nav. And what a coding
/// agent loads as instructions by itself, in any folder: the reviewer would follow a file of the change that it judges.
const NEIGHBOURS: [&str; 13] = [
    ".skills/azimuth/azimuth.toml",
    ".skills/azimuth/RULES.md",
    ".skills/azimuth/tools/",
    ".skills/azimuth/tickets/README.md",
    "CLAUDE.md",
    "CLAUDE.local.md",
    "AGENTS.md",
    ".githooks/",
    ".claude/", // hooks, skills and agents: what the next session starts or follows
    ".mcp.json",
    "docs/parallax/parallax.toml",
    "docs/parallax/tools/",
    "docs/parallax/requirements.txt",
];
/// What no session of an agent edits: both lists.
pub const PROTECTED: [&str; OWN.len() + NEIGHBOURS.len()] = {
    let (mut all, mut at) = ([""; OWN.len() + NEIGHBOURS.len()], 0);
    while at < all.len() {
        all[at] = if at < OWN.len() { OWN[at] } else { NEIGHBOURS[at - OWN.len()] };
        at += 1;
    }
    all
};

/// Whether this call may run, as far as its role and the protected files go.
pub fn check(asked: &Asked, work: &Path, places: &Places) -> Result {
    let note = Note::of(work)?;
    match &asked.call {
        Call::Command(command) => check_command(command),
        Call::Files(files) if files.act.changes() && note.can == Role::Supervise => {
            refuse("a supervisor changes no file. What needs code is a task or an instruction for a squad.")
        }
        Call::Files(files) if files.act.changes() => check_edit(files, asked.folder(work), work, places, &note.protect),
        Call::Files(_) | Call::Subagent(_) | Call::Plain => Ok(()),
        // A connector (mail, files, GitHub...) acts outside every rule here, and anyone can write the text that an agent reads.
        Call::Other(tool) => {
            refuse(format!("agent sessions use no connector and no tool that pulsar does not know ({tool}); work through git and gh."))
        }
    }
}

// --- files --------------------------------------------------------------------

/// Without its case, because some disks do not tell it apart.
fn folded(text: &str) -> String {
    text.to_uppercase().to_lowercase()
}

/// Whether a changed file touches a protected one. A name with no `/` is that file at any depth. A single name that ends in `/`
/// is that folder at any depth. Anything else is one path, or one folder, from the top. A file in the place of a folder above
/// it counts too: a link does that.
pub fn touches(path: &str, place: &str) -> bool {
    let (path, bare) = (folded(path), folded(place.trim_end_matches('/')));
    let within = |inner: &str, outer: &str| inner.strip_prefix(outer).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    let from_top = within(&path, &bare) || within(&bare, &path);
    match (bare.contains('/'), place.ends_with('/')) {
        (true, _) => from_top,
        (false, true) => from_top || path.split('/').any(|name| name == bare),
        (false, false) => from_top || path.rsplit('/').next() == Some(&bare),
    }
}

fn check_edit(files: &Files, folder: &Path, work: &Path, places: &Places, more: &[String]) -> Result {
    let (top, temporary) = (Real::of(work)?, Real::of(&places.temporary)?);
    for written in &files.paths {
        let target = Real::of(&places.from(folder, written)?)?;
        // Outside the working copy a file tool could change the coding agent's own settings, its hooks included, for this
        // session and the person's. The temporary folder stays open.
        let Ok(inside) = target.path().strip_prefix(top.path()) else {
            if target.is_in(&temporary) && target != temporary {
                continue;
            }
            return refuse(format!("agent sessions edit files inside the working copy only, not {}.", target.path().display()));
        };
        let Some(inside) = inside.to_str() else { return refuse(format!("{} is no name in UTF-8.", target.path().display())) };
        if inside.is_empty() || PROTECTED.into_iter().chain(more.iter().map(String::as_str)).any(|place| touches(inside, place)) {
            return refuse(format!("{inside} is a protected file (see .skills/pulsar/RULES.md)."));
        }
    }
    Ok(())
}

// --- commands -----------------------------------------------------------------

const PUSH: &str =
    "a session puts no code on GitHub by itself. Commit, then run `pulsar push`: the runner checks the branch and pushes it.";
const WRITE: &str = "a session writes no code, pull request or commit status on GitHub by itself: the runner does it, after `pulsar pull`, \
                     `pulsar verdict`, `pulsar merge` or `pulsar drop`.";

fn check_command(command: &str) -> Result {
    let runs = running(command)?;
    for run in &runs {
        match run {
            Run::Git(words) => check_git(words)?,
            Run::Gh(words) => check_gh(words)?,
            Run::Pulsar(name) if name == "approve" => return approval(),
            Run::Pulsar(_) => {}
            Run::Text(text) => check_text(text)?,
        }
    }
    // The rules above read `gh` and `git`. An agent that reached GitHub's API another way would pass them.
    if pattern!(
        r"api\.github\.com|GH_TOKEN|GITHUB_TOKEN|GH_CONFIG_DIR|\bgh\s+auth\s+(token|login|refresh|switch|setup-git)\b|\bgit\b[^\n]*\scredential(-\w+)?\b|\bgit-credential|\bcredential\."
    )
    .is_match(&without_carried(command))
    {
        return refuse("agent sessions reach GitHub only through gh and git, never with the token directly.");
    }
    Ok(())
}

/// Whether a command approves a pull request, or may do so. One that cannot be read counts by its words. That is enough for a
/// question to a person, and no guard asks here.
pub fn approves(command: &str) -> bool {
    let approves = |run: &Run| match run {
        Run::Pulsar(name) => name == "approve",
        Run::Text(text) => names_approval(text),
        Run::Git(_) | Run::Gh(_) => false,
    };
    running(command).map_or_else(|_| names_approval(command), |runs| runs.iter().any(approves))
}

fn names_approval(text: &str) -> bool {
    pattern!(r#"(\bpulsar|\$\S*)["']?\s+["']?approve\b"#).is_match(text)
}

fn approval() -> Result {
    refuse("`pulsar approve` is the owner's command; an agent session does not approve.")
}

fn check_git(words: &[String]) -> Result {
    let Some((verb, args)) = words.split_first() else { return Ok(()) };
    match verb.as_str() {
        "push" => refuse(PUSH),
        "subtree" if args.iter().any(|arg| arg == "push") => refuse(PUSH),
        "branch" => {
            let deletes = |arg: &String| {
                let short = arg.starts_with('-') && !arg.starts_with("--") && arg.contains(['d', 'D']);
                short || arg.len() > 2 && "--delete".starts_with(arg.as_str()) // git takes a part of a long name
            };
            if args.iter().any(deletes) { check_names(args.iter().map(String::as_str)) } else { Ok(()) }
        }
        _ => Ok(()),
    }
}

/// The names after `git branch -D`.
fn check_names<'a>(mut words: impl Iterator<Item = &'a str>) -> Result {
    let ours = |name: &str| {
        let name = name.trim_matches(['\'', '"']);
        is_work(name.strip_prefix("origin/").unwrap_or(name))
    };
    if words.any(|word| !word.starts_with('-') && !ours(word)) {
        return refuse("agents delete only their work branches, agents/pulsar/<agent>/<name>.");
    }
    Ok(())
}

fn check_gh(words: &[String]) -> Result {
    if merges(words) {
        return refuse(WRITE);
    }
    match words.split_first() {
        Some((noun, args)) if noun == "api" => match Api::read(args)? {
            api if api.reads() => Ok(()),
            api => check_write(&api.path),
        },
        _ => Ok(()),
    }
}

/// `gh pr merge`, also with the repository in between: `gh pr -R o/r merge 5`.
fn merges(words: &[String]) -> bool {
    matches!(words, [noun, rest @ ..] if noun == "pr" && subcommand(rest, &GH_VALUES).0.first().is_some_and(|verb| verb == "merge"))
}

/// A write to this place of GitHub's API.
fn check_write(path: &str) -> Result {
    if pattern!(r"/(git|pulls|statuses|merges|contents)\b").is_match(path) {
        return refuse(WRITE);
    }
    if pattern!(r"/protection\b|/rulesets\b").is_match(path) {
        return refuse("branch protection is changed by the human only.");
    }
    if pattern!(r"/milestones\b").is_match(path) {
        return refuse(
            "milestones belong to the human. A finished one stays open: say in your report that it is met, and go to the next one.",
        );
    }
    Ok(())
}

/// Something that runs and was not read word by word.
fn check_text(text: &str) -> Result {
    if names_approval(text) {
        return approval();
    }
    if pattern!(r"\bgit\b[^|;&]*\bpush\b").is_match(text) {
        return refuse(PUSH);
    }
    for part in text.split(['|', ';', '&', '\n']) {
        // Each `git` and `gh` in it is read as a call, with the options that can stand in front of its command.
        let words: Vec<String> = part.split_whitespace().map(|word| word.trim_matches(['\'', '"', '(', ')', '`']).to_string()).collect();
        let calls = |name: &str, with_value: &[&str]| -> Vec<&[String]> {
            let at = words.iter().enumerate().filter(|(_, word)| base(word) == name).map(|(at, _)| at + 1);
            at.map(|at| subcommand(&words[at..], with_value).0).collect()
        };
        for call in calls("git", &GIT_VALUES) {
            check_git(call)?;
        }
        let gh = calls("gh", &GH_VALUES);
        if gh.iter().any(|call| merges(call)) {
            return refuse(WRITE);
        }
        let writes = pattern!(r"(?i)(?:-X|--method)[\s=]*(POST|PUT|PATCH|DELETE)\b").is_match(part)
            || pattern!(r"(?:^|\s)(?:-f|-F|--field|--raw-field|--input)(?:\s|=)").is_match(part)
                && !pattern!(r"(?i)(?:-X|--method)[\s=]*GET\b").is_match(part);
        if writes && gh.iter().any(|call| call.first().is_some_and(|noun| noun == "api")) {
            check_write(part)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const YES: &str = "pulsar approve 7";

    /// Text only: nothing in these approves.
    const TEXT: [&str; 20] = [
        "grep -rn 'YES' docs/",
        "rg \"YES\" | head -5",
        "sed -n '/YES/p' README.md",
        "echo \"the owner runs YES\"",
        "git commit -m \"docs: say when YES is needed\"",
        "git commit -am 'x: YES' && git status",
        "git log --grep 'YES'",
        "gh pr comment 3 --body \"run YES\"",
        "cat > notes.md <<'EOF'\nThe owner's step:\nYES\nEOF",
        "cat > notes.md <<EOF\nYES\nEOF\ngit add notes.md",
        "git commit -F - <<'EOF'\nfix: it's done\n\nYES\nEOF",
        "git commit -m \"$(cat <<'EOF'\nit's text (with YES\nEOF\n)\"",
        "python3 - <<'EOF'\nfrom pathlib import Path\nPath('a').write_text('YES')\nEOF",
        "python3 -c \"print('YES')\"",
        "ls  # YES",
        "pulsar record 5 --done 'YES is the next step'",
        "cat <<'EOF' > notes.md; bash tests/run.sh\nYES\nEOF",
        "X='YES'; echo \"$X\"",
        "find . -name '*.md' -newer x | grep 'YES'",
        "echo 'YES' | grep owner | wc -l",
    ];

    /// These run it, or may run it.
    const RUNS: [&str; 43] = [
        "YES",
        "cd x && YES",
        "/home/me/bin/YES",
        "python3 bin/YES",
        "pulsar 'approve' 7",
        "FOO=1 YES",
        "sudo YES",
        "timeout 5 YES",
        "env -u X YES",
        "if true; then YES; fi",
        "f() { YES; }; f",
        "(YES)",
        "echo $(YES)",
        "echo \"done: $(YES)\"",
        "echo `YES`",
        "bash -c 'YES'",
        "bash -lc \"cd x; YES\"",
        "eval 'YES'",
        "eval \"$(echo YES)\"",
        "echo 'YES' | bash",
        "echo 'YES' | tee log | sh",
        "printf '%s' 'YES' | xargs -I{} sh -c '{}'",
        "(echo 'YES') | bash",
        "{ echo 'YES'; } | bash",
        "{ echo 'YES'; } 2>&1 | bash",
        "bash <<'EOF'\nYES\nEOF",
        "cat <<'EOF' | bash\nYES\nEOF",
        "bash <<< 'YES'",
        "cat > notes.md <<EOF\n$(YES)\nEOF",
        "cat > run.sh <<'EOF'\nYES\nEOF\nbash run.sh",
        "cat >& run.sh <<'EOF'\nYES\nEOF\nbash run.sh",
        "echo 'YES' > run.sh && chmod +x run.sh && ./run.sh",
        "python3 - <<'EOF'\nimport os\nos.system('YES')\nEOF",
        "python3 -c \"import subprocess; subprocess.run(['pulsar', 'approve', '7'])\"",
        "X='YES'; $X",
        "P=pulsar; $P approve 7",
        "find . -exec YES \\;",
        "some-tool 'YES'",
        "echo it is; # a note\nYES",
        "ssh host 'YES'",
        "git -c alias.x='!YES' x",
        "git config alias.x '!YES'",
        "pulsar appr\\\nove 7",
    ];

    #[test]
    fn a_text_is_no_command() {
        for command in TEXT {
            assert_eq!(check_command(&command.replace("YES", YES)), Ok(()), "{command}");
        }
    }

    #[test]
    fn what_runs_or_may_run_is_read() {
        for command in RUNS {
            assert_eq!(check_command(&command.replace("YES", YES)), approval(), "{command}");
        }
    }

    #[test]
    fn what_cannot_be_followed_does_not_run() {
        use crate::shell::Unsure::{Open, Output};
        for (command, why) in [("bash <(echo 'YES')", Output), ("echo 'not closed; YES", Open)] {
            assert_eq!(check_command(&command.replace("YES", YES)), Err(why.into()), "{command}");
        }
    }

    #[test]
    fn a_branch_is_deleted_by_its_own_agent_only() {
        for command in [
            "git branch -D other",
            "git branch --del other",
            "git -C x branch -rd origin/main",
            "git branch -D agents/pulsar/main",
            "x; git branch -D $b",
            "env git branch -D other",
            "env git -C . branch -D other",
            "env -u A git --no-pager -c a.b=c branch -q -D other",
            "time -p /usr/bin/git branch other --delete",
            "find . -exec git --git-dir .git branch -f -d other \\;",
        ] {
            assert!(check_command(command).is_err(), "{command}");
        }
        for command in [
            "git branch -D agents/pulsar/a/issue-1",
            "git branch -dr origin/agents/pulsar/a/issue-1",
            "env git -C . branch -D agents/pulsar/a/issue-1",
            "env git -C . branch --list dev",
            "git branch --list dev",
            "git branch new",
        ] {
            assert_eq!(check_command(command), Ok(()), "{command}");
        }
    }

    #[test]
    fn a_merge_is_found_with_the_repository_in_between() {
        for command in [
            "gh pr merge 5",
            "gh -R o/r pr merge 5",
            "gh pr -R o/r merge 5",
            "gh pr --repo=o/r merge 5",
            "env gh pr merge 5",
            "env gh -R o/r pr merge 5",
            "env gh pr -R o/r merge 5",
        ] {
            assert_eq!(check_command(command), refuse(WRITE), "{command}");
        }
        for command in ["gh pr -R o/r view 5", "env gh -R o/r pr list --search merge"] {
            assert_eq!(check_command(command), Ok(()), "{command}");
        }
    }

    #[test]
    fn a_write_is_found_in_each_form_of_its_options() {
        for command in [
            "gh api -X DELETE repos/o/r/milestones/2",
            "gh api -XDELETE repos/o/r/milestones/2",
            "gh api -iXDELETE repos/o/r/milestones/2",
            "gh api --method=delete repos/o/r/milestones/2",
            "gh -R o/r api repos/o/r/milestones -ftitle=x",
            "gh api repos/o/r/rulesets --input x.json",
            "env gh -R o/r api -X DELETE repos/o/r/milestones/2",
            "find . -exec gh api -X DELETE repos/o/r/milestones/2 \\;",
        ] {
            assert!(check_command(command).is_err(), "{command}");
        }
        for command in [
            "gh api -X GET repos/o/r/milestones -f state=open",
            "gh api repos/o/r/issues/3 -F milestone=4",
            "gh api repos/o/r/issues/3/comments -f body='see /git/refs/heads/x and git push origin main'",
        ] {
            assert_eq!(check_command(command), Ok(()), "{command}");
        }
    }

    #[test]
    fn a_supervisor_changes_no_file() {
        let made = tempfile::tempdir().expect("a folder");
        let top = made.path().canonicalize().expect("its real path");
        let (work, temporary) = (top.join("work"), std::env::temp_dir());
        std::fs::create_dir(&work).expect("a folder");
        let places = Places { home: top.join("home"), state: top.join("state"), temporary };
        let does = |can: &str, tool: &str, path: &str| {
            let note = serde_json::json!({"can": can, "repository": "o/r", "protect": []});
            std::fs::write(top.join("session.json"), note.to_string()).expect("a note");
            let event = serde_json::json!({"tool_name": tool, "tool_input": {"file_path": path}}).to_string();
            crate::claude_code::read(&event).and_then(|asked| check(&asked, &work, &places))
        };
        let outside = std::env::temp_dir().join("a.md");
        for path in ["src/a.rs", "notes.md", outside.to_str().expect("UTF-8")] {
            for tool in ["Edit", "Write"] {
                assert!(does("supervise", tool, path).is_err_and(|said| said.to_string().contains("changes no file")), "{tool} {path}");
                assert_eq!(does("code", tool, path), Ok(()), "{tool} {path}");
            }
            assert_eq!(does("supervise", "Read", path), Ok(()), "{path}");
        }
    }

    #[test]
    fn a_place_is_protected_as_it_is_written() {
        for (path, place) in [
            ("a/b/conftest.py", "conftest.py"),
            ("a/deploy/x", "deploy/"),
            ("deploy", "deploy/"),
            ("a/b/c", "a/b"),
            ("a", "a/b/c.txt"),
            ("A/ſ", "a/s/"),
        ] {
            assert!(touches(path, place), "{path} {place}");
        }
        for (path, place) in [("conftest.pyc", "conftest.py"), ("x/a/b", "a/b"), ("a/bc", "a/b"), ("deployed/x", "deploy/")] {
            assert!(!touches(path, place), "{path} {place}");
        }
    }

    /// Each row of `tests/test_guard.sh` that an agent's session has: the code that it expects, its role, its name there and
    /// the call. The rows of a person's session are `hook questions`.
    #[test]
    fn each_row_of_the_python_guards_test() {
        let rows: Vec<(u8, String, String, String)> = serde_json::from_str(include_str!("test_guard_rows.json")).expect("the rows");
        let made = tempfile::tempdir().expect("a folder");
        let top = made.path().canonicalize().expect("its real path");
        let (work, temporary) = (top.join("work"), std::env::temp_dir());
        std::fs::create_dir(&work).expect("a folder");
        let places = Places { home: top.join("home"), state: top.join("state"), temporary };
        for (code, can, name, event) in rows {
            let note = serde_json::json!({"can": can, "repository": "o/r", "protect": ["GOALS.md", "conftest.py", ".github/", "configs/limits.yaml"]});
            std::fs::write(top.join("session.json"), note.to_string()).expect("a note");
            let event = event.replace("{work}", work.to_str().expect("UTF-8")).replace("{top}", top.to_str().expect("UTF-8"));
            let event = event.replace("{tmp}", places.temporary.to_str().expect("UTF-8"));
            let said = crate::claude_code::read(&event).and_then(|asked| check(&asked, &work, &places));
            assert_eq!(said.is_err(), code == 2, "{name}: {said:?}");
        }
    }
}
