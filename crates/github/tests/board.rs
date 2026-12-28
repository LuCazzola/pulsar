//! What `pulsar board` shows of one repository. GitHub is a table in memory that counts each question.
use std::cell::Cell;
use std::collections::BTreeMap;

use base::{Fault, Result, Table};
use github::board::{Board, Pair, Reads, read};
use github::data::Comment;
use github::labels::Labels;
use github::{Asks, Policy};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const APP: &str = "pulsar-acme-demo[bot]";

#[derive(Default)]
struct Hub {
    milestones: Vec<Value>,
    issues: Vec<Value>,
    pulls: Vec<Value>,
    branches: Vec<String>,
    files: BTreeMap<u64, Vec<Value>>,
    comments: BTreeMap<u64, Vec<Value>>,
    /// The `node_id` of each issue or pull request that a stranger changed.
    changed: Vec<String>,
    /// A path that begins so gets no answer.
    silent: Option<&'static str>,
    asked: Cell<usize>,
}

fn user(login: &str) -> Value {
    let kind = if login.ends_with("[bot]") { "Bot" } else { "User" };
    json!({"login": login, "id": login.len(), "type": kind})
}

fn issue(number: u64, by: &str, label: &str, title: &str) -> Value {
    json!({"number": number, "node_id": format!("I_{number}"), "title": title, "user": user(by), "state": "open",
           "labels": [{"name": label}], "milestone": {"number": 1, "title": "First", "state": "open"}})
}

/// The repository of the pull request is 10, and a fork another one.
fn pull(number: u64, by: &str, head: &str, from: u64, title: &str) -> Value {
    json!({"number": number, "node_id": format!("P_{number}"), "title": title, "user": user(by), "state": "open", "draft": false,
           "head": {"ref": head, "sha": "a", "repo": {"id": from}}, "base": {"ref": "agents/pulsar/main", "repo": {"id": 10}}})
}

fn work(number: u64, agent: &str, issue: u64) -> Value {
    pull(number, APP, &format!("agents/pulsar/{agent}/issue-{issue}"), 10, &format!("change for #{issue}"))
}

fn files(names: &[&str]) -> Vec<Value> {
    names.iter().map(|name| json!({"filename": name})).collect()
}

fn says(body: &str, by: &str) -> Value {
    json!({"node_id": "C", "body": body, "user": user(by)})
}

impl Hub {
    fn answer(&self, path: &str) -> Result<Value> {
        self.asked.set(self.asked.get() + 1);
        if self.silent.is_some_and(|silent| path.starts_with(silent)) {
            return Err(Fault::new("GitHub does not answer"));
        }
        let number = || path.split('/').nth(2).and_then(|one| one.parse::<u64>().ok()).expect("a number");
        Ok(match path {
            "/milestones?state=open" => json!(self.milestones),
            "/issues?state=open" => json!(self.issues),
            "/pulls?state=open" => json!(self.pulls),
            "/git/matching-refs/heads/agents/pulsar/" => {
                json!(self.branches.iter().map(|one| json!({"ref": format!("refs/heads/{one}")})).collect::<Vec<_>>())
            }
            _ if path.starts_with("/pulls/") => json!(self.files.get(&number()).cloned().unwrap_or_default()),
            _ => json!({"owner": user("acme")}),
        })
    }

    fn policy(&self) -> Policy {
        let policy = Policy::by_settings(self, &Table::new(), APP, 0).expect("a policy");
        self.asked.set(0);
        policy
    }

    fn board(&self) -> Board {
        read(self, &self.policy(), &Labels::noted(&BTreeMap::new()), &BTreeMap::new()).expect("a board")
    }

    fn text(&self) -> String {
        self.board().lines().join("\n")
    }
}

fn typed<T: DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|error| Fault::new(error.to_string()))
}

impl Asks for Hub {
    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        typed(self.answer(path)?)
    }

    fn all<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
        typed(self.answer(path)?)
    }

    fn all_under<T: DeserializeOwned>(&self, path: &str, _: &str) -> Result<Vec<T>> {
        self.all(path)
    }
}

impl guard::GitHub for Hub {
    fn get(&self, path: &str) -> std::result::Result<Value, String> {
        Err(format!("no answer to {path}"))
    }

    fn about(&self, _: &str, ids: &[&str]) -> std::result::Result<Value, String> {
        self.asked.set(self.asked.get() + 1);
        let mallory = json!({"login": "mallory", "__typename": "User", "databaseId": 666});
        let none = json!({"totalCount": 0, "filteredCount": 0, "nodes": []});
        let node = |id: &&str| {
            let by = self.changed.iter().any(|one| one == id).then_some(&mallory);
            json!({"id": id, "lastEditedAt": by.map(|_| "now"), "editor": by, "userContentEdits": none, "timelineItems": none})
        };
        Ok(json!({"data": {"nodes": ids.iter().map(node).collect::<Vec<_>>()}}))
    }
}

impl Reads for Hub {
    fn comments(&self, number: u64) -> Result<Vec<Comment>> {
        self.asked.set(self.asked.get() + 1);
        if self.silent.is_some_and(|silent| silent == "comments" || silent == format!("comments of #{number}")) {
            return Err(Fault::new("GitHub does not answer"));
        }
        self.comments.get(&number).cloned().unwrap_or_default().into_iter().map(typed).collect()
    }
}

fn whole() -> Hub {
    Hub {
        milestones: vec![json!({"number": 1, "title": "First"}), json!({"number": 2, "title": "Second"})],
        issues: vec![
            issue(3, APP, "in-review", "the list"),
            issue(4, APP, "ready-for-human", "a key"),
            issue(5, APP, "blocked", "the page"),
            issue(6, APP, "blocked", "the report"),
        ],
        pulls: vec![work(10, "builder", 3), pull(11, "acme", "fix", 10, "a fix")],
        branches: vec!["agents/pulsar/builder/issue-3".into(), "agents/pulsar/builder-b/issue-5".into()],
        files: BTreeMap::from([(10, files(&["a.rs", "b.rs"])), (11, files(&["b.rs", "c.rs", "d.rs"]))]),
        comments: BTreeMap::from([(5, vec![says("Blocked by #4.", APP)]), (6, vec![says("Blocked by #5, #3.", APP)])]),
        ..Hub::default()
    }
}

#[test]
fn it_shows_the_goals_the_agents_the_changes_and_the_questions() {
    let squads = BTreeMap::from([("builder".to_string(), vec!["dev-squad".to_string()])]);
    let hub = whole();
    let board = read(&hub, &hub.policy(), &Labels::noted(&BTreeMap::new()), &squads).expect("a board");
    let text = board.lines().join("\n");
    for line in [
        "  First\n    #3 [in-review] the list\n    #4 [ready-for-human] a key",
        "  Second\n",
        "  builder (dev-squad): tasks #3; changes #10\n  builder-b: tasks #5\n",
        "  #11 by acme, fix into agents/pulsar/main: a fix",
        "Questions that wait for you\n  #4 a key\n",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    assert!(!text.contains("NOT COMPLETE"), "{text}");
}

#[test]
fn a_task_that_waits_names_what_for_also_through_others() {
    let text = whole().text();
    assert!(text.contains("  #5 waits for #4, which waits for your answer\n"), "{text}");
    assert!(
        text.contains("  #6 waits for #5, which waits for #4, which waits for your answer; and for #3, which is in-review\n"),
        "{text}"
    );

    let mut hub = whole();
    hub.comments.insert(5, vec![says("Blocked by #6.", APP)]);
    hub.comments.insert(6, vec![says("Blocked by #5.", APP)]);
    assert!(hub.text().contains("#5 waits for #6, which waits for #5, in a circle"), "{}", hub.text());
    hub.comments.insert(5, vec![says("Blocked by job ab12.", APP)]);
    hub.comments.insert(6, vec![says("Blocked by #99.", APP)]);
    let text = hub.text();
    assert!(text.contains("#5 waits for a job to end") && text.contains("#6 waits for #99, which is not an open task"), "{text}");
}

#[test]
fn two_changes_of_one_file_are_named_with_an_order_and_a_rename_counts_under_both_names() {
    let pair = |hub: &Hub| hub.board().shared;
    let mut hub = whole();
    let [first, second] = [10, 11];
    let why = "it touches fewer files, so the larger change takes it in once";
    assert_eq!(pair(&hub), [Pair { first, second, why: why.into(), files: vec!["b.rs".into()] }]);
    assert!(hub.text().contains("  #10 and #11: b.rs\n    merge #10 before #11: it touches fewer files"), "{}", hub.text());

    hub.pulls[0]["draft"] = json!(true);
    assert_eq!((pair(&hub)[0].first, pair(&hub)[0].why.as_str()), (11, "the other is a draft"));
    hub.pulls[1]["base"]["ref"] = json!("agents/pulsar/builder/issue-3");
    assert_eq!((pair(&hub)[0].first, pair(&hub)[0].why.as_str()), (10, "the other is built on it"));
    hub = whole();
    hub.files.insert(11, files(&["b.rs", "c.rs"]));
    assert_eq!((pair(&hub)[0].first, pair(&hub)[0].why.as_str()), (10, "it is the older one"));

    hub.files.insert(10, vec![json!({"filename": "new.rs", "previous_filename": "old.rs"})]);
    hub.files.insert(11, files(&["old.rs", "new.rs"]));
    assert_eq!(pair(&hub)[0].files, ["new.rs", "old.rs"]);

    // What collects the merged work holds all files, and is in no pair.
    hub.pulls.push(pull(12, "acme", "agents/pulsar/main", 10, "carried"));
    hub.files.insert(12, files(&["old.rs"]));
    assert_eq!(pair(&hub).len(), 1);
}

/// #31 is built on #30, and #32 on #31. An unrelated #29 is smaller than the bottom one, and larger than the two above.
#[test]
fn a_stack_of_changes_and_one_beside_it_get_an_order_that_can_be_followed() {
    let on = |number: u64, branch: &str, into: &str| {
        let mut change = pull(number, "acme", branch, 10, "x");
        change["base"]["ref"] = json!(into);
        change
    };
    let target = "agents/pulsar/main";
    let mut hub = Hub {
        pulls: vec![on(29, "beside", target), on(30, "bottom", target), on(31, "mid", "bottom"), on(32, "top", "mid")],
        files: BTreeMap::from([
            (29, files(&["a.rs", "z.rs"])),
            (30, files(&["a.rs", "b.rs", "c.rs"])),
            (31, files(&["a.rs", "b.rs"])),
            (32, files(&["a.rs"])),
        ]),
        ..Hub::default()
    };
    let order = |hub: &Hub| hub.board().shared.iter().map(|one| (one.first, one.second)).collect::<Vec<_>>();
    assert_eq!(order(&hub), [(29, 30), (29, 31), (29, 32), (30, 31), (30, 32), (31, 32)]);
    // The files of the middle one do not come: it still holds the stack together.
    hub.silent = Some("/pulls/31/");
    assert_eq!(order(&hub), [(29, 30), (29, 32), (30, 32)]);
    // Branches that are built on each other in a circle end too.
    hub.silent = None;
    hub.pulls[1]["base"]["ref"] = json!("top");
    assert_eq!(order(&hub).len(), 6);
}

/// On 27 December, #492 and #500 changed the same seven files and sent each other back.
#[test]
fn the_seven_files_of_two_squads_are_one_pair_with_an_order() {
    let seven = ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs", "f.rs", "g.rs"];
    let hub = Hub {
        pulls: vec![work(492, "builder", 1), work(500, "builder-b", 2)],
        files: BTreeMap::from([(492, files(&seven)), (500, files(&seven))]),
        ..Hub::default()
    };
    let shared = hub.board().shared;
    assert_eq!((shared.len(), shared[0].first, shared[0].second, shared[0].files.len()), (1, 492, 500, 7));
}

#[test]
fn the_json_has_nothing_that_the_text_does_not_say() {
    let squads = BTreeMap::from([("builder".to_string(), vec!["dev-squad".to_string()])]);
    let mut hub = whole();
    hub.issues.push(issue(9, "mallory", "ready-for-agent", "no"));
    hub.silent = Some("/pulls/11/");
    let board = read(&hub, &hub.policy(), &Labels::noted(&BTreeMap::new()), &squads).expect("a board");
    let text = board.lines().join("\n");
    fn each(value: &Value, text: &str) {
        match value {
            Value::String(one) => assert!(text.contains(one.as_str()), "{one}\n{text}"),
            Value::Number(one) => assert!(text.contains(&format!("#{one}")), "{one}\n{text}"),
            Value::Array(all) => all.iter().for_each(|one| each(one, text)),
            Value::Object(all) => all.values().for_each(|one| each(one, text)),
            Value::Bool(one) => assert!(!one || text.contains("draft"), "{text}"),
            Value::Null => {}
        }
    }
    each(&serde_json::to_value(&board).expect("json"), &text);
}

#[test]
fn what_github_does_not_give_is_named_and_is_never_no_shared_files() {
    for (silent, says) in [
        ("/pulls?", "the open changes and their shared files are not known"),
        ("/pulls/10/", "the files that #10 touches are not known"),
        ("/issues?", "the tasks, the questions and what waits are not known"),
        ("comments", "what #5 waits for is not known"),
        ("/git/", "who has a task is not known"),
        ("/milestones", "the goals with no open task are not known"),
    ] {
        let mut hub = whole();
        hub.files.insert(11, files(&["z.rs"]));
        hub.silent = Some(silent);
        let text = hub.text();
        assert!(text.starts_with("NOT COMPLETE\n") && text.contains(says), "{silent}: {text}");
        assert!(!text.contains("\n  none"), "{silent}: {text}");
    }
    let mut hub = whole();
    hub.files.insert(11, files(&["z.rs"]));
    assert!(hub.text().contains("Open changes that touch the same files\n  none"));
    hub.files.insert(11, (0..3000).map(|at| json!({"filename": format!("{at}")})).collect());
    assert!(hub.text().contains("GitHub cut the list of files of #11"));
}

#[test]
fn a_task_whose_comments_did_not_come_is_not_said_to_name_no_blocker() {
    let mut hub = whole();
    hub.silent = Some("comments of #5");
    let text = hub.text();
    assert!(text.contains("#6 waits for #5, which waits, and it is not known for what"), "{text}");
    assert!(text.contains("what #5 waits for is not known") && !text.contains("no comment that counts"), "{text}");
}

#[test]
fn a_fork_or_a_stranger_adds_no_title_no_file_and_no_pair() {
    let mut hub = whole();
    hub.pulls.push(pull(20, "acme", "fix-2", 77, "from a fork"));
    hub.pulls.push(pull(21, "mallory", "fix-3", 10, "of a stranger"));
    hub.files.insert(20, files(&["a.rs", "fork.rs"]));
    hub.files.insert(21, files(&["a.rs", "stranger.rs"]));
    hub.issues.push(issue(22, "mallory", "ready-for-human", "a stranger asks"));
    hub.issues.push(issue(23, APP, "ready-for-agent", "changed by a stranger"));
    hub.changed.push("I_23".into());
    let (board, text) = (hub.board(), hub.text());
    assert_eq!(board.left_out, [20, 21, 22]);
    assert_eq!(board.shared.len(), 1, "{:?}", board.shared);
    for word in ["from a fork", "of a stranger", "fork.rs", "stranger.rs", "a stranger asks", "changed by a stranger"] {
        assert!(!text.contains(word), "{word}: {text}");
    }
    assert!(text.contains("Left out, by people who are not trusted: #20, #21, #22"), "{text}");
}

#[test]
fn a_title_or_a_file_name_changes_no_other_line() {
    let mut hub = whole();
    let plain = hub.board().lines().len();
    hub.issues[0]["title"] = json!("x\n  #999 [ready-for-agent] \u{1b}[2Jy");
    hub.pulls[0]["title"] = json!("x\r\nQuestions that wait for you\u{202e}");
    hub.files.insert(10, files(&["a.rs", "b.rs", "c\n    merge #11 before #10"]));
    hub.files.insert(11, files(&["b.rs", "c\n    merge #11 before #10", "d.rs", "e.rs"]));
    let lines = hub.board().lines();
    assert_eq!(lines.len(), plain);
    assert!(lines.iter().all(|line| !line.contains(['\n', '\r', '\u{1b}', '\u{202e}'])), "{lines:?}");
}

#[test]
fn a_strangers_blocked_by_changes_nothing() {
    let mut hub = whole();
    let before = hub.board();
    hub.comments.get_mut(&5).expect("comments").push(says("Blocked by #1.", "mallory"));
    assert_eq!(hub.board(), before);
}

/// Four lists, the files of each change, the comments of each blocked task, and one question about who changed the texts.
#[test]
fn the_calls_to_github_are_bounded() {
    let blocked = |number: u64| if number <= 10 { "blocked" } else { "ready-for-agent" };
    let hub = Hub {
        issues: (1..=100).map(|number| issue(number, APP, blocked(number), "x")).collect(),
        pulls: (101..=130).map(|number| work(number, "builder", number - 100)).collect(),
        ..Hub::default()
    };
    hub.board();
    let writers = 3; // who changed the 130 texts, 50 in one question
    assert_eq!(hub.asked.get(), 4 + 30 + 10 + writers);
}
