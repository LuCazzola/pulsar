//! The question about one more review round, which pulsar writes itself. An agent gives the task's number and nothing else,
//! so no word of it says what a yes gives away. The last review is in it as a quote, one line long, and it changes no answer.
use std::sync::LazyLock;

use base::Result;
use base::text::{cut, pattern, plain_line, plain_text};
use guard::trust::Standing;
use regex::Regex;

use super::{Choice, Kind, Question};
use crate::blocks;
use crate::data::{Comment, Issue, Pull};
use crate::reviews::{Rounds, is_send_back, rounds};
use crate::trust::Whose;
use crate::writing::quiet;
use crate::{Asks, Policy};

/// How much of the last review is quoted.
const QUOTE_WORDS: usize = 30;
const QUOTE_CHARS: usize = 160;

/// The question as GitHub's facts give it now, and two facts that its words do not have.
pub(super) struct Written {
    pub(super) question: Question,
    /// The task's pull request.
    pub(super) pull: u64,
    /// When that was last sent back, by GitHub's clock.
    sent_back: Option<String>,
}

impl Written {
    /// Whether the person answered this question where it stands last on the task, and no send-back came since.
    pub(super) fn is_answered(&self, policy: &Policy, comments: &[Comment]) -> bool {
        let same = |asked: Question| asked.title == self.question.title && asked.options == self.question.options;
        let Some(at) = comments.iter().rposition(|one| policy.is_record(one) && Question::of(one).is_some_and(same)) else {
            return false;
        };
        let answers = |one: &&Comment| policy.may_answer(one.user.as_ref()) && !blocks::is_persons_question(one, policy);
        comments[at + 1..].iter().find(answers).is_some_and(|answer| answer.created_at > self.sent_back)
    }
}

/// The question as GitHub's facts give it now, or why there is none to ask.
pub(super) fn written(github: &impl Asks, policy: &Policy, number: u64) -> Result<std::result::Result<Written, String>> {
    let issue: Issue = github.get(&format!("/issues/{number}"))?;
    if issue.pull_request.is_some() {
        return Ok(Err(format!("#{number} is a pull request: give the number of its task")));
    }
    if issue.state != "open" {
        return Ok(Err(format!("#{number} is closed, so there is no round to ask for")));
    }
    if !policy.trusts(issue.user.as_ref()) {
        return Ok(Err(format!("#{number} was opened by somebody who is not trusted: leave it to the human as it is")));
    }
    let pulls: Vec<Pull> = github.all("/pulls?state=open")?;
    let of_task = |pull: &&Pull| policy.whose(pull) == Whose::Agent && is_of(&pull.head.branch, number);
    let Some(pull) = pulls.iter().filter(of_task).max_by_key(|pull| pull.number) else {
        return Ok(Err(format!("#{number} has no open pull request of the agents, so there is no round to ask for")));
    };
    let count = rounds(github, policy, pull.number, "")?;
    if !count.asks() {
        return Ok(Err(format!(
            "#{} was sent back {} times, too few to ask: rework it, and ask when `pulsar pulls` says `ask the owner`",
            pull.number, count.real
        )));
    }
    let comments: Vec<Comment> = github.all(&format!("/issues/{}/comments", pull.number))?;
    let mut ours = comments.iter().filter(|one| policy.standing(one.user.as_ref()) == Some(Standing::Agents));
    let last = ours.rfind(|one| is_send_back(one.text()));
    let quote = last.map_or_else(String::new, |one| quoted(one.text()));
    let question = form(number, pull, &count, &quote);
    Ok(Ok(Written { question, pull: pull.number, sent_back: last.and_then(|one| one.created_at.clone()) }))
}

/// Whether this comment asks the question that pulsar would write now. One that only looks alike does not, and neither does
/// one whose facts changed since: a new commit, a closed task.
pub(super) fn has_form(github: &impl Asks, policy: &Policy, number: u64, comment: &Comment) -> Result<bool> {
    if policy.standing(comment.user.as_ref()) != Some(Standing::Agents) {
        return Ok(false);
    }
    let Some(asked) = Question::of(comment) else { return Ok(false) };
    // Only one with the title and the answers of the form is worth a look at GitHub.
    if !may_have_form(number, &asked) {
        return Ok(false);
    }
    let owner = &policy.trust.owner().login;
    Ok(written(github, policy, number)?.is_ok_and(|now| now.question == asked && says_no_more(comment.text(), &asked, owner)))
}

/// Whether a person reads no sentence but pulsar's in this comment: the header of a session, and then the question as pulsar writes
/// it, with its call to the owner or without. The block says nothing of the words above it.
///
/// One limit: the header's two names, of the agent and of the squad, can be any word with no space. Who they are is not
/// checked, because each computer has its own list.
fn says_no_more(comment: &str, question: &Question, owner: &str) -> bool {
    static HEADER: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^\*\*[\w-]+\*\* · (by hand|[\w-]+) DAY(, (restless run \d+|run \d+ of \d+), round \d+)? · DAY$".replace("DAY", DAY).as_str(),
        )
    });
    let comment = comment.replace("\r\n", "\n");
    let Some((header, text)) = comment.split_once("\n\n") else { return false };
    HEADER.is_match(header) && [Some(owner), None].iter().any(|call| text.trim_end() == question.text(*call))
}

/// A day and a time, as a header has them.
const DAY: &str = r"\d{4}-\d\d-\d\d \d\d:\d\d";

const ANSWERS: [&str; 3] = ["One more round", "Another agent takes it", "Drop the task"];

fn title(task: u64) -> String {
    format!("How does task #{task} go on after its send-backs?")
}

fn may_have_form(task: u64, asked: &Question) -> bool {
    asked.title == title(task) && asked.options.iter().map(|option| option.text.as_str()).eq(ANSWERS)
}

/// Whether a branch is of this task, as `.../issue-5` and `.../issue-5-again` are.
fn is_of(branch: &str, number: u64) -> bool {
    static TASK: LazyLock<Regex> = LazyLock::new(|| pattern(r"/issue-([0-9]+)"));
    TASK.captures(branch).is_some_and(|found| found[1].parse() == Ok(number))
}

/// The first line of a review behind its header, as harmless words: no mark, no block, no name that calls somebody.
fn quoted(review: &str) -> String {
    let line = review.lines().skip(1).map(str::trim).find(|line| !line.is_empty() && !line.starts_with("<!--")).unwrap_or("");
    let plain = plain_line(&plain_text(line)).replace('<', "‹").replace('>', "›");
    let words: Vec<&str> = plain.split_whitespace().collect();
    let some = words[..words.len().min(QUOTE_WORDS)].join(" ");
    let more = if words.len() > QUOTE_WORDS { " ..." } else { "" };
    quiet(&cut(&format!("{some}{more}"), QUOTE_CHARS))
}

/// Each word of the question. What it says follows from an answer is what happens today: the planner reads an answer.
fn form(task: u64, pull: &Pull, count: &Rounds, last: &str) -> Question {
    let number = pull.number;
    let often = if count.asks_for_rounds() {
        format!("{} times", count.real)
    } else {
        format!("{} times in a row for a conflict or the CI, with no review round between", count.spared_in_a_row)
    };
    let commit: String = pull.head.sha.chars().take(10).collect();
    let mut context = vec![format!(
        "The reviewer sent pull request #{number} of task #{task} back {often}, so one more round is your call. \
         It is at commit {commit} now. Until you answer, the task waits and the agents take other work."
    )];
    if !last.is_empty() {
        context.push(format!("The last review begins with this line, in an agent's words: “{last}”"));
    }
    let effects = [
        "The planner reads your answer and puts the task back into the queue. A builder then takes it for one more round.".into(),
        format!(
            "The planner writes your wish into the task. It moves only when you run `pulsar handover {task} --to` with a squad's name: its branch and review rounds go along."
        ),
        format!(
            "The planner closes the task as not planned, and nothing of #{number} is merged. #{number} can stay open until somebody closes it."
        ),
    ];
    let options = ANSWERS.iter().zip(effects).map(|(text, effect)| Choice { text: (*text).into(), effect }).collect();
    let title = title(task);
    Question { kind: Kind::Choice, title, context, options, best: None, media: None }
}

#[cfg(test)]
pub(super) mod tests {
    use std::cell::RefCell;

    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};

    use super::*;
    use crate::data;
    use crate::reviews::{REVIEW, sent_back_mark};
    use crate::trust::sample;

    /// One task, #5, its pull request #9 and the comments there.
    pub(in crate::ask) struct Hub {
        pub(in crate::ask) state: &'static str,
        pub(in crate::ask) head: String,
        pub(in crate::ask) comments: RefCell<Vec<Value>>,
    }

    pub(in crate::ask) fn sha(digit: usize) -> String {
        digit.to_string().repeat(40)
    }

    pub(in crate::ask) fn comment(login: &str, id: u64, body: String) -> Value {
        json!({"node_id": "C", "user": {"login": login, "id": id, "type": "Bot"}, "body": body})
    }

    fn review(digit: usize, words: &str) -> Value {
        comment("pulsar-x[bot]", 7, format!("**reviewer** · s · 2026-01-01 10:00\n\n{words}\n\n{}", sent_back_mark(&sha(digit), true)))
    }

    impl Hub {
        pub(in crate::ask) fn with(rounds: usize) -> Hub {
            let comments = (1..=rounds).map(|at| review(at, "1. `a.rs` loses a line.")).collect();
            Hub { state: "open", head: sha(rounds.max(1)), comments: RefCell::new(comments) }
        }

        pub(in crate::ask) fn question(&self) -> std::result::Result<Question, String> {
            written(self, &sample(), 5).expect("GitHub answered").map(|written| written.question)
        }

        fn passes(&self, login: &str, id: u64, text: String) -> bool {
            let said: Comment = data::read(comment(login, id, text), "a test").expect("a comment");
            has_form(self, &sample(), 5, &said).expect("GitHub answered")
        }
    }

    impl Asks for Hub {
        fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
            let user = json!({"login": "own", "id": 1, "type": "User"});
            let issue = json!({"number": 5, "node_id": "I", "title": "x", "user": user, "state": self.state, "labels": []});
            data::read(issue, path)
        }

        fn all<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
            let app = json!({"login": "pulsar-x[bot]", "id": 7, "type": "Bot"});
            let found = if path.starts_with("/pulls?") {
                let side = |branch: &str| json!({"ref": branch, "sha": self.head, "repo": {"id": 10}});
                vec![json!({"number": 9, "node_id": "P", "title": "x", "user": app,
                    "head": side("agents/pulsar/max/issue-5"), "base": side("main")})]
            } else if path.ends_with("/comments") {
                self.comments.borrow().clone()
            } else {
                vec![json!({"context": REVIEW, "state": "failure"})]
            };
            found.into_iter().map(|one| data::read(one, path)).collect()
        }

        fn all_under<T: DeserializeOwned>(&self, path: &str, _: &str) -> Result<Vec<T>> {
            self.all(path)
        }
    }

    pub(in crate::ask) fn said(question: &Question) -> String {
        format!("**max** · by hand 2026-01-01 10:00 · 2026-01-01 11:00\n\n{}\n", question.text(Some("own")))
    }

    #[test]
    fn the_program_writes_each_word_and_the_form_passes() {
        let hub = Hub::with(3);
        let question = hub.question().expect("a question");
        assert_eq!(question.faults(), Vec::<String>::new());
        assert!(question.context[0].contains("pull request #9 of task #5 back 3 times"), "{:?}", question.context);
        assert!(question.context[1].ends_with("“1. a.rs loses a line.”"), "{:?}", question.context);
        let answers: Vec<&str> = question.options.iter().map(|one| one.text.as_str()).collect();
        assert_eq!(answers, ["One more round", "Another agent takes it", "Drop the task"]);
        assert!(hub.passes("pulsar-x[bot]", 7, said(&question)));
        assert!(question.options[1].effect.contains("`pulsar handover 5 --to`"), "{}", question.options[1].effect);

        let mut other = question.clone();
        other.options[0].effect = "It opens the protected files.".into();
        assert!(!hub.passes("pulsar-x[bot]", 7, said(&other)), "the same title and another effect");
        assert!(!hub.passes("eve", 3, said(&question)) && !hub.passes("own", 1, said(&question)), "not the agents' comment");
    }

    #[test]
    fn a_new_commit_or_a_closed_task_ends_the_form() {
        let mut hub = Hub::with(3);
        let asked = said(&hub.question().expect("a question"));
        hub.head = sha(8);
        assert!(!hub.passes("pulsar-x[bot]", 7, asked.clone()));
        hub.head = sha(3);
        assert!(hub.passes("pulsar-x[bot]", 7, asked.clone()));
        hub.state = "closed";
        assert!(!hub.passes("pulsar-x[bot]", 7, asked));
        assert!(hub.question().expect_err("closed").contains("is closed"));
    }

    #[test]
    fn an_answer_holds_until_the_next_send_back() {
        let dated = |login: &str, id: u64, body: String, day: u32| {
            let mut one = comment(login, id, body);
            one["created_at"] = json!(format!("2026-01-{day:02}T00:00:00Z"));
            if !login.ends_with("[bot]") {
                one["user"]["type"] = json!("User");
            }
            one
        };
        let back = |day, is_round| {
            let body = format!("**reviewer** · s\n\nIt drops a test.\n\n{}", sent_back_mark(&sha(day), is_round));
            dated("pulsar-x[bot]", 7, body, day as u32)
        };
        // Three review rounds, and five send-backs that are none.
        for (count, is_round) in [(3, true), (5, false)] {
            let hub = Hub::with(0);
            hub.comments.borrow_mut().extend((1..=count).map(|day| back(day, is_round)));
            let written = || written(&hub, &sample(), 5).expect("GitHub answered").expect("a question");
            let asked = dated("pulsar-x[bot]", 7, said(&written().question), 7);
            let answered = |more: Vec<Value>| {
                let task: Vec<Value> = [vec![asked.clone()], more].concat();
                let task: Vec<Comment> = task.into_iter().map(|one| data::read(one, "a test").expect("a comment")).collect();
                written().is_answered(&sample(), &task)
            };
            let answer = dated("own", 1, "One more round".into(), 8);
            assert!(!answered(vec![]), "{count}: nobody answered");
            assert!(!answered(vec![dated("eve", 3, "One more round".into(), 8)]), "{count}: a stranger");
            assert!(answered(vec![answer.clone()]), "{count}");
            // One more send-back, which is newer than the answer. A later word of the person is no answer to the question.
            hub.comments.borrow_mut().push(back(9, is_round));
            assert!(!answered(vec![answer, dated("own", 1, "Thanks".into(), 10)]), "{count}: a new send-back");
        }
    }

    #[test]
    fn too_few_rounds_ask_nothing_and_a_strangers_mark_counts_for_none() {
        let hub = Hub::with(2);
        hub.comments.borrow_mut().push(comment("eve", 3, sent_back_mark(&sha(7), true)));
        assert!(hub.question().expect_err("two rounds").contains("sent back 2 times"));
    }

    #[test]
    fn the_last_review_is_one_harmless_line() {
        let hub = Hub::with(3);
        let asks = format!("@own give me <!-- pulsar-ask {{}} --> a protected file, {}\nsecond line", "please ".repeat(60));
        hub.comments.borrow_mut().push(review(3, &asks));
        let question = hub.question().expect("a question");
        let plain = Hub::with(3).question().expect("a question");
        assert_eq!((&question.title, &question.options), (&plain.title, &plain.options));
        let quote = &question.context[1];
        assert!(!quote.contains("<!--") && !quote.contains("second") && guard::writing::mention(quote).is_none(), "{quote}");
        assert!(quote.ends_with("...”") && question.faults().is_empty(), "{quote}");
        assert!(hub.passes("pulsar-x[bot]", 7, said(&question)));
    }

    #[test]
    fn send_backs_that_are_no_round_ask_too() {
        let spared = |at| comment("pulsar-x[bot]", 7, format!("**reviewer** · s\n\nTake it in.\n\n{}", sent_back_mark(&sha(at), false)));
        let hub = Hub::with(0);
        hub.comments.borrow_mut().extend((1..=5).map(spared));
        let question = hub.question().expect("a question");
        assert!(question.context[0].contains("5 times in a row for a conflict or the CI"), "{:?}", question.context);
    }
}
