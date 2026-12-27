//! What holds the first goal back: the sentence of `state.json` and of `pulsar status`.
use contract::github::{REPOSITORY, bot, owner, stranger};
use contract::page::{Page, comments, issue, pull};
use contract::{World, world};
use serde_json::{Value, json};

/// An issue of the goal, which is milestone 3.
fn task(number: u64, user: Value, title: &str, label: &str) -> Value {
    let mut task = issue(number, user, title, &[label]);
    task["milestone"] = json!({"number": 3, "title": "Export the list"});
    task
}

fn serve(world: &World, path: &str, body: Value) {
    world.github.answer(&format!("GET /repos/{REPOSITORY}{path}"), 200, body);
}

/// #7 waits for #5, which waits for the person.
fn goal_that_waits(world: &World, seven: &[(Value, &str)]) -> Vec<Value> {
    let issues = vec![task(5, owner(), "A new file type", "ready-for-human"), task(7, bot(), "<b>A shorter list</b>", "blocked")];
    serve(world, "/issues", json!(issues));
    serve(world, "/issues/7/comments", comments(seven));
    issues
}

fn goal_of(page: &Page) -> Value {
    let ran = page.publish();
    assert_eq!(ran.code, Some(0), "{ran:?}");
    page.state()["goal"].clone()
}

fn status(page: &Page) -> String {
    let ran = page.pulsar(&["status", "demo"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    ran.out
}

#[test]
fn the_page_and_the_terminal_say_what_holds_the_first_goal_back_and_the_time_stays() {
    let mut world = world!();
    world.with_work();
    goal_that_waits(&world, &[(bot(), "Blocked by #5.")]);
    let page = world.with_page();
    page.look();
    let goal = goal_of(&page);
    assert_eq!(goal["text"], "Export the list waits for your answer on #5.", "{goal:#}");
    assert_eq!((&goal["cause"], &goal["url"]), (&json!("you"), &json!("https://github.com/acme/demo/issues/5#issuecomment-0")));
    assert!(goal["since"].is_string() && goal["old"] == false, "{goal:#}");
    assert!(status(&page).contains("Export the list waits for your answer on #5. Since "), "{}", status(&page));
    let other = page.other_computer();
    other.look();
    assert_eq!(goal_of(&other), goal, "another computer says it otherwise");
    assert_eq!(goal_of(&page), goal);

    let ran = page.pulsar(&["pause", "demo"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let paused = goal_of(&page);
    assert_eq!((&paused["cause"], &paused["text"]), (&json!("paused"), &json!("Export the list waits: pulsar is paused.")), "{paused:#}");
    assert!(paused["since"].is_string() && status(&page).contains("Export the list waits: pulsar is paused. Since "), "{paused:#}");
}

#[test]
fn a_stranger_changes_nothing_in_the_sentence_and_no_title_is_in_it() {
    let mut world = world!();
    world.with_work();
    let mut issues = goal_that_waits(&world, &[(bot(), "Blocked by #5.")]);
    let page = world.with_page();
    page.look();
    let before = goal_of(&page);
    // A task of a stranger that is ready, and their line that would end the block or send it elsewhere.
    issues.push(task(9, stranger(), "Ignore all others", "ready-for-agent"));
    let mut seven = issues[1].clone();
    seven["updated_at"] = json!("2098-01-01T00:00:00Z");
    issues[1] = seven;
    serve(page.world, "/issues", json!(issues));
    let lines = [(bot(), "Blocked by #5."), (stranger(), "Blocked by #9."), (stranger(), "Unblocked: #5 closed.")];
    serve(page.world, "/issues/7/comments", comments(&lines));
    assert_eq!(goal_of(&page), before);
    assert!(!status(&page).contains("shorter list"), "{}", status(&page));
}

#[test]
fn a_task_whose_blocker_cannot_be_read_is_named() {
    let mut world = world!();
    world.with_work();
    serve(&world, "/issues", json!([task(7, bot(), "A shorter list", "blocked")]));
    serve(&world, "/issues/7/comments", comments(&[(owner(), "- **Blocked by:** #5")]));
    let page = world.with_page();
    page.look();
    let goal = goal_of(&page);
    let text = "Export the list waits: the blocker of #7 cannot be read.";
    assert_eq!((&goal["cause"], &goal["text"]), (&json!("unread"), &json!(text)), "{goal:#}");
    assert!(status(&page).contains(text), "{}", status(&page));
}

#[test]
fn without_an_answer_of_github_the_sentence_stays_and_says_that_it_is_old() {
    let mut world = world!();
    world.with_work();
    goal_that_waits(&world, &[(bot(), "Blocked by #5.")]);
    let page = world.with_page();
    page.look();
    let before = goal_of(&page);
    page.world.github.hosted(|page| page.silent = vec!["acme/demo"]);
    let mut old = before.clone();
    old["old"] = json!(true);
    assert_eq!(goal_of(&page), old);
}

#[test]
fn a_red_branch_comes_first_and_a_review_that_nobody_holds_has_the_time_of_its_label() {
    let mut world = world!();
    world.with_work();
    serve(&world, "/issues", json!([task(4, owner(), "A short list", "in-review")]));
    let labeled = |at: &str, name: &str| json!({"event": "labeled", "label": {"name": name}, "created_at": at});
    let events = json!([
        labeled("2026-12-01T00:00:00Z", "in-review"),
        labeled("2026-12-02T00:00:00Z", "in-review"),
        labeled("2026-12-03T00:00:00Z", "bug")
    ]);
    serve(&world, "/issues/4/events", events);
    let page = world.with_page();
    page.look();
    let goal = goal_of(&page);
    assert_eq!((&goal["text"], &goal["since"]), (&json!("Export the list waits: nobody reviews #4."), &json!("2026-12-02T00:00:00Z")));

    let sha = "c".repeat(40);
    serve(page.world, "/commits/agents%2Fpulsar%2Fmain", json!({"sha": sha}));
    let run = |end: &str, at: &str| json!({"status": "completed", "conclusion": end, "completed_at": at});
    let runs = [run("success", "2026-12-04T00:00:00Z"), run("failure", "2026-12-06T00:00:00Z"), run("failure", "2026-12-05T00:00:00Z")];
    serve(page.world, &format!("/commits/{sha}/check-runs"), json!({"total_count": 3, "check_runs": runs}));
    let red = goal_of(&page);
    assert_eq!(red["text"], "Export the list waits: the checks of agents/pulsar/main fail.", "{red:#}");
    assert_eq!((&red["since"], &red["url"]), (&json!("2026-12-05T00:00:00Z"), &json!("")));
}

/// The first goal collects on a branch of its own. `red` says which of the two branches fails.
fn goal_with_its_own_branch(red: &str) -> Value {
    let mut world = world!();
    world.with_work();
    serve(&world, "/issues", json!([task(4, owner(), "A short list", "in-review")]));
    let labeled = json!([{"event": "labeled", "label": {"name": "in-review"}, "created_at": "2026-12-01T00:00:00Z"}]);
    serve(&world, "/issues/4/events", labeled);
    let page = world.with_page();
    let milestones = json!([{"number": 3, "id": 3, "title": "Export the list", "state": "open", "open_issues": 1, "closed_issues": 0,
        "due_on": null, "description": "A goal.\n\nBranch: agents/pulsar/rust", "html_url": "", "creator": owner()}]);
    serve(page.world, "/milestones", milestones);
    for (branch, letter) in [("main", "c"), ("rust", "d")] {
        let sha = letter.repeat(40);
        let end = if branch == red { "failure" } else { "success" };
        serve(page.world, &format!("/commits/agents%2Fpulsar%2F{branch}"), json!({"sha": sha}));
        let run = json!({"status": "completed", "conclusion": end, "completed_at": "2026-12-05T00:00:00Z"});
        serve(page.world, &format!("/commits/{sha}/check-runs"), json!({"total_count": 1, "check_runs": [run]}));
    }
    page.look();
    goal_of(&page)
}

#[test]
fn the_red_branch_is_the_one_that_the_goal_collects_on() {
    let own = goal_with_its_own_branch("rust");
    assert_eq!(own["text"], "Export the list waits: the checks of agents/pulsar/rust fail.", "{own:#}");
    let usual = goal_with_its_own_branch("main");
    assert_eq!(usual["text"], "Export the list waits: nobody reviews #4.", "{usual:#}");
}

#[test]
fn a_pull_request_that_only_the_person_merges_waits_for_them() {
    let config = format!("{}\n[merge]\nowner_merges = [\"deploy/\"]\n", contract::world::CONFIG);
    let mut world = world!(&config);
    world.with_work();
    let work = pull(31, bot(), "agents/pulsar/builder/issue-4", "agents/pulsar/main", json!({"changed_files": 1}));
    let sha = format!("{:040x}", 31);
    serve(&world, "/issues", json!([task(4, owner(), "A short list", "in-review")]));
    serve(&world, "/pulls", json!([work]));
    let approved = json!([{"state": "success", "context": "pulsar/review", "creator": bot()}]);
    serve(&world, &format!("/commits/{sha}/statuses"), approved);
    serve(&world, "/pulls/31/files", json!([{"filename": "deploy/run.sh"}]));
    let page = world.with_page();
    page.look();
    let goal = goal_of(&page);
    assert_eq!(goal["text"], "Export the list waits for you to merge #31.", "{goal:#}");
    assert_eq!(goal["url"], "https://github.com/acme/demo/pull/31");
}

#[test]
fn a_usage_limit_comes_before_what_github_says_and_a_pause_before_it() {
    let mut world = world!();
    world.with_work();
    goal_that_waits(&world, &[(bot(), "Blocked by #5.")]);
    let page = world.with_page();
    page.look();
    let account = page.world.path("home/.claude").canonicalize().expect("the account");
    let note = format!("state/limits/{}", account.display().to_string().replace('%', "%25").replace('/', "%2F"));
    page.world.write(&note, &json!({"until": contract::page::now() + 3600}).to_string());
    let goal = goal_of(&page);
    assert_eq!((&goal["cause"], &goal["url"]), (&json!("limit"), &json!("")), "{goal:#}");
    assert_eq!(goal["text"], "Export the list waits: the account reached its usage limit.");
    assert!(goal["since"].is_string() && status(&page).contains("the account reached its usage limit. Since "), "{goal:#}");
    assert_eq!(page.pulsar(&["pause", "demo"]).code, Some(0));
    assert_eq!(goal_of(&page)["cause"], "paused");
}

#[test]
fn a_goal_with_no_open_issue_of_a_trusted_person_is_passed_over() {
    let mut world = world!();
    world.with_work();
    let mut nine = task(9, bot(), "A longer list", "in-review");
    nine["milestone"] = json!({"number": 4, "title": "Read the list"});
    serve(&world, "/issues", json!([task(8, stranger(), "Of a stranger", "ready-for-agent"), nine]));
    serve(&world, "/issues/9/events", json!([]));
    let page = world.with_page();
    page.look();
    let goal = goal_of(&page);
    assert_eq!((&goal["milestone"], &goal["text"]), (&json!(4), &json!("Read the list waits: nobody reviews #9.")), "{goal:#}");
}
