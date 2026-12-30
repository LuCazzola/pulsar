//! What `pulsar board` shows of one repository. GitHub is a table in memory that counts each question.
use std::cell::Cell;
use std::collections::BTreeMap;

use base::routines::Routine;
use base::runs::{self, Alone, Around, Ended, How, Outcome, Way};
use base::systemd::Systemd;
use base::{Computer, Fault, Result, Table};
use github::board::{Board, Pair, Reads, read};
use github::data::Comment;
use github::labels::Labels;
use github::struggles::{Here, Ran, Run, runs_of, same};
use github::{Asks, Policy};
use jiff::{SignedDuration, Timestamp};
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
    statuses: BTreeMap<String, Vec<Value>>,
    runs: Vec<Value>,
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
            "/actions/runs?per_page=100" => json!({"workflow_runs": self.runs}),
            _ if path.ends_with("/comments") => json!(self.comments.get(&number()).cloned().unwrap_or_default()),
            _ if path.starts_with("/commits/") => {
                json!(self.statuses.get(path.split('/').nth(2).expect("a commit")).cloned().unwrap_or_default())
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
        read(self, &self.policy(), &Labels::noted(&BTreeMap::new()), &BTreeMap::new(), None, now()).expect("a board")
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
    let board = read(&hub, &hub.policy(), &Labels::noted(&BTreeMap::new()), &squads, None, now()).expect("a board");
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
    let board = read(&hub, &hub.policy(), &Labels::noted(&BTreeMap::new()), &squads, None, now()).expect("a board");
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

/// Four lists, the files and comments of each change, the comments of each blocked task, and one question about who changed the
/// texts.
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
    assert_eq!(hub.asked.get(), 4 + 30 + 30 + 10 + writers);
}

/// However often each of 30 changes was sent back, it asks for ten of its commits and its head at most.
#[test]
fn the_calls_stay_bounded_when_all_30_changes_were_sent_back_often() {
    let mut hub = Hub { pulls: (101..=130).map(|number| work(number, "builder", number - 100)).collect(), ..Hub::default() };
    for number in 101..=130 {
        hub.comments.insert(number, vec![sent_back(APP, 1..=40)]);
    }
    for at in 1..=40 {
        hub.statuses.insert(sha(at), vec![failed()]);
    }
    let board = hub.board();
    assert_eq!(board.struggles.len(), 30);
    assert!(board.struggles[0].says.ends_with("was sent back 10 times or more"), "{}", board.struggles[0].says);
    let writers = 1;
    assert_eq!(hub.asked.get(), 4 + 30 + 30 * (1 + 10 + 1) + writers);
}

fn now() -> Timestamp {
    "2026-12-28T12:00:00Z".parse().expect("a time")
}

fn sha(at: u64) -> String {
    format!("{at:040x}")
}

fn failed() -> Value {
    json!({"context": "pulsar/review", "state": "failure", "creator": user(APP)})
}

/// The comment that names these commits as sent back.
fn sent_back(by: &str, commits: impl IntoIterator<Item = u64>) -> Value {
    let marks: Vec<String> = commits.into_iter().map(|at| format!("<!-- pulsar-sent-back {} -->", sha(at))).collect();
    says(&marks.join("\n"), by)
}

/// A comment that asks, as `pulsar ask` writes it, at this time.
fn asks(by: &str, title: &str, about: &str, at: &str) -> Value {
    let context = format!(
        "The export must read a new file type, {about}. The parser that is here cannot do it, and three tries with it failed. \
         A package does it in one call. It has the same licence as this project. Until you answer, the task waits."
    );
    let question = json!({"kind": "text", "title": title, "context": [context], "options": [], "best": null, "media": null});
    let head = "**builder** · night run · 2026-12-28 01:00";
    let mut comment = says(&format!("{head}\n\n{}", github::blocks::write(github::blocks::ASK, &question)), by);
    comment["node_id"] = json!(format!("C{at}{title}"));
    comment["created_at"] = json!(at);
    comment
}

/// #30 was sent back three times, #4 and #5 ask the same, #7 is ready for long, and two squads ran into the same.
fn struggling() -> (Hub, Here) {
    let mut ready = issue(7, APP, "ready-for-agent", "take me");
    ready["updated_at"] = json!("2026-12-28T01:00:00Z");
    let hub = Hub {
        issues: vec![
            issue(3, APP, "changes-requested", "the list"),
            issue(4, APP, "ready-for-human", "a key"),
            issue(5, APP, "ready-for-human", "another key"),
            ready,
        ],
        pulls: vec![work(30, "builder", 3)],
        branches: vec!["agents/pulsar/builder/issue-3".into()],
        comments: BTreeMap::from([
            (30, vec![sent_back(APP, [1, 2, 3])]),
            (4, vec![asks(APP, "May I add a package?", "a table", "2026-12-27T20:00:00Z")]),
            (5, vec![asks(APP, "May  I add a Package?", "a picture", "2026-12-28T11:00:00Z")]),
        ]),
        statuses: (1..=3).map(|at| (sha(at), vec![failed()])).collect(),
        ..Hub::default()
    };
    let failed = |summary: &str| Run { outcome: "error".into(), summary: summary.into(), ..Run::default() };
    let ran = |name: &str, runs: Vec<Run>| Ran { name: name.into(), runs };
    let here = Here {
        ran: vec![
            ran("squad-a", vec![failed("the checks failed after 12 min"), failed("the checks failed after 9 min")]),
            ran("squad-b", vec![failed("no room on the disk"), failed("the checks failed after 3 min")]),
        ],
        ..Here::default()
    };
    (hub, here)
}

fn board_of(hub: &Hub, here: Option<&Here>) -> Board {
    read(hub, &hub.policy(), &Labels::noted(&BTreeMap::new()), &BTreeMap::new(), here, now()).expect("a board")
}

fn text_of(hub: &Hub, here: Option<&Here>) -> String {
    board_of(hub, here).lines().join("\n")
}

#[test]
fn it_names_who_struggles_and_what_repeats() {
    let (hub, here) = struggling();
    let text = text_of(&hub, Some(&here));
    let named = "Who struggles
  #3: its change #30 was sent back 3 times. More hands: can help.
  squad-a: its last two runs failed for the same reason: the checks failed after 9 min. More hands: can help.
  #4: its question waits for you for 16 hours: May I add a package?. More hands: no help, because of an open question.
  #7: it is ready for 11 hours, and no squad took it. Its goal: First. More hands: can help.
What repeats
  3 times: runs failed: the checks failed after 12 min (squad-a, squad-b)
  2 times: the question: May I add a package? (#4, #5)
Only the runs that this computer made are counted";
    assert!(text.contains(named), "{text}");
    let json = serde_json::to_value(board_of(&hub, Some(&here))).expect("json");
    assert_eq!((json["struggles"][0]["task"].as_u64(), json["repeats"][1]["times"].as_u64()), (Some(3), Some(2)));
}

#[test]
fn it_says_why_more_hands_do_not_help() {
    let lines = |hub: &Hub, here: &Here| {
        board_of(hub, Some(here)).struggles.iter().map(|one| one.no_help.clone().unwrap_or_default()).collect::<Vec<_>>()
    };
    let (mut hub, mut here) = struggling();
    here.paused = true;
    assert_eq!(lines(&hub, &here), ["a pause"; 4]);
    (here.paused, here.limited) = (false, true);
    assert_eq!(lines(&hub, &here), ["a usage limit"; 4]);
    here.limited = false;
    here.ran[0].runs[1].limit = true;
    assert_eq!(lines(&hub, &here), ["", "a usage limit", "an open question", ""]);
    (here.ran[0].runs[1].tasks, here.ran[0].runs[1].limit) = (vec![4], false);
    assert_eq!(lines(&hub, &here)[1], "an open question");
    hub.comments.insert(4, vec![asks(APP, "May I change it?", "a protected file", "2026-12-27T20:00:00Z")]);
    assert_eq!(lines(&hub, &here)[1..3], ["a protected file", "a protected file"]);
    hub.issues[0]["labels"] = json!([{"name": "ready-for-human"}]);
    assert_eq!(lines(&hub, &here)[0], "an open question", "the sent-back task waits for an answer");
}

#[test]
fn reasons_that_differ_in_a_number_a_time_or_a_folder_of_a_run_are_the_same() {
    let in_run = |id: &str| format!("blocked: /home/a/.local/share/pulsar/runs/pulsar-b/{id}/work/x.py: no such file");
    for (one, other) in [
        ("the checks failed after 12 min", "the checks failed after 9 min"),
        ("stopped at 2026-12-27T23:16:00 by the system", "stopped at 2026-12-28 01:02 by the system"),
        (&*in_run("20261227-231600"), &*in_run("20261228-010203x")),
        ("no socket /tmp/pulsar-1001/s-dcRjP3", "no socket /tmp/pulsar-1001/s-aaBB"),
        ("no commit 1a2b3c4d5e", "no commit 9f8e7d6c5b"),
    ] {
        assert_eq!(same(one), same(other));
    }
    for (one, other) in [
        ("the checks failed after 12 min", "the setup failed after 12 min"),
        ("cannot read src/a.rs", "cannot read src/b.rs"),
        (&*in_run("20261227-231600"), "blocked: /home/a/work/x.py: no such file"),
    ] {
        assert_ne!(same(one), same(other));
    }
}

#[test]
fn a_long_reason_is_compared_whole_and_shown_cut() {
    let (hub, mut here) = struggling();
    let words = "a word ".repeat(22);
    for (run, time) in here.ran[0].runs.iter_mut().zip([9, 123_456]) {
        run.summary = format!("after {time} min: {words}and the end");
    }
    let board = board_of(&hub, Some(&here));
    let says = &board.struggles[1].says;
    assert!(says.starts_with("its last two runs failed") && says.ends_with("..."), "{says}");
}

#[test]
fn what_went_well_since_then_is_not_named() {
    let (mut hub, mut here) = struggling();
    // The head passed its review, the question has an answer, the ready task has a branch, and the runs passed.
    hub.statuses.insert("a".into(), vec![json!({"context": "pulsar/review", "state": "success", "creator": user(APP)})]);
    hub.comments.get_mut(&4).expect("comments").push(says("Yes.", "acme"));
    hub.branches.push("agents/pulsar/builder-b/issue-7".into());
    here.ran.clear();
    let board = board_of(&hub, Some(&here));
    assert_eq!((board.struggles.len(), board.repeats.len()), (0, 0), "{:?}", board.struggles);
    assert!(text_of(&hub, Some(&here)).contains("Who struggles\n  nothing struggles\nWhat repeats"));
}

#[test]
fn what_is_missing_is_named_and_it_never_says_that_nothing_struggles() {
    for (silent, says) in [
        ("/issues/30/", "how often #30 was sent back is not known"),
        ("comments of #4", "what #4 asks is not known"),
        ("/issues?", "the tasks, the questions and what waits are not known"),
    ] {
        let (mut hub, _) = struggling();
        hub.silent = Some(silent);
        let text = text_of(&hub, Some(&Here::default()));
        assert!(text.starts_with("NOT COMPLETE\n") && text.contains(says) && !text.contains("nothing struggles"), "{silent}: {text}");
    }
    let here = Here { damaged: vec!["A record of a run of squad-a is damaged: x.".into()], ..Here::default() };
    let text = text_of(&Hub::default(), Some(&here));
    assert!(text.starts_with("NOT COMPLETE\n  A record of a run of squad-a") && !text.contains("nothing struggles"), "{text}");
    assert!(text.contains("touch the same files\n  none"), "a damaged record hides no shared file: {text}");
}

#[test]
fn a_strangers_comment_issue_or_question_counts_for_nothing() {
    let (mut hub, here) = struggling();
    hub.comments.insert(30, vec![sent_back("mallory", [1, 2, 3])]);
    hub.comments.insert(4, vec![asks("mallory", "May I add a package?", "a table", "2026-12-27T20:00:00Z")]);
    hub.issues.push(issue(9, "mallory", "ready-for-human", "no"));
    hub.comments.insert(9, vec![asks(APP, "May I add a package?", "a table", "2026-12-27T20:00:00Z")]);
    let board = board_of(&hub, Some(&here));
    let tasks: Vec<_> = board.struggles.iter().map(|one| one.task).collect();
    assert_eq!(tasks, [None, Some(7)], "{:?}", board.struggles);
    assert_eq!(board.repeats.len(), 1, "{:?}", board.repeats);
}

#[test]
fn a_summary_of_a_run_changes_no_other_line() {
    let (hub, mut here) = struggling();
    let plain = board_of(&hub, Some(&here)).lines().len();
    for run in &mut here.ran[0].runs {
        run.summary = "x\u{1b}[2J\r  #999: y\u{2028}What repeats\u{202e}\nWho struggles".into();
    }
    here.ran[1].runs.clear();
    let lines = board_of(&hub, Some(&here)).lines();
    assert_eq!(lines.len(), plain);
    assert!(lines.iter().all(|line| !line.contains(['\n', '\r', '\u{1b}', '\u{2028}', '\u{202e}'])), "{lines:?}");
}

#[test]
fn a_session_is_told_nothing_of_the_runs_of_this_computer() {
    let (hub, _) = struggling();
    let text = text_of(&hub, None);
    assert!(text.contains("The runs, the pause and the usage limit of this computer are not told to a session."), "{text}");
    assert!(!text.contains("squad-") && !text.contains("failed"), "{text}");
}

#[test]
fn the_records_on_disk_are_read_up_to_the_last_run_that_passed() {
    let folder = tempfile::tempdir().expect("a folder");
    let at = |name: &str| folder.path().join(name);
    let computer = Computer::at(&at("home"), at("state"), at("config"), Systemd { units: at("units"), live: false }, Vec::new());
    let routine = |id: &str, key: &str, name: &str| Routine(serde_json::from_value(json!({"id": id, key: name})).expect("a table"));
    let routines = [routine("demo-night", "constellation", "night"), routine("demo-builder", "agent", "builder")];
    let write = |id: &str, day: u32, record: Value| {
        let run = at("state").join("runs").join(id).join(format!("202612{day}-000000"));
        std::fs::create_dir_all(&run).expect("a folder");
        std::fs::write(run.join("meta.json"), record.to_string()).expect("a record");
    };
    let record = |outcome: &str, summary: &str| json!({"started": "x", "outcome": outcome, "summary": summary});
    write("demo-night", 20, record("error", "before"));
    write("demo-night", 21, record("success", "done"));
    write(
        "demo-night",
        22,
        json!({"started": "x", "outcome": "error", "summary": "a", "sessions": [{"agent": "builder", "outcome": "cut", "line": "c"}]}),
    );
    write("demo-night", 23, record("paused", ""));
    write("demo-builder", 22, json!({"started": "x", "outcome": "cut", "summary": "b", "limit": true, "tasks": [4]}));

    let (ran, damaged) = runs_of(&computer, &routines);
    assert!(damaged.len() == 1 && damaged[0].contains("a session of builder"), "it has no record of its own: {damaged:?}");
    let night: Vec<_> = ran[0].runs.iter().map(|run| (run.summary.as_str(), run.failed.clone())).collect();
    assert_eq!((ran[0].name.as_str(), night), ("night", vec![("a", vec!["c".to_string()])]));
    let one = &ran[1].runs[0];
    assert_eq!((ran[1].name.as_str(), one.limit, one.tasks.as_slice()), ("builder", true, &[4][..]));

    write("demo-night", 24, json!({"broken": true}));
    let (ran, damaged) = runs_of(&computer, &routines);
    assert!(ran[0].runs.is_empty() && damaged.len() == 1 && damaged[0].contains("night is damaged"), "{damaged:?}");
}

/// The records of the squad `night`, written as the runner writes them: one of each session under its agent, and one of the
/// run with a line for each session.
struct Night {
    folder: tempfile::TempDir,
    computer: Computer,
    routines: [Routine; 3],
}

/// The agent, how its session ended, the first line of its report, the tasks that it worked on, and whether the usage limit
/// ended it.
type Ran1 = (&'static str, How, &'static str, &'static [u64], bool);

impl Night {
    fn new() -> Night {
        let folder = tempfile::tempdir().expect("a folder");
        let at = |name: &str| folder.path().join(name);
        let computer = Computer::at(&at("home"), at("state"), at("config"), Systemd { units: at("units"), live: false }, Vec::new());
        let routine = |id: &str, key: &str, name: &str| Routine(serde_json::from_value(json!({"id": id, key: name})).expect("a table"));
        let routines = [
            routine("demo-night", "constellation", "night"),
            routine("demo-planner", "agent", "planner"),
            routine("demo-builder", "agent", "builder"),
        ];
        Night { folder, computer, routines }
    }

    fn run(&self, hour: i8, sessions: &[Ran1]) {
        let started = jiff::civil::date(2026, 12, 27).at(hour, 0, 0, 0).to_zoned(jiff::tz::TimeZone::UTC).expect("a time");
        let mut listed = Vec::new();
        for (minute, &(agent, how, line, tasks, limit)) in (0..).zip(sessions) {
            let id = format!("demo-{agent}");
            let at = started.checked_add(SignedDuration::from_mins(minute)).expect("a time");
            let time = runs::time(&at);
            let record = Alone {
                id: id.clone(),
                started: time.clone(),
                ended: time.clone(),
                how,
                tag: String::new(),
                by: Some("demo-night".into()),
                summary: line.into(),
                told: None,
                around: Around { tasks: tasks.to_vec(), ..Around::default() },
                limit,
            };
            let folder = runs::new_folder(&self.computer, &id, &at).expect("a folder");
            runs::write_alone(&folder, &record).expect("a record");
            listed.push(runs::Session {
                agent: agent.into(),
                outcome: how.to_string(),
                line: line.into(),
                started: Some(time),
                ended: None,
                cost_usd: None,
            });
        }
        let lines: Vec<String> = sessions.iter().map(|(agent, how, line, ..)| format!("{agent}: {how} ({line})")).collect();
        let way = Way::Start { run: 1, of: 1, since: String::new() };
        let ended = Ended { started: &started, outcome: Outcome::Error, lines: &lines, way: Some(&way), sessions: &listed };
        runs::write(&self.computer, "demo-night", &ended).expect("a record");
    }

    fn here(&self) -> Here {
        let (ran, damaged) = runs_of(&self.computer, &self.routines);
        Here { ran, damaged, ..Here::default() }
    }

    /// What the board says of the squad, with #4 waiting for an answer.
    fn squad(&self) -> Option<String> {
        let (hub, _) = struggling();
        let text = text_of(&hub, Some(&self.here()));
        text.lines().find(|line| line.starts_with("  night: ")).map(str::to_string)
    }
}

const PLANNED: Ran1 = ("planner", How::Success, "nothing to do", &[], false);
const NO_ROOM: Ran1 = ("builder", How::Error, "no room on the disk", &[], false);

#[test]
fn a_squads_reason_is_that_of_the_session_that_failed() {
    let night = Night::new();
    night.run(1, &[PLANNED, NO_ROOM]);
    night.run(2, &[PLANNED, ("builder", How::Timeout, "stopped after 90 min", &[], false)]);
    assert_eq!(night.squad(), None, "a planner that passed is no reason");

    let night = Night::new();
    night.run(1, &[("planner", How::Success, "cut three tasks", &[], false), NO_ROOM]);
    night.run(2, &[PLANNED, NO_ROOM]);
    let says = "  night: its last two runs failed for the same reason: no room on the disk. More hands: can help.";
    assert_eq!(night.squad().as_deref(), Some(says));
}

#[test]
fn a_squads_line_knows_the_causes_of_its_sessions() {
    for (tasks, limit, cause) in [(&[4][..], false, "an open question"), (&[], true, "a usage limit")] {
        let night = Night::new();
        for hour in [1, 2] {
            night.run(hour, &[PLANNED, ("builder", How::Blocked, "blocked: no key", tasks, limit)]);
        }
        let line = night.squad().expect("the squad struggles");
        assert!(line.ends_with(&format!("More hands: no help, because of {cause}.")), "{line}");
    }
}

#[test]
fn a_session_without_a_record_leaves_the_help_of_more_hands_unknown() {
    let night = Night::new();
    night.run(1, &[NO_ROOM]);
    night.run(2, &[NO_ROOM]);
    std::fs::remove_dir_all(night.folder.path().join("state/runs/demo-builder")).expect("removed");
    assert!(night.squad().expect("the squad struggles").ends_with("More hands: not known."));
    assert!(night.here().damaged.iter().any(|line| line.contains("a session of builder")), "{:?}", night.here().damaged);
}

#[test]
fn a_long_repeated_reason_is_shown_cut() {
    let (hub, mut here) = struggling();
    for run in here.ran.iter_mut().flat_map(|one| &mut one.runs) {
        run.summary = "a word ".repeat(40);
    }
    let says = &board_of(&hub, Some(&here)).repeats[0].says;
    assert!(says.starts_with("runs failed: a word") && says.ends_with("..."), "{says}");
}

/// A run of the CI, as GitHub lists it. `from` is the repository of its branch, and 10 is this one. The later `id` is newer.
fn ci(id: u64, branch: &str, sha: &str, event: &str, conclusion: Option<&str>) -> Value {
    json!({"id": id, "event": event, "status": if conclusion.is_some() { "completed" } else { "in_progress" },
           "conclusion": conclusion, "path": ".github/workflows/ci.yml@main", "head_branch": branch, "head_sha": sha,
           "created_at": format!("2026-12-28T10:00:{id:02}Z"), "actor": user(APP), "repository": {"id": 10},
           "head_repository": {"id": 10}})
}

const TARGET: &str = "agents/pulsar/main";

/// One open change of the agents, #10, whose head is `a`, and what the checks then say of the target and of it.
fn checked(runs: Vec<Value>) -> Vec<(String, String, Vec<String>)> {
    let hub = Hub { pulls: vec![work(10, "builder", 3), pull(11, "acme", "fix", 10, "a fix")], runs, ..Hub::default() };
    states(&hub)
}

fn states(hub: &Hub) -> Vec<(String, String, Vec<String>)> {
    let policy = hub.policy();
    let mut board = read(hub, &policy, &Labels::noted(&BTreeMap::new()), &BTreeMap::new(), None, now()).expect("a board");
    board.read_checks(hub, &policy, &[TARGET.into()]);
    let json = serde_json::to_value(&board).expect("json");
    let text = |one: &Value| one.as_str().expect("a text").to_string();
    let failed = |one: &Value| one["failed"].as_array().expect("a list").iter().map(text).collect();
    json["checks"].as_array().expect("checks").iter().map(|one| (text(&one["on"]), text(&one["state"]), failed(one))).collect()
}

fn state(on: &str, state: &str, failed: &[&str]) -> (String, String, Vec<String>) {
    (on.into(), state.into(), failed.iter().map(ToString::to_string).collect())
}

#[test]
fn the_red_checks_name_the_target_and_each_red_change_of_the_agents() {
    let found = checked(vec![
        ci(2, TARGET, "t", "push", Some("failure")),
        ci(1, "agents/pulsar/builder/issue-3", "a", "pull_request", Some("timed_out")),
    ]);
    assert_eq!(found, [state(TARGET, "red", &["ci.yml"]), state("#10", "red", &["ci.yml"])]);
}

#[test]
fn the_newest_finished_run_of_a_workflow_counts() {
    let mended = checked(vec![ci(2, TARGET, "u", "push", Some("success")), ci(1, TARGET, "t", "push", Some("failure"))]);
    assert_eq!(mended[0], state(TARGET, "green", &[]));
    let still = checked(vec![
        ci(3, TARGET, "v", "push", None),
        ci(2, TARGET, "u", "push", Some("cancelled")),
        ci(1, TARGET, "t", "push", Some("failure")),
    ]);
    assert_eq!(still[0], state(TARGET, "red", &["ci.yml"]));
    let mut other = ci(2, TARGET, "t", "push", Some("success"));
    other["path"] = ".github/workflows/lint.yml".into();
    assert_eq!(checked(vec![other, ci(1, TARGET, "t", "push", Some("failure"))])[0], state(TARGET, "red", &["ci.yml"]));
}

#[test]
fn a_run_of_one_event_that_passed_hides_no_failure_of_another() {
    // The two events test different code: the branch, and its merge into the base.
    for (newer, older) in [("pull_request", "push"), ("push", "pull_request")] {
        let found = checked(vec![
            ci(4, TARGET, "t", newer, Some("success")),
            ci(3, TARGET, "t", older, Some("failure")),
            ci(2, "agents/pulsar/builder/issue-3", "a", newer, Some("success")),
            ci(1, "agents/pulsar/builder/issue-3", "a", older, Some("failure")),
        ]);
        assert_eq!(found, [state(TARGET, "red", &["ci.yml"]), state("#10", "red", &["ci.yml"])], "{older}");
    }
    // A file that failed for both events is named once.
    let both = checked(vec![ci(2, TARGET, "t", "push", Some("failure")), ci(1, TARGET, "t", "pull_request", Some("failure"))]);
    assert_eq!(both[0], state(TARGET, "red", &["ci.yml"]));
}

#[test]
fn a_branch_or_a_change_with_no_finished_run_is_not_known_and_never_green() {
    let unknown = [state(TARGET, "not known", &[]), state("#10", "not known", &[])];
    assert_eq!(checked(Vec::new()), unknown);
    let nothing = |conclusion| vec![ci(2, TARGET, "t", "push", conclusion), ci(1, "x", "a", "push", conclusion)];
    for conclusion in [None, Some("skipped"), Some("cancelled")] {
        assert_eq!(checked(nothing(conclusion)), unknown, "{conclusion:?}");
    }
    // A workflow that was skipped says nothing, and one that still runs on the head of a change keeps it from being green.
    let mut skipped = ci(2, "x", "a", "pull_request", Some("skipped"));
    skipped["path"] = ".github/workflows/owner.yml".into();
    assert_eq!(checked(vec![skipped.clone(), ci(1, "x", "a", "push", Some("success"))])[1], state("#10", "green", &[]));
    skipped["conclusion"] = Value::Null;
    assert_eq!(checked(vec![skipped, ci(1, "x", "a", "push", Some("success"))])[1], state("#10", "not known", &[]));
}

#[test]
fn a_run_of_a_fork_of_a_stranger_or_of_a_comment_makes_nothing_red_and_nothing_green() {
    for conclusion in ["failure", "success"] {
        let mut fork = ci(3, TARGET, "a", "push", Some(conclusion));
        fork["head_repository"] = json!({"id": 77});
        let mut stranger = ci(2, TARGET, "a", "pull_request", Some(conclusion));
        stranger["actor"] = user("mallory");
        let comment = ci(1, TARGET, "a", "issue_comment", Some(conclusion));
        let found = checked(vec![fork, stranger, comment]);
        assert_eq!(found, [state(TARGET, "not known", &[]), state("#10", "not known", &[])], "{conclusion}");
    }
}

#[test]
fn the_checks_cost_one_call_however_many_changes_are_open() {
    for changes in [0, 1, 30] {
        let hub = Hub { pulls: (101..101 + changes).map(|number| work(number, "builder", number - 100)).collect(), ..Hub::default() };
        let policy = hub.policy();
        let mut board = read(&hub, &policy, &Labels::noted(&BTreeMap::new()), &BTreeMap::new(), None, now()).expect("a board");
        let before = hub.asked.get();
        board.read_checks(&hub, &policy, &[TARGET.into(), "agents/pulsar/night".into()]);
        assert_eq!(hub.asked.get(), before + 1, "{changes}");
    }
}

#[test]
fn the_board_has_the_checks_only_where_they_were_read_and_says_when_github_gave_none() {
    let mut hub = whole();
    assert!(!hub.text().contains("Checks on GitHub"), "a session is told no more");
    hub.silent = Some("/actions/runs");
    let policy = hub.policy();
    let mut board = read(&hub, &policy, &Labels::noted(&BTreeMap::new()), &BTreeMap::new(), None, now()).expect("a board");
    board.read_checks(&hub, &policy, &[TARGET.into()]);
    let text = board.lines().join("\n");
    assert!(text.contains("GitHub did not answer: the checks on GitHub are not known."), "{text}");
    assert!(text.contains("Checks on GitHub\n  agents/pulsar/main: not known\n  #10: not known"), "{text}");
}
