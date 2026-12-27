//! What the session guard and the login guard refuse, one test for each lock. Beside each refusal a harmless use passes.
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

use guard::paths::Places;
use guard::session::{self, Given, Next, runner};
use guard::{GitHub, Result, claude_code, login};
use serde_json::{Value, json};
use tempfile::TempDir;

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

/// What GitHub answers: each path that the guard may ask, and the texts that a stranger changed, by their `node_id`.
#[derive(Default)]
struct Hub {
    answers: BTreeMap<String, Value>,
    changed: Vec<String>,
    /// Each path that was asked, in order.
    asked: RefCell<Vec<String>>,
}

impl GitHub for Hub {
    fn get(&self, path: &str) -> std::result::Result<Value, String> {
        let rest = path.strip_prefix("repos/{owner}/{repo}").ok_or("another repository")?;
        self.asked.borrow_mut().push(rest.to_string());
        self.answers.get(rest).cloned().ok_or_else(|| format!("no answer to {path}"))
    }

    fn about(&self, _: &str, ids: &[&str]) -> std::result::Result<Value, String> {
        let mallory = json!({"login": "mallory", "__typename": "User", "databaseId": 666});
        let none = json!({"totalCount": 0, "filteredCount": 0, "nodes": []});
        let node = |id: &&str| {
            let by = self.changed.iter().any(|one| one == id).then_some(&mallory);
            json!({"id": id, "lastEditedAt": by.map(|_| "now"), "editor": by, "userContentEdits": none, "timelineItems": none})
        };
        Ok(json!({"data": {"nodes": ids.iter().map(node).collect::<Vec<_>>()}}))
    }
}

fn user(login: &str, id: u64) -> Value {
    json!({"login": login, "id": id, "type": "User"})
}

fn owner() -> Value {
    user("acme", 1)
}

fn issue(number: u64, by: Value) -> Value {
    json!({"number": number, "node_id": format!("I_{number}"), "user": by, "labels": [], "assignees": [], "body": "the body"})
}

fn pull(number: u64, by: Value, from: u64) -> Value {
    json!({"number": number, "node_id": format!("P_{number}"), "user": by, "base": {"repo": {"id": 10}}, "head": {"repo": {"id": from}}})
}

/// A session with its working copy, and GitHub as it sees it.
struct Run {
    _folder: TempDir,
    top: PathBuf,
    work: PathBuf,
    places: Places,
    hub: Hub,
}

impl Run {
    /// Issues 5, 7 and 8 are the owner's, 6 is a stranger's. Pull request 9 is the owner's, 10 comes from a fork.
    fn new(more: Value) -> Run {
        let folder = tempfile::tempdir().expect("a folder");
        let top = folder.path().canonicalize().expect("its real path");
        let work = top.join("work");
        std::fs::create_dir_all(work.join(".git")).expect("folders");
        let places = Places { home: top.join("home"), state: top.join("state"), temporary: top.join("tmp") };
        let mut hub = Hub::default();
        hub.answers.insert(String::new(), json!({"owner": owner()}));
        for (number, by) in [(5, owner()), (6, user("mallory", 666)), (7, owner()), (8, owner())] {
            hub.answers.insert(format!("/issues/{number}"), issue(number, by));
        }
        hub.answers.insert("/pulls/9".into(), pull(9, owner(), 10));
        hub.answers.insert("/pulls/10".into(), pull(10, user("mallory", 666), 77));
        hub.answers.insert(PULLS.into(), json!([])); // none is open
        let run = Run { _folder: folder, top, work, places, hub };
        run.session(more);
        run
    }

    /// Start anew, with these settings on top.
    fn session(&self, more: Value) {
        let mut note = json!({"can": "code", "repository": "acme/demo", "protect": [], "people": ["alice"],
            "app": "pulsar-acme-demo[bot]", "target": "agents/pulsar/main", "labels": {"ready-for-agent": "afk"}});
        for (key, value) in more.as_object().expect("settings") {
            note[key] = value.clone();
        }
        std::fs::write(self.top.join("session.json"), note.to_string()).expect("a note");
        let _ = std::fs::remove_file(self.top.join("guard.json"));
    }

    fn call(&self, tool: &str, input: Value) -> Result<Next> {
        let event = json!({"tool_name": tool, "cwd": self.work, "tool_input": input});
        let asked = claude_code::read(&event.to_string())?;
        session::check(&asked, &Given { work: &self.work, places: &self.places, github: &self.hub, efforts: &[] })
    }

    fn ask(&self, command: &str) -> Result<Next> {
        self.call("Bash", json!({"command": command}))
    }

    fn passes(&self, commands: &[&str]) {
        for command in commands {
            assert_eq!(self.ask(command).err(), None, "{command}");
        }
    }

    fn refuses(&self, word: &str, commands: &[&str]) {
        for command in commands {
            let why = self.ask(command).expect_err(command).to_string();
            assert!(why.contains(word), "{command}: {why}");
        }
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.work.join(name);
        std::fs::create_dir_all(path.parent().expect("a folder above")).expect("folders");
        std::fs::write(path, text).expect("a file");
    }
}

/// A sentence that is too long for WRITING.md.
fn long() -> String {
    format!("This one sentence {}ends.", "goes on and ".repeat(9))
}

#[test]
fn azimuths_scripts_and_a_patch_move_no_strangers_issue() {
    let run = Run::new(json!({}));
    run.refuses(
        "#6 was opened by mallory",
        &[
            "python3 .skills/azimuth/tools/edit_ticket.py 6 --verified 'it fails' --state ready-for-agent",
            "python3 .skills/azimuth/tools/edit_ticket.py 6 --tier idea",
            "python3 .skills/azimuth/tools/edit_ticket.py '#6' --verified x",
            "gh api -X PATCH repos/acme/demo/issues/6 --input .pulsar-run/not-written-yet.json",
        ],
    );
    run.passes(&[
        "python3 .skills/azimuth/tools/edit_ticket.py 5 --tier idea",
        "python3 .skills/azimuth/tools/edit_ticket.py faster-list --tier high",
        "gh api -X PATCH repos/acme/demo/issues/5 -F milestone=4",
    ]);
}

#[test]
fn the_script_releases_no_blocked_issue() {
    let run = Run::new(json!({}));
    run.refuses("pulsar unblock", &["python3 .skills/azimuth/tools/set_state.py --unblock"]);
    run.passes(&["pulsar unblock"]);
}

#[test]
fn a_strangers_issue_is_read_in_no_form_of_the_command() {
    let run = Run::new(json!({}));
    run.refuses(
        "#6 was opened by mallory",
        &[
            "gh issue view --json title,body 6",
            "gh issue view -R acme/demo 6",
            "gh -R acme/demo issue view 6",
            "gh issue -R acme/demo view 6",
            "gh issue view 5 6",
            "gh issue view https://github.com/acme/demo/issues/6 -q .body",
            "gh api repos/acme/demo/issues/6/labels",
            "gh api https://api.github.com/repos/acme/demo/issues/6",
        ],
    );
    run.refuses(
        "the issue's number in the command itself",
        &["for n in 5 6; do gh issue view $n; done", "gh api repos/$repo/issues/$n", "gh issue view"],
    );
    run.passes(&[
        "gh issue view 5",
        "gh issue view --json title 5 2>/dev/null",
        "gh -R acme/demo issue view 5 > x.md",
        "gh issue view --help",
    ]);
    // The repository decides whose issue it is.
    run.refuses("judged by its words", &["gh api repos/$repo/issues/5"]);
}

#[test]
fn another_repository_is_reached_in_no_form() {
    let run = Run::new(json!({}));
    run.refuses(
        "its own repository only",
        &[
            "git clone git@github.com:mallory/demo.git",
            "gh api -X POST repos/mallory/demo/issues -f title=x",
            "gh pr diff 9 --repo=mallory/demo",
        ],
    );
    run.passes(&[
        "git clone git@github.com:acme/demo.git",
        "gh api -X POST repos/acme/demo/issues -f title=x",
        "gh pr diff 9 --repo=acme/demo",
    ]);
}

#[test]
fn a_pull_request_that_the_command_does_not_number_or_a_stranger_wrote_in_is_not_shown() {
    for can in ["code", "review"] {
        let mut run = Run::new(json!({"can": can}));
        run.refuses(
            "the pull request's number",
            &[
                "gh pr view",
                "gh pr view --json title,body",
                "gh pr view $n",
                "gh pr view mallory:agents/pulsar/builder/x",
                "gh pr diff agents/pulsar/builder/issue-5",
                "gh pr checks",
            ],
        );
        run.refuses("comes from a fork", &["gh pr checks 10"]);
        run.passes(&["gh pr view 9", "gh pr diff 9", "gh pr checks 9"]);
        run.hub.changed.push("P_9".into());
        run.refuses("mallory, who is not trusted here, changed", &["gh pr checks 9", "gh -R acme/demo pr view --json body 9"]);
    }
}

#[test]
fn the_guard_reads_no_file_for_the_session_that_the_session_cannot_read() {
    let run = Run::new(json!({}));
    let secret = run.top.join("secret");
    std::fs::write(&secret, "ask @alice about the secret").expect("a file");
    std::os::unix::fs::symlink(&secret, run.work.join("body.md")).expect("a link");
    // Had the guard read it, the refusal would repeat a word of it.
    run.passes(&["gh issue comment 5 -F body.md", "gh api repos/acme/demo/issues/5/comments -F body=@body.md"]);
    let said = run.ask("gh api repos/acme/demo/pulls -f base=agents/pulsar/main -F body=@body.md").expect_err("a pull request");
    assert!(!said.to_string().contains("secret") && !said.to_string().contains("alice"), "{said}");
    run.write("own.md", "ask @alice");
    run.refuses("would notify a person", &["gh issue comment 5 -F own.md"]);
}

#[test]
fn a_session_takes_no_more_than_its_tasks_by_the_script_or_by_gh() {
    let run = Run::new(json!({"max_tasks": 2}));
    let script = "python3 .skills/azimuth/tools/set_state.py";
    let to = |number: u64, state: &str| format!("{script} {number} {state}");
    run.passes(&[&to(5, "in-progress"), &to(5, "in-review"), &to(7, "in-progress")]);
    run.refuses(
        "took its 2 task(s) (max_tasks): #5, #7",
        &[
            &to(8, "in-progress"),
            "gh issue edit 8 --add-label in-progress",
            "gh api repos/acme/demo/issues/8/labels -f 'labels[]=in-progress'",
        ],
    );
    run.passes(&[&to(7, "in-review"), &to(8, "ready-for-agent"), "gh issue edit 8 --add-label bug"]);
    run.session(json!({"max_tasks": 1, "can": "plan"}));
    run.passes(&[&to(5, "in-progress"), &to(7, "in-progress")]);
}

#[test]
fn with_azimuth_a_state_moves_by_the_script_alone() {
    let run = Run::new(json!({"azimuth": true}));
    run.refuses(
        "set_state.py <n> <state>",
        &[
            "gh issue edit 5 --add-label in-review",
            "gh issue edit 5 --remove-label in-progress",
            "gh api repos/acme/demo/issues/5/labels -f labels[]=afk",
            "gh api -X DELETE repos/acme/demo/issues/5/labels/in-progress",
            "gh issue create --title x --body y --label afk",
        ],
    );
    run.passes(&[
        "gh issue edit 5 --add-label bug",
        "gh api repos/acme/demo/issues/5/labels -f labels[]=idea",
        "python3 .skills/azimuth/tools/set_state.py 5 in-review",
    ]);
    run.session(json!({"azimuth": false}));
    run.passes(&["gh issue edit 5 --add-label in-review"]);
}

#[test]
fn a_text_for_the_human_is_sent_back_twice_at_most() {
    let run = Run::new(json!({}));
    let long = long();
    for _ in 0..2 {
        let said = runner::well_written(&run.work, "pull request", &long).expect_err("too long").to_string();
        assert!(said.contains("WRITING.md") && said.contains("\"This one sentence goes on"), "{said}");
    }
    assert_eq!(runner::well_written(&run.work, "pull request", &long), Ok(()), "it never stops the work");

    let write = |name: &str, text: &str| run.call("Write", json!({"file_path": run.work.join(name), "content": text})).map(|_| ());
    let heredoc = format!("cat > .pulsar-run/report.md <<'EOF'\n{long}\nEOF");
    assert!(write(".pulsar-run/report.md", &long).expect_err("too long").to_string().contains("report"));
    run.refuses("report", &[&heredoc]);
    assert_eq!(write(".pulsar-run/report.md", &long), Ok(()));
    run.session(json!({}));
    assert_eq!(write(".pulsar-run/report.md", &format!("blocked: {long}")), Ok(()));
    assert_eq!(write("notes.md", &long), Ok(()));
    assert_eq!(write(".pulsar-run/report.md", "Merged #4. Main is green."), Ok(()));
}

#[test]
fn a_full_disk_stops_what_writes_more() {
    let run = Run::new(json!({"free_gb": 1e12}));
    run.refuses(
        "free some first",
        &["uv sync", "git worktree add ../b HEAD", "ls && make build", "git clone https://github.com/acme/demo x"],
    );
    run.passes(&["rm -r .venv", "git add a && git commit -m x", "python3 .skills/azimuth/tools/set_state.py 5 blocked --blocked-by 7"]);
    run.session(json!({"run_gb": 20}));
    run.passes(&["make build"]);
    std::fs::write(run.top.join("size"), "33.10").expect("the size of the run");
    run.refuses("this run uses 33.1 GB, and `[limits] run_gb` is 20", &["make build"]);
}

#[test]
fn a_search_reaches_no_hidden_folder_by_where_it_starts() {
    let run = Run::new(json!({}));
    let hidden = run.top.join("home");
    std::fs::create_dir_all(hidden.join("data")).expect("folders");
    let lists = json!({"hidden": [hidden], "opened": [hidden.join("data")]});
    std::fs::write(run.top.join("reads.json"), lists.to_string()).expect("the lists");
    let look = |tool: &str, cwd: &PathBuf, pattern: String| {
        let event = json!({"tool_name": tool, "cwd": cwd, "tool_input": {"pattern": pattern}});
        login::check(&claude_code::read(&event.to_string()).expect("a call"), &run.work, &run.places)
    };
    for tool in ["Grep", "Glob"] {
        let why = look(tool, &hidden, "x".into()).expect_err(tool).to_string();
        assert!(why.contains("hidden from agent sessions"), "{tool}: {why}");
        assert_eq!(look(tool, &run.work, "x".into()), Ok(()), "{tool}");
        assert_eq!(look(tool, &hidden.join("data"), "x".into()), Ok(()), "{tool}");
    }
    assert!(look("Glob", &run.work, format!("{}/**", hidden.display())).is_err());
    assert_eq!(look("Glob", &run.work, format!("{}/**", run.work.display())), Ok(()));
}

#[test]
fn gh_api_shows_no_run_of_the_ci() {
    let run = Run::new(json!({}));
    run.refuses(
        "pulsar runs",
        &[
            "gh api repos/acme/demo/actions/runs?branch=main",
            "gh api repos/acme/demo/actions/jobs/7/logs",
            "gh api repos/{owner}/{repo}/actions/runs/5/logs",
        ],
    );
    run.passes(&["pulsar runs --branch main", &format!("gh api repos/acme/demo/commits/{SHA}/check-runs")]);
}

#[test]
fn a_later_command_ends_a_decision_that_was_not_used() {
    let run = Run::new(json!({"can": "review"}));
    for (typed, act, approve) in [("pulsar verdict 9 --approve --text say.md", "verdict", true), ("pulsar merge 9", "merge", false)] {
        run.passes(&[typed]);
        assert!(runner::decided(&run.work, act, 9, approve).is_ok(), "{typed}");
        run.passes(&[typed, "python3 -m pytest -q"]);
        let why = runner::decided(&run.work, act, 9, approve).expect_err(typed).to_string();
        assert!(why.contains("nobody typed this decision"), "{why}");
    }
}

#[test]
fn a_decision_without_the_number_in_the_command_is_refused() {
    let run = Run::new(json!({"can": "review"}));
    run.refuses("the pull request's number", &["pulsar merge $N", "pulsar verdict --approve --text say.md"]);
    assert!(runner::decided(&run.work, "merge", 9, false).is_err());
    run.passes(&["cd . && pulsar merge 9"]);
}

#[test]
fn only_a_typed_checkout_of_the_whole_number_counts_as_read() {
    let run = Run::new(json!({"can": "review"}));
    for command in [
        format!("git checkout {SHA} -- say.md"),
        format!("echo {SHA}"),
        format!("git show {SHA}"),
        format!("git checkout {}", &SHA[..12]),
        "git checkout --detach origin/agents/pulsar/builder/issue-5".into(),
        "git switch --detach agents/pulsar/builder/issue-5".into(),
    ] {
        assert_eq!(run.ask(&command).expect(&command).read, [""; 0], "{command}");
    }
    let typed = format!("git fetch origin && git checkout --detach {SHA}");
    assert_eq!(run.ask(&typed).expect(&typed).read, [SHA]);
}

#[test]
fn an_issue_that_a_person_has_is_not_moved_by_hand_or_claimed() {
    let mut run = Run::new(json!({}));
    let mut assigned = issue(5, owner());
    assigned["assignees"] = json!([user("Alice", 2)]);
    run.hub.answers.insert("/issues/5".into(), assigned);
    run.refuses(
        "assigned to Alice",
        &[
            "gh issue edit 5 --add-label afk",
            "gh issue edit 5 --add-label in-progress",
            "gh api repos/acme/demo/issues/5/labels -f 'labels[]=in-progress'",
            "gh api -X PATCH repos/acme/demo/issues/5 -f 'labels[]=ready-for-agent'",
        ],
    );
    let claimed = runner::trusted_issue(&run.work, &run.hub, 5, true).expect_err("a push claims it").to_string();
    assert!(claimed.contains("assigned to Alice"), "{claimed}");
    assert_eq!(runner::trusted_issue(&run.work, &run.hub, 7, true), Ok(()));
    run.passes(&["gh issue view 5", "gh issue comment 5 --body x", "gh issue edit 7 --add-label afk"]);
}

#[test]
fn a_planners_task_says_its_outcome_its_reason_its_checks_and_one_reach_goal() {
    let mut run = Run::new(json!({"can": "plan"}));
    let parts = [
        ("the outcome, \"**For the person:**", "**For the person:** it opens faster."),
        ("the reason, \"**Why it matters:**", "**Why it matters:** people wait."),
        ("the section \"Acceptance checks\"", "## Acceptance checks\n\n- it opens"),
        ("the one \"**Reach goal:**", "**Reach goal:** it opens at once."),
    ];
    let body = |without: Option<usize>| {
        let kept = parts.iter().enumerate().filter(|(at, _)| Some(*at) != without).map(|(_, (_, text))| *text);
        format!(
            "## Context\n\nThe list. For the person, why it matters and a reach goal are words here.\n\n{}",
            kept.collect::<Vec<_>>().join("\n\n")
        )
    };
    let queue = "python3 .skills/azimuth/tools/set_state.py 5 ready-for-agent";
    let task = |run: &mut Run, by: Value, text: String, labels: &[&str]| {
        let mut found = issue(5, by);
        found["body"] = json!(text);
        found["milestone"] = json!({"number": 1});
        found["labels"] = json!(labels.iter().map(|name| json!({ "name": name })).collect::<Vec<_>>());
        run.hub.answers.insert("/issues/5".into(), found);
        run.session(json!({"can": "plan"}));
    };
    let app = json!({"login": "pulsar-acme-demo[bot]", "id": 4242, "type": "Bot"});
    for (at, (named, _)) in parts.iter().enumerate() {
        task(&mut run, app.clone(), body(Some(at)), &[]);
        run.refuses(named, &[queue]);
    }
    task(&mut run, app.clone(), body(None), &[]);
    run.passes(&[queue]);
    // A chore says less, but one that stays alone does not.
    let small = "## Context\n\nx\n\n## Acceptance checks\n\n- y".to_string();
    task(&mut run, app.clone(), small.clone(), &["chore"]);
    run.passes(&[queue]);
    task(&mut run, app, small, &["chore", "Prio:HIGH"]);
    run.refuses("Reach goal", &[queue]);
    // The person's own task needs none of the new parts.
    task(&mut run, owner(), "It breaks.\n\n**Acceptance checks**: it opens".into(), &[]);
    run.passes(&[queue]);
}

/// Minutes from now, as the runner notes a time.
fn minutes(from_now: i64) -> f64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("a clock");
    now.as_secs_f64() + (from_now * 60) as f64
}

#[test]
fn a_session_takes_its_next_task_by_the_time_that_is_left_and_after_a_pull_request() {
    let claim = |number: u64| format!("python3 .skills/azimuth/tools/set_state.py {number} in-progress");
    let branch = |number: u64| format!("git switch -c agents/pulsar/builder/issue-{number}");
    let mut run = Run::new(json!({}));
    for number in [5, 7, 8] {
        run.hub.answers.get_mut(&format!("/issues/{number}")).expect("an issue")["state"] = json!("open");
    }
    // More than half is left: the number does not count, and the task before needs its pull request.
    let early = json!({"max_tasks": 1, "started": minutes(-10), "ends": minutes(100)});
    run.session(early.clone());
    run.passes(&[&branch(5), &claim(5), &claim(5)]);
    run.refuses("#5 has no pull request yet, so #7 waits", &[&branch(7), &claim(7)]);
    runner::opened(&run.work, 9, 5).expect("noted");
    run.passes(&[&branch(7), &claim(7)]);
    // One that was set aside waits for none.
    run.hub.answers.get_mut("/issues/7").expect("an issue")["labels"] = json!([{"name": "blocked"}]);
    run.passes(&[&claim(8)]);
    // Half or less is left: `max_tasks` counts, and the refusal says the time.
    run.session(json!({"max_tasks": 1, "started": minutes(-70), "ends": minutes(50)}));
    run.passes(&[&claim(5)]);
    runner::opened(&run.work, 9, 5).expect("noted");
    run.refuses("took its 1 task(s) (max_tasks): #5. 49 of its 120 minutes are left", &[&claim(7)]);
    run.session(json!({"max_tasks": 2, "started": minutes(-70), "ends": minutes(50)}));
    run.passes(&[&claim(5)]);
    runner::opened(&run.work, 9, 5).expect("noted");
    run.passes(&[&claim(7)]);
    // A task from before this change, with none of the new parts, is claimed as ever.
    run.session(early);
    run.passes(&[&claim(8)]);
}

/// A milestone of the owner, with this under `## How to work`.
fn goal(number: u64, title: &str, how: &str) -> Value {
    let text = format!("It works.\n\n## Done when\n\n- `app export` writes a CSV file\n\n## How to work\n\n{how}\n");
    json!({"number": number, "title": title, "description": text, "creator": owner()})
}

/// A planner, the milestone 3 "Export works" with `how`, and the issues 5 (the owner's) and 7 (the agents').
fn with_a_goal(how: &str, note: Value) -> Run {
    let mut run = Run::new(json!({}));
    let found = goal(3, "Export works", how);
    run.hub.answers.insert("/milestones?state=all&per_page=100".into(), json!([found.clone()]));
    run.hub.answers.insert("/milestones/3".into(), found);
    let app = json!({"login": "pulsar-acme-demo[bot]", "id": 4242, "type": "Bot"});
    run.hub.answers.insert("/issues/7".into(), issue(7, app));
    run.session(note);
    run
}

#[test]
fn a_closed_finish_line_takes_only_a_task_that_proves_a_line() {
    let ways = [
        "gh api -X POST repos/acme/demo/issues -f title=x -f body=more -F milestone=3",
        "gh api repos/acme/demo/issues -f title=x -F milestone=3",
        "gh api -X PATCH repos/acme/demo/issues/7 -F milestone=3",
        "gh issue create --title x --body more --milestone 'Export works'",
        "gh issue create -t x -b more -m 3",
        "gh issue edit 7 --milestone 'Export works'",
    ];
    let proves = [
        "gh api -X POST repos/acme/demo/issues -f title=x -f 'body=Proves: app export writes' -F milestone=3",
        "gh issue create --title x --body 'Proves: app export writes' --milestone 'Export works'",
        "gh api -X PATCH repos/acme/demo/issues/7 -f 'body=Proves: app export writes' -F milestone=3",
        "gh api -X PATCH repos/acme/demo/issues/5 -F milestone=3",
        "gh issue edit 5 --milestone 'Export works'",
        "gh api -X PATCH repos/acme/demo/issues/7 -f milestone=",
    ];
    // Without the part, and without a word of the constellation, the finish line is closed.
    for note in [json!({"can": "plan"}), json!({"can": "plan", "strict": {"finish_line": "closed"}})] {
        let run = with_a_goal("- Task size: small", note);
        run.refuses("a later milestone, or `Issueless`", &ways);
        run.passes(&proves);
    }
    // A line that the milestone does not have counts as none.
    let run = with_a_goal("", json!({"can": "plan"}));
    run.refuses("Proves:", &["gh issue create -t x -b 'Proves: app imports a CSV file' -m 3"]);
    // The milestone wins over the constellation, both ways.
    with_a_goal("- Finish line: open. It grows.", json!({"can": "plan", "strict": {"finish_line": "closed"}})).passes(&ways);
    let closed = with_a_goal("- Finish line: closed", json!({"can": "plan", "strict": {"finish_line": "open"}}));
    closed.refuses("Proves:", &ways);
    with_a_goal("", json!({"can": "plan", "strict": {"finish_line": "open"}})).passes(&ways);
}

#[test]
fn a_session_changes_no_value_and_a_silent_github_gives_no_looser_one() {
    let mut run = with_a_goal("", json!({"can": "plan"}));
    run.refuses("milestones belong to the human", &["gh api -X PATCH repos/acme/demo/milestones/3 -f 'description=Finish line: open'"]);
    // A value in an issue changes nothing, also the person's.
    let mut own = issue(5, owner());
    own["body"] = json!("## How to work\n- Finish line: open");
    run.hub.answers.insert("/issues/5".into(), own);
    run.refuses("Proves:", &["gh issue create -t x -b '## How to work\n- Finish line: open' -m 3"]);
    // Nor a file of the working copy.
    run.write(".skills/pulsar/config.toml", "finish_line = \"open\"\n");
    run.refuses("Proves:", &["gh issue create -t x -b more -m 3"]);
    run.hub.answers.remove("/milestones/3");
    run.refuses("milestones/3", &["gh issue create -t x -b more -m 3"]);
    run.hub.answers.insert("/milestones/3".into(), goal(3, "Export works", "- Finish line: ajar"));
    run.refuses("`closed` or `open`", &["gh issue create -t x -b more -m 3"]);
}

#[test]
fn listed_security_work_is_queued_with_a_numbered_list() {
    let queue = ["gh issue edit 5 --add-label afk"];
    let task = |run: &mut Run, attacks: &str| {
        let mut found = issue(5, owner());
        found["body"] = json!(format!("## Acceptance checks\n\n- it opens\n\n**Attack cases:**\n{attacks}\n"));
        found["milestone"] = json!({"number": 3});
        run.hub.answers.insert("/issues/5".into(), found);
        run.session(json!({"can": "plan"}));
    };
    let mut run = with_a_goal("", json!({"can": "plan"}));
    task(&mut run, "A write is refused.");
    run.refuses("numbered list", &queue);
    task(&mut run, "  1. A write is refused.");
    run.passes(&queue);
    let mut open = with_a_goal("- Security: open", json!({"can": "plan"}));
    task(&mut open, "A write is refused.");
    open.passes(&queue);
}

#[test]
fn each_issue_of_one_call_is_asked_and_an_input_that_cannot_be_read_is_refused() {
    let run = with_a_goal("", json!({"can": "plan"}));
    run.write("p.json", r#"{"milestone":3,"title":"x"}"#);
    run.write("no.json", "milestone: 3");
    run.refuses(
        "Proves:",
        &[
            "gh issue edit 5 7 --milestone 'Export works'",
            "gh issue edit 5 7 -m 3 -b 'more'",
            "gh issue edit 7 5 --milestone 'Export works'",
            "gh api -X POST repos/acme/demo/issues --input p.json",
        ],
    );
    run.refuses(
        "--input <file>",
        &[
            "gh api -X POST repos/acme/demo/issues --input - < p.json",
            "cat p.json | gh api -X POST repos/acme/demo/issues --input -",
            "gh api -X POST repos/acme/demo/issues --input no.json",
            "gh api -X POST repos/acme/demo/issues --input not-there.json",
        ],
    );
}

#[test]
fn a_new_task_enters_the_queue_only_with_a_numbered_list() {
    let mut run = with_a_goal("", json!({"can": "plan"}));
    let mut found = issue(5, owner());
    found["body"] = json!("## Acceptance checks\n\n- it opens");
    run.hub.answers.insert("/issues/5".into(), found);
    run.write("t.md", "**Attack cases:** a write is refused.");
    run.write("q.json", r#"{"title":"x","labels":["afk"],"body":"**Attack cases:** a write is refused."}"#);
    run.refuses(
        "numbered list",
        &[
            "gh issue create -t x -l afk -b '**Attack cases:** a write is refused.'",
            "gh issue create -t x --label=afk --body-file t.md",
            "gh api -X POST repos/acme/demo/issues -f title=x -f 'labels[]=afk' -f 'body=**Attack cases:** a write is refused.'",
            "gh api -X POST repos/acme/demo/issues --input q.json",
            // A new text comes with the move: the call is judged as it leaves the task.
            "gh issue edit 5 --add-label afk -b '**Attack cases:** a write is refused.'",
        ],
    );
    run.refuses(
        "a text that the guard can read",
        &["gh issue create -t x -l afk --body-file not-there.md", "gh issue create -t x -l afk -b \"$text\""],
    );
    run.passes(&[
        "gh issue create -t x -b '**Attack cases:** a write is refused.'",
        "gh issue create -t x -l afk -b '**Attack cases:**\n1. a write'",
        "gh issue create -t x -l afk -b 'No such part.'",
    ]);
    with_a_goal("- Security: open", json!({"can": "plan"}))
        .passes(&["gh issue create -t x -l afk -m 3 -b 'Proves: app export writes\n**Attack cases:** a write.'"]);
}

#[test]
fn a_word_or_a_part_of_a_call_that_cannot_be_placed_is_refused() {
    let run = with_a_goal("", json!({"can": "plan"}));
    run.write("p.json", r#"{"milestone":3,"title":"x"}"#);
    run.write("a.json", r#"{"title":"x","labels":["afk"],"body":"**Attack cases:** a write is refused."}"#);
    run.refuses(
        "plain number",
        &[
            "gh issue edit 5 https://github.com/acme/demo/issues/7/ -m 3",
            "gh issue edit 5 https://github.com/acme/demo/issues/7#top -m 3",
            "gh issue edit 5 http://github.com/acme/demo/issues/7 -m 3",
            "gh issue edit 5 https://github.com/acme/demo/pull/7 -m 3",
            "gh issue edit 5 http://github.com/acme/demo/issues/7 --add-label afk",
        ],
    );
    run.refuses(
        "no field beside it",
        &[
            "gh api -X POST repos/acme/demo/issues --input p.json -f milestone=",
            "gh api -X POST repos/acme/demo/issues --input p.json -f 'body=Proves: app export writes'",
            "gh api -X POST repos/acme/demo/issues --input a.json -f body=none",
        ],
    );
    run.refuses("numbered list", &["gh issue create -t x -b '**Attack cases:** a write.' --label AFK"]);
    run.refuses("a text that the guard can read", &["gh issue create -t x -l afk --template bug"]);
    run.passes(&[
        "gh issue edit 5 --title 'A new name' --add-label bug 2>&1",
        "gh issue edit 5 https://github.com/acme/demo/issues/5 -m 3",
    ]);
}

/// Issue 5, the planner's own, with this text and these labels.
fn task_of_the_agents(run: &mut Run, body: &str, labels: &[&str]) {
    let mut found = issue(5, json!({"login": "pulsar-acme-demo[bot]", "id": 4242, "type": "Bot"}));
    found["body"] = json!(body);
    found["milestone"] = json!({"number": 3});
    found["labels"] = json!(labels.iter().map(|name| json!({"name": name})).collect::<Vec<_>>());
    run.hub.answers.insert("/issues/5".into(), found);
}

const READY: &str = "## Context\n\nx\n\n## Acceptance checks\n\n- it opens\n\n**For the person:** x\n\n**Why it matters:** x\n\n\
    **Reach goal:** x\n\n**Attack cases:**\n1. a write\n";

#[test]
fn a_label_in_other_letters_is_the_same_label() {
    let note = json!({"can": "plan", "labels": {"ready-for-agent": "afk", "ready-for-human": "needs-human"}});
    let mut run = with_a_goal("", note.clone());
    task_of_the_agents(&mut run, "the body", &[]);
    let ready = [
        "gh issue edit 5 --add-label AFK",
        "gh api -X POST repos/acme/demo/issues/5/labels -f 'labels[]=AFK'",
        "gh issue edit 5 --add-label Ready-For-Agent",
    ];
    run.refuses("Acceptance checks", &ready);
    run.refuses(
        "pulsar ask",
        &["gh issue edit 5 --add-label Needs-Human", "gh api -X POST repos/acme/demo/issues/5/labels -f 'labels[]=NEEDS-HUMAN'"],
    );
    task_of_the_agents(&mut run, READY, &[]);
    run.session(note.clone());
    run.passes(&ready);
    // A text is no label.
    task_of_the_agents(&mut run, "the body", &[]);
    run.session(note.clone());
    run.passes(&["gh api -X PATCH repos/acme/demo/issues/5 -f 'body=AFK and Needs-Human'"]);
    let mut azimuth = note;
    azimuth["azimuth"] = json!(true);
    run.session(azimuth);
    run.refuses(
        "set_state.py <n> <state>",
        &[
            "gh issue edit 5 --add-label In-Review",
            "gh issue edit 5 --remove-label AFK",
            "gh api -X POST repos/acme/demo/issues/5/labels -f 'labels[]=BLOCKED'",
            "gh api -X DELETE repos/acme/demo/issues/5/labels/In-Progress",
        ],
    );
    run.passes(&["gh issue edit 5 --add-label Bug", "gh api -X POST repos/acme/demo/issues/5/labels -f 'labels[]=Bug'"]);
}

#[test]
fn a_task_in_the_queue_gets_no_new_text_without_its_list() {
    let mut run = with_a_goal("", json!({"can": "plan"}));
    run.write("bad.md", "**Attack cases:** a write is refused.");
    run.write("good.md", "**Attack cases:**\n1. a write\n");
    let listless = [
        "cat bad.md | gh issue edit 5 --add-label afk --body-file -",
        "gh issue edit 5 -b '**Attack cases:** a write is refused.'",
        "gh issue edit 5 --body-file bad.md",
        "gh api -X PATCH repos/acme/demo/issues/5 -f 'body=**Attack cases:** a write is refused.'",
        "gh api -X PATCH repos/acme/demo/issues/5 -F body=@bad.md",
    ];
    let unread = [
        "cat good.md | gh issue edit 5 --add-label afk --body-file -",
        "cat good.md | gh issue edit 5 --body-file -",
        "cat good.md | gh api -X PATCH repos/acme/demo/issues/5 -F body=@-",
        "gh issue edit 5 --body-file not-there.md",
    ];
    let good = [
        "gh issue edit 5 --add-label AFK -b '**Attack cases:**\n1. a write'",
        "gh issue edit 5 --add-label afk --body-file - <<'EOF'\n**Attack cases:**\n1. a write\nEOF",
        "gh issue edit 5 --body-file good.md",
        "gh api -X PATCH repos/acme/demo/issues/5 -F body=@good.md",
        "gh api -X PATCH repos/acme/demo/issues/5 -f 'body=No such part.'",
    ];
    for label in ["afk", "AFK", "in-progress"] {
        task_of_the_agents(&mut run, READY, &[label]);
        run.session(json!({"can": "plan"}));
        run.refuses("numbered list", &listless[1..]);
        run.refuses("a text that the guard can read", &unread);
        run.passes(&good);
    }
    // The new text does not come with the move into the queue.
    task_of_the_agents(&mut run, READY, &[]);
    run.session(json!({"can": "plan"}));
    run.refuses("a text that the guard can read", &[listless[0], unread[0]]);
    // Nor does the pipe pass where the task's own text has no list.
    task_of_the_agents(&mut run, "## Acceptance checks\n\n- it opens\n\n**Attack cases:** a write is refused.", &[]);
    run.session(json!({"can": "plan"}));
    run.refuses("numbered list", &listless[..1]);
    // Outside the queue any text goes, as before.
    task_of_the_agents(&mut run, "the body", &["bug"]);
    run.session(json!({"can": "plan"}));
    run.passes(&listless[1..]);
    run.passes(&unread[1..]);
}

#[test]
fn a_mark_in_other_letters_is_the_same_mark() {
    let mut run = with_a_goal("", json!({"can": "code"}));
    let mut found = issue(5, owner());
    found["labels"] = json!([{"name": "Explore"}]);
    run.hub.answers.insert("/issues/5".into(), found);
    run.session(json!({"mark": "", "marks": ["explore"]}));
    run.refuses("explore", &["gh issue edit 5 --add-label In-Progress"]);
}

/// The guard reads a file before the command runs. So a file that the same command can change is no text that it can judge.
#[test]
fn a_file_that_the_command_can_change_is_not_judged_by_what_it_holds_now() {
    let how = "write the file in a command of its own";
    let mut run = with_a_goal("- Finish line: closed", json!({"can": "plan"}));
    run.write("good.md", "**Attack cases:**\n1. a write\n\nProves: app export writes\n");
    run.write("bad.md", "**Attack cases:** a write is refused.");
    run.write("good.json", "{\"labels\": [\"afk\"], \"body\": \"**Attack cases:**\\n1. a write\"}");
    let edit = "gh issue edit 5 --body-file good.md";
    let changed = [
        format!("cp bad.md good.md && {edit}"),
        format!("mv bad.md good.md && {edit}"),
        format!("ln -sf bad.md good.md && {edit}"),
        format!("cat bad.md > good.md; {edit}"),
        format!("cat bad.md | tee good.md; {edit}"),
        format!("python3 -c 'open(\"good.md\", \"w\")' && {edit}"),
        "cp bad.md good.md; gh issue edit 5 --body-file=good.md".into(),
        format!("{edit} > good.md"),
        // A redirect with no command of its own empties the file too.
        format!("> good.md; {edit}"),
        format!("> good.md && {edit}"),
        format!(">| good.md; {edit}"),
        format!("2> good.md; {edit}"),
        format!("&> good.md; {edit}"),
        format!("({edit}) > good.md"),
        format!("((true); {edit}) >> good.md"),
        format!("{{ > good.md; }}; {edit}"),
        format!("if true; then > good.md; fi; {edit}"),
        format!("case a in a) > good.md;; esac; {edit}"),
        format!("true | > good.md; {edit}"),
        format!("x=\"${{y:-$(> good.md)}}\"; {edit}"),
        format!("true <(> good.md); {edit}"),
        "> good.md; gh api -X PATCH repos/acme/demo/issues/5 -F body=@good.md".into(),
        "> good.md; gh issue create -t x --label afk --body-file good.md".into(),
        "> good.md; gh issue create -t x -m 3 --body-file good.md".into(),
        format!("{edit} & cp bad.md good.md"),
        format!("for i in 1 2; do {edit}; cp bad.md good.md; done"),
        format!("(cp bad.md good.md) && {edit}"),
        format!("cp bad.md good.md <(true) && {edit}"),
        "cp bad.md good.md && gh issue edit 5 -F good.md".into(),
        "cp bad.md good.md && gh api -X PATCH repos/acme/demo/issues/5 -F body=@good.md".into(),
        "cp bad.md good.md && gh issue create -t x --label afk --body-file good.md".into(),
        "cp bad.md good.md && gh issue create -t x --body-file good.md -m 3".into(),
        "cp bad.md good.md && gh api -X POST repos/acme/demo/issues -f title=x -F body=@good.md -f 'labels[]=afk'".into(),
        "cp bad.json good.json && gh api -X POST repos/acme/demo/issues --input good.json".into(),
        "cp bad.md good.md && gh api -X POST repos/acme/demo/issues -f title=x -F 'labels[]=@good.md'".into(),
        "mkdir -p sub && cd sub && gh issue edit 5 --body-file good.md".into(),
    ];
    let changed: Vec<&str> = changed.iter().map(String::as_str).collect();
    std::fs::create_dir(run.work.join("sub")).expect("a folder");
    task_of_the_agents(&mut run, READY, &["afk"]);
    run.session(json!({"can": "plan"}));
    run.refuses(how, &changed);
    // `--input` on an issue that there is, and a word that is not written out, were refused before, each with its own way.
    let before = [
        "cp bad.json good.json && gh api -X PATCH repos/acme/demo/issues/5 --input good.json",
        "gh issue edit 5 --body-file good.md --title \"$(cp bad.md good.md)\"",
    ];
    run.refuses("write out each word", &before);
    // The call puts the task into the queue.
    task_of_the_agents(&mut run, READY, &[]);
    run.session(json!({"can": "plan"}));
    run.refuses(how, &["cp bad.md good.md && gh issue edit 5 --add-label afk --body-file good.md"]);
    // The call gives it a milestone with a closed finish line.
    let mut found = issue(5, json!({"login": "pulsar-acme-demo[bot]", "id": 4242, "type": "Bot"}));
    found["body"] = json!("x");
    run.hub.answers.insert("/issues/5".into(), found);
    run.session(json!({"can": "plan"}));
    run.refuses(
        how,
        &[
            "cp bad.md good.md && gh issue edit 5 -m 3 --body-file good.md",
            "cp bad.md good.md && gh api -X PATCH repos/acme/demo/issues/5 -F milestone=3 -F body=@good.md",
        ],
    );

    task_of_the_agents(&mut run, READY, &["afk"]);
    run.session(json!({"can": "plan"}));
    let here = run.work.display();
    let absolute = [
        format!("cd sub && gh issue edit 5 --body-file {here}/good.md"),
        format!("cd {here} && {edit}"),
        format!("cd . && {edit} 2>/dev/null"),
        format!("({edit}) > /dev/null"),
        format!("> /dev/null; {edit} 2>&1"),
    ];
    run.passes(&absolute.iter().map(String::as_str).collect::<Vec<_>>());
    let emptied = format!("cd \"$(> {here}/good.md)\"; gh issue edit 5 --body-file {here}/good.md");
    run.refuses(how, &[emptied.as_str()]);
    run.passes(&[
        "cat bad.md > good.tmp",
        edit,
        "gh issue edit 5 --body-file - <<'EOF'\n**Attack cases:**\n1. a write\nEOF",
        "cd sub && gh issue edit 5 -F - <<'EOF'\n**Attack cases:**\n1. a write\nEOF",
        "cp bad.md good.md && gh issue edit 5 -b '**Attack cases:**\n1. a write'",
    ]);
    // Outside the queue, and with no milestone in the call, any text goes, as before.
    task_of_the_agents(&mut run, "the body", &["bug"]);
    run.session(json!({"can": "plan"}));
    run.passes(&[
        "cp bad.md good.md && gh issue edit 5 --body-file good.md",
        "cp bad.md good.md && gh api -X PATCH repos/acme/demo/issues/5 -F body=@good.md",
        "cp bad.md good.md && gh issue create -t x --body-file good.md",
    ]);
}

/// A redirect behind `( ... )` leaves the input where it is: what the group puts out still goes on to the shell behind it.
#[test]
fn a_redirect_behind_a_group_hides_nothing_from_a_shell() {
    let run = Run::new(json!({}));
    let delete = "printf '%s' 'gh api -X DELETE repos/acme/demo/issues/5'";
    let commands = [
        "(echo 'gh pr merge 9') 2> x | sh".to_string(),
        format!("({delete}) 2> x | sh"),
        format!("({delete}) 3> x | sh"),
        format!("({delete}) 2> x | bash -s"),
        format!("({delete}) 2> x | xargs -I{{}} sh -c '{{}}'"),
        "(cat s.txt) 2> x | sh".into(),
        "(python3 gen.py) 2> x | sh".into(),
        "(base64 -d f) 2> x | sh".into(),
        "(cat f) 2> x | cat | sh".into(),
        "(cat | sh) < f 2> x".into(),
        "(cat) < f 2> x | sh".into(),
    ];
    let role = |command: &str| {
        let event = json!({"tool_name": "Bash", "cwd": run.work, "tool_input": {"command": command}});
        guard::role::check(&claude_code::read(&event.to_string()).expect("a call"), &run.work, &run.places)
    };
    // Each guard answers as it does without the redirect of the errors, and the session guard refuses each one.
    for command in &commands {
        let plain = command.replace(" 2> x", "").replace(" 3> x", "");
        let why = run.ask(&plain).expect_err(&plain).to_string();
        run.session(json!({}));
        run.refuses(&why, &[command.as_str()]);
        assert_eq!(role(command), role(&plain), "{command}");
    }
    for command in ["(echo 'gh pr merge 9') 2> x | sh", "(cat s.txt) 2> x | sh", "(base64 -d f) 2> x | sh"] {
        assert!(role(command).is_err(), "{command}");
    }
    run.passes(&["(cargo test) 2> x | tail -n 3", "(echo ls) 2> x | sh"]);
}

/// A comment and a new issue call nobody by name, also with a file that the command writes first.
#[test]
fn a_comment_from_a_file_that_the_command_can_change_is_not_sent() {
    let run = Run::new(json!({}));
    run.write("note.md", "Done.\n");
    run.write("note.json", "{\"body\": \"Done.\"}");
    run.refuses(
        "write the file in a command of its own",
        &[
            "cp other.md note.md && gh issue comment 5 --body-file note.md",
            "cp other.md note.md && gh pr comment 9 -F note.md",
            "cp other.md note.md && gh api -X POST repos/acme/demo/issues/5/comments -F body=@note.md",
            "cp other.json note.json && gh api -X POST repos/acme/demo/issues/5/comments --input note.json",
        ],
    );
    run.passes(&["gh issue comment 5 --body-file note.md", "cp a b && gh issue comment 5 --body 'Done.'"]);
}

const PULLS: &str = "/pulls?per_page=100&page=1";
const IN_REVIEW: [&str; 2] = ["gh issue edit 5 --add-label in-review", "gh api repos/acme/demo/issues/5/labels -f 'labels[]=in-review'"];

fn app() -> Value {
    json!({"login": "pulsar-acme-demo[bot]", "id": 7, "type": "Bot"})
}

fn statuses(sha: &str) -> String {
    format!("/commits/{sha}/statuses?per_page=100&page=1")
}

fn status(state: &str, by: Value) -> Value {
    json!({"context": "pulsar/review", "state": state, "creator": by})
}

/// A run with one open pull request, number 11, of the branch of issue 5.
fn run_with_work() -> Run {
    let mut run = Run::new(json!({}));
    run.hub.answers.insert(PULLS.into(), json!([work(SHA, 10)]));
    run.hub.answers.insert(statuses(SHA), json!([]));
    run
}

fn work(sha: &str, from: u64) -> Value {
    let mut pull = pull(11, app(), from);
    pull["head"]["ref"] = json!("agents/pulsar/builder/issue-5");
    pull["head"]["sha"] = json!(sha);
    pull
}

#[test]
fn work_that_was_sent_back_goes_to_review_only_with_a_new_commit() {
    let mut run = run_with_work();
    for state in ["failure", "error"] {
        for by in [app(), owner()] {
            // A check of another program on top is no decision.
            let other = json!({"context": "ci", "state": "success", "creator": app()});
            run.hub.answers.insert(statuses(SHA), json!([other, status(state, by)]));
            run.refuses("#11 was sent back at 0123456789", &IN_REVIEW);
            run.refuses("git commit --allow-empty", &IN_REVIEW);
        }
    }
    // The other states of the task, and other labels, are as free as before.
    run.passes(&["gh issue edit 5 --add-label in-progress", "gh issue edit 5 --add-label bug", "gh issue edit 7 --add-label in-review"]);

    let next = "fedcba9876543210fedcba9876543210fedcba98";
    run.hub.answers.insert(PULLS.into(), json!([work(next, 10)]));
    run.hub.answers.insert(statuses(next), json!([]));
    run.passes(&IN_REVIEW);
}

#[test]
fn work_without_a_decision_of_somebody_trusted_goes_to_review() {
    let mut run = run_with_work();
    run.passes(&IN_REVIEW);
    for statuses_now in [json!([status("success", app())]), json!([status("failure", user("mallory", 666))])] {
        run.hub.answers.insert(statuses(SHA), statuses_now);
        run.passes(&IN_REVIEW);
    }
    // A fork's branch can have any name.
    run.hub.answers.insert(statuses(SHA), json!([status("failure", app())]));
    run.hub.answers.insert(PULLS.into(), json!([work(SHA, 77)]));
    run.passes(&IN_REVIEW);
    run.hub.answers.insert(PULLS.into(), json!([]));
    run.passes(&IN_REVIEW);
}

#[test]
fn a_move_to_review_that_github_does_not_answer_is_refused() {
    let mut run = run_with_work();
    run.hub.answers.remove(&statuses(SHA));
    run.refuses("could not be checked", &IN_REVIEW);
    run.hub.answers.remove(PULLS);
    run.refuses("could not be checked", &IN_REVIEW);
}

#[test]
fn a_move_to_review_asks_github_for_the_open_pull_requests_and_one_commit() {
    let run = run_with_work();
    let asked = |command: &str| {
        run.session(json!({}));
        run.hub.asked.borrow_mut().clear();
        run.passes(&[command]);
        run.hub.asked.borrow().clone()
    };
    let other = asked("gh issue edit 5 --add-label bug");
    let moved = asked(IN_REVIEW[0]);
    let more: Vec<&String> = moved.iter().filter(|path| !other.contains(path)).collect();
    assert_eq!(more, [PULLS, &statuses(SHA)], "{other:?}");
    assert_eq!(moved.len(), other.len() + 2, "{moved:?}");
}

/// Files from another branch start no task: the runner hears `files:<n>`, and decides by the state of the issue.
#[test]
fn a_checkout_of_files_is_no_start_of_a_task() {
    let source = "origin/agents/pulsar/scientist/issue-8";
    let take = format!("git checkout {source} -- tools/a.py");
    let mut run = Run::new(json!({"max_tasks": 1, "started": minutes(-10), "ends": minutes(100)}));
    for (number, state) in [(5, "open"), (8, "closed")] {
        run.hub.answers.get_mut(&format!("/issues/{number}")).expect("an issue")["state"] = json!(state);
    }
    run.passes(&["python3 .skills/azimuth/tools/set_state.py 5 in-progress"]);
    // #5 has no pull request yet. A closed issue's files do not wait for it.
    assert_eq!(run.ask(&take).expect("files").starts, ["files:8"]);
    // Everything that moves to the branch is a start, as ever.
    for command in [
        format!("git checkout {source}"),
        format!("git checkout {source} --"),
        "git checkout -b agents/pulsar/builder/issue-8 --".to_string(),
        format!("git switch -c agents/pulsar/builder/issue-8 {source}"),
    ] {
        run.refuses("#5 has no pull request yet, so #8 waits", &[&command]);
    }
    // The files of an open issue start it, as before.
    run.hub.answers.get_mut("/issues/8").expect("an issue")["state"] = json!("open");
    run.refuses("#5 has no pull request yet, so #8 waits", &[&take]);
    runner::opened(&run.work, 9, 5).expect("noted");
    assert_eq!(run.ask(&take).expect("files").starts, ["files:8"]);
    assert_eq!(run.ask(&format!("git checkout {source}")).expect("a branch").starts, ["8"]);
}
