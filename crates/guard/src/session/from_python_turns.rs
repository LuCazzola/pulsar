//! The former Python tests that hold a session over several calls, or need files on disk. Each test here has the
//! name of the one there.
use std::os::unix::fs::symlink;
use std::process::Command;

use serde_json::json;

use super::*;

/// Issues that the owner opened.
struct Owners;

impl GitHub for Owners {
    fn get(&self, path: &str) -> Result<Value, String> {
        if path.contains("/pulls?") {
            return Ok(json!([])); // none is open
        }
        let owner = json!({"login": "acme", "id": 1, "type": "User"});
        let Some((_, number)) = path.split_once("/issues/") else { return Ok(json!({"owner": owner})) };
        if number.contains("/comments") {
            return Ok(json!([])); // an empty notebook
        }
        // Alice works on #9.
        let assignees = if number == "9" { json!([{"login": "alice"}]) } else { json!([]) };
        Ok(json!({"number": number.parse::<u64>().ok(), "node_id": number, "user": owner, "labels": [], "assignees": assignees}))
    }

    fn about(&self, _: &str, ids: &[&str]) -> Result<Value, String> {
        let none = json!({"totalCount": 0, "filteredCount": 0, "nodes": []});
        let node = |id: &&str| json!({"id": id, "lastEditedAt": null, "userContentEdits": none, "timelineItems": none});
        Ok(json!({"data": {"nodes": ids.iter().map(node).collect::<Vec<_>>()}}))
    }
}

/// One session: what the runner noted about it, and its working copy.
struct Turns {
    _made: tempfile::TempDir,
    top: PathBuf,
    work: PathBuf,
}

impl Turns {
    fn new(more: Value) -> Turns {
        let made = tempfile::tempdir().expect("a folder");
        let top = made.path().canonicalize().expect("its real path");
        let work = top.join("work");
        std::fs::create_dir_all(work.join(".pulsar-run")).expect("folders");
        let mut note = json!({"can": "code", "repository": "acme/demo", "protect": []});
        note.as_object_mut().expect("an object").extend(more.as_object().expect("an object").clone());
        std::fs::write(top.join("session.json"), note.to_string()).expect("a note");
        Turns { _made: made, top, work }
    }

    /// Why the call does not run, or "".
    fn asks(&self, tool: &str, input: Value, cwd: &Path) -> String {
        let call = json!({"tool_name": tool, "tool_input": input, "cwd": cwd}).to_string();
        let places = Places { home: self.top.join("home"), state: self.top.join("state"), temporary: self.top.join("tmp") };
        let given = Given { work: &self.work, places: &places, github: &Owners, efforts: &["low", "medium", "high", "xhigh", "max"] };
        let said = crate::claude_code::read(&call).and_then(|asked| check(&asked, &given));
        said.and_then(|next| {
            let taken: Vec<(&str, bool)> = next.tasks.iter().map(|task| (task.as_str(), true)).collect();
            settle(&self.work, &taken)
        })
        .map_or_else(|why| why.to_string(), |()| String::new())
    }

    fn bash(&self, command: &str) -> String {
        self.asks("Bash", json!({"command": command}), &self.work)
    }

    fn passes(&self, commands: &[&str]) {
        for command in commands {
            assert_eq!(self.bash(command), "", "{command}");
        }
    }

    fn refuses(&self, word: &str, commands: &[&str]) {
        for command in commands {
            let said = self.bash(command);
            assert!(said.contains(word), "{command}: {said}");
        }
    }
}

fn state(number: u32, state: &str) -> String {
    format!("python3 .skills/azimuth/tools/set_state.py {number} {state}")
}

#[test]
fn a_session_takes_no_more_than_its_tasks() {
    let session = Turns::new(json!({"max_tasks": 2}));
    session.passes(&[&state(5, "in-progress"), &state(7, "in-progress"), &state(5, "in-review")]);
    let labels = "gh api repos/acme/demo/issues/8/labels -f labels[]=in-progress";
    session.refuses("took its 2 task(s) (max_tasks): #5, #7", &[&state(8, "in-progress"), labels]);
}

#[test]
fn each_way_to_move_an_issue_asks_what_the_move_asks() {
    let ways: [fn(u32, &str) -> String; 3] = [
        |number, state| format!("gh api repos/acme/demo/issues/{number}/labels -f labels[]={state}"),
        |number, state| format!("gh issue edit {number} --add-label {state}"),
        state,
    ];
    for way in ways {
        Turns::new(json!({})).refuses("so a person works on it", &[&way(9, "ready-for-agent")]);
        Turns::new(json!({"can": "plan"})).refuses("Acceptance checks", &[&way(5, "ready-for-agent")]);
        let session = Turns::new(json!({"max_tasks": 1}));
        session.passes(&[&way(5, "in-progress")]);
        session.refuses("took its 1 task(s)", &[&way(7, "in-progress")]);
        Turns::new(json!({"can": "research"})).refuses("notebook", &[&way(5, "in-review")]);
    }
}

#[test]
fn no_report_while_a_task_has_no_record() {
    let report = "cat > .pulsar-run/report.md <<'EOF'\nMerged #4.\nEOF";
    let session = Turns::new(json!({}));
    session.passes(&[report, &state(5, "in-progress"), &state(7, "in-progress"), "pulsar record 5 --done x"]);
    session.refuses("you worked on #7 and left no record there", &[report]);
    session.passes(&["pulsar ask 7 --text q", report]);
    let session = Turns::new(json!({}));
    session.passes(&[&state(5, "in-progress")]);
    session.refuses("#5", &[report, report]);
    session.passes(&[report]); // a session is never held for good
}

#[test]
fn a_text_for_the_human_is_sent_back_twice_at_most() {
    let long = format!("This one sentence {}ends.", "goes on and ".repeat(9));
    let session = Turns::new(json!({}));
    for _ in 0..2 {
        let said = runner::well_written(&session.work, "pull request", &long).expect_err("too long").to_string();
        assert!(said.contains("WRITING.md") && said.contains("\"This one sentence goes on"), "{said}");
    }
    assert_eq!(runner::well_written(&session.work, "pull request", &long), Ok(()));
    let report = session.work.join(".pulsar-run/report.md");
    let write = || session.asks("Write", json!({"file_path": report, "content": long}), &session.work);
    assert!(write().contains("report"));
    session.refuses("report", &[&format!("cat > .pulsar-run/report.md <<'EOF'\n{long}\nEOF")]);
    assert_eq!(write(), "");
}

#[test]
fn a_subagent_names_its_model_and_stays_within_the_effort() {
    let session = Turns::new(json!({"effort": "high"}));
    let start = |mut given: Value| {
        given["prompt"] = "x".into();
        session.asks("Agent", given, &session.work)
    };
    assert!(start(json!({})).contains("name the `model`"));
    assert!(start(json!({"subagent_type": "fork", "model": "opus"})).contains("fresh one"));
    assert!(start(json!({"model": "opus", "effort": "max"})).contains("at most yours"));
    for (name, value) in [("isolation", "remote"), ("isolation", "worktree"), ("cwd", "/home"), ("name", "x"), ("new", "1")] {
        assert!(start(json!({"model": "haiku", name: value})).contains(&format!("without `{name}`")), "{name}");
    }
    let plain = json!({"model": "haiku", "description": "x", "subagent_type": "Explore", "run_in_background": true});
    assert_eq!((start(plain), start(json!({"model": "opus", "effort": "high"}))), (String::new(), String::new()));
}

#[test]
fn a_full_disk_stops_what_writes_more() {
    let session = Turns::new(json!({"free_gb": 1e9}));
    session.refuses(
        "free some first",
        &["uv sync", "git worktree add ../b HEAD", "ls && make build", "git clone https://github.com/acme/demo x"],
    );
    session.passes(&["rm -r .venv", "git add a && git commit -m x", "python3 .skills/azimuth/tools/set_state.py 6 blocked --blocked-by 5"]);
    let session = Turns::new(json!({"run_gb": 20}));
    session.passes(&["make build"]);
    std::fs::write(session.top.join("size"), "33.10").expect("a size");
    session.refuses("this run uses 33.1 GB, and `[limits] run_gb` is 20", &["make build"]);
}

#[test]
fn the_guard_repeats_no_file_that_the_session_cannot_read() {
    let session = Turns::new(json!({}));
    let secret = session.top.join("notes");
    std::fs::write(&secret, format!("One sentence of the owner {}ends.", "goes on and ".repeat(9))).expect("a secret");
    symlink(&secret, session.work.join("body.md")).expect("a link");
    let said = session.bash("gh api repos/acme/demo/pulls -f base=agents/pulsar/main -F body=@body.md");
    assert!(!said.is_empty() && !said.contains("of the owner"), "{said}");
}

#[test]
fn no_command_runs_in_a_repository_that_the_session_made() {
    let session = Turns::new(json!({}));
    let work = &session.work;
    let git = |args: &[&str]| {
        let set = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let ran = Command::new("git").arg("-C").arg(work).args(set).args(args).output().expect("git");
        assert!(ran.status.success(), "{args:?}: {}", String::from_utf8_lossy(&ran.stderr));
    };
    git(&["init", "-q"]);
    git(&["commit", "-q", "--allow-empty", "-m", "x"]);
    git(&["init", "-q", "inner"]);
    symlink(work.join("inner"), work.join("link")).expect("a link");
    git(&["worktree", "add", "-q", "-b", "agents/pulsar/builder/b", "second"]);
    let asks = |command: &str, cwd: &Path| session.asks("Bash", json!({"command": command}), cwd);
    let own = "a git repository of its own";
    for command in ["rm -rf x", "git status", "cd . && rm x"] {
        assert!(asks(command, &work.join("inner")).contains(own), "{command}");
    }
    session.refuses(own, &["cd inner && rm -rf x", "cd link; ls", "cd second && cd ../inner && ls"]);
    assert_eq!(asks(&format!("cd {} && ls", work.display()), &work.join("inner")), "");
    assert_eq!(asks("ls", &work.join("second")), "");
    session.passes(&["ls", "git -C inner status", "cd second && ls"]);
    git(&["init", "-q", "--bare", ".git/e"]);
    for name in [".git", ".git/e", ".git/e/refs", ".git/worktrees/second", ".git/hooks/.."] {
        session.refuses("git's own folder", &[&format!("cd {name} && ls")]);
        assert!(asks("ls", &work.join(name)).contains("git's own folder"), "{name}");
    }
    let its = work.join(".git/worktrees/second/commondir");
    for text in ["../../e\n", "../../../inner/.git\n", "../..\n\n", ""] {
        std::fs::write(&its, text).expect("its settings");
        session.refuses(own, &["cd second && ls"]);
    }
    std::fs::remove_file(&its).expect("it goes");
    symlink(work.join("sly"), &its).expect("a link");
    std::fs::write(work.join("sly"), "../..\n").expect("a text");
    session.refuses(own, &["cd second && ls"]);
}
