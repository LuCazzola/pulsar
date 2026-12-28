//! `pulsar order`: a person says which of two tasks goes first, and the other one waits with its open change.
use contract::github::{bot, owner, stranger};
use contract::stage::{Pull, Stage, TARGET, config, does, refused};
use contract::world;
use contract::world::Running;
use serde_json::{Value, json};

use crate::app_accounts::App;

const WAIT: &str = "Blocked by #4. Was: in-review.\nOrder: #4 goes first.";

/// Two open tasks, #5 and #4, and a squad with the reviewer alone.
fn two(state: &str) -> Stage {
    let stage = Stage::new(world!(&config()));
    stage.world.constellation("look", "agents = [\"reviewer\"]\n");
    stage.world.sync();
    stage.commit(TARGET, TARGET, "src/before.py", "x = 0\n");
    task(&stage, 4, "ready-for-agent");
    task(&stage, 5, state);
    stage
}

fn task(stage: &Stage, number: u64, state: &str) -> Value {
    stage.comments(number, &[]);
    let issue = stage.issue(number, bot(), &[state]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([issue]));
    issue
}

fn closed(stage: &Stage, number: u64) {
    let mut issue = stage.issue(number, bot(), &[]);
    issue["state"] = "closed".into();
    stage.world.github.answer(&format!("GET /repos/acme/demo/issues/{number}"), 200, issue);
}

/// #5 as GitHub has it once the person ordered it behind #4.
fn ordered(stage: &Stage, label: &str) {
    let issue = stage.issue(5, bot(), &[label]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([issue]));
    stage.comments(5, &[(owner(), WAIT)]);
}

fn says(stage: &Stage, args: &[&str]) -> String {
    let ran = stage.world.pulsar(args);
    assert_eq!(ran.code, Some(0), "{args:?}: {ran:?}");
    ran.out
}

fn refuses(stage: &Stage, args: &[&str], words: &str) {
    let before = stage.seen();
    let ran = stage.world.pulsar(args);
    assert!(ran.code == Some(1) && ran.err.contains(words), "{args:?}: {ran:?}");
    assert_eq!(stage.seen(), before, "{args:?}");
}

fn last(stage: &Stage, method: &str, path: &str) -> Value {
    stage.sent(method, path).pop().unwrap_or_else(|| panic!("nothing sent to {path}"))
}

#[test]
fn an_order_names_the_state_from_before_and_the_runner_gives_each_back() {
    for state in ["ready-for-agent", "in-progress", "in-review", "changes-requested"] {
        let stage = two(state);
        let said = says(&stage, &["order", "5", "4"]);
        assert!(said.starts_with("#5 waits for #4: nobody takes it"), "{said}");
        let body = last(&stage, "POST", "/issues/5/comments")["body"].as_str().expect("a text").to_string();
        assert_eq!(body, format!("Blocked by #4. Was: {state}.\nOrder: #4 goes first."));
        assert_eq!(last(&stage, "PATCH", "/issues/5")["labels"], json!(["blocked"]));

        let issue = stage.issue(5, bot(), &["blocked"]);
        stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([issue]));
        stage.comments(5, &[(owner(), &body)]);
        // Somebody closes the first one by hand: no merge, and no agent's turn. The runner's pass frees the other one.
        closed(&stage, 4);
        says(&stage, &["run", "demo-look"]);
        assert_eq!(last(&stage, "PATCH", "/issues/5")["labels"], json!([state]), "{state}");
    }
}

#[test]
fn a_task_that_waited_already_waits_for_both_and_an_undo_removes_one_wait() {
    let stage = two("blocked");
    task(&stage, 3, "ready-for-agent");
    let issue = stage.issue(5, bot(), &["blocked"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([issue]));
    stage.comments(5, &[(bot(), "Blocked by #3. Was: ready-for-agent.")]);
    says(&stage, &["order", "5", "4"]);
    let body = last(&stage, "POST", "/issues/5/comments")["body"].as_str().expect("a text").to_string();
    assert_eq!(body, "Blocked by #3, #4. Was: ready-for-agent.\nOrder: #4 goes first.");

    stage.comments(5, &[(bot(), "Blocked by #3. Was: ready-for-agent."), (owner(), &body)]);
    let said = says(&stage, &["order", "5", "4", "--undo"]);
    assert!(said.contains("no more, and still for #3"), "{said}");
    assert_eq!(last(&stage, "POST", "/issues/5/comments")["body"], "Order taken back: #4.\nBlocked by #3. Was: ready-for-agent.");
    refuses(&stage, &["order", "5", "9", "--undo"], "you did not put #9 before #5");
}

#[test]
fn an_undo_of_the_only_wait_gives_the_old_state() {
    let stage = two("changes-requested");
    ordered(&stage, "blocked");
    let said = says(&stage, &["order", "5", "4", "--undo"]);
    assert!(said.contains("and is in-review again"), "{said}");
    assert_eq!(last(&stage, "PATCH", "/issues/5")["labels"], json!(["in-review"]));
    assert_eq!(last(&stage, "POST", "/issues/5/comments")["body"], "Order taken back: #4.");
}

#[test]
fn a_circle_and_work_of_a_session_are_refused() {
    let stage = two("ready-for-agent");
    task(&stage, 3, "blocked");
    stage.comments(3, &[(bot(), "Blocked by #5. Was: ready-for-agent.")]);
    stage.issue(4, bot(), &["blocked"]);
    stage.comments(4, &[(bot(), "Blocked by #3. Was: ready-for-agent.")]);
    refuses(&stage, &["order", "5", "4"], "#5 waits for #4 waits for #3 waits for #5");
    refuses(&stage, &["order", "5", "5"], "cannot wait for itself");

    let stage = two("in-progress");
    stage.world.lock_elsewhere("issue-5");
    refuses(&stage, &["order", "5", "4"], "a session works on #5 now");
}

/// The change of a waiting task: the list names it as waiting, no verdict is taken, the runner does not merge it, and no
/// reviewer session starts, look after look. The label alone does not decide: a session can set it.
#[test]
fn a_held_change_is_not_reviewed_and_not_merged_and_starts_no_reviewer() {
    let stage = two("in-review");
    let pull = stage.work(5);
    ordered(&stage, "in-review");
    stage.pulls(&[&pull]);
    let listed = says(&stage, &["pulls"]);
    assert!(listed.contains("it waits: #4 goes first by the person's order"), "{listed}");
    for _ in 0..3 {
        says(&stage, &["run", "demo-look"]);
    }
    assert!(stage.world.sessions().is_empty(), "a reviewer started for a held change");

    let says_so = stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass.");
    let approves = "pulsar verdict 5 --approve --text .pulsar-run/say.md";
    let pull = Pull { number: 9, ..pull };
    stage.pulls(&[&pull]);
    stage.session("reviewer", vec![stage.reads(&pull.sha), says_so, refused(approves.replace("verdict 5", "verdict 9"))]);
    assert!(stage.sent("POST", &format!("/statuses/{}", pull.sha)).is_empty() && stage.sent("PUT", "/pulls/9/merge").is_empty());

    // The first one is closed: the same verdict passes.
    closed(&stage, 4);
    assert!(!says(&stage, &["pulls"]).contains("it waits"));
    let says_so = stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass.");
    stage.session("reviewer", vec![stage.reads(&pull.sha), says_so, does(approves.replace("verdict 5", "verdict 9"))]);
    assert_eq!(stage.sent("PUT", "/pulls/9/merge").len(), 1);
}

/// A change is that of a task by its branch, also with a word behind the number, and by the text that closes the task.
#[test]
fn a_held_change_escapes_by_no_name_of_its_branch() {
    for (number, branch) in [(9, "issue-5-again"), (5, "side")] {
        let stage = two("in-review");
        stage.issue(9, bot(), &["in-review"]);
        stage.comments(9, &[]);
        let branch = format!("agents/pulsar/builder/{branch}");
        let sha = stage.commit(&branch, TARGET, "src/5.py", "x = 1\n");
        let pull = Pull { number, branch: branch.clone(), sha, ..stage.work(4) };
        ordered(&stage, "in-review");
        stage.pulls(&[&pull]);
        let listed = says(&stage, &["pulls"]);
        assert!(listed.contains("it waits: #4 goes first by the person's order"), "{branch}: {listed}");
        let says_so = stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass.");
        let approves = format!("pulsar verdict {number} --approve --text .pulsar-run/say.md");
        stage.session("reviewer", vec![stage.reads(&pull.sha), says_so, refused(approves)]);
        assert!(stage.sent("PUT", &format!("/pulls/{number}/merge")).is_empty(), "{branch}");
    }
}

#[test]
fn a_review_that_runs_stops_the_order_whatever_the_branch_is_called() {
    for branch in ["issue-5", "issue-5-again", "side"] {
        let stage = two("in-review");
        let pull =
            Pull { number: if branch == "side" { 5 } else { 9 }, branch: format!("agents/pulsar/builder/{branch}"), ..stage.work(5) };
        stage.pulls(&[&pull]);
        stage.world.lock_elsewhere(&format!("pull-{}", pull.number));
        refuses(&stage, &["order", "5", "4"], "a session works on #5 now");
    }
}

/// The planner made #5 wait before the person ordered the same, or names it after.
#[test]
fn an_undo_keeps_a_wait_that_stands_without_the_order() {
    let planner = "Blocked by #4. Was: ready-for-agent.";
    let stage = two("blocked");
    stage.comments(5, &[(bot(), planner)]);
    says(&stage, &["order", "5", "4"]);
    let body = last(&stage, "POST", "/issues/5/comments")["body"].as_str().expect("a text").to_string();
    assert_eq!(body, format!("{planner}\nOrder: #4 goes first.\nWaited before: #4."));

    for comments in [[(bot(), planner), (owner(), body.as_str())], [(owner(), WAIT), (bot(), planner)]] {
        let stage = two("blocked");
        stage.comments(5, &comments);
        let patched = stage.sent("PATCH", "/issues/5").len();
        let said = says(&stage, &["order", "5", "4", "--undo"]);
        assert!(said.contains("still waits for #4"), "{said}");
        let body = last(&stage, "POST", "/issues/5/comments")["body"].as_str().expect("a text").to_string();
        assert!(body.starts_with("Order taken back: #4.\nBlocked by #4.") && !body.contains("Order: "), "{body}");
        assert_eq!(stage.sent("PATCH", "/issues/5").len(), patched, "the label stays");
    }
}

/// What is approved and only waits can be held too.
#[test]
fn the_runner_merges_no_approved_change_that_is_held() {
    let stage = two("in-review");
    let pull = stage.work(5);
    stage.pulls(&[&Pull { mergeable: false, ..pull.clone() }]);
    let says_so = stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass.");
    stage.session("reviewer", vec![stage.reads(&pull.sha), says_so, does("pulsar verdict 5 --approve --text .pulsar-run/say.md")]);
    ordered(&stage, "in-review");
    stage.pulls(&[&pull]);
    let open = json!([{"number": 5, "node_id": "P_5", "title": "x", "user": bot(), "state": "open", "draft": false, "labels": [],
        "html_url": "https://github.com/acme/demo/pull/5", "head": {"ref": pull.branch, "sha": pull.sha, "repo": {"id": 10}},
        "base": {"ref": TARGET, "repo": {"id": 10}}}]);
    stage.world.github.answer("GET /repos/acme/demo/pulls", 200, open);
    says(&stage, &["run", "demo-look"]);
    assert!(stage.sent("PUT", "/pulls/5/merge").is_empty(), "a held change merged");
    closed(&stage, 4);
    says(&stage, &["run", "demo-look"]);
    assert!(!stage.sent("PUT", "/pulls/5/merge").is_empty(), "the same change merges once the first task is closed");
}

#[test]
fn a_waiting_task_is_claimed_by_nobody_and_a_strangers_words_change_nothing() {
    let claim = format!("git switch -q -c agents/pulsar/builder/issue-5 --no-track origin/{TARGET} && pulsar push");
    let stage = two("ready-for-agent");
    ordered(&stage, "ready-for-agent");
    stage.comments(5, &[(owner(), WAIT), (stranger(), "Order taken back: #4.\nUnblocked: #4 closed.")]);
    stage.session("builder", vec![refused(claim.clone())]);

    // A stranger's order holds nothing, and neither does one that the agents wrote.
    let stage = two("ready-for-agent");
    stage.comments(5, &[(stranger(), WAIT), (bot(), "Order: #4 goes first.")]);
    stage.session("builder", vec![does(claim)]);
}

#[test]
fn a_strangers_task_a_pull_request_and_a_closed_one_are_refused_and_no_session_orders() {
    let stage = two("ready-for-agent");
    stage.issue(6, stranger(), &[]);
    closed(&stage, 7);
    let mut pull = stage.issue(8, bot(), &[]);
    pull["pull_request"] = json!({});
    stage.world.github.answer("GET /repos/acme/demo/issues/8", 200, pull);
    for (other, why) in [("6", "not trusted"), ("7", "is closed"), ("8", "is a pull request")] {
        refuses(&stage, &["order", "5", other], why);
        refuses(&stage, &["order", other, "5"], why);
    }
    stage.session("builder", vec![refused("pulsar order 5 4"), refused("pulsar order 5 4 --undo")]);
    assert!(stage.sent("POST", "/issues/5/comments").is_empty());
}

/// A squad `look` with the reviewer alone, where #5 and its open change wait behind #4, which waits for the person.
fn held_change_and_a_squad_that_looks() -> (Stage, Pull) {
    let mut world = world!(&config());
    world.set("PULSAR_LOOK", "1");
    world.set("PULSAR_BACKOFF", "1");
    let stage = Stage::new(world);
    stage.world.constellation("look", "agents = [\"reviewer\"]\n");
    stage.world.sync();
    stage.commit(TARGET, TARGET, "src/before.py", "x = 0\n");
    let pull = Pull { number: 9, ..stage.work(5) };
    let first = task(&stage, 4, "ready-for-human");
    let second = stage.issue(5, bot(), &["blocked"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([first, second]));
    stage.comments(5, &[(owner(), WAIT)]);
    stage.pulls(&[&pull]);
    stage.world.plays("reviewer", json!([{"report": "nothing to do"}]));
    stage.world.plays("reviewer-b", json!([{"report": "nothing to do"}]));
    (stage, pull)
}

/// The first task is closed by hand, and no commit, verdict or check of the change moves.
fn release(stage: &Stage) {
    closed(stage, 4);
    let second = stage.issue(5, bot(), &["in-review"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([second]));
}

/// Start a run and wait until it says that it waits.
fn waiting_run(stage: &Stage, id: &str, more: &[&str]) -> Running {
    let note = stage.world.path(&format!("state/active/{id}.json"));
    let mut run = stage.world.start(&[&["restless", "look", "--hours", "1"], more].concat());
    run.until(&format!("{id} to wait"), || std::fs::read_to_string(&note).unwrap_or_default().contains("waiting_since").then_some(()));
    run
}

/// Let some looks pass.
fn looks(stage: &Stage, count: usize) {
    let looked = || stage.world.github.requests().len();
    for _ in 0..count {
        let before = looked();
        stage.world.wait_for("another look", || looked() > before);
        std::thread::sleep(std::time::Duration::from_millis(1100));
    }
}

fn sessions_of(stage: &Stage, agent: &str) -> usize {
    stage.world.sessions().iter().filter(|session| session["agent"] == agent).count()
}

fn stop(stage: &Stage, names: &[&str], runs: Vec<Running>) {
    for name in names {
        assert_eq!(stage.world.pulsar(&["stop", name]).code, Some(0));
    }
    for run in runs {
        assert_eq!(run.end().code, Some(0));
    }
}

/// Covers: `restless`
#[test]
fn a_run_that_stays_reviews_the_change_once_the_order_ends() {
    let (stage, _pull) = held_change_and_a_squad_that_looks();
    let run = waiting_run(&stage, "demo-look", &["--stay"]);
    looks(&stage, 4);
    assert_eq!(sessions_of(&stage, "reviewer"), 0, "a reviewer started for a held change");
    assert!(stage.world.runs("demo-look").len() <= 1, "passes with no session fill the history");

    release(&stage);
    stage.world.wait_for("the reviewer", || sessions_of(&stage, "reviewer") == 1);
    looks(&stage, 4);
    assert_eq!(sessions_of(&stage, "reviewer"), 1, "what gave nothing starts no second session");
    stop(&stage, &["look"], vec![run]);
}

/// Covers: `restless`
#[test]
fn a_copy_that_waits_reviews_the_change_once_the_order_ends() {
    let (stage, _pull) = held_change_and_a_squad_that_looks();
    let first = waiting_run(&stage, "demo-look", &["--stay"]);
    let second = waiting_run(&stage, "demo-look-b", &["--another"]);
    looks(&stage, 6);
    assert!(stage.world.sessions().is_empty(), "a reviewer started for a held change");
    assert!(stage.world.runs("demo-look-b").len() <= 1, "passes with no session fill the history");

    release(&stage);
    stage.world.wait_for("the reviewer of the copy", || sessions_of(&stage, "reviewer-b") >= 1);
    stop(&stage, &["look", "look-b"], vec![first, second]);
}

/// Covers: `restless`
#[test]
fn an_order_that_comes_during_a_pass_wakes_the_reviewer_after_its_end() {
    let (stage, _pull) = held_change_and_a_squad_that_looks();
    stage.world.constellation("look", "agents = [\"builder\", \"reviewer\"]\n");
    stage.world.sync();
    let first = task(&stage, 4, "ready-for-human");
    let second = stage.issue(5, bot(), &["in-review"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([first, second]));
    stage.comments(5, &[]);
    let command = format!("until [ -e '{}' ]; do sleep 0.05; done", stage.world.path("go").display());
    let works = json!({"report": "nothing to do", "calls": [{"tool": "Bash", "input": {"command": command}}]});
    stage.world.plays("builder", json!([works, {"report": "nothing to do"}]));
    let run = stage.world.start(&["restless", "look", "--hours", "1", "--stay"]);
    stage.world.wait_for("the builder", || sessions_of(&stage, "builder") == 1);
    // The person gives the order now.
    let first = task(&stage, 4, "ready-for-human");
    let second = stage.issue(5, bot(), &["blocked"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([first, second]));
    stage.comments(5, &[(owner(), WAIT)]);
    stage.world.write("go", "");
    looks(&stage, 6);
    assert_eq!(sessions_of(&stage, "reviewer"), 0);
    release(&stage);
    stage.world.wait_for("the reviewer", || sessions_of(&stage, "reviewer") == 1);
    stop(&stage, &["look"], vec![run]);
}

/// Covers: open
#[test]
fn the_app_lists_each_line_and_order_and_takes_one_back_as_the_terminal_does() {
    let mut stage = two("in-review");
    ordered(&stage, "blocked");
    stage.comments(5, &[(owner(), WAIT), (bot(), "Order: #3 goes first.")]);
    let mut issue = stage.issue(5, bot(), &["blocked"]);
    issue["comments"] = 2.into();
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([issue, stage.issue(4, bot(), &["ready-for-agent"])]));
    says(&stage, &["tell", "look", "5", "use <b>the</b> old name"]);
    let app = App::open(&mut stage.world);

    let post = |address: &str, body: &str| {
        let length = body.len().to_string();
        app.post(address, &[("X-Session", &app.session), ("Content-Length", &length)], body)
    };
    post("/refresh?repo=demo", "");
    let standing = || {
        let (status, body) = app.request("GET", "/look?repo=demo", &[("X-Session", &app.session)]);
        assert_eq!(status, 200, "{body}");
        let state: Value = serde_json::from_str(&body).expect("the state");
        let lines = state["standing"].as_array().unwrap_or_else(|| panic!("no list: {state}"));
        let told =
            |one: &Value| format!("{} {} {}", one["id"].as_str().unwrap_or(""), one["text"].as_str().unwrap_or(""), one["end"]["how"]);
        lines.iter().map(told).collect::<Vec<_>>()
    };
    // The comment of the agents that looks like an order is no line.
    assert_eq!(standing(), ["t1 use <b>the</b> old name null", "o5-4 #5 waits for #4 null"]);

    let made = stage.world.command("date".as_ref()).args(["-u", "+%FT%TZ"]).output().expect("the time").stdout;
    let made = String::from_utf8_lossy(&made).trim().to_string();
    let back = json!({"v": 1, "id": "00000000-0000-4000-8000-000000000001", "made": made, "do": "line-back", "line": "o5-4"});
    let said = post("/request?repo=demo", &back.to_string());
    assert!(said.contains("\"ok\":true") && said.contains("#5 waits for #4 no more, and is in-review again"), "{said}");
    assert_eq!(last(&stage, "POST", "/issues/5/comments")["body"], "Order taken back: #4.");
    assert_eq!(last(&stage, "PATCH", "/issues/5")["labels"], json!(["in-review"]));
}

/// Covers: open
#[test]
fn a_book_that_cannot_be_read_hides_the_list_alone_and_the_app_says_why() {
    let mut stage = two("in-review");
    says(&stage, &["tell", "look", "5", "use the old name"]);
    let book = stage.world.path("state/told/demo.json");
    let text = std::fs::read_to_string(&book).expect("the book");
    std::fs::write(&book, &text[..text.len() / 2]).expect("a cut book");
    let app = App::open(&mut stage.world);
    let length = [("X-Session", app.session.as_str()), ("Content-Length", "0")];
    app.post("/refresh?repo=demo", &length, "");

    let (status, body) = app.request("GET", "/look?repo=demo", &[("X-Session", &app.session)]);
    assert_eq!(status, 200, "{body}");
    let state: Value = serde_json::from_str(&body).expect("the state");
    // No empty list: that would say that nothing is told to a squad.
    assert_eq!(state["standing"], Value::Null, "{state}");
    let troubles = state["troubles"].to_string();
    assert!(troubles.contains("cannot show what the squads were told") && troubles.contains("demo.json"), "{troubles}");
    // The look at GitHub went on.
    assert_eq!(state["tasks"][0]["number"], 5, "{state}");
    assert!(!troubles.contains("cannot read acme/demo"), "{troubles}");
}

/// Covers: `restless`
#[test]
fn a_waiting_run_names_the_held_change_and_reads_its_task_once_a_look() {
    let (stage, _pull) = held_change_and_a_squad_that_looks();
    let mut run = waiting_run(&stage, "demo-look", &["--stay"]);
    let note = stage.world.path("state/active/demo-look.json");
    run.until("the wait to name the held change", || {
        std::fs::read_to_string(&note).unwrap_or_default().contains("a change that your order holds: #9").then_some(())
    });
    let before = stage.world.github.requests().len();
    looks(&stage, 6);
    let requests = stage.world.github.requests().split_off(before);
    // A turn of the wait starts with the watch. Before the look, the release and the merge each read the task once.
    let turns: Vec<_> = requests.split(|one| one.path == "/repos/acme/demo/activity").collect();
    let whole = turns.get(1..turns.len() - 1).unwrap_or_default();
    assert!(!whole.is_empty(), "no whole turn");
    for turn in whole {
        let read = turn.iter().filter(|one| one.method == "GET" && one.path == "/repos/acme/demo/issues/5/comments").count();
        assert_eq!(read, 3, "{turn:#?}");
    }
    stop(&stage, &["look"], vec![run]);
}

/// A play that says nothing to do once the test has written `file`.
fn until(stage: &Stage, file: &str) -> Value {
    let command = format!("until [ -e '{}' ]; do sleep 0.05; done", stage.world.path(file).display());
    json!({"report": "nothing to do", "calls": [{"tool": "Bash", "input": {"command": command}}]})
}

/// The tasks as GitHub lists them: #4 waits for the person, #5 is in `state`, and then those of `more`.
fn listed(stage: &Stage, state: &str, more: &[Value]) {
    let first = task(stage, 4, "ready-for-human");
    let mut all = vec![first, stage.issue(5, bot(), &[state])];
    all.extend_from_slice(more);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!(all));
}

/// A squad `look` of three, where the change #9 of #5 is free work when a run begins. The builder of the copy `of` and its
/// planner each stay in their first session until the test writes `go` or `end`.
fn a_squad_of_three(of: &str) -> (Stage, Pull) {
    let mut world = world!(&config());
    world.set("PULSAR_LOOK", "1");
    world.set("PULSAR_BACKOFF", "1");
    let stage = Stage::new(world);
    stage.world.constellation("look", "agents = [\"builder\", \"reviewer\", \"planner\"]\n");
    stage.world.sync();
    stage.commit(TARGET, TARGET, "src/before.py", "x = 0\n");
    let pull = Pull { number: 9, ..stage.work(5) };
    stage.pulls(&[&pull]);
    stage.comments(5, &[]);
    let nothing = json!({"report": "nothing to do"});
    stage.world.plays(&format!("builder{of}"), json!([until(&stage, "go"), nothing]));
    stage.world.plays(&format!("planner{of}"), json!([until(&stage, "end"), nothing]));
    stage.world.plays(&format!("reviewer{of}"), json!([nothing]));
    (stage, pull)
}

/// The person's order comes while the builder of the copy `of` works, so the pass has no work for its reviewer.
fn ordered_during_the_builder(stage: &Stage, of: &str, more: &[Value]) {
    stage.world.wait_for("the builder", || sessions_of(stage, &format!("builder{of}")) == 1);
    listed(stage, "blocked", more);
    stage.comments(5, &[(owner(), WAIT)]);
    stage.world.write("go", "");
    stage.world.wait_for("the planner", || sessions_of(stage, &format!("planner{of}")) == 1);
}

/// The order ends while the planner of the copy `of` works.
fn ended_during_the_planner(stage: &Stage, more: &[Value]) {
    closed(stage, 4);
    let mut all = vec![stage.issue(5, bot(), &["in-review"])];
    all.extend_from_slice(more);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!(all));
    stage.world.write("end", "");
}

/// Covers: `restless`
#[test]
fn an_order_that_comes_and_ends_within_one_pass_leaves_the_change_its_reviewer() {
    let (stage, _pull) = a_squad_of_three("");
    listed(&stage, "in-review", &[]);
    let run = stage.world.start(&["restless", "look", "--hours", "1", "--stay"]);
    ordered_during_the_builder(&stage, "", &[]);
    assert_eq!(sessions_of(&stage, "reviewer"), 0, "a reviewer started for a held change");
    ended_during_the_planner(&stage, &[]);
    stage.world.wait_for("the reviewer", || sessions_of(&stage, "reviewer") == 1);
    looks(&stage, 4);
    assert_eq!(sessions_of(&stage, "reviewer"), 1, "what gave nothing starts no second session");
    stop(&stage, &["look"], vec![run]);
}

/// Covers: `restless`
#[test]
fn a_copy_that_waits_keeps_no_note_of_a_change_that_its_pass_could_not_review() {
    let (stage, _pull) = a_squad_of_three("-b");
    // A task with no state is news, so the copy's planner starts.
    let new = stage.issue(3, owner(), &[]);
    listed(&stage, "in-review", std::slice::from_ref(&new));
    // The first run stays in its builder's session, so it does nothing else.
    stage.world.plays("builder", json!([until(&stage, "first")]));
    let first = stage.world.start(&["restless", "look", "--hours", "1"]);
    stage.world.wait_for("the first run", || sessions_of(&stage, "builder") == 1);
    let second = stage.world.start(&["restless", "look", "--hours", "1", "--another"]);
    ordered_during_the_builder(&stage, "-b", std::slice::from_ref(&new));
    ended_during_the_planner(&stage, std::slice::from_ref(&new));
    stage.world.wait_for("the reviewer of the copy", || sessions_of(&stage, "reviewer-b") == 1);
    looks(&stage, 4);
    assert_eq!(sessions_of(&stage, "reviewer-b"), 1, "what gave nothing starts no second session");
    stage.world.write("first", "");
    stop(&stage, &["look", "look-b"], vec![first, second]);
}

/// The reviewer starts for #7, and the person holds #9 meanwhile: it had no look at #9.
///
/// Covers: `restless`
#[test]
fn a_change_held_beside_one_that_is_reviewed_is_noted_as_seen_by_nobody() {
    let (stage, held) = a_squad_of_three("");
    let free = Pull { number: 7, ..stage.work(6) };
    stage.comments(6, &[]);
    stage.pulls(&[&free, &held]);
    let other = [stage.issue(6, bot(), &["in-review"])];
    listed(&stage, "in-review", &other);
    let run = stage.world.start(&["restless", "look", "--hours", "1", "--stay"]);
    ordered_during_the_builder(&stage, "", &other);
    assert_eq!(sessions_of(&stage, "reviewer"), 1);
    ended_during_the_planner(&stage, &other);
    // A review session takes one change: the first of the new pass leaves #7, and the one after it gets #9.
    stage.world.wait_for("the reviewers again", || sessions_of(&stage, "reviewer") == 3);
    looks(&stage, 4);
    assert_eq!(sessions_of(&stage, "reviewer"), 3, "what gave nothing starts no further session");
    stop(&stage, &["look"], vec![run]);
}

/// The builder also has a ready task on which it found nothing to do. Neither it nor the reviewer starts again.
///
/// Covers: `restless`
#[test]
fn an_order_that_stays_starts_no_session_again_for_work_that_did_not_change() {
    let (stage, _pull) = a_squad_of_three("");
    let ready = [task(&stage, 3, "ready-for-agent")];
    listed(&stage, "in-review", &ready);
    let run = stage.world.start(&["restless", "look", "--hours", "1", "--stay"]);
    ordered_during_the_builder(&stage, "", &ready);
    stage.world.write("end", "");
    looks(&stage, 6);
    assert_eq!((sessions_of(&stage, "builder"), sessions_of(&stage, "reviewer")), (1, 0));
    stop(&stage, &["look"], vec![run]);
}

/// The person orders #5 behind #4 and lifts the wait again, all while the session of `reviewer` runs. Then it may end.
fn ordered_and_released_during(stage: &Stage, reviewer: &str) {
    stage.world.wait_for("the reviewer at work", || sessions_of(stage, reviewer) == 1);
    listed(stage, "blocked", &[]);
    stage.comments(5, &[(owner(), WAIT)]);
    release(stage);
    stage.world.write("go", "");
}

/// #5 waits for nothing yet, and its change #9 is free.
fn free_change_and_a_squad_that_looks(reviewer: &str) -> (Stage, Pull) {
    let (stage, pull) = held_change_and_a_squad_that_looks();
    listed(&stage, "in-review", &[]);
    stage.comments(5, &[]);
    stage.world.plays(reviewer, json!([until(&stage, "go"), {"report": "nothing to do"}]));
    (stage, pull)
}

/// The order comes after the pass looked at it, so the session may decide nothing.
///
/// Covers: `restless`
#[test]
fn an_order_that_comes_while_a_reviewer_starts_leaves_the_change_its_reviewer() {
    let (stage, _pull) = free_change_and_a_squad_that_looks("reviewer");
    let run = stage.world.start(&["restless", "look", "--hours", "1", "--stay"]);
    ordered_and_released_during(&stage, "reviewer");
    stage.world.wait_for("the reviewer again", || sessions_of(&stage, "reviewer") == 2);
    looks(&stage, 4);
    assert_eq!(sessions_of(&stage, "reviewer"), 2, "what gave nothing starts no further session");
    stop(&stage, &["look"], vec![run]);
}

/// Covers: `restless`
#[test]
fn a_copy_that_waits_reviews_a_change_ordered_while_its_reviewer_started() {
    let (stage, _pull) = free_change_and_a_squad_that_looks("reviewer-b");
    stage.world.constellation("look", "agents = [\"builder\", \"reviewer\"]\n");
    stage.world.sync();
    // The first run stays in its builder's session, so it does nothing else.
    stage.world.plays("builder", json!([until(&stage, "first")]));
    stage.world.plays("builder-b", json!([{"report": "nothing to do"}]));
    let first = stage.world.start(&["restless", "look", "--hours", "1"]);
    stage.world.wait_for("the first run", || sessions_of(&stage, "builder") == 1);
    let second = stage.world.start(&["restless", "look", "--hours", "1", "--another"]);
    ordered_and_released_during(&stage, "reviewer-b");
    stage.world.wait_for("the reviewer of the copy again", || sessions_of(&stage, "reviewer-b") == 2);
    looks(&stage, 4);
    assert_eq!(sessions_of(&stage, "reviewer-b"), 2, "what gave nothing starts no further session");
    stage.world.write("first", "");
    stop(&stage, &["look", "look-b"], vec![first, second]);
}

/// Covers: `restless`
#[test]
fn a_change_held_in_one_round_and_free_in_the_next_gets_its_reviewer() {
    let (stage, _pull) = held_change_and_a_squad_that_looks();
    let rounds = "agents = [\"builder\", \"reviewer\"]\nloop = [\"builder\", \"reviewer\"]\nmax_rounds = 2\n";
    stage.world.constellation("look", rounds);
    stage.world.sync();
    let first = task(&stage, 4, "ready-for-human");
    let ready = stage.issue(3, bot(), &["ready-for-agent"]);
    let second = stage.issue(5, bot(), &["blocked"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([ready, first, second]));
    stage.comments(3, &[]);
    stage.world.plays("builder", json!([{"report": "built a thing"}, until(&stage, "go"), {"report": "nothing to do"}]));
    let run = stage.world.start(&["restless", "look", "--hours", "1", "--stay"]);
    stage.world.wait_for("the second round", || sessions_of(&stage, "builder") == 2);
    assert_eq!(sessions_of(&stage, "reviewer"), 0, "a reviewer started for a held change");
    closed(&stage, 4);
    let second = stage.issue(5, bot(), &["in-review"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!([ready, second]));
    stage.world.write("go", "");
    stage.world.wait_for("the reviewer", || sessions_of(&stage, "reviewer") >= 1);
    assert_eq!(sessions_of(&stage, "builder"), 2, "the reviewer of the second round did not start");
    stop(&stage, &["look"], vec![run]);
}
