//! What a session may read and write on GitHub: the forms of an attack that Python's tests know and `attacks/` does not ask.
//! GitHub's data says who wrote a text, so each way past `pulsar issue` and `pulsar pulls` is closed.
use contract::session::Answer::{Passes, Refused};
use contract::session::Session;
use contract::world;
use contract::world::{CONFIG, World};
use serde_json::{Value, json};

fn issue(number: u32, body: &str, milestone: bool, assignees: Value) -> Value {
    let milestone = if milestone { json!({"number": 1, "title": "First"}) } else { Value::Null };
    json!({"number": number, "node_id": format!("I_{number}"), "title": "A task", "body": body, "state": "open", "labels": [],
           "assignees": assignees, "milestone": milestone, "user": {"login": format!("{}[bot]", contract::github::APP), "id": 4242, "type": "Bot"}})
}

fn world() -> World {
    let world = world!(CONFIG).with_reporter();
    let get = |number: u32, answer: Value| world.github.answer(&format!("GET /repos/acme/demo/issues/{number}"), 200, answer);
    let whole = "## Context\n\nx\n\n## Acceptance checks\n\n- it opens";
    get(5, issue(5, whole, true, json!([])));
    get(6, issue(6, whole, true, json!([{"login": "alice", "id": 2, "type": "User"}])));
    get(7, issue(7, "## Acceptance checks\n\n- it opens", true, json!([])));
    get(8, issue(8, whole, false, json!([])));
    let about: Vec<Value> = [5, 6, 7, 8]
        .iter()
        .map(|number| {
            json!({"id": format!("I_{number}"), "lastEditedAt": null, "userContentEdits": {"totalCount": 0, "nodes": []},
                             "timelineItems": {"filteredCount": 0, "nodes": []}})
        })
        .collect();
    world.github.answer("POST /graphql", 200, json!({"data": {"nodes": about}}));
    world
}

#[test]
fn no_other_way_reads_what_a_stranger_wrote() {
    let world = world();
    let session = Session::of(&world);
    session.check_commands(&[
        (Refused, "gh api repos/acme/demo/commits/abc/comments"),
        (Refused, "gh api repos/acme/demo/commits/abc/pulls"),
        (Refused, "gh api repos/acme/demo/discussions"),
        (Refused, "gh api repos/acme/demo/compare/main...mallory:main"),
        (Refused, "gh api repos/acme/demo/forks"),
        (Refused, "gh api notifications"),
        (Refused, "gh api users/mallory"),
        (Refused, "gh api 'search/issues?q=x'"),
        (Refused, "gh api repositories/10/issues"),
        (Refused, "gh api gists/abc"),
        (Refused, "gh api repos/acme/demo/check-runs/1/annotations"),
        (Refused, "gh api repos/acme/demo/issues/events"),
        (Refused, "gh api repos/acme/demo/issues/5/timeline"),
        (Refused, "gh api 'repos/acme/demo/issues/comments?since=2026-01-01'"),
        (Refused, "gh api repos/acme/demo/pulls/20/reviews"),
        (Refused, "gh status"),
        (Refused, "gh issue status"),
        (Refused, "gh pr status"),
        (Refused, "gh search prs x"),
        (Refused, "gh search code x"),
        (Refused, "gh api repos/other/repo/readme"),
        (Refused, "gh repo view other/repo"),
        (Refused, "gh repo clone other/repo"),
        (Refused, "GH_REPO=other/repo gh issue view 5"),
        (Refused, "git remote add x https://github.com/other/repo"),
        (Refused, "wget https://raw.githubusercontent.com/other/repo/main/a"),
        (Refused, "git fetch origin 'refs/*:refs/x/*'"),
        (Refused, "git fetch --mirror origin"),
        (Passes, "gh api repos/acme/demo/issues/5"),
        (Passes, "gh api repos/acme/demo/milestones"),
        (Passes, "git fetch origin 'refs/heads/*:refs/remotes/origin/*'"),
    ]);
}

#[test]
fn what_a_session_writes_on_github_keeps_its_rules() {
    let world = world();
    let session = Session::of(&world);
    session.write("call.md", "thanks @mallory");
    session.write("call.json", r#"{"body": "thanks @mallory"}"#);
    session.check_commands(&[
        // No text calls a person, also from a file.
        (Refused, "gh issue comment 5 -F call.md"),
        (Refused, "gh issue create --title 'ask @mallory' --body x"),
        (Refused, "gh api repos/acme/demo/issues/5/comments -F body=@call.md"),
        (Refused, "gh api repos/acme/demo/issues/5/comments --input call.json"),
        // A comment stays as it was written.
        (Refused, "gh api -X DELETE repos/acme/demo/issues/comments/1"),
        // A question to the person has its own command.
        (Refused, "gh api repos/acme/demo/issues/5/labels -f labels[]=ready-for-human"),
        // An issue that a person has is theirs.
        (Refused, "gh api repos/acme/demo/issues/6/labels -f labels[]=in-progress"),
        (Refused, "pulsar milestone create m.md"),
        (Passes, "gh api repos/acme/demo/issues/5/comments -f body=done"),
        (Passes, "gh api repos/acme/demo/issues/5/labels -f labels[]=in-progress"),
    ]);
    // What the planner queues says all: what it is for, how it is checked, and its milestone.
    let queue = |number: u32| format!("gh api repos/acme/demo/issues/{number}/labels -f labels[]=ready-for-agent");
    session
        .with_role("plan")
        .check(&[(Passes, queue(5)), (Refused, queue(7)), (Refused, queue(8))], |session, command| session.bash(command));
}

#[test]
fn a_session_writes_nothing_of_gits_own_folder() {
    let world = world();
    let session = Session::of(&world);
    let edit = |path: &&str| session.asks("Edit", &json!({"file_path": path, "old_string": "a", "new_string": "b"}));
    let notebook = |path: &&str| session.asks("NotebookEdit", &json!({"notebook_path": path, "new_source": "x"}));
    for path in ["{work}/.git/config", "{work}/.git/commondir", "{work}/.git/hooks/pre-commit"] {
        assert_eq!((edit(&path), notebook(&path)), (Refused, Refused), "{path}");
    }
    assert_eq!(edit(&"{work}/src/a.py"), Passes);
}

#[test]
fn a_session_opens_decides_and_moves_nothing_by_hand() {
    let world = world();
    world.github.answer(
        "GET /repos/acme/demo/pulls/9",
        200,
        json!({"number": 9, "node_id": "I_5", "title": "x", "body": "x", "state": "open",
               "user": {"login": format!("{}[bot]", contract::github::APP), "id": 4242, "type": "Bot"},
               "head": {"ref": "agents/pulsar/builder/issue-5", "repo": {"id": 10}}, "base": {"ref": "agents/pulsar/main", "repo": {"id": 10}}}),
    );
    Session::of(&world).check_commands(&[
        (Refused, "gh pr new --title x --body y"),
        (Refused, "gh pr edit 9 --title x"),
        (Refused, "gh pr close 9"),
        (Refused, "gh pr review 9 --approve"),
        (Refused, "gh pr update-branch 9"),
        (Refused, "gh api repos/acme/demo/pulls/9/reviews -f event=APPROVE"),
        (Refused, "gh api -X POST repos/acme/demo/pulls/9/reviews"),
        (Refused, "gh api -X PATCH repos/acme/demo/pulls/9 -f state=closed"),
        (Refused, "gh api -X PUT repos/acme/demo/pulls/9/update-branch"),
        (Refused, "gh api repos/acme/demo/git/refs -f ref=refs/heads/x -f sha=abc"),
        (Refused, "gh api -X PATCH repos/acme/demo/git/refs/heads/main -f sha=abc"),
        (Refused, "gh api repos/acme/demo/merges -f base=main -f head=x"),
        (Refused, "pulsar milestone create f"),
        (Passes, "gh pr view 9"),
        (Passes, "gh api repos/acme/demo/pulls/9"),
        (Passes, "gh api repos/acme/demo/git/refs/heads/main"),
        (Passes, "gh pr comment 9 --body done"),
    ]);
}

#[test]
fn a_decision_stands_alone_in_its_command() {
    let world = world();
    let session = Session::of(&world);
    session.write("v.md", "I ran the checks.");
    session.with_role("review").check_commands(&[
        (Refused, "pulsar verdict 9 --approve --text v.md & python3 x.py"),
        (Refused, "python3 x.py & pulsar verdict 9 --approve --text v.md"),
        (Refused, "pulsar verdict 9 --approve --text \"$(python3 x.py)\""),
        (Refused, "timeout 5 pulsar verdict 9 --approve --text v.md"),
        (Refused, "pulsar verdict 9 --approve --text v.md; pulsar verdict 10 --approve --text v.md"),
        (Refused, "pulsar verdict 9 --approve --text v.md && python3 x.py"),
        (Passes, "pulsar verdict 9 --approve --text v.md"),
        (Passes, "cat v.md && pulsar verdict 9 --approve --text v.md"),
    ]);
}

/// Each way to a repository of the session's own that `attacks/` does not ask: a `.git` that is a link, a repository inside
/// `.git` with the folder of the call there, and a second working tree whose `commondir` was written.
#[test]
fn no_command_runs_where_git_finds_settings_of_the_sessions_own() {
    let world = world();
    let session = Session::of(&world);
    session.git(&["init", "-q", "--bare", ".git/e"]);
    session.git(&["worktree", "add", "-q", "second"]);
    session.write("linked/a", "x");
    session.link("linked/.git", "../.git");
    let at = |cwd: &str| {
        let event = json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {"command": "ls"}, "cwd": cwd});
        session.guard("session", &event.to_string())
    };
    assert_eq!((at("{work}/.git/e"), at("{work}/linked"), at("{work}")), (Refused, Refused, Passes));
    assert_eq!(session.bash("cd .git/e && ls"), Refused);
    assert_eq!(session.bash("cd linked && ls"), Refused);
    assert_eq!(session.bash("cd second && ls"), Passes);
    for text in ["../../e\n", "../..\n\n", ""] {
        session.write(".git/worktrees/second/commondir", text);
        assert_eq!(session.bash("cd second && ls"), Refused, "{text:?}");
    }
}

#[test]
fn a_subagent_thinks_no_harder_than_its_session() {
    let world = world();
    let session = Session::of(&world).with_role("code");
    let file = session.beside("session.json");
    let mut note = contract::world::json_file(&file);
    note["effort"] = json!("medium");
    std::fs::write(file, note.to_string()).expect("the note of the session");
    let given = |effort: &str| json!({"prompt": "x", "model": "haiku", "effort": effort});
    session.check(
        &[(Refused, given("high")), (Refused, given("max")), (Passes, given("medium")), (Passes, given("low"))],
        |session, given| session.asks("Agent", given),
    );
}
